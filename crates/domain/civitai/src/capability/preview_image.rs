//! Retrieval of preview images discovered in Civitai model responses.
//!
//! Use [call] for a buffered response or [stream] for incremental reads.
//!
//! Preview fields follow the official [Model Versions API]. The allowed
//! production image origin follows Civitai's [pinned host configuration].
//!
//! [Model Versions API]: https://developer.civitai.com/site/reference/model-versions
//! [pinned host configuration]: https://github.com/civitai/civitai/blob/2a2fe66428330a13c84fc2d7f8fb07d3cc61cf23/next.config.mjs

use std::{error, fmt};

use bytes::Bytes;
use reqwest::{Client, StatusCode, Url, header};

use super::preview;
use crate::model::PreviewMedia;

const USER_AGENT: &str = concat!("provider-civitai/", env!("CARGO_PKG_VERSION"));

#[derive(Debug)]
pub struct Response {
    pub content_type: String,
    pub bytes: Bytes,
}

pub enum Error {
    InvalidPreviewUrl,
    UnexpectedContentType,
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
            Self::Response { body, .. } => Some(body),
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
            Self::InvalidPreviewUrl => {
                formatter.write_str("Civitai preview URL is not an official HTTPS media URL")
            }
            Self::UnexpectedContentType => {
                formatter.write_str("Civitai preview response is not an image")
            }
            Self::Exchange(_) => formatter.write_str("Civitai preview image request failed"),
            Self::Response { status, .. } => {
                write!(formatter, "Civitai preview image returned HTTP {status}")
            }
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::BodyRead { source, .. } => Some(source),
            Self::Exchange(source) => Some(source),
            _ => None,
        }
    }
}

/// A validated preview whose body is read on demand.
pub struct Stream {
    pub content_type: String,
    response: reqwest::Response,
}

impl fmt::Debug for Stream {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Stream")
            .field("content_type", &self.content_type)
            .finish_non_exhaustive()
    }
}

impl Stream {
    /// Return the next available bytes, or None at the end of the body.
    /// Chunk boundaries have no relation to media frames.
    pub async fn chunk(&mut self) -> Result<Option<Bytes>, Error> {
        let status = self.response.status();
        self.response
            .chunk()
            .await
            .map_err(|source| Error::BodyRead { status, source })
    }
}

/// Download the entire preview into memory.
pub async fn call(client: &Client, preview: &PreviewMedia) -> Result<Response, Error> {
    let url = preview::validate_url(&preview.url).ok_or(Error::InvalidPreviewUrl)?;
    fetch_from(client, url).await
}

/// Open a preview without buffering the successful response body.
/// Non-success responses are read in full to preserve error diagnostics.
pub async fn stream(client: &Client, preview: &PreviewMedia) -> Result<Stream, Error> {
    let url = preview::validate_url(&preview.url).ok_or(Error::InvalidPreviewUrl)?;
    stream_from(client, url).await
}

async fn fetch_from(client: &Client, url: Url) -> Result<Response, Error> {
    let Stream {
        content_type,
        response,
    } = stream_from(client, url).await?;
    let status = response.status();
    let bytes = response
        .bytes()
        .await
        .map_err(|source| Error::BodyRead { status, source })?;
    Ok(Response {
        content_type,
        bytes,
    })
}

async fn stream_from(client: &Client, url: Url) -> Result<Stream, Error> {
    let response = client
        .get(url)
        .header(header::ACCEPT, "image/*")
        .header(header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .map_err(Error::Exchange)?;
    let (response, content_type) = preview::check_response(
        response,
        "image",
        Error::UnexpectedContentType,
        |status, source| Error::BodyRead { status, source },
        |status, body| Error::Response { status, body },
    )
    .await?;
    Ok(Stream {
        content_type,
        response,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use reqwest::{Client, StatusCode, Url};

    use super::{Error, call, fetch_from, stream, stream_from};
    use provider_test_support::serve;

    use crate::model::PreviewMedia;

    fn preview(url: impl Into<String>) -> PreviewMedia {
        PreviewMedia {
            id: Some(7),
            url: url.into(),
            nsfw_level: Some(1),
            width: Some(512),
            height: Some(768),
            hash: None,
            kind: Some("image".to_owned()),
            extra: BTreeMap::new(),
        }
    }

    #[tokio::test]
    async fn requests_discovered_image_and_returns_binary_body() {
        let body = [0x52, 0x49, 0x46, 0x46];
        let (base_url, requests) = serve("200 OK", "image/webp", body);

        let response = fetch_from(
            &Client::new(),
            Url::parse(&format!("{base_url}/preview.jpeg")).expect("valid test URL"),
        )
        .await
        .expect("request succeeds");

        assert_eq!(response.content_type, "image/webp");
        assert_eq!(response.bytes.as_ref(), body);

        let request = requests.recv().expect("captured request");
        let headers = request
            .split_once("\r\n\r\n")
            .expect("HTTP request")
            .0
            .to_ascii_lowercase();
        assert!(headers.starts_with("get /preview.jpeg http/1.1\r\n"));
        assert!(headers.contains("\r\naccept: image/*\r\n"));
        assert!(!headers.contains("\r\nauthorization:"));
    }

    #[tokio::test]
    async fn streams_binary_image_with_original_content_type() {
        let (endpoint, _requests) = serve("200 OK", "Image/PNG", b"\x89PNG\r\n\x1a\n");
        let mut image = stream_from(&Client::new(), Url::parse(&endpoint).expect("test URL"))
            .await
            .expect("valid image headers");
        assert_eq!(image.content_type, "Image/PNG");
        let mut bytes = Vec::new();
        while let Some(chunk) = image.chunk().await.expect("image chunk") {
            bytes.extend_from_slice(&chunk);
        }
        assert_eq!(bytes, b"\x89PNG\r\n\x1a\n");
    }

    #[tokio::test]
    async fn rejects_untrusted_urls_and_non_image_responses() {
        assert!(matches!(
            call(&Client::new(), &preview("https://example.com/preview.jpeg")).await,
            Err(Error::InvalidPreviewUrl)
        ));
        assert!(matches!(
            stream(&Client::new(), &preview("https://example.com/preview.jpeg")).await,
            Err(Error::InvalidPreviewUrl)
        ));

        let (base_url, requests) = serve("200 OK", "text/html", b"<html></html>");
        let error = fetch_from(
            &Client::new(),
            Url::parse(&format!("{base_url}/preview.jpeg")).expect("valid test URL"),
        )
        .await
        .expect_err("content type is rejected");

        assert!(matches!(error, Error::UnexpectedContentType));
        requests.recv().expect("captured request");
    }

    #[tokio::test]
    async fn preserves_unsuccessful_status_and_body() {
        let body = br#"{"error":"preview unavailable"}"#;
        let (base_url, requests) = serve("404 Not Found", "application/json", body);

        let error = fetch_from(
            &Client::new(),
            Url::parse(&format!("{base_url}/preview.jpeg")).expect("valid test URL"),
        )
        .await
        .expect_err("request fails");

        assert_eq!(error.status(), Some(StatusCode::NOT_FOUND));
        assert_eq!(error.raw_body(), Some(r#"{"error":"preview unavailable"}"#));
        requests.recv().expect("captured request");
    }

    #[tokio::test]
    async fn preserves_status_when_response_body_is_truncated() {
        for (status, expected) in [
            ("200 OK", StatusCode::OK),
            ("429 Too Many Requests", StatusCode::TOO_MANY_REQUESTS),
        ] {
            let (endpoint, _requests) = provider_test_support::serve_truncated(status, "image/png");
            let error = fetch_from(&Client::new(), Url::parse(&endpoint).expect("test URL"))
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

    provider_test_support::test_error_redaction!(Error);
}
