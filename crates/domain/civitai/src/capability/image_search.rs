//! Public [Civitai gallery](https://github.com/civitai/civitai-developer-docs/blob/main/site/reference/images.md)
//! lookup by image, post, model, version, uploader or tag IDs.
//!
//! ```no_run
//! use provider_civitai::capability::image_search::{self, Request};
//!
//! # async fn gallery(client: &reqwest::Client) -> Result<(), image_search::Error> {
//! let request = Request {
//!     with_meta: Some(true),
//!     limit: Some(10),
//!     ..Request::for_version(290640)
//! };
//! let page = image_search::call(client, &request).await?;
//! for image in &page.items {
//!     let sampler = image.generation().and_then(|meta| meta.sampler);
//!     println!("{} {:?} {:?}", image.id, sampler, image.referenced_version_ids());
//! }
//! let next = request.next_request(&page.metadata);
//! # Ok(())
//! # }
//! ```

use std::{collections::BTreeMap, fmt::Display};

use reqwest::{Client, header};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

mod image;
pub use image::{Image, Stats, Tag, Thumbnail};

const ORIGIN: &str = "https://civitai.red";
const USER_AGENT: &str = concat!("provider-civitai/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    Image,
    Video,
    Audio,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_version_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browsing_level: Option<u32>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<MediaType>,
    #[serde(skip_serializing_if = "Vec::is_empty", serialize_with = "csv")]
    pub tags: Vec<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty", serialize_with = "csv")]
    pub base_models: Vec<String>,
    /// Request optional generation metadata from the server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub with_meta: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub with_tags: Option<bool>,
}

fn csv<S: Serializer, T: Display>(values: &[T], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(
        &values
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(","),
    )
}

impl Request {
    pub fn for_version(id: u64) -> Self {
        Self {
            model_version_id: Some(id),
            ..Self::default()
        }
    }

    pub fn for_image(id: u64) -> Self {
        Self {
            image_id: Some(id),
            ..Self::default()
        }
    }

    /// Even an empty page may have a continuation. Keep every filter and use
    /// only the opaque cursor, never the server-supplied URL.
    pub fn next_request(&self, metadata: &Metadata) -> Option<Self> {
        let next = metadata.next_cursor.as_deref()?;
        if next.is_empty() || self.cursor.as_deref() == Some(next) {
            return None;
        }
        Some(Self {
            cursor: Some(next.to_owned()),
            ..self.clone()
        })
    }

    fn validate(&self) -> Result<(), Error> {
        if self.limit.is_some_and(|limit| limit > 200) {
            return Err(Error::InvalidRequest("limit"));
        }
        for (field, id) in [
            ("image_id", self.image_id),
            ("post_id", self.post_id),
            ("model_id", self.model_id),
            ("model_version_id", self.model_version_id),
            ("user_id", self.user_id),
        ] {
            if id == Some(0) {
                return Err(Error::InvalidRequest(field));
            }
        }
        for (field, value) in [
            ("username", &self.username),
            ("cursor", &self.cursor),
            ("sort", &self.sort),
            ("period", &self.period),
        ] {
            if value.as_deref().is_some_and(|v| v.trim().is_empty()) {
                return Err(Error::InvalidRequest(field));
            }
        }
        if self.tags.contains(&0) {
            return Err(Error::InvalidRequest("tags"));
        }
        if self
            .base_models
            .iter()
            .any(|v| v.trim().is_empty() || v.contains(','))
        {
            return Err(Error::InvalidRequest("base_models"));
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct Response {
    pub items: Vec<Image>,
    pub metadata: Metadata,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    pub next_cursor: Option<String>,
    pub next_page: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

super::lookup_error::define!("image search", " request failed", InvalidRequest);

pub async fn call(client: &Client, request: &Request) -> Result<Response, Error> {
    search_at(client, request, ORIGIN).await
}

async fn search_at(client: &Client, request: &Request, origin: &str) -> Result<Response, Error> {
    request.validate()?;
    let response = client
        .get(format!("{origin}/api/v1/images"))
        .header(header::ACCEPT, "application/json")
        .header(header::USER_AGENT, USER_AGENT)
        .query(request)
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
mod tests;
