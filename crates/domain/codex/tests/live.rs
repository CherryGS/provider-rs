#![allow(clippy::expect_used, clippy::unwrap_used)]

use provider_codex::{
    Credentials, SecretString, account_usage,
    responses::{self, Reasoning, Request},
};
use serde::Deserialize;
use serde_json::json;
use std::{env, fs};

const AUTH_PATH_ENV: &str = "CODEX_AUTH_PATH";
const MODEL_ENV: &str = "CODEX_RESPONSES_MODEL";

#[derive(Deserialize)]
struct AuthFile {
    tokens: Tokens,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: SecretString,
    account_id: SecretString,
}

impl Tokens {
    fn credentials(&self) -> Credentials<'_> {
        Credentials::new(&self.access_token, &self.account_id)
    }
}

fn load_tokens() -> Tokens {
    let path = env::var_os(AUTH_PATH_ENV)
        .filter(|path| !path.is_empty())
        .expect("set CODEX_AUTH_PATH to run the live Codex tests");
    let bytes = fs::read(path).expect("CODEX_AUTH_PATH must point to a readable auth file");
    serde_json::from_slice::<AuthFile>(&bytes)
        .unwrap_or_else(|_| panic!("Codex auth JSON must contain ChatGPT tokens and an account ID"))
        .tokens
}

#[tokio::test]
#[ignore = "queries a live Codex account using CODEX_AUTH_PATH"]
async fn fetches_usage_with_env_auth() {
    let tokens = load_tokens();
    let usage = account_usage::call(&reqwest::Client::new(), tokens.credentials())
        .await
        .expect("Codex account usage request failed");
    assert!(!usage.plan_type.trim().is_empty());
}

#[tokio::test]
#[ignore = "uses Codex generation quota and requires CODEX_AUTH_PATH"]
async fn streams_response_with_env_auth() {
    let tokens = load_tokens();
    let model = env::var(MODEL_ENV).unwrap_or_else(|_| "gpt-5.6-sol".to_string());
    let mut request = Request::new(
        model,
        vec![json!({
            "type": "message",
            "role": "user",
            "content": [{"type": "input_text", "text": "Reply with OK."}]
        })],
    );
    request.reasoning = Some(Reasoning {
        effort: Some("low".to_string()),
        summary: None,
        context: Some("all_turns".to_string()),
    });

    let mut events = responses::call(&reqwest::Client::new(), tokens.credentials(), &request)
        .await
        .expect("Codex Responses request failed");

    let mut completed = false;
    while let Some(event) = events.next().await.expect("Codex stream failed") {
        completed |= event.kind == "response.completed";
    }
    assert!(completed, "Codex Responses stream must complete");
}
