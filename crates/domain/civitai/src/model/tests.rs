use super::{CommercialUse, Model, ModelVersion};
use crate::capability::model_search;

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
    assert!(archive.hashes.is_empty());
    assert!(archive.metadata["fp"].is_null());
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
