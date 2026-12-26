//! OpenCode Go quota usage.
//!
//! The public endpoint contract is defined by OpenCode's official
//! [server implementation](https://github.com/anomalyco/opencode/blob/4643e65ad6334de3e4e68dedc201d5fbb828c9fe/packages/console/app/src/routes/zen/go/v1/usage.ts).

use std::{error, fmt};

use reqwest::{Client, StatusCode, header};
use serde::{Deserialize, Serialize};

use crate::{Credentials, ExposeSecret};

const ENDPOINT: &str = "https://opencode.ai/zen/go/v1/usage";
const USER_AGENT: &str = concat!("provider-opencode/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Response {
    pub usage: Usage,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Usage {
    pub rolling: UsageWindow,
    pub weekly: UsageWindow,
    pub monthly: UsageWindow,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub status: String,
    pub percent: f64,
    pub resets_at: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct ProviderError {
    #[serde(rename = "type")]
    pub code: String,
    pub message: String,
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: ProviderError,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsageWindowError {
    NonFinite,
    PercentageOutOfRange,
}

impl UsageWindow {
    pub fn used_percent(&self) -> Result<f64, UsageWindowError> {
        if !self.percent.is_finite() {
            return Err(UsageWindowError::NonFinite);
        }
        if !(0.0..=100.0).contains(&self.percent) {
            return Err(UsageWindowError::PercentageOutOfRange);
        }
        Ok(self.percent)
    }

    pub fn remaining_percent(&self) -> Result<f64, UsageWindowError> {
        Ok(100.0 - self.used_percent()?)
    }
}

pub enum Error {
    InvalidCredentials,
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

    pub fn provider_error(&self) -> Option<ProviderError> {
        serde_json::from_str::<ErrorEnvelope>(self.raw_body()?)
            .ok()
            .map(|envelope| envelope.error)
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
                    "OpenCode response body read failed after HTTP {status}"
                )
            }
            Self::InvalidCredentials => formatter.write_str("OpenCode API key is empty"),
            Self::Exchange(_) => formatter.write_str("OpenCode Go usage request failed"),
            Self::Response { status, .. } => {
                write!(formatter, "OpenCode Go usage returned HTTP {status}")
            }
            Self::Decode { .. } => formatter.write_str("OpenCode Go usage returned invalid JSON"),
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

pub async fn call(client: &Client, credentials: Credentials<'_>) -> Result<Response, Error> {
    get_at(client, credentials, ENDPOINT).await
}

async fn get_at(
    client: &Client,
    credentials: Credentials<'_>,
    endpoint: &str,
) -> Result<Response, Error> {
    if credentials.api_key.expose_secret().trim().is_empty() {
        return Err(Error::InvalidCredentials);
    }

    let response = client
        .get(endpoint)
        .bearer_auth(credentials.api_key.expose_secret())
        .header(header::ACCEPT, "application/json")
        .header(header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .map_err(Error::Exchange)?;
    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|source| Error::BodyRead { status, source })?;
    if !status.is_success() {
        return Err(Error::Response {
            status,
            body: String::from_utf8_lossy(&body).into_owned(),
        });
    }

    serde_json::from_slice(&body).map_err(|source| Error::Decode {
        source,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use provider_test_support::serve_json as serve;

    use super::*;

    #[tokio::test]
    async fn gets_go_usage() {
        let body = r#"{"usage":{"rolling":{"status":"ok","percent":12.5,"resetsAt":"2026-08-15T01:02:03.000Z"},"weekly":{"status":"ok","percent":25,"resetsAt":"2026-08-17T00:00:00.000Z"},"monthly":{"status":"rate-limited","percent":100,"resetsAt":"2026-09-01T00:00:00.000Z"}}}"#;
        let (base_url, requests) = serve("200 OK", body);

        let response = get_at(
            &Client::new(),
            Credentials::new(&crate::SecretString::from("go-key")),
            &format!("{base_url}/zen/go/v1/usage"),
        )
        .await
        .expect("request succeeds");

        assert_eq!(response.usage.rolling.percent, 12.5);
        assert_eq!(response.usage.rolling.remaining_percent(), Ok(87.5));
        assert_eq!(response.usage.monthly.status, "rate-limited");
        assert_eq!(response.usage.weekly.resets_at, "2026-08-17T00:00:00.000Z");

        let request = requests.recv().expect("captured request");
        let (headers, request_body) = request.split_once("\r\n\r\n").expect("HTTP request");
        let headers = headers.to_ascii_lowercase();
        assert!(headers.starts_with("get /zen/go/v1/usage http/1.1\r\n"));
        assert!(headers.contains("\r\nauthorization: bearer go-key\r\n"));
        assert!(request_body.is_empty());
    }

    #[test]
    fn rejects_invalid_usage_percentages() {
        let window = UsageWindow {
            status: "ok".into(),
            percent: 101.0,
            resets_at: "2026-08-15T01:02:03.000Z".into(),
        };

        assert_eq!(
            window.remaining_percent(),
            Err(UsageWindowError::PercentageOutOfRange)
        );
    }

    #[test]
    fn decodes_typed_provider_error() {
        let error = Error::Response {
            status: StatusCode::FORBIDDEN,
            body: r#"{"type":"error","error":{"type":"EntitlementError","message":"OpenCode Go subscription required."},"debug":"not typed"}"#.into(),
        };

        assert_eq!(
            error.provider_error(),
            Some(ProviderError {
                code: "EntitlementError".into(),
                message: "OpenCode Go subscription required.".into(),
            })
        );
    }

    #[tokio::test]
    async fn preserves_status_when_response_body_is_truncated() {
        for (status, expected) in [
            ("200 OK", StatusCode::OK),
            ("429 Too Many Requests", StatusCode::TOO_MANY_REQUESTS),
        ] {
            let (endpoint, _requests) =
                provider_test_support::serve_truncated(status, "application/json");
            let error = get_at(
                &Client::new(),
                Credentials {
                    api_key: &crate::SecretString::from("key"),
                },
                &endpoint,
            )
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
