use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub mode: Option<String>,
    #[serde(default)]
    pub base_models: Vec<String>,
    pub cover_image_id: Option<u64>,
    pub allow_no_credit: Option<bool>,
    pub allow_commercial_use: Option<CommercialUse>,
    pub allow_derivatives: Option<bool>,
    pub allow_different_license: Option<bool>,
    #[serde(default)]
    pub nsfw: Option<bool>,
    #[serde(default)]
    pub nsfw_level: Option<u32>,
    #[serde(default)]
    pub availability: Option<String>,
    #[serde(default)]
    pub supports_generation: Option<bool>,
    #[serde(default)]
    pub stats: Option<Stats>,
    #[serde(default)]
    pub creator: Option<Creator>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub model_versions: Vec<ModelVersion>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Preserve both the list returned by the API and the single-string form.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum CommercialUse {
    List(Vec<String>),
    Text(String),
}

/// The abbreviated parent embedded in a standalone version response.
#[derive(Debug, Deserialize)]
pub struct ModelSummary {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub nsfw: Option<bool>,
    pub poi: Option<bool>,
    pub mode: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
pub struct Creator {
    pub username: String,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    #[serde(default)]
    pub download_count: Option<u64>,
    #[serde(default)]
    pub thumbs_up_count: Option<u64>,
    #[serde(default)]
    pub thumbs_down_count: Option<u64>,
    #[serde(default)]
    pub comment_count: Option<u64>,
    #[serde(default)]
    pub tipped_amount_count: Option<u64>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelVersion {
    pub id: u64,
    #[serde(default)]
    pub model_id: Option<u64>,
    pub model: Option<ModelSummary>,
    pub air: Option<String>,
    pub name: String,
    pub status: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub early_access_ends_at: Option<String>,
    pub usage_control: Option<String>,
    pub nsfw_level: Option<u32>,
    pub trained_words: Option<Vec<String>>,
    /// The referenced VAE version ID. File IDs belong to the files array.
    pub vae_id: Option<u64>,
    pub download_url: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub base_model: Option<String>,
    #[serde(default)]
    pub base_model_type: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub availability: Option<String>,
    #[serde(default)]
    pub supports_generation: Option<bool>,
    #[serde(default)]
    pub stats: Option<Stats>,
    #[serde(default)]
    pub files: Vec<ModelFile>,
    #[serde(default)]
    /// Image and video previews, both returned under the API's `images` field.
    pub images: Vec<PreviewMedia>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFile {
    pub id: u64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, rename = "sizeKB", alias = "sizeKb")]
    pub size_kb: Option<f64>,
    pub pickle_scan_result: Option<String>,
    pub virus_scan_result: Option<String>,
    pub scanned_at: Option<String>,
    #[serde(default)]
    pub download_url: Option<String>,
    #[serde(default)]
    pub primary: Option<bool>,
    #[serde(default, deserialize_with = "nullable_map")]
    pub hashes: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "nullable_map")]
    pub metadata: BTreeMap<String, Value>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn nullable_map<'de, D, T>(deserializer: D) -> Result<BTreeMap<String, T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

/// A discovered preview. `kind` preserves the API's `type` (for example, `image`
/// or `video`); the URL alone is not a reliable media-type discriminator.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewMedia {
    #[serde(default)]
    pub id: Option<u64>,
    pub url: String,
    #[serde(default)]
    pub nsfw_level: Option<u32>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub hash: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[cfg(test)]
mod tests;
