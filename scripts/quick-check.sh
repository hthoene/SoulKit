#!/usr/bin/env bash
# The check before every push: conventions, formatting and licences first, since they take a
# moment, then side by side clippy for both builds, the tests of the crates the change can affect
# and the documentation. Exits non-zero on failure. scripts/check.sh checks everything.
set -uo pipefail
. "$(dirname "$0")/env.sh"

pids=()
step "conventions" python3 scripts/lint.py & pids+=($!)
step "the interface only grows" scripts/interface-lock & pids+=($!)
step "which library a release gives to whom" env PYTHONPATH=scripts python3 -m releasing.tests & pids+=($!)
step "formatting" cargo fmt --all -- --check & pids+=($!)
step "licences and sources" cargo deny --locked check licenses bans sources & pids+=($!)
all "${pids[@]}" || exit 1

mapfile -t packages < <(python3 scripts/project.py affected) || exit 1
tests() { [ $# = 0 ] || cargo test --locked "${@/#/--package=}"; }
# Beside clippy's results, which it can use.
documentation() {
    CARGO_TARGET_DIR=$TARGET/clippy RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
}

pids=()
{
    # The sandbox has no network, and soulkit-web is not for it.
    if python3 scripts/project.py wasm-waits; then
        echo "--  clippy for WASM: Cargo.toml says that there is no guest for this SDK yet"
    else
        step "clippy for WASM" wasm clippy --workspace --exclude soulkit-web -- -D warnings
    fi &&
        step "soulkit without its features" \
            wasm clippy --package soulkit --package soulkit-protect --no-default-features -- -D warnings
} & pids+=($!)
{
    step "clippy" lint --workspace --all-targets &&
        step "documentation" documentation
} & pids+=($!)
step "tests of ${packages[*]:-nothing}" tests "${packages[@]}" & pids+=($!)
all "${pids[@]}"
