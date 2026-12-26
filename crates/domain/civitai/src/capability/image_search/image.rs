use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use crate::{generation::Generation, model::PreviewMedia};

/// A gallery entry. Civitai also lists video and audio through the images endpoint.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    pub id: u64,
    pub url: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Placeholder BlurHash, independent of model file hashes.
    pub hash: Option<String>,
    pub nsfw: Option<bool>,
    pub nsfw_level: Option<String>,
    pub browsing_level: Option<u32>,
    pub created_at: Option<String>,
    pub post_id: Option<u64>,
    pub username: Option<String>,
    pub base_model: Option<String>,
    #[serde(default)]
    pub model_version_ids: Vec<u64>,
    pub tags: Option<Vec<Tag>>,
    pub thumbnail: Option<Thumbnail>,
    pub stats: Option<Stats>,
    pub meta: Option<Value>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Image {
    pub fn generation(&self) -> Option<Generation<'_>> {
        let meta = self.meta.as_ref()?;
        // Single-image and model lookups can wrap the payload in { id, meta }.
        // Keep the envelope intact and only read metadata for this image.
        if let (Some(id), Some(inner)) = (meta.get("id").and_then(Value::as_u64), meta.get("meta"))
        {
            if id != self.id {
                return None;
            }
            return Generation::from_meta(inner);
        }
        Generation::from_meta(meta)
    }

    /// Union of top-level and embedded explicit version IDs, in first-seen order.
    pub fn referenced_version_ids(&self) -> Vec<u64> {
        let mut seen = BTreeSet::new();
        let embedded = self
            .generation()
            .into_iter()
            .flat_map(|meta| meta.version_ids());
        self.model_version_ids
            .iter()
            .copied()
            .chain(embedded)
            .filter(|id| *id != 0 && seen.insert(*id))
            .collect()
    }

    /// Build a lightweight download descriptor for the existing preview capabilities.
    /// The gallery rating label and generation metadata stay on the gallery entry.
    pub fn preview(&self) -> Option<PreviewMedia> {
        if !matches!(self.kind.as_deref(), Some("image" | "video")) {
            return None;
        }
        Some(PreviewMedia {
            id: Some(self.id),
            url: self.url.clone(),
            nsfw_level: None,
            width: self.width,
            height: self.height,
            hash: self.hash.clone(),
            kind: self.kind.clone(),
            extra: BTreeMap::new(),
        })
    }
}

#[derive(Debug, Deserialize)]
pub struct Tag {
    pub id: u64,
    pub name: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
pub struct Thumbnail {
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub cry_count: Option<u64>,
    pub laugh_count: Option<u64>,
    pub like_count: Option<u64>,
    pub dislike_count: Option<u64>,
    pub heart_count: Option<u64>,
    pub comment_count: Option<u64>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
