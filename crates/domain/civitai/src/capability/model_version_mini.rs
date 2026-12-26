//! Unauthenticated Civitai file summary for a model version.

use std::collections::BTreeMap;

use reqwest::{Client, header};
use serde::Deserialize;
use serde_json::Value;

const ORIGIN: &str = "https://civitai.red";
const USER_AGENT: &str = concat!("provider-civitai/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub version_id: u64,
    pub model_file_id: Option<u64>,
}

impl Request {
    pub const fn new(version_id: u64) -> Self {
        Self {
            version_id,
            model_file_id: None,
        }
    }

    pub const fn for_file(version_id: u64, model_file_id: u64) -> Self {
        Self {
            version_id,
            model_file_id: Some(model_file_id),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub air: String,
    /// Civitai's generation default can differ from the requested file.
    pub default_file_id: Option<u64>,
    pub version_name: String,
    pub model_name: String,
    pub user_id: Option<u64>,
    pub base_model: Option<String>,
    pub availability: Option<String>,
    pub published_at: Option<String>,
    /// The selected file's size in KB, when disclosed.
    pub size: Option<f64>,
    pub file_type: Option<String>,
    pub file_name: Option<String>,
    pub hashes: Option<BTreeMap<String, String>>,
    pub download_urls: Option<Vec<String>>,
    pub weights_locked: Option<bool>,
    pub format: Option<String>,
    pub precision: Option<String>,
    pub can_generate: Option<bool>,
    pub require_auth: Option<bool>,
    pub check_permission: Option<bool>,
    pub early_access_ends_at: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

super::lookup_error::define!("model-version mini");

pub async fn call(client: &Client, request: &Request) -> Result<Response, Error> {
    fetch_at(client, request, ORIGIN).await
}

async fn fetch_at(client: &Client, request: &Request, origin: &str) -> Result<Response, Error> {
    let mut builder = client.get(format!(
        "{origin}/api/v1/model-versions/mini/{}",
        request.version_id
    ));
    if let Some(id) = request.model_file_id {
        builder = builder.query(&[("modelFileId", id)]);
    }
    let response = builder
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

#[cfg(test)]
mod tests {
    use provider_test_support::{serve_json, serve_truncated};
    use reqwest::{Client, StatusCode};

    use super::{Error, Request, fetch_at};

    #[tokio::test]
    async fn selects_a_file_and_preserves_summary_metadata() {
        let (base, requests) = serve_json(
            "200 OK",
            include_str!("../../tests/fixtures/model_version_mini.json"),
        );
        let response = fetch_at(&Client::new(), &Request::for_file(290640, 228616), &base)
            .await
            .unwrap();
        let request = requests.recv().unwrap();
        assert!(
            request.starts_with(
                "GET /api/v1/model-versions/mini/290640?modelFileId=228616 HTTP/1.1\r\n"
            )
        );
        let headers = request.to_ascii_lowercase();
        assert!(headers.contains("\r\naccept: application/json\r\n"));
        assert!(headers.contains("\r\nuser-agent: provider-civitai/"));
        assert!(!headers.contains("\r\nauthorization:"));
        assert_eq!(response.default_file_id, Some(228616));
        assert_eq!(response.file_name.as_deref(), Some("v6.safetensors"));
        assert_eq!(response.file_type.as_deref(), Some("Model"));
        assert_eq!(response.size, Some(6775430.712890625));
        assert_eq!(response.precision.as_deref(), Some("fp16"));
        assert_eq!(response.hashes.unwrap()["BLAKE3"].len(), 64);
        assert_eq!(
            response.download_urls.unwrap(),
            ["https://civitai.com/api/download/models/290640?fileId=228616"]
        );
        assert_eq!(response.require_auth, Some(false));
        assert_eq!(response.extra["isFeatured"], false);
    }

    #[tokio::test]
    async fn omits_selection_and_accepts_withheld_file_details() {
        let (base, requests) = serve_json(
            "200 OK",
            r#"{
            "air":"urn:air:sdxl:lora:civitai:1@2","modelName":"Example","versionName":"v1",
            "defaultFileId":null,"fileName":null,"size":null,"hashes":null,
            "downloadUrls":[],"weightsLocked":true,"checkPermission":true
        }"#,
        );
        let response = fetch_at(&Client::new(), &Request::new(2), &base)
            .await
            .unwrap();
        assert!(
            requests
                .recv()
                .unwrap()
                .starts_with("GET /api/v1/model-versions/mini/2 HTTP/1.1\r\n")
        );
        assert_eq!(response.default_file_id, None);
        assert_eq!(response.weights_locked, Some(true));
        assert_eq!(response.check_permission, Some(true));
        assert_eq!(response.file_name, None);
        assert_eq!(response.size, None);
        assert_eq!(response.hashes, None);
        assert_eq!(response.download_urls, Some(vec![]));
    }

    #[tokio::test]
    async fn keeps_the_generation_default_distinct_from_the_request() {
        let (base, _requests) = serve_json(
            "200 OK",
            r#"{
            "air":"urn:air:sdxl:lora:civitai:1@2+3","modelName":"Example","versionName":"v1",
            "defaultFileId":4,"downloadUrls":null,"hashes":{}
        }"#,
        );
        let response = fetch_at(&Client::new(), &Request::for_file(2, 3), &base)
            .await
            .unwrap();
        assert_eq!(response.default_file_id, Some(4));
        assert_eq!(response.download_urls, None);
        assert!(response.hashes.unwrap().is_empty());
    }

    #[tokio::test]
    async fn preserves_rejected_file_and_decode_evidence() {
        let client = Client::new();
        let request = Request::for_file(290640, 233666);
        let (base, _requests) = serve_json("404 Not Found", "missing file");
        let error = fetch_at(&client, &request, &base).await.unwrap_err();
        assert_eq!(error.status(), Some(StatusCode::NOT_FOUND));
        assert_eq!(error.raw_body(), Some("missing file"));

        let (base, _requests) = serve_json("200 OK", "{}");
        let error = fetch_at(&client, &request, &base).await.unwrap_err();
        assert!(matches!(error, Error::Decode { .. }));
        assert_eq!(error.raw_body(), Some("{}"));
    }

    #[tokio::test]
    async fn retains_status_and_source_on_truncation() {
        for (status, expected) in [
            ("200 OK", StatusCode::OK),
            ("429 Too Many Requests", StatusCode::TOO_MANY_REQUESTS),
        ] {
            let (base, _requests) = serve_truncated(status, "application/json");
            let error = fetch_at(&Client::new(), &Request::new(1), &base)
                .await
                .unwrap_err();
            assert!(matches!(error, Error::BodyRead { .. }));
            assert_eq!(error.status(), Some(expected));
            assert!(
                std::error::Error::source(&error)
                    .unwrap()
                    .is::<reqwest::Error>()
            );
            assert_eq!(error.raw_body(), None);
        }
    }

    provider_test_support::test_error_redaction!(Error, Decode);
}
