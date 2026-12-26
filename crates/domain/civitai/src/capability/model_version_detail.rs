//! Unauthenticated Civitai version detail, including files and preview media.
//!
//! ```no_run
//! use provider_civitai::capability::{model_version_detail, model_version_mini};
//!
//! # async fn inspect(client: &reqwest::Client) -> Result<(), Box<dyn std::error::Error>> {
//! let version = model_version_detail::call(client, 290640).await?;
//! if let Some(file) = version.file_by_id(228616) {
//!     let request = model_version_mini::Request::for_file(version.id, file.id);
//!     let summary = model_version_mini::call(client, &request).await?;
//!     println!("{} {:?} {:?}", file.name, file.size_kb, summary.weights_locked);
//! }
//! # Ok(())
//! # }
//! ```

use reqwest::{Client, header};

use crate::model::ModelVersion;

const ORIGIN: &str = "https://civitai.red";
const USER_AGENT: &str = concat!("provider-civitai/", env!("CARGO_PKG_VERSION"));

super::lookup_error::define!("model-version detail");

pub async fn call(client: &Client, version_id: u64) -> Result<ModelVersion, Error> {
    fetch_at(client, version_id, ORIGIN).await
}

async fn fetch_at(client: &Client, version_id: u64, origin: &str) -> Result<ModelVersion, Error> {
    let response = client
        .get(format!("{origin}/api/v1/model-versions/{version_id}"))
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

    use super::{Error, fetch_at};

    #[tokio::test]
    async fn requests_version_with_parent_and_file_metadata() {
        let (base, requests) = serve_json(
            "200 OK",
            include_str!("../../tests/fixtures/model_version.json"),
        );
        let version = fetch_at(&Client::new(), 290640, &base).await.unwrap();
        let headers = requests.recv().unwrap().to_ascii_lowercase();
        assert!(headers.starts_with("get /api/v1/model-versions/290640 http/1.1\r\n"));
        assert!(headers.contains("\r\naccept: application/json\r\n"));
        assert!(headers.contains("\r\nuser-agent: provider-civitai/"));
        assert!(!headers.contains("\r\nauthorization:"));
        assert_eq!(version.id, 290640);
        assert_eq!(version.model_id, Some(257749));
        assert_eq!(
            version.air.as_deref(),
            Some("urn:air:sdxl:checkpoint:civitai:257749@290640")
        );
        assert_eq!(version.status.as_deref(), Some("Published"));
        assert_eq!(
            version.created_at.as_deref(),
            Some("2024-01-08T01:54:45.998Z")
        );
        assert_eq!(
            version.updated_at.as_deref(),
            Some("2025-09-30T19:02:10.947Z")
        );
        assert_eq!(version.usage_control.as_deref(), Some("Download"));
        assert_eq!(version.nsfw_level, Some(3));
        let parent = version.model.as_ref().unwrap();
        assert_eq!(parent.name, "Pony Diffusion V6 XL");
        assert_eq!(parent.kind, "Checkpoint");
        assert_eq!(parent.poi, Some(false));
        assert_eq!(version.files.len(), 2);
        let file = version.primary_file().unwrap();
        assert_eq!(file.size_kb, Some(6775430.712890625));
        assert_eq!(
            file.download_url.as_deref(),
            Some("https://civitai.red/api/download/models/290640?fileId=228616")
        );
        assert_eq!(
            version.download_url.as_deref(),
            Some("https://civitai.red/api/download/models/290640")
        );
    }

    #[tokio::test]
    async fn preserves_http_and_decode_evidence() {
        let client = Client::new();
        let (base, _requests) = serve_json("404 Not Found", "missing version");
        let error = fetch_at(&client, 99, &base).await.unwrap_err();
        assert_eq!(error.status(), Some(StatusCode::NOT_FOUND));
        assert_eq!(error.raw_body(), Some("missing version"));

        let (base, _requests) = serve_json("200 OK", "{}");
        let error = fetch_at(&client, 99, &base).await.unwrap_err();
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
            let error = fetch_at(&Client::new(), 1, &base).await.unwrap_err();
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
