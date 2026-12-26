use provider_test_support::{serve_json, serve_truncated};
use reqwest::{Client, StatusCode};

use super::{Error, Image, MediaType, Request, search_at};
use crate::model::PreviewMedia;

#[tokio::test]
async fn fetches_gallery_and_combines_explicit_version_references() {
    let (base, requests) = serve_json(
        "200 OK",
        include_str!("../../../tests/fixtures/image_search.json"),
    );
    let request = Request {
        limit: Some(4),
        browsing_level: Some(1),
        kind: Some(MediaType::Image),
        with_meta: Some(true),
        with_tags: Some(true),
        ..Request::for_version(290640)
    };
    let result = search_at(&Client::new(), &request, &base).await.unwrap();
    let wire = requests.recv().unwrap();
    assert!(wire.starts_with("GET /api/v1/images?limit=4&modelVersionId=290640&browsingLevel=1&type=image&withMeta=true&withTags=true HTTP/1.1\r\n"));
    let headers = wire.to_ascii_lowercase();
    assert!(headers.contains("\r\naccept: application/json\r\n"));
    assert!(headers.contains("\r\nuser-agent: provider-civitai/"));
    assert!(!headers.contains("\r\nauthorization:"));

    let first = &result.items[0];
    assert_eq!(first.post_id, Some(2669960));
    assert_eq!(first.nsfw_level.as_deref(), Some("None"));
    assert_eq!(first.browsing_level, Some(1));
    assert_eq!(first.stats.as_ref().unwrap().like_count, Some(17322));
    assert_eq!(first.tags.as_ref().unwrap()[0].id, 5133);
    assert_eq!(first.referenced_version_ids(), first.model_version_ids);
    let preview = first.preview().unwrap();
    assert_eq!(preview.url, first.url);
    assert_eq!(preview.id, Some(first.id));
    assert_eq!(preview.nsfw_level, None);
    let meta = first.generation().unwrap();
    assert_eq!(meta.size, Some("896x1152"));
    assert_eq!(meta.seed, Some(3269595310));
    assert_eq!(meta.sampler, Some("Euler a Karras"));
    assert_eq!(meta.steps, Some(25));
    assert_eq!(meta.cfg_scale, Some(7.0));

    let second = &result.items[1];
    let meta = second.generation().unwrap();
    assert_eq!(meta.cfg_scale, Some(4.5));
    assert_eq!(meta.clip_skip, Some(2));
    assert_eq!(meta.resources().count(), 3);
    let lora = meta.civitai_resources().nth(1).unwrap();
    assert_eq!(lora.kind, Some("lora"));
    assert_eq!(lora.weight, Some(0.55));
    assert_eq!(lora.model_version_id, Some(564162));
    assert_eq!(
        second.referenced_version_ids(),
        [290640, 449481, 522995, 564162]
    );

    let third = &result.items[2];
    assert_eq!(third.model_version_ids, [290640, 408720]);
    assert_eq!(third.referenced_version_ids(), [290640, 408720, 106916]);
}

#[tokio::test]
async fn continues_empty_pages_with_original_filters_and_opaque_cursor() {
    let request = Request {
        model_id: Some(13),
        user_id: Some(10),
        username: Some("some user".into()),
        tags: vec![2, 3],
        base_models: vec!["SDXL 1.0".into(), "Pony".into()],
        period: Some("Month".into()),
        sort: Some("Most Reactions".into()),
        with_meta: Some(false),
        ..Request::default()
    };
    let body = r#"{"items":[],"metadata":{"nextCursor":"feed:2|+/%","nextPage":"https://example.invalid/","other":1}}"#;
    let (base, _requests) = serve_json("200 OK", body);
    let first = search_at(&Client::new(), &request, &base).await.unwrap();
    assert!(first.items.is_empty());
    assert_eq!(first.metadata.extra["other"], 1);
    let next = request.next_request(&first.metadata).unwrap();
    assert!(next.next_request(&first.metadata).is_none());
    let (base, requests) = serve_json("200 OK", r#"{"items":[],"metadata":{"nextCursor":null}}"#);
    let last = search_at(&Client::new(), &next, &base).await.unwrap();
    assert!(next.next_request(&last.metadata).is_none());
    let wire = requests.recv().unwrap();
    assert!(wire.starts_with("GET /api/v1/images?cursor=feed%3A2%7C%2B%2F%25&modelId=13&userId=10&username=some+user&period=Month&sort=Most+Reactions&tags=2%2C3&baseModels=SDXL+1.0%2CPony&withMeta=false HTTP/1.1"));
}

#[test]
fn keeps_free_form_generator_fields_and_resource_hints_independent() {
    let image: Image = serde_json::from_str(
        r#"{
        "id":1,"url":"https://image.civitai.com/example.jpeg",
        "modelVersionIds":[9,9,2],"future":true,
        "meta":{"prompt":"Blue hills","negativePrompt":"fog","seed":"18446744073709551615",
            "steps":"24","clipSkip":-1,"cfgScale":"6.5","scheduler":"normal",
            "Model":"sample","Model hash":"123abc","custom":{"value":42},
            "hashes":{"model":"123abc","lora:reference":"a1b2","unknown":{}},
            "resources":[{"id":71,"modelId":88,"name":"reference","hash":"a1b2","weight":"NaN"}],
            "civitaiResources":[null,"unknown",{"modelVersionId":"2","weight":"0.6"},
              {"modelVersionId":3,"modelVersionName":"v1"},{"modelVersionId":3,"weight":0.8},
              {"modelVersionId":0},{"modelVersionId":-2},{"modelVersionId":1.5}]}
    }"#,
    )
    .unwrap();
    assert_eq!(image.extra["future"], true);
    let meta = image.generation().unwrap();
    assert_eq!(meta.prompt, Some("Blue hills"));
    assert_eq!(meta.negative_prompt, Some("fog"));
    assert_eq!(meta.seed, Some(i128::from(u64::MAX)));
    assert_eq!(meta.steps, Some(24));
    assert_eq!(meta.clip_skip, None);
    assert_eq!(meta.cfg_scale, Some(6.5));
    assert_eq!(meta.model_hash, Some("123abc"));
    assert_eq!(meta.hashes().count(), 2);
    assert!(
        meta.hashes()
            .any(|entry| entry == ("lora:reference", "a1b2"))
    );
    assert_eq!(meta.scheduler, Some("normal"));
    assert_eq!(meta.raw["custom"]["value"], 42);
    let hint = meta.resources().next().unwrap();
    assert_eq!(hint.model_version_id, None);
    assert_eq!(hint.name, Some("reference"));
    assert_eq!(hint.hash, Some("a1b2"));
    assert_eq!(hint.weight, None);
    assert_eq!(hint.raw["modelId"], 88);
    assert_eq!(meta.civitai_resources().next().unwrap().weight, Some(0.6));
    assert!(meta.version_ids().eq([2, 3, 3]));
    assert_eq!(image.referenced_version_ids(), [9, 2, 3]);
}

#[test]
fn single_image_envelope_matches_feed_and_preserves_null_or_mismatched_metadata() {
    let feed: super::Response =
        serde_json::from_str(include_str!("../../../tests/fixtures/image_search.json")).unwrap();
    let mut image = feed.items.into_iter().find(|i| i.id == 12654388).unwrap();
    let flat = image.meta.take().unwrap();
    image.meta = Some(serde_json::json!({"id":12654388, "meta":flat}));
    assert_eq!(image.generation().unwrap().seed, Some(1756146257));
    assert_eq!(image.referenced_version_ids(), [290640, 408720, 106916]);
    assert_eq!(image.meta.as_ref().unwrap()["id"], 12654388);
    image.meta = Some(serde_json::json!({"id":12654388,"meta":null}));
    assert!(image.generation().is_none());
    image.meta = Some(serde_json::json!({"id":99,"meta":flat}));
    assert!(image.generation().is_none());
    assert_eq!(image.referenced_version_ids(), [290640, 408720]);
}

#[test]
fn preview_metadata_uses_the_same_view_without_consuming_extra() {
    let preview: PreviewMedia = serde_json::from_str(
        r#"{"url":"a","nsfwLevel":1,
        "meta":{"seed":-1,"Negative prompt":"fog","CFG scale":"7.5","Clip skip":"2",
        "resources":[{"modelVersionId":4}],"civitaiResources":false}}"#,
    )
    .unwrap();
    let meta = preview.generation().unwrap();
    assert_eq!(meta.seed, Some(-1));
    assert_eq!(meta.negative_prompt, Some("fog"));
    assert_eq!(meta.cfg_scale, Some(7.5));
    assert_eq!(meta.clip_skip, Some(2));
    assert!(meta.version_ids().eq([4]));
    assert_eq!(preview.extra["meta"]["seed"], -1);
}

#[test]
fn handles_absent_or_unstructured_meta_and_distinguishes_media() {
    let response: super::Response = serde_json::from_str(
        r#"{"items":[
        {"id":1,"type":"video","url":"v","meta":null,"thumbnail":{"url":"frame","width":null}},
        {"id":2,"type":"audio","url":"a","meta":"opaque"},
        {"id":3,"type":"future","url":"u"}
    ],"metadata":{}}"#,
    )
    .unwrap();
    assert!(
        response
            .items
            .iter()
            .all(|item| item.generation().is_none())
    );
    assert_eq!(response.items[0].thumbnail.as_ref().unwrap().url, "frame");
    assert_eq!(
        response.items[0].preview().unwrap().kind.as_deref(),
        Some("video")
    );
    assert!(response.items[1].preview().is_none());
    assert!(response.items[2].preview().is_none());
    assert_eq!(response.items[1].meta.as_ref().unwrap(), "opaque");
}

#[test]
fn validates_filters_before_exchange() {
    for (request, key) in [
        (Request::for_image(0), "image_id"),
        (Request::for_version(0), "model_version_id"),
        (
            Request {
                limit: Some(201),
                ..Request::default()
            },
            "limit",
        ),
        (
            Request {
                tags: vec![1, 0],
                ..Request::default()
            },
            "tags",
        ),
        (
            Request {
                base_models: vec!["A,B".into()],
                ..Request::default()
            },
            "base_models",
        ),
        (
            Request {
                cursor: Some(" ".into()),
                ..Request::default()
            },
            "cursor",
        ),
    ] {
        assert!(matches!(request.validate(),Err(Error::InvalidRequest(field)) if field==key));
    }
    for limit in [0, 200] {
        Request {
            limit: Some(limit),
            ..Request::default()
        }
        .validate()
        .unwrap();
    }
}

#[tokio::test]
async fn preserves_failures_and_image_lookup_path() {
    let query = Request::for_image(17);
    let (base, requests) = serve_json("503 Service Unavailable", "overloaded");
    let error = search_at(&Client::new(), &query, &base).await.unwrap_err();
    assert!(
        requests
            .recv()
            .unwrap()
            .starts_with("GET /api/v1/images?imageId=17 HTTP/1.1")
    );
    assert_eq!(error.status(), Some(StatusCode::SERVICE_UNAVAILABLE));
    assert_eq!(error.raw_body(), Some("overloaded"));
    let (base, _requests) = serve_json("200 OK", "{}");
    let error = search_at(&Client::new(), &query, &base).await.unwrap_err();
    assert!(matches!(error, Error::Decode { .. }));
    assert_eq!(error.raw_body(), Some("{}"));
    let (base, _requests) = serve_truncated("429 Too Many Requests", "application/json");
    let error = search_at(&Client::new(), &query, &base).await.unwrap_err();
    assert_eq!(error.status(), Some(StatusCode::TOO_MANY_REQUESTS));
    assert!(
        std::error::Error::source(&error)
            .unwrap()
            .is::<reqwest::Error>()
    );
    assert_eq!(error.raw_body(), None);
}

provider_test_support::test_error_redaction!(Error, Decode);
