#!/bin/sh
#
# Dev-mode frontend builder.
#
# Rebuilds the AnyTrack web bundle whenever UI code (or nsh.json /
# icon.png / the workspace manifest) changes, writing the result to
# `anytrack/.nsh/out/AnyTrack/` — the directory
# `run_dev_anytrack_server.sh` already serves at
# <http://127.0.0.1:8080>.
#
# This script does NOT serve anything itself. Start it in one terminal
# and `run_dev_anytrack_server.sh` in another, then reload the page
# after a rebuild lands. For the older workflow (nsh's own hot-reload
# dev server on its own port), run `nsh run anytrack --target web`
# directly instead.

set -eu

if ! command -v cargo-watch >/dev/null 2>&1; then
    echo "cargo-watch is not installed; this script needs it." >&2
    echo "Install it once with:" >&2
    echo "  cargo install cargo-watch --locked" >&2
    exit 1
fi

if ! command -v nsh >/dev/null 2>&1; then
    echo "nsh CLI is not on PATH; follow the Prerequisites in anytrack/readme.md." >&2
    exit 1
fi

# Running `nsh package .` from inside `anytrack/` keeps both the output
# path (`anytrack/.nsh/out/AnyTrack/`) and `cargo watch`'s `-w` paths
# relative to the same spot — cargo-watch needs a `Cargo.toml` in its
# own cwd. Resolving the script's directory keeps this working wherever
# you invoke the script from.
SCRIPT_DIR=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$SCRIPT_DIR/anytrack"

# `nsh package` is always a release build (there is no --release flag),
# so the first run after `cargo clean` takes a while; subsequent rebuilds
# reuse Cargo's incremental cache and are much faster.
exec cargo watch \
    -w crates/anytrack-app/src \
    -w crates/anytrack-core/src \
    -w crates/anytrack-app/Cargo.toml \
    -w crates/anytrack-core/Cargo.toml \
    -w Cargo.toml \
    -w nsh.json \
    -w icon.png \
    -s "nsh package . --target web"
