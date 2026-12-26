//! Borrowed views of free-form gallery and preview generation metadata.

use serde_json::Value;

use crate::model::PreviewMedia;

/// Individual fields can be missing or malformed without invalidating an image.
#[derive(Debug, Clone, Copy)]
pub struct Generation<'a> {
    pub raw: &'a Value,
    pub prompt: Option<&'a str>,
    pub negative_prompt: Option<&'a str>,
    /// Preserve signed seeds and unsigned 64-bit seeds without rounding.
    pub seed: Option<i128>,
    pub steps: Option<u32>,
    pub sampler: Option<&'a str>,
    pub scheduler: Option<&'a str>,
    pub cfg_scale: Option<f64>,
    pub clip_skip: Option<u32>,
    pub size: Option<&'a str>,
    pub model: Option<&'a str>,
    pub model_hash: Option<&'a str>,
}

impl<'a> Generation<'a> {
    pub fn from_meta(meta: &'a Value) -> Option<Self> {
        let fields = meta.as_object()?;
        let text = |key: &str| fields.get(key).and_then(Value::as_str);
        Some(Self {
            raw: meta,
            prompt: text("prompt"),
            negative_prompt: text("negativePrompt").or_else(|| text("Negative prompt")),
            seed: integer(fields.get("seed")),
            steps: integer(fields.get("steps")).and_then(|v| v.try_into().ok()),
            sampler: text("sampler"),
            scheduler: text("scheduler"),
            cfg_scale: decimal(fields.get("cfgScale")).or_else(|| decimal(fields.get("CFG scale"))),
            clip_skip: integer(fields.get("clipSkip"))
                .or_else(|| integer(fields.get("Clip skip")))
                .and_then(|v| v.try_into().ok()),
            size: text("Size").or_else(|| text("size")),
            model: text("Model").or_else(|| text("model")),
            model_hash: text("Model hash"),
        })
    }

    /// Civitai annotations in their original order, including duplicate uses.
    pub fn civitai_resources(&self) -> impl Iterator<Item = Resource<'a>> + use<'a> {
        resources(self.raw, "civitaiResources")
    }

    /// Generator-provided hints. Names and hashes alone do not identify versions.
    pub fn resources(&self) -> impl Iterator<Item = Resource<'a>> + use<'a> {
        resources(self.raw, "resources")
    }

    /// Generator labels and hash strings, with no assumed hash algorithm.
    pub fn hashes(&self) -> impl Iterator<Item = (&'a str, &'a str)> + use<'a> {
        self.raw
            .get("hashes")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(label, value)| Some((label.as_str(), value.as_str()?)))
    }

    /// Explicit positive version IDs, including repeated references.
    pub fn version_ids(&self) -> impl Iterator<Item = u64> + use<'a> {
        self.civitai_resources()
            .chain(self.resources())
            .filter_map(|r| r.model_version_id)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Resource<'a> {
    pub raw: &'a Value,
    pub kind: Option<&'a str>,
    pub model_version_id: Option<u64>,
    pub model_version_name: Option<&'a str>,
    pub name: Option<&'a str>,
    pub hash: Option<&'a str>,
    pub weight: Option<f64>,
}

fn resources<'a>(meta: &'a Value, key: &str) -> impl Iterator<Item = Resource<'a>> + use<'a> {
    meta.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|raw| {
            let fields = raw.as_object()?;
            Some(Resource {
                raw,
                kind: fields.get("type").and_then(Value::as_str),
                model_version_id: integer(fields.get("modelVersionId"))
                    .and_then(|id| u64::try_from(id).ok())
                    .filter(|id| *id != 0),
                model_version_name: fields.get("modelVersionName").and_then(Value::as_str),
                name: fields.get("name").and_then(Value::as_str),
                hash: fields.get("hash").and_then(Value::as_str),
                weight: decimal(fields.get("weight")),
            })
        })
}

fn integer(value: Option<&Value>) -> Option<i128> {
    match value? {
        Value::Number(n) => n.as_i128(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn decimal(value: Option<&Value>) -> Option<f64> {
    let number = match value? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse().ok()?,
        _ => return None,
    };
    number.is_finite().then_some(number)
}

impl PreviewMedia {
    /// Read embedded metadata when present without changing the raw preview.
    pub fn generation(&self) -> Option<Generation<'_>> {
        Generation::from_meta(self.extra.get("meta")?)
    }
}
