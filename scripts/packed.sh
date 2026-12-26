#!/usr/bin/env bash
# Tries the crates for crates.io as an author gets them: packs them, builds each from its package, and
# builds examples/dice from the packages in a project of its own, natively and as WASM. Publishes
# nothing; scripts/release.sh --crates runs it first. Changes that are not committed are packed too.
set -uo pipefail
. "$(dirname "$0")/env.sh"
VERSION=$(python3 scripts/release.py version) || exit 1
ROOT=$PWD
TOOL=${XDG_CACHE_HOME:-$HOME/.cache}/soulshale-plugin-tools/$(python3 scripts/project.py wasm-rev)/bin

# The project is outside of the repository, so nothing of this workspace reaches it.
OUTSIDE=$(mktemp -d) || exit 1
trap 'rm -rf "$OUTSIDE"' EXIT

# With --dry-run cargo leaves out what is not to be published, as it does when it publishes.
pack() {
    rm -rf "$TARGET/package"
    cargo publish --workspace --dry-run --locked --allow-dirty || return 1
    local crate
    for crate in "$TARGET"/package/tmp-crate/*.crate; do
        tar xzf "$crate" -C "$OUTSIDE" && echo "$(stat -c %s "$crate") bytes: ${crate##*/}" || return 1
    done
}

project() {
    cd "$OUTSIDE" && "$TOOL/soulshale-wasm" new dice --template "$ROOT/examples/start" && cd dice || return 1
    cp -r "$ROOT/examples/dice/src" "$ROOT/examples/dice/lang" . || return 1
    # The versions from crates.io, and in their place the packages that are not there yet.
    sed -i "s|git = \"[^\"]*/SoulKit\", branch = \"main\"|version = \"=$VERSION\"|" Cargo.toml || return 1
    ! grep -n "git = " Cargo.toml || return 1
    echo "[patch.crates-io]" >>Cargo.toml
    local crate
    for crate in "$OUTSIDE"/*-"$VERSION"; do
        crate=${crate##*/}
        echo "${crate%-"$VERSION"} = { path = \"../$crate\" }" >>Cargo.toml
    done
}

build() { cd "$OUTSIDE/dice" && "$TOOL/soulshale-wasm" build && ls -l dist; }

# scripts/package.sh knows how to build the tool.
[ -x "$TOOL/soulshale-wasm" ] || PROFILE=trial scripts/package.sh --wasm || exit 1
step "packages of $VERSION" pack || exit 1
step "a project outside of the repository" project || exit 1
step "dice.soul and dice.wasm from the packages" build
