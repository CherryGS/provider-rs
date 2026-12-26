//! Shared decoding for endpoints that expect JSON on every successful status.

use reqwest::{Response, StatusCode};
use serde::de::DeserializeOwned;

/// Read the body once, preserving the status on read failures. Decode the
/// original bytes and only allocate diagnostic text on a completed failure.
/// The endpoint supplies its own error constructors.
pub async fn decode<T: DeserializeOwned, E>(
    response: Response,
    body_read: impl FnOnce(StatusCode, reqwest::Error) -> E,
    rejected: impl FnOnce(StatusCode, String) -> E,
    malformed: impl FnOnce(serde_json::Error, String) -> E,
) -> Result<T, E> {
    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|source| body_read(status, source))?;
    let text = || String::from_utf8_lossy(&body).into_owned();
    if !status.is_success() {
        return Err(rejected(status, text()));
    }
    serde_json::from_slice(&body).map_err(|source| malformed(source, text()))
}
