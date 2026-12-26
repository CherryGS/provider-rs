use reqwest::{Response, StatusCode, Url, header};

pub(super) fn validate_url(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("image.civitai.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url)
}

/// Leave successful media bodies unread. HTTP failures retain their body
/// even if the server returned a different content type.
pub(super) async fn check_response<E>(
    response: Response,
    media_type: &str,
    unexpected_type: E,
    body_read: impl FnOnce(StatusCode, reqwest::Error) -> E,
    rejected: impl FnOnce(StatusCode, String) -> E,
) -> Result<(Response, String), E> {
    let status = response.status();
    if !status.is_success() {
        let body = response
            .bytes()
            .await
            .map_err(|source| body_read(status, source))?;
        return Err(rejected(
            status,
            String::from_utf8_lossy(&body).into_owned(),
        ));
    }

    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .filter(|value| {
            value
                .split_once('/')
                .is_some_and(|(kind, _)| kind.eq_ignore_ascii_case(media_type))
        })
        .ok_or(unexpected_type)?
        .to_owned();
    Ok((response, content_type))
}
