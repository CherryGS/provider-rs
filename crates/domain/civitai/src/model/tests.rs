use super::{CommercialUse, Model, ModelVersion, VersionComparisonError};
use crate::capability::model_search;

#[test]
fn compares_visible_publications_independently_of_id_and_display_order() {
    let result: model_search::Response =
        serde_json::from_str(include_str!("../../tests/fixtures/models_by_id.json")).unwrap();
    let checkpoint = result.model_by_id(257749).unwrap();
    assert!(result.model_by_id(999).is_none());
    let later = checkpoint.versions_published_after(298112).unwrap();
    assert_eq!(later.len(), 1);
    assert_eq!(later[0].id, 290640);
    assert!(
        checkpoint
            .versions_published_after(290640)
            .unwrap()
            .is_empty()
    );
    let workflow = result.model_by_id(410919).unwrap();
    assert_eq!(workflow.version_by_id(458051).unwrap().index, Some(1));
    let later = workflow.versions_published_after(458051).unwrap();
    assert!(later.iter().map(|v| v.id).eq([640517, 467126]));
}

#[test]
fn compares_instants_and_reports_inconclusive_version_checks() {
    use VersionComparisonError::{InvalidPublishedAt, MissingPublishedAt, VersionNotVisible};
    let mut model: Model = serde_json::from_str(r#"{
        "id":1, "name":"Test","type":"Checkpoint","modelVersions":[
          {"id":4,"name":"base","publishedAt":"2025-01-01T01:00:00+01:00"},
          {"id":3,"name":"same","publishedAt":"2025-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"},
          {"id":2,"name":"later","publishedAt":"2025-01-01T00:00:00.001Z"}
        ]
    }"#).unwrap();
    assert!(
        model
            .versions_published_after(4)
            .unwrap()
            .iter()
            .map(|v| v.id)
            .eq([2])
    );
    assert_eq!(
        model.versions_published_after(0).unwrap_err(),
        VersionNotVisible(0)
    );
    model.model_versions[2].published_at = None;
    assert_eq!(
        model.versions_published_after(4).unwrap_err(),
        MissingPublishedAt(2)
    );
    model.model_versions[0].published_at = Some("unknown".into());
    assert_eq!(
        model.versions_published_after(4).unwrap_err(),
        InvalidPublishedAt(4)
    );
}

#[test]
fn decodes_search_metadata_for_checkpoint_and_archive() {
    let result: model_search::Response =
        serde_json::from_str(include_str!("../../tests/fixtures/model_search.json")).unwrap();
    let model = &result.items[0];
    assert_eq!(model.base_models, ["Pony", "SD 1.5"]);
    assert_eq!(model.allow_no_credit, Some(false));
    assert_eq!(model.allow_derivatives, Some(true));
    assert_eq!(model.allow_different_license, Some(false));
    assert_eq!(
        model.allow_commercial_use,
        Some(CommercialUse::List(vec![
            "Image".into(),
            "RentCivit".into()
        ]))
    );
    assert_eq!(model.extra["userId"], 492754);
    let version = &model.model_versions[0];
    assert_eq!(version.model_id, None);
    assert!(version.model.is_none());
    assert_eq!(version.trained_words, Some(vec![]));
    assert_eq!(version.vae_id, Some(155933));
    assert_eq!(version.files[1].id, 233666);
    assert_eq!(version.extra["flags"], 8);
    let file = &version.files[0];
    assert_eq!(file.size_kb, Some(6775430.712890625));
    assert_eq!(file.virus_scan_result.as_deref(), Some("Success"));
    assert_eq!(file.pickle_scan_result.as_deref(), Some("Success"));
    assert_eq!(file.scanned_at.as_deref(), Some("2025-09-30T18:34:49.911Z"));
    let archive = &result.items[1].model_versions[0].files[0];
    assert_eq!(archive.kind, "Archive");
    assert_eq!(
        result.items[1].model_versions[0].primary_file().unwrap().id,
        archive.id
    );
    assert_eq!(archive.blake3(), None);
    assert_eq!(archive.sha256(), None);
    assert!(archive.hashes.is_empty());
    assert!(archive.metadata["fp"].is_null());
}

#[test]
fn matches_auxiliary_files_without_assuming_the_primary_file() {
    let version: ModelVersion =
        serde_json::from_str(include_str!("../../tests/fixtures/model_version.json")).unwrap();
    let primary = version.primary_file().unwrap();
    assert_eq!(primary.id, 228616);
    assert_eq!(primary.format(), Some("SafeTensor"));
    assert_eq!(primary.fp(), Some("fp16"));
    assert_eq!(primary.size_variant(), Some("pruned"));
    assert_eq!(
        primary.sha256(),
        Some("67AB2FD8EC439A89B3FEDB15CC65F54336AF163C7EB5E4F2ACC98F090A29B0B3")
    );
    let vae = version.file_by_id(233666).unwrap();
    assert_eq!(vae.fp(), None);
    assert_eq!(vae.size_variant(), None);
    assert!(version.file_by_id(155933).is_none());
    assert!(
        version
            .files_by_kind("VAE")
            .map(|file| file.id)
            .eq([vae.id])
    );
    let hash = vae.blake3().unwrap();
    assert!(
        version
            .files_by_blake3(hash)
            .map(|file| file.id)
            .eq([vae.id])
    );
}

#[test]
fn preserves_duplicate_matches_and_ambiguous_primary_flags() {
    let digest = "af".repeat(32);
    let mut version: ModelVersion = serde_json::from_value(serde_json::json!({
        "id":1,"name":"mixed","files":[
            {"id":11,"type":"Model","name":"a","hashes":{"BLAKE3":"broken","SHA256":"abc"}},
            {"id":12,"type":"Model","name":"b","hashes":{"BLAKE3":digest}},
            {"id":13,"type":"Other","name":"c","hashes":{"BLAKE3":digest.to_uppercase()}}
        ]
    }))
    .unwrap();
    assert!(version.primary_file().is_none());
    assert_eq!(version.files[0].blake3(), None);
    assert_eq!(version.files[0].hashes["BLAKE3"], "broken");
    assert_eq!(version.files[0].sha256(), None);
    version.files[0].primary = Some(true);
    version.files[1].primary = Some(true);
    assert!(version.primary_file().is_none());
    assert!(
        version
            .files_by_blake3(digest.parse().unwrap())
            .map(|file| file.id)
            .eq([12, 13])
    );
    assert_eq!(version.files_by_blake3([0u8; 32].into()).count(), 0);
}

#[test]
fn accepts_sparse_versions_and_single_license_strings() {
    let model: Model = serde_json::from_str(
        r#"{
        "id":1,"name":"Archived","type":"Other","mode":"Archived",
        "allowCommercialUse":"Image","coverImageId":3,
        "modelVersions":[{"id":2,"name":"v1"}]
    }"#,
    )
    .unwrap();
    assert_eq!(model.mode.as_deref(), Some("Archived"));
    assert_eq!(model.cover_image_id, Some(3));
    assert_eq!(
        model.allow_commercial_use,
        Some(CommercialUse::Text("Image".into()))
    );
    assert!(model.model_versions[0].files.is_empty());
    assert!(model.model_versions[0].trained_words.is_none());
}

#[test]
fn retains_unknown_fields_and_legacy_size_spelling() {
    let version: ModelVersion = serde_json::from_str(
        r#"{
        "id":2,"name":"v1","trainedWords":["trigger"],
        "model":{"name":"Example","type":"Other","future":true},
        "files":[{"id":3,"name":"a","type":"Future","sizeKb":0.5,
                  "metadata":null,"hashes":null,"external":1}]
    }"#,
    )
    .unwrap();
    assert_eq!(version.model.unwrap().extra["future"], true);
    assert_eq!(version.trained_words.unwrap(), ["trigger"]);
    let file = &version.files[0];
    assert_eq!(file.size_kb, Some(0.5));
    assert!(file.metadata.is_empty());
    assert!(file.hashes.is_empty());
    assert_eq!(file.extra["external"], 1);
}
