set quiet
set windows-shell := ["pwsh", "-NoLogo", "-NoProfile", "-Command"]

clippy_lints := "-D warnings -D clippy::expect_used -D clippy::unwrap_used"
nextest_args := "--all-features --locked --no-fail-fast --status-level none --final-status-level fail --failure-output final --success-output never --show-progress none"

rust-clippy-fix:
    cargo clippy --fix --workspace --all-targets --all-features --locked -- {{ clippy_lints }}

rust-fmt:
    cargo fmt --all

rust-fmt-check:
    cargo fmt --all -- --check

rust-lint:
    cargo clippy --workspace --all-targets --all-features --locked -- {{ clippy_lints }}

# A single workspace build can hide missing dependency features.
check_provider := "cargo check --locked --package provider --no-default-features --features"

[windows]
rust-check-features:
    foreach ($manifest in Get-ChildItem -File crates/domain/*/Cargo.toml) { \
        {{ check_provider }} $manifest.Directory.Name; \
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE } \
    }

[unix]
rust-check-features:
    for manifest in crates/domain/*/Cargo.toml; do \
        dir=${manifest%/*}; \
        {{ check_provider }} "${dir##*/}" || exit $?; \
    done

rust-test-code package *args:
    cargo nextest run --package {{ package }} {{ nextest_args }} --no-tests pass {{ args }}

rust-test-doc package *args:
    cargo test --doc --quiet --package {{ package }} --all-features --locked {{ args }}

rust-test-all:
    cargo nextest run --workspace {{ nextest_args }}
    cargo test --doc --quiet --workspace --all-features --locked

rust-test-live *args:
    cargo nextest run --package provider-codex --test live --run-ignored only --no-tests fail {{ nextest_args }} {{ args }}

rust-finalize: rust-clippy-fix rust-fmt rust-fmt-check rust-lint rust-test-all
