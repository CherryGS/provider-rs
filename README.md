# provider-rs

`provider-rs` is a personal Rust workspace for the provider API endpoints used by
this project. Each endpoint is an independently callable capability with its own
request, response, credentials, and errors.

This is an interest-driven endpoint set, not a general-purpose or
production-ready SDK. Use official provider SDKs when broad API coverage or
stability guarantees matter.

## Capabilities

| Provider | Workspace crate / facade feature | Capabilities |
| --- | --- | --- |
| Anthropic | `provider-anthropic` / `anthropic` | Messages, token count, model list |
| Civitai | `provider-civitai` / `civitai` | Model and gallery search, model and version detail, Mini, version comparisons, BLAKE3 lookup and file matching, generation metadata and resource references, buffered and streaming previews |
| Codex | `provider-codex` / `codex` | OAuth, account usage, model list, Responses |
| DeepSeek | `provider-deepseek` / `deepseek` | Chat Completions, Responses, model list, user balance |
| Exa | `provider-exa` / `exa` | Search |
| OpenAI | `provider-openai` / `openai` | Chat Completions, Responses, embeddings, model list |
| OpenCode | `provider-opencode` / `opencode` | Go quota usage |
| SiliconFlow | `provider-siliconflow` / `siliconflow` | Embeddings, rerank, model list |
| TypeSafe (Jev) | `provider-typesafe` / `typesafe` | System One (Choice, Score, Noul), model list |
| Volcengine | `provider-volcengine` / `volcengine` | Chat Completions, text and multimodal embeddings, Coding Plan usage, Agent Plan usage |

OpenCode Zen balance is intentionally absent because no observable balance API
endpoint currently exists; authenticated dashboard extraction is outside the
project scope.

## Usage

Capabilities accept a caller-owned `reqwest::Client` and explicit
provider-local credentials. For example, with the facade's `deepseek` feature
enabled:

```rust
use provider::deepseek::{Credentials, SecretString, capability::user_balance};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api_key = SecretString::from(std::env::var("DEEPSEEK_API_KEY")?);
    let balance = user_balance::call(
        &reqwest::Client::new(),
        Credentials::new(&api_key),
    )
    .await?;

    for info in balance.balance_infos {
        println!("{} {}", info.currency, info.total_balance);
    }
    Ok(())
}
```

Optional composed clients exist only for providers where they remove useful
repetition. Standalone capability functions remain the primary API.

With the `civitai` feature, public metadata lookups require no API key.
Start with `model_search::Request::new("pony")` for text or
`model_search::Request::for_ids([257749, 410919])` for a set of model IDs.
Comma-separated `types` and `base_models` become repeated query parameters.
Use `request.next_request(&response.metadata)` for the next cursor, keeping
the original filters. Each call fetches one page.

Use `response.model_by_id(id)` to locate a returned model.
`model.versions_published_after(version_id)` compares publication times
across all visible base models and preserves Civitai's display order.
Search filters can hide versions. Use `model_detail::call` for the full
public list. A missing baseline or unusable timestamp returns an error.

Use `model_version_detail` for the full file list and `model_version_mini`
for a default or selected file summary.

```rust
use provider::civitai::capability::{model_version_detail, model_version_mini};

async fn inspect(client: &reqwest::Client) -> Result<(), Box<dyn std::error::Error>> {
    let version = model_version_detail::call(client, 290640).await?;
    if let Some(file) = version.file_by_id(228616) {
        let request = model_version_mini::Request::for_file(version.id, file.id);
        let summary = model_version_mini::call(client, &request).await?;
        println!("{} {:?} {:?}", file.name, file.size_kb, summary.weights_locked);
    }
    Ok(())
}
```

Use `Request::new(version_id)` to omit the Mini file selector. Its
`default_file_id` describes the generation default. Locked responses can
omit the filename, size and hashes. Download URLs are returned as data only.

`model_version_by_hash::call(client, hash)` accepts a caller-supplied
`Blake3Hash`. Use `version.files_by_blake3(hash)` to inspect all matching
files, including auxiliary files. `primary_file()` returns a file only when
exactly one is marked primary.

Use `image_search::Request::for_version(id)` to browse a gallery or
`image_search::Request::for_image(id)` to look up a single item. Set
`with_meta = Some(true)` to request generation parameters. Gallery filters
include post, model, uploader, numeric tag IDs, base models and media type.
Use `request.next_request(&page.metadata)` even if a page contains no items.

`image.generation()` and `preview.generation()` expose optional parameters
and resource lists while preserving the raw metadata. Use
`image.referenced_version_ids()` for deduplicated version IDs, or inspect
`generation.civitai_resources()` and `generation.resources()` to see each
reference and its weight. Names and short hashes alone never generate IDs.

For Civitai previews, pass a discovered `PreviewMedia` or the descriptor
from a gallery image or video's `preview()` method to
`preview_image::stream` or `preview_video::stream`. The returned stream
exposes `content_type` and yields bytes through `chunk().await?` until
it returns `None`. Use `call` to buffer an entire preview in memory.

For Jev, enable the facade's `typesafe` feature (or depend on `provider-typesafe`
directly). The caller loads `TYPESAFE_API_KEY` and passes it explicitly:

```rust
use provider::typesafe::{Credentials, SecretString, capability::system_one};

async fn evaluate() -> Result<(), Box<dyn std::error::Error>> {
    let api_key = SecretString::from(std::env::var("TYPESAFE_API_KEY")?);
    let request = system_one::Request::new(
        "jev-latest",
        "The nightly export failed and the report is due this morning.",
        [("urgent".into(), system_one::Question::noul("Does this need urgent attention?"))].into(),
    );
    let response = system_one::call(
        &reqwest::Client::new(),
        Credentials::new(&api_key),
        &request,
    ).await?;
    if let Some(system_one::Answer::Noul(answer)) = response.answers.get("urgent") {
        println!("Urgency probability: {}", answer.noul);
    }
    Ok(())
}
```

`Question::choice` and `Question::score` can be mixed with Noul questions in the
same request. Responses preserve probability distributions, confidence, score
legends, and optional token counts. `typesafe::capability::model_list::call`
lists available models; `typesafe::Client` optionally binds credentials and the
HTTP client for both endpoints. Contracts follow the official
[System One API](https://docs.typesafe.ai/api) and
[model list](https://docs.typesafe.ai/models).

Errors distinguish request/exchange failures from `BodyRead { status, source }`
failures after HTTP headers arrive. `status()` preserves the received status,
including a successful status when its body is truncated, and
`std::error::Error::source()` preserves the underlying reqwest error. Consumers
that exhaustively match an endpoint's error enum must handle `BodyRead`.

Endpoint errors omit response bodies from both `Display` and `Debug`.
Treat retained bodies and the underlying error chain as sensitive when
logging them explicitly.

## CLI

The narrow CLI currently exposes Codex account usage:

```text
provider codex usage <auth path>
```

## Development

Run the complete formatting, lint, and test gate with:

```text
just rust-finalize
```

After changing dependencies, run `just rust-check-features` to compile each
provider through the facade with default features disabled. A workspace
build can mask a missing feature if another crate enables it.

`just rust-test-all` runs workspace code tests and doctests. The two live
Codex tests are ignored by default, even when `CODEX_AUTH_PATH` is set.
To run them, set `CODEX_AUTH_PATH` to a Codex auth file and use
`just rust-test-live`. This queries account usage and sends a generation
request that consumes quota. Set `CODEX_RESPONSES_MODEL` to override the
model. To query usage alone, run `just rust-test-live fetches_usage_with_env_auth`.

See [`project-doc/INTENT.md`](project-doc/INTENT.md) for project scope and
[`project-doc/design/standard/`](project-doc/design/standard/) for settled design
contracts.
