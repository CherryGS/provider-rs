//! Unauthenticated Civitai model search over the selected `.red` endpoint.
//!
//! Query and response behavior follow the official
//! [Models API](https://developer.civitai.com/site/reference/models).
//!
//! ```no_run
//! use provider_civitai::capability::model_search::{self, Request};
//!
//! # async fn check(client: &reqwest::Client) -> Result<(), Box<dyn std::error::Error>> {
//! let mut request = Request::for_ids([257749, 410919]);
//! loop {
//!     let response = model_search::call(client, &request).await?;
//!     if let Some(model) = response.model_by_id(257749) {
//!         for version in model.versions_published_after(298112)? {
//!             println!("{} {}", version.id, version.name);
//!         }
//!         break;
//!     }
//!     let Some(next) = request.next_request(&response.metadata) else { break };
//!     request = next;
//! }
//! # Ok(())
//! # }
//! ```

use std::{collections::BTreeMap, error, fmt};

use reqwest::{Client, RequestBuilder, StatusCode, header};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Model;

const ENDPOINT: &str = "https://civitai.red/api/v1/models";
const USER_AGENT: &str = concat!("provider-civitai/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum CheckpointType {
    Trained,
    Merge,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u8>,
    /// One-based. Incompatible with a text query or cursor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// Restrict the result to these model IDs. An explicit empty list is invalid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ids: Option<Vec<u64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// Comma-separated model types, sent as repeated query parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub types: Option<String>,
    /// Comma-separated base models, sent as repeated query parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_models: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint_type: Option<CheckpointType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nsfw: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supports_generation: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_file_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_platform: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub early_access: Option<bool>,
}

impl Request {
    pub fn new(query: impl Into<String>) -> Self {
        Self {
            query: Some(query.into()),
            ..Self::default()
        }
    }

    pub fn for_ids(ids: impl IntoIterator<Item = u64>) -> Self {
        Self {
            ids: Some(ids.into_iter().collect()),
            ..Self::default()
        }
    }

    /// Keep all filters and switch to the opaque cursor, even after a numbered
    /// page. Stop on a missing, empty or unchanged cursor. Never follow nextPage.
    pub fn next_request(&self, metadata: &Metadata) -> Option<Self> {
        let next = metadata.next_cursor.as_deref()?;
        if next.is_empty() || self.cursor.as_deref() == Some(next) {
            return None;
        }
        Some(Self {
            page: None,
            cursor: Some(next.to_owned()),
            ..self.clone()
        })
    }
}

#[derive(Debug, Deserialize)]
pub struct Response {
    pub items: Vec<Model>,
    pub metadata: Metadata,
}

impl Response {
    /// Results can omit IDs or arrive in a different order from the request.
    pub fn model_by_id(&self, id: u64) -> Option<&Model> {
        self.items.iter().find(|model| model.id == id)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    #[serde(default)]
    pub next_cursor: Option<String>,
    #[serde(default)]
    pub next_page: Option<String>,
    #[serde(default)]
    pub current_page: Option<u64>,
    #[serde(default)]
    pub page_size: Option<u64>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

pub enum Error {
    InvalidRequest(&'static str),
    Exchange(reqwest::Error),
    /// Reading the response body failed after receiving the HTTP status.
    BodyRead {
        status: StatusCode,
        source: reqwest::Error,
    },
    Response {
        status: StatusCode,
        body: String,
    },
    Decode {
        source: serde_json::Error,
        body: String,
    },
}

impl Error {
    pub fn status(&self) -> Option<StatusCode> {
        match self {
            Self::Response { status, .. } | Self::BodyRead { status, .. } => Some(*status),
            _ => None,
        }
    }

    pub fn raw_body(&self) -> Option<&str> {
        match self {
            Self::Response { body, .. } | Self::Decode { body, .. } => Some(body),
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
                    "Civitai response body read failed after HTTP {status}"
                )
            }
            Self::InvalidRequest(field) => {
                write!(formatter, "Civitai model search field `{field}` is invalid")
            }
            Self::Exchange(_) => formatter.write_str("Civitai model search request failed"),
            Self::Response { status, .. } => {
                write!(formatter, "Civitai model search returned HTTP {status}")
            }
            Self::Decode { .. } => {
                formatter.write_str("Civitai model search returned invalid JSON")
            }
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::BodyRead { source, .. } => Some(source),
            Self::Exchange(source) => Some(source),
            Self::Decode { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub async fn call(client: &Client, request: &Request) -> Result<Response, Error> {
    search_at(client, request, ENDPOINT).await
}

async fn search_at(client: &Client, request: &Request, endpoint: &str) -> Result<Response, Error> {
    validate(request)?;

    let response = with_query(client.get(endpoint), request)
        .header(header::ACCEPT, "application/json")
        .header(header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .map_err(Error::Exchange)?;
    provider_json::decode(
        response,
        |status, source| Error::BodyRead { status, source },
        |status, body| Error::Response { status, body },
        |source, body| Error::Decode { source, body },
    )
    .await
}

// Keep the public request serializable as a regular object. Only the HTTP
// query uses CSV for IDs and repeated keys for the two multi-value filters.
fn with_query(builder: RequestBuilder, request: &Request) -> RequestBuilder {
    let single = |filter: &str| !filter.contains(',') && filter == filter.trim();
    if request.ids.is_none()
        && request.types.as_deref().is_none_or(single)
        && request.base_models.as_deref().is_none_or(single)
    {
        return builder.query(request);
    }
    let mut scalar = request.clone();
    let ids = scalar.ids.take();
    let types = scalar.types.take();
    let bases = scalar.base_models.take();
    let mut builder = builder.query(&scalar);
    if let Some(ids) = ids {
        let csv = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        builder = builder.query(&[("ids", csv)]);
    }
    let mut filters = Vec::new();
    for (key, values) in [
        ("types", types.as_deref()),
        ("baseModels", bases.as_deref()),
    ] {
        if let Some(values) = values {
            for value in values.split(',') {
                filters.push((key, value.trim()));
            }
        }
    }
    builder.query(&filters)
}

fn validate(request: &Request) -> Result<(), Error> {
    if request
        .limit
        .is_some_and(|limit| !(1..=100).contains(&limit))
    {
        return Err(Error::InvalidRequest("limit"));
    }

    if request.page.is_some()
        && (request.page == Some(0) || request.cursor.is_some() || request.query.is_some())
    {
        return Err(Error::InvalidRequest("page"));
    }
    if request
        .ids
        .as_ref()
        .is_some_and(|ids| ids.is_empty() || ids.contains(&0))
    {
        return Err(Error::InvalidRequest("ids"));
    }
    for (name, values) in [
        ("types", request.types.as_deref()),
        ("base_models", request.base_models.as_deref()),
    ] {
        if values.is_some_and(|v| v.split(',').any(|item| item.trim().is_empty())) {
            return Err(Error::InvalidRequest(name));
        }
    }

    for (name, value) in [
        ("query", request.query.as_deref()),
        ("cursor", request.cursor.as_deref()),
        ("tag", request.tag.as_deref()),
        ("username", request.username.as_deref()),
        ("sort", request.sort.as_deref()),
        ("period", request.period.as_deref()),
    ] {
        if value.is_some_and(str::is_empty) {
            return Err(Error::InvalidRequest(name));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use reqwest::{Client, StatusCode};

    use super::{CheckpointType, Error, Metadata, Request, search_at, validate};
    use provider_test_support::{serve, serve_json};

    #[tokio::test]
    async fn restricts_an_otherwise_unfiltered_request_to_model_ids() {
        let (base, requests) = serve_json(
            "200 OK",
            include_str!("../../tests/fixtures/models_by_id.json"),
        );
        let request = Request::for_ids([410919, 257749]);
        let response = search_at(&Client::new(), &request, &base).await.unwrap();
        assert!(
            requests
                .recv()
                .unwrap()
                .starts_with("GET /?ids=410919%2C257749 HTTP/1.1")
        );
        assert_eq!(response.model_by_id(410919).unwrap().kind, "Workflows");
    }

    #[tokio::test]
    async fn repeats_filters_and_advances_with_only_the_opaque_cursor() {
        let request = Request {
            limit: Some(1),
            page: Some(1),
            types: Some("Checkpoint, Workflows".into()),
            base_models: Some("Pony, SDXL 1.0".into()),
            checkpoint_type: Some(CheckpointType::Trained),
            from_platform: Some(false),
            early_access: Some(true),
            ..Request::for_ids([410919, 257749])
        };
        let (base, requests) = serve_json(
            "200 OK",
            r#"{"items":[],"metadata":{
            "currentPage":1,"pageSize":1,"nextCursor":"106|+ /%",
            "nextPage":"https://example.invalid/?page=1&cursor=ignored"
        }}"#,
        );
        let response = search_at(&Client::new(), &request, &base).await.unwrap();
        let filters = "checkpointType=Trained&fromPlatform=false&earlyAccess=true&ids=410919%2C257749&types=Checkpoint&types=Workflows&baseModels=Pony&baseModels=SDXL+1.0";
        assert!(
            requests
                .recv()
                .unwrap()
                .starts_with(&format!("GET /?limit=1&page=1&{filters} HTTP/1.1"))
        );
        assert_eq!(response.metadata.current_page, Some(1));
        let next = request.next_request(&response.metadata).unwrap();
        assert!(next.next_request(&response.metadata).is_none());
        let (base, requests) = serve_json("200 OK", r#"{"items":[],"metadata":{}}"#);
        let last = search_at(&Client::new(), &next, &base).await.unwrap();
        assert!(requests.recv().unwrap().starts_with(&format!(
            "GET /?limit=1&cursor=106%7C%2B+%2F%25&{filters} HTTP/1.1"
        )));
        assert!(next.next_request(&last.metadata).is_none());
    }

    #[test]
    fn text_search_retains_filters_and_ignores_unusable_cursors() {
        let request = Request {
            tag: Some("style".into()),
            ..Request::new("pony")
        };
        let mut metadata: Metadata =
            serde_json::from_str(r#"{"nextCursor":"1","nextPage":"https://example.invalid/"}"#)
                .unwrap();
        let next = request.next_request(&metadata).unwrap();
        assert_eq!(
            next,
            Request {
                cursor: Some("1".into()),
                ..request.clone()
            }
        );
        metadata.next_cursor = Some(String::new());
        assert!(request.next_request(&metadata).is_none());
        metadata.next_cursor = None;
        assert!(request.next_request(&metadata).is_none());
    }

    #[test]
    fn rejects_ambiguous_pages_empty_filters_and_unrestricted_id_queries() {
        for (request, field) in [
            (
                Request {
                    page: Some(0),
                    ..Request::default()
                },
                "page",
            ),
            (
                Request {
                    page: Some(1),
                    ..Request::new("text")
                },
                "page",
            ),
            (
                Request {
                    page: Some(1),
                    cursor: Some("a".into()),
                    ..Request::default()
                },
                "page",
            ),
            (Request::for_ids([]), "ids"),
            (Request::for_ids([1, 0]), "ids"),
            (
                Request {
                    types: Some("LORA,".into()),
                    ..Request::default()
                },
                "types",
            ),
            (
                Request {
                    base_models: Some("Pony, ,Flux".into()),
                    ..Request::default()
                },
                "base_models",
            ),
        ] {
            assert!(
                matches!(validate(&request), Err(Error::InvalidRequest(name)) if name == field)
            );
        }
    }

    #[tokio::test]
    async fn sends_query_and_decodes_models() {
        let body = br#"{"items":[{"id":42,"name":"Pony Style","description":null,"type":"LORA","nsfw":false,"modelVersions":[{"id":84,"name":"v1","baseModel":"Pony","files":[],"images":[{"id":7,"url":"https://image.civitai.com/preview.jpeg","width":512,"height":768,"type":"image"}]}]}],"metadata":{"nextCursor":"84|42","nextPage":"https://civitai.red/api/v1/models?cursor=84%7C42"}}"#;
        let (base_url, requests) = serve("200 OK", "application/json", body);
        let mut request = Request::new("pony style");
        request.limit = Some(2);
        request.cursor = Some("84|42".to_owned());
        request.base_models = Some("Pony".to_owned());
        request.nsfw = Some(false);

        let response = search_at(
            &Client::new(),
            &request,
            &format!("{base_url}/api/v1/models"),
        )
        .await
        .expect("request succeeds");

        assert_eq!(response.items[0].id, 42);
        assert_eq!(response.items[0].model_versions[0].images[0].id, Some(7));
        assert_eq!(response.metadata.next_cursor.as_deref(), Some("84|42"));

        let request = requests.recv().expect("captured request");
        let headers = request
            .split_once("\r\n\r\n")
            .expect("HTTP request")
            .0
            .to_ascii_lowercase();
        assert!(headers.starts_with(
            "get /api/v1/models?query=pony+style&limit=2&cursor=84%7c42&basemodels=pony&nsfw=false http/1.1\r\n"
        ));
        assert!(headers.contains("\r\naccept: application/json\r\n"));
        assert!(!headers.contains("\r\nauthorization:"));
    }

    #[tokio::test]
    async fn validates_requests_and_preserves_unsuccessful_responses() {
        let invalid = Request {
            limit: Some(0),
            ..Request::default()
        };
        assert!(matches!(
            search_at(&Client::new(), &invalid, "http://unused").await,
            Err(Error::InvalidRequest("limit"))
        ));

        let body = br#"{"error":"invalid cursor"}"#;
        let (base_url, requests) = serve("400 Bad Request", "application/json", body);
        let error = search_at(
            &Client::new(),
            &Request::default(),
            &format!("{base_url}/api/v1/models"),
        )
        .await
        .expect_err("request fails");

        assert_eq!(error.status(), Some(StatusCode::BAD_REQUEST));
        assert_eq!(error.raw_body(), Some(r#"{"error":"invalid cursor"}"#));
        requests.recv().expect("captured request");
    }

    #[tokio::test]
    async fn preserves_status_when_response_body_is_truncated() {
        for (status, expected) in [
            ("200 OK", StatusCode::OK),
            ("429 Too Many Requests", StatusCode::TOO_MANY_REQUESTS),
        ] {
            let (endpoint, _requests) =
                provider_test_support::serve_truncated(status, "application/json");
            let error = search_at(&Client::new(), &Request::new("hello"), &endpoint)
                .await
                .expect_err("truncated response must fail");
            assert!(matches!(&error, Error::BodyRead { .. }));
            assert_eq!(error.status(), Some(expected));
            assert!(
                std::error::Error::source(&error)
                    .and_then(|source| source.downcast_ref::<reqwest::Error>())
                    .is_some()
            );
            assert_eq!(error.raw_body(), None);
        }
    }

    provider_test_support::test_error_redaction!(Error, Decode);
}
