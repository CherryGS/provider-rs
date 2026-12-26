use std::fmt;

use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{Model, ModelVersion};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VersionComparisonError {
    VersionNotVisible(u64),
    MissingPublishedAt(u64),
    InvalidPublishedAt(u64),
}

impl fmt::Display for VersionComparisonError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::VersionNotVisible(id) => write!(
                formatter,
                "Civitai version {id} is absent from this response"
            ),
            Self::MissingPublishedAt(id) => {
                write!(formatter, "Civitai version {id} has no publication time")
            }
            Self::InvalidPublishedAt(id) => write!(
                formatter,
                "Civitai version {id} has an invalid publication time"
            ),
        }
    }
}

impl std::error::Error for VersionComparisonError {}

impl Model {
    pub fn version_by_id(&self, id: u64) -> Option<&ModelVersion> {
        self.model_versions.iter().find(|version| version.id == id)
    }

    /// Visible versions published strictly after the supplied version, in
    /// provider order. Includes all base models. Search filters can hide
    /// versions, so use model detail for the widest visible comparison.
    ///
    /// Missing versions or unusable timestamps make the comparison inconclusive.
    pub fn versions_published_after(
        &self,
        version_id: u64,
    ) -> Result<Vec<&ModelVersion>, VersionComparisonError> {
        let baseline = self
            .version_by_id(version_id)
            .ok_or(VersionComparisonError::VersionNotVisible(version_id))?;
        let since = publication_time(baseline)?;
        let mut later = Vec::new();
        for version in &self.model_versions {
            if version.id != version_id && publication_time(version)? > since {
                later.push(version);
            }
        }
        Ok(later)
    }
}

fn publication_time(version: &ModelVersion) -> Result<OffsetDateTime, VersionComparisonError> {
    let timestamp = version
        .published_at
        .as_deref()
        .ok_or(VersionComparisonError::MissingPublishedAt(version.id))?;
    OffsetDateTime::parse(timestamp, &Rfc3339)
        .map_err(|_| VersionComparisonError::InvalidPublishedAt(version.id))
}
