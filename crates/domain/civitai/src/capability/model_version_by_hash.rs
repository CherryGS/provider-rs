//! Unauthenticated Civitai model-version lookup by a BLAKE3 file digest.
//!
//! Endpoint behavior follows the official
//! [Model Versions API](https://developer.civitai.com/site/reference/model-versions).

use reqwest::{Client, header};

pub use crate::hash::{Blake3Hash, ParseBlake3HashError};
use crate::model::ModelVersion;

const ENDPOINT: &str = "https://civitai.red/api/v1/model-versions/by-hash";
const USER_AGENT: &str = concat!("provider-civitai/", env!("CARGO_PKG_VERSION"));

super::lookup_error::define!("model-version hash lookup", " failed");

pub async fn call(client: &Client, hash: Blake3Hash) -> Result<ModelVersion, Error> {
    fetch_at(client, hash, ENDPOINT).await
}

async fn fetch_at(
    client: &Client,
    hash: Blake3Hash,
    endpoint: &str,
) -> Result<ModelVersion, Error> {
    let response = client
        .get(format!("{endpoint}/{hash}"))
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
    use reqwest::{Client, StatusCode};

    use super::{Blake3Hash, Error, ParseBlake3HashError, fetch_at};
    use provider_test_support::serve;

    const LOWER_HASH: &str = "1a411d9b9cb3896e76157c2167fb808b992e29d38d6c10410d7e42fdb830d48f";
    const UPPER_HASH: &str = "1A411D9B9CB3896E76157C2167FB808B992E29D38D6C10410D7E42FDB830D48F";

    #[test]
    fn parses_and_formats_full_blake3_hashes() {
        let lower = LOWER_HASH.parse::<Blake3Hash>().expect("valid hash");
        let upper = UPPER_HASH.parse::<Blake3Hash>().expect("valid hash");

        assert_eq!(lower, upper);
        assert_eq!(lower.to_string(), UPPER_HASH);
        assert_eq!(Blake3Hash::from(lower.into_bytes()).as_bytes().len(), 32);
        assert_eq!(
            "A1".parse::<Blake3Hash>(),
            Err(ParseBlake3HashError::InvalidLength)
        );
        assert_eq!(
            format!("{}G", &UPPER_HASH[..63]).parse::<Blake3Hash>(),
            Err(ParseBlake3HashError::InvalidCharacter)
        );
    }

    #[tokio::test]
    async fn requests_hash_and_decodes_matching_model_file() {
        let body = format!(
            r#"{{"id":290640,"modelId":257749,"name":"v1.0","baseModel":"SDXL 1.0","files":[{{"id":283681,"name":"example.safetensors","type":"Model","hashes":{{"BLAKE3":"{UPPER_HASH}"}},"metadata":{{"format":"SafeTensor"}},"primary":true}}],"images":[],"air":"urn:air:sdxl:lora:civitai:257749@290640"}}"#
        );
        let (base_url, requests) = serve("200 OK", "application/json", body.as_bytes());
        let hash = LOWER_HASH.parse().expect("valid hash");

        let version = fetch_at(
            &Client::new(),
            hash,
            &format!("{base_url}/api/v1/model-versions/by-hash"),
        )
        .await
        .expect("request succeeds");

        assert_eq!(version.id, 290640);
        assert_eq!(version.model_id, Some(257749));
        assert_eq!(version.files[0].id, 283681);
        assert_eq!(
            version.files[0].hashes.get("BLAKE3").map(String::as_str),
            Some(UPPER_HASH)
        );
        assert_eq!(
            version.air.as_deref(),
            Some("urn:air:sdxl:lora:civitai:257749@290640")
        );

        let request = requests.recv().expect("captured request");
        assert!(request.starts_with(&format!(
            "GET /api/v1/model-versions/by-hash/{UPPER_HASH} HTTP/1.1\r\n"
        )));
        let headers = request
            .split_once("\r\n\r\n")
            .expect("HTTP request")
            .0
            .to_ascii_lowercase();
        assert!(headers.contains("\r\naccept: application/json\r\n"));
        assert!(headers.contains("\r\nuser-agent: provider-civitai/"));
        assert!(!headers.contains("\r\nauthorization:"));
    }

    #[tokio::test]
    async fn auxiliary_vae_resolves_to_its_own_version_as_a_primary_model() {
        let checkpoint: crate::model::ModelVersion =
            serde_json::from_str(include_str!("../../tests/fixtures/model_version.json")).unwrap();
        let auxiliary = checkpoint.files_by_kind("VAE").next().unwrap();
        let digest = auxiliary.blake3().unwrap();
        let (base, _requests) = provider_test_support::serve_json(
            "200 OK",
            include_str!("../../tests/fixtures/model_version_by_hash.json"),
        );
        let version = fetch_at(&Client::new(), digest, &base).await.unwrap();
        assert_eq!((version.model_id, version.id), (Some(140686), 155933));
        assert_ne!(version.id, checkpoint.id);
        let matched = version.files_by_blake3(digest).next().unwrap();
        assert_eq!(matched.id, auxiliary.id);
        assert_eq!(matched.kind, "Model");
        assert_eq!(matched.size_kb, auxiliary.size_kb);
        assert_eq!(version.primary_file().unwrap().id, matched.id);
    }

    #[tokio::test]
    async fn preserves_not_found_status_and_body() {
        let body = br#"{"error":"No model version found for hash"}"#;
        let (base_url, requests) = serve("404 Not Found", "application/json", body);
        let hash = LOWER_HASH.parse().expect("valid hash");

        let error = fetch_at(
            &Client::new(),
            hash,
            &format!("{base_url}/api/v1/model-versions/by-hash"),
        )
        .await
        .expect_err("request fails");

        assert_eq!(error.status(), Some(StatusCode::NOT_FOUND));
        assert_eq!(
            error.raw_body(),
            Some(r#"{"error":"No model version found for hash"}"#)
        );
        requests.recv().expect("captured request");
    }

    #[tokio::test]
    async fn preserves_invalid_json_body() {
        let body = br#"{"id":"not-a-number"}"#;
        let (base_url, requests) = serve("200 OK", "application/json", body);
        let hash = LOWER_HASH.parse().expect("valid hash");

        let error = fetch_at(
            &Client::new(),
            hash,
            &format!("{base_url}/api/v1/model-versions/by-hash"),
        )
        .await
        .expect_err("decode fails");

        assert!(matches!(error, Error::Decode { .. }));
        assert_eq!(error.raw_body(), Some(r#"{"id":"not-a-number"}"#));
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
            let error = fetch_at(&Client::new(), Blake3Hash::from_bytes([1; 32]), &endpoint)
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
