//! Stateless access to Codex Responses through the ChatGPT backend.
//!
//! The request fields and streaming behavior are materially adapted from
//! `openai/codex` files `codex-rs/codex-api/src/common.rs`,
//! `codex-rs/codex-api/src/endpoint/responses.rs`, and
//! `codex-rs/core/src/client.rs` at pinned commit
//! `50ef7395faee1d0e2d01730f9636aa06091c7be3`:
//! <https://github.com/openai/codex/tree/50ef7395faee1d0e2d01730f9636aa06091c7be3>.

use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{borrow::Cow, collections::BTreeMap, error, fmt, mem, str};

pub use crate::Credentials;
use crate::ExposeSecret;

const ENDPOINT: &str = "https://chatgpt.com/backend-api/codex/responses";
const USER_AGENT: &str = concat!("provider-codex/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Reasoning {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StreamOptions {
    pub reasoning_summary_delivery: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TextControls {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verbosity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<TextFormat>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TextFormat {
    pub r#type: String,
    pub strict: bool,
    pub schema: Value,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub model: String,
    pub instructions: String,
    pub input: Vec<Value>,
    pub tools: Option<Vec<Value>>,
    pub tool_choice: String,
    pub parallel_tool_calls: bool,
    pub reasoning: Option<Reasoning>,
    pub stream_options: Option<StreamOptions>,
    pub include: Vec<String>,
    pub service_tier: Option<String>,
    pub prompt_cache_key: Option<String>,
    pub text: Option<TextControls>,
    pub client_metadata: Option<BTreeMap<String, String>>,
}

impl Request {
    pub fn new(model: impl Into<String>, input: Vec<Value>) -> Self {
        Self {
            model: model.into(),
            instructions: String::new(),
            input,
            tools: None,
            tool_choice: "auto".to_string(),
            parallel_tool_calls: false,
            reasoning: None,
            stream_options: None,
            include: vec!["reasoning.encrypted_content".to_string()],
            service_tier: None,
            prompt_cache_key: None,
            text: None,
            client_metadata: None,
        }
    }
}

#[derive(Serialize)]
struct WireRequest<'a> {
    model: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    instructions: &'a str,
    input: &'a [Value],
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<&'a [Value]>,
    tool_choice: &'a str,
    parallel_tool_calls: bool,
    reasoning: Option<&'a Reasoning>,
    store: bool,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream_options: Option<&'a StreamOptions>,
    include: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    service_tier: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt_cache_key: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<&'a TextControls>,
    #[serde(skip_serializing_if = "Option::is_none")]
    client_metadata: Option<&'a BTreeMap<String, String>>,
}

impl<'a> From<&'a Request> for WireRequest<'a> {
    fn from(request: &'a Request) -> Self {
        Self {
            model: &request.model,
            instructions: &request.instructions,
            input: &request.input,
            tools: request.tools.as_deref(),
            tool_choice: &request.tool_choice,
            parallel_tool_calls: request.parallel_tool_calls,
            reasoning: request.reasoning.as_ref(),
            store: false,
            stream: true,
            stream_options: request.stream_options.as_ref(),
            include: &request.include,
            service_tier: request.service_tier.as_deref(),
            prompt_cache_key: request.prompt_cache_key.as_deref(),
            text: request.text.as_ref(),
            client_metadata: request.client_metadata.as_ref(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct Event {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}

#[derive(Debug)]
pub struct EventStream {
    response: reqwest::Response,
    buffer: FrameBuffer,
    finished: bool,
    pub request_id: Option<Box<str>>,
    pub model: Option<Box<str>>,
    pub turn_state: Option<Box<str>>,
}

impl EventStream {
    pub async fn next(&mut self) -> Result<Option<Event>, Error> {
        loop {
            let Some(frame) = self.buffer.take_frame(self.finished) else {
                if self.finished {
                    return Ok(None);
                }
                let status = self.response.status();
                match self
                    .response
                    .chunk()
                    .await
                    .map_err(|source| Error::BodyRead { status, source })?
                {
                    Some(chunk) => self.buffer.append(&chunk),
                    None => self.finished = true,
                }
                continue;
            };

            match parse_frame(frame)? {
                ParsedFrame::Event(event) => return Ok(Some(event)),
                ParsedFrame::Done => {
                    self.finished = true;
                    self.buffer = FrameBuffer::default();
                    return Ok(None);
                }
                ParsedFrame::Ignore => {}
            }
        }
    }
}

pub enum Error {
    InvalidCredentials(&'static str),
    InvalidRequest(&'static str),
    Exchange(reqwest::Error),
    /// Reading the response body failed after receiving the HTTP status.
    BodyRead {
        status: StatusCode,
        source: reqwest::Error,
    },
    Response {
        status: StatusCode,
        body: Box<str>,
    },
    Utf8(str::Utf8Error),
    Decode(serde_json::Error),
}

impl Error {
    pub fn status(&self) -> Option<StatusCode> {
        match self {
            Self::Response { status, .. } | Self::BodyRead { status, .. } => Some(*status),
            _ => None,
        }
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BodyRead { status, .. } => {
                write!(
                    formatter,
                    "Codex response body read failed after HTTP {status}"
                )
            }
            Self::InvalidCredentials(field) => write!(formatter, "Codex {field} is empty"),
            Self::InvalidRequest(field) => write!(formatter, "Codex Responses {field} is empty"),
            Self::Exchange(_) => formatter.write_str("Codex Responses request failed"),
            Self::Response { status, .. } => {
                write!(formatter, "Codex Responses request returned {status}")
            }
            Self::Utf8(error) => write!(formatter, "invalid Codex Responses event text: {error}"),
            Self::Decode(error) => write!(
                formatter,
                "invalid Codex Responses event at line {} column {}",
                error.line(),
                error.column()
            ),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::BodyRead { source, .. } => Some(source),
            Self::Exchange(error) => Some(error),
            Self::Utf8(error) => Some(error),
            Self::Decode(error) => Some(error),
            Self::InvalidCredentials(_) | Self::InvalidRequest(_) | Self::Response { .. } => None,
        }
    }
}

pub async fn call(
    client: &Client,
    credentials: Credentials<'_>,
    request: &Request,
) -> Result<EventStream, Error> {
    stream_from(client, credentials, request, ENDPOINT).await
}

async fn stream_from(
    client: &Client,
    credentials: Credentials<'_>,
    request: &Request,
    endpoint: &str,
) -> Result<EventStream, Error> {
    if credentials.access_token.expose_secret().trim().is_empty() {
        return Err(Error::InvalidCredentials("access token"));
    }
    if credentials.account_id.expose_secret().trim().is_empty() {
        return Err(Error::InvalidCredentials("account ID"));
    }
    if request.model.trim().is_empty() {
        return Err(Error::InvalidRequest("model"));
    }

    let response = client
        .post(endpoint)
        .bearer_auth(credentials.access_token.expose_secret())
        .header("ChatGPT-Account-Id", credentials.account_id.expose_secret())
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .header(reqwest::header::ACCEPT, "text/event-stream")
        .json(&WireRequest::from(request))
        .send()
        .await
        .map_err(Error::Exchange)?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|source| Error::BodyRead { status, source })?
            .into_boxed_str();
        return Err(Error::Response { status, body });
    }

    let request_id = response_header(&response, "x-request-id");
    let model = response_header(&response, "openai-model")
        .or_else(|| response_header(&response, "x-openai-model"));
    let turn_state = response_header(&response, "x-codex-turn-state");

    Ok(EventStream {
        response,
        buffer: FrameBuffer::default(),
        finished: false,
        request_id,
        model,
        turn_state,
    })
}

fn response_header(response: &reqwest::Response, name: &str) -> Option<Box<str>> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(Into::into)
}

#[derive(Debug, Default)]
struct FrameBuffer {
    bytes: Vec<u8>,
    frame_start: usize,
    scanned: usize,
    line_start: usize,
    skip_lf: bool,
}

impl FrameBuffer {
    fn append(&mut self, chunk: &[u8]) {
        // Compact only when more input is needed. Complete frames from the
        // same chunk are borrowed in place without shifting the unread tail.
        if self.frame_start > 0 {
            self.bytes.drain(..self.frame_start);
            self.scanned -= self.frame_start;
            self.line_start -= self.frame_start;
            self.frame_start = 0;
        }
        self.bytes.extend_from_slice(chunk);
    }

    fn take_frame(&mut self, eof: bool) -> Option<&[u8]> {
        while let Some(&byte) = self.bytes.get(self.scanned) {
            let index = self.scanned;
            self.scanned += 1;

            // CR ends a line immediately. Swallow its optional LF even when
            // the pair crosses a network chunk or a dispatched frame.
            if mem::take(&mut self.skip_lf) && byte == b'\n' {
                self.line_start = self.scanned;
                continue;
            }
            if matches!(byte, b'\r' | b'\n') {
                self.skip_lf = byte == b'\r';
                let empty_line = index == self.line_start;
                self.line_start = self.scanned;
                if empty_line {
                    let start = mem::replace(&mut self.frame_start, self.scanned);
                    return Some(&self.bytes[start..index]);
                }
            }
        }
        if eof && self.frame_start < self.bytes.len() {
            let start = mem::replace(&mut self.frame_start, self.bytes.len());
            return Some(&self.bytes[start..]);
        }
        None
    }
}

enum ParsedFrame {
    Event(Event),
    Done,
    Ignore,
}

fn parse_frame(frame: &[u8]) -> Result<ParsedFrame, Error> {
    let frame = str::from_utf8(frame).map_err(Error::Utf8)?;
    let mut data: Option<Cow<'_, str>> = None;

    for line in frame.split(['\r', '\n']) {
        let value = if line == "data" {
            ""
        } else if let Some(value) = line.strip_prefix("data:") {
            value.strip_prefix(' ').unwrap_or(value)
        } else {
            continue;
        };

        if let Some(data) = &mut data {
            let data = data.to_mut();
            data.push('\n');
            data.push_str(value);
        } else {
            data = Some(Cow::Borrowed(value));
        }
    }

    let Some(data) = data else {
        return Ok(ParsedFrame::Ignore);
    };
    if data == "[DONE]" {
        return Ok(ParsedFrame::Done);
    }

    serde_json::from_str(&data)
        .map(ParsedFrame::Event)
        .map_err(Error::Decode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use provider_test_support::{serve, serve_json, serve_with_headers};
    use serde_json::json;

    #[test]
    fn parses_line_endings_across_chunk_boundaries() {
        for line_ending in ["\r", "\n", "\r\n"] {
            let wire = format!(
                ": keepalive{line_ending}event: message{line_ending}\
                 data: {{\"type\":\"response.output_text.delta\",{line_ending}\
                 data: \"delta\":\"hello 🌍\"}}{line_ending}{line_ending}\
                 data: [DONE]{line_ending}{line_ending}"
            );
            assert_decodes_chunks(wire.as_bytes());
        }
    }

    #[test]
    fn parses_mixed_line_endings_across_chunk_boundaries() {
        assert_decodes_chunks(
            concat!(
                ": keepalive\r\n",
                "event: message\r",
                "data: {\"type\":\"response.output_text.delta\",\n",
                "data: \"delta\":\"hello 🌍\"}\n\r",
                "data: [DONE]\r\n\r",
            )
            .as_bytes(),
        );
    }

    #[test]
    fn borrows_batched_frames_and_emits_a_partial_tail_once_at_eof() {
        let mut buffer = FrameBuffer::default();
        let wire = b"data: first\n\ndata: second\r\rdata: th";
        buffer.append(wire);
        let first = buffer.bytes.as_ptr();
        let second = buffer.bytes[b"data: first\n\n".len()..].as_ptr();
        assert_eq!(buffer.take_frame(false).unwrap().as_ptr(), first);
        assert_eq!(buffer.take_frame(false).unwrap().as_ptr(), second);
        assert!(buffer.take_frame(false).is_none());
        buffer.append(b"ird");
        assert!(buffer.take_frame(false).is_none());
        assert_eq!(buffer.take_frame(true), Some(b"data: third".as_slice()));
        assert!(buffer.take_frame(true).is_none());
    }

    fn assert_decodes_chunks(wire: &[u8]) {
        for chunk_size in 1..=wire.len() {
            let mut buffer = FrameBuffer::default();
            let mut events = Vec::new();
            let mut done = 0;
            for chunk in wire.chunks(chunk_size) {
                buffer.append(chunk);
                while let Some(frame) = buffer.take_frame(false) {
                    match parse_frame(frame).expect("valid SSE frame") {
                        ParsedFrame::Event(event) => events.push(event),
                        ParsedFrame::Done => done += 1,
                        ParsedFrame::Ignore => {}
                    }
                }
            }
            assert_eq!(
                events,
                vec![Event {
                    kind: "response.output_text.delta".into(),
                    fields: Map::from_iter([("delta".into(), json!("hello 🌍"))]),
                }],
                "chunk size {chunk_size}"
            );
            assert_eq!(done, 1, "chunk size {chunk_size}");
        }
    }

    #[tokio::test]
    async fn streams_cr_terminated_events_without_losing_following_frames() {
        let (base_url, requests) = serve(
            "200 OK",
            "text/event-stream",
            concat!(
                "event: message\rdata: {\"type\":\"response.created\"}\r\r\n",
                "data: {\"type\":\"response.completed\"}\n\r",
                "data: [DONE]\r\r",
            ),
        );
        let mut events = stream_from(
            &Client::new(),
            Credentials::new(
                &crate::SecretString::from("token"),
                &crate::SecretString::from("account"),
            ),
            &Request::new("model", Vec::new()),
            &format!("{base_url}/responses"),
        )
        .await
        .expect("stream opens");
        assert_eq!(
            events
                .next()
                .await
                .expect("valid event")
                .expect("created")
                .kind,
            "response.created"
        );
        assert_eq!(
            events
                .next()
                .await
                .expect("valid event")
                .expect("completed")
                .kind,
            "response.completed"
        );
        assert!(events.next().await.expect("done").is_none());
        assert!(events.next().await.expect("still done").is_none());
        requests.recv().expect("captured request");
    }

    #[tokio::test]
    async fn preserves_status_when_response_body_is_truncated() {
        for (status, expected) in [
            ("200 OK", StatusCode::OK),
            ("429 Too Many Requests", StatusCode::TOO_MANY_REQUESTS),
        ] {
            let (endpoint, _requests) =
                provider_test_support::serve_truncated(status, "text/event-stream");
            let result = stream_from(
                &Client::new(),
                Credentials::new(
                    &crate::SecretString::from("token"),
                    &crate::SecretString::from("account"),
                ),
                &Request::new("model", Vec::new()),
                &endpoint,
            )
            .await;
            let error = match result {
                Ok(mut stream) => stream.next().await.expect_err("truncated stream must fail"),
                Err(error) => error,
            };
            assert!(matches!(&error, Error::BodyRead { .. }));
            assert_eq!(error.status(), Some(expected));
            assert!(
                std::error::Error::source(&error)
                    .and_then(|source| source.downcast_ref::<reqwest::Error>())
                    .is_some()
            );
        }
    }

    #[tokio::test]
    async fn streams_response_events() {
        let body = concat!(
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}\n\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\"}}\n\n",
            "data: [DONE]\n\n",
        );
        let (base_url, requests) = serve_with_headers(
            "200 OK",
            "text/event-stream",
            &[
                ("X-Request-Id", "req_123"),
                ("OpenAI-Model", "routed-model"),
                ("X-Codex-Turn-State", "state_1"),
            ],
            body,
        );
        let input = vec![json!({
            "type": "message",
            "role": "user",
            "content": [{"type": "input_text", "text": "Reply ok"}]
        })];
        let mut request = Request::new("gpt-test", input);
        request.parallel_tool_calls = true;

        let mut events = stream_from(
            &Client::new(),
            Credentials {
                access_token: &crate::SecretString::from("token"),
                account_id: &crate::SecretString::from("account"),
            },
            &request,
            &format!("{base_url}/responses"),
        )
        .await
        .unwrap();

        assert_eq!(events.request_id.as_deref(), Some("req_123"));
        assert_eq!(events.model.as_deref(), Some("routed-model"));
        assert_eq!(events.turn_state.as_deref(), Some("state_1"));
        assert_eq!(
            events.next().await.unwrap().unwrap().kind,
            "response.created"
        );
        let delta = events.next().await.unwrap().unwrap();
        assert_eq!(delta.kind, "response.output_text.delta");
        assert_eq!(delta.fields["delta"], "ok");
        assert_eq!(
            events.next().await.unwrap().unwrap().kind,
            "response.completed"
        );
        assert!(events.next().await.unwrap().is_none());

        let request = requests.recv().expect("captured request");
        let (headers, body) = request.split_once("\r\n\r\n").expect("HTTP request");
        let headers = headers.to_ascii_lowercase();
        let body: Value = serde_json::from_str(body).expect("JSON request");

        assert!(headers.starts_with("post /responses http/1.1\r\n"));
        assert!(headers.contains("\r\nauthorization: bearer token\r\n"));
        assert!(headers.contains("\r\nchatgpt-account-id: account\r\n"));
        assert!(headers.contains("\r\naccept: text/event-stream\r\n"));
        assert_eq!(body["model"], "gpt-test");
        assert_eq!(body["stream"], true);
        assert_eq!(body["store"], false);
        assert_eq!(body["reasoning"], Value::Null);
        assert_eq!(body["parallel_tool_calls"], true);
        assert_eq!(body["include"], json!(["reasoning.encrypted_content"]));
        assert!(body.get("instructions").is_none());
        assert!(body.get("tools").is_none());
    }

    #[tokio::test]
    async fn preserves_unsuccessful_response() {
        let body = r#"{"error":{"message":"denied"}}"#;
        let (base_url, requests) = serve_json("429 Too Many Requests", body);
        let request = Request::new("gpt-test", Vec::new());

        let error = stream_from(
            &Client::new(),
            Credentials {
                access_token: &crate::SecretString::from("secret-token"),
                account_id: &crate::SecretString::from("account"),
            },
            &request,
            &format!("{base_url}/responses"),
        )
        .await
        .unwrap_err();
        requests.recv().expect("captured request");

        match &error {
            Error::Response { status, body: raw } => {
                assert_eq!(*status, StatusCode::TOO_MANY_REQUESTS);
                assert_eq!(&**raw, body);
            }
            error => panic!("unexpected error: {error}"),
        }
        assert!(!error.to_string().contains(body));
        assert!(!error.to_string().contains("secret-token"));
    }

    #[test]
    fn redacts_invalid_event_values_but_keeps_the_source() {
        let error = parse_frame(br#"data: "private-value""#)
            .err()
            .expect("an event must be an object");
        assert!(matches!(error, Error::Decode(_)));
        provider_test_support::assert_redacted(&error, "private-value");
        let source = std::error::Error::source(&error).expect("JSON error");
        assert!(source.to_string().contains("private-value"));
    }

    provider_test_support::test_error_redaction!(Error);
}
