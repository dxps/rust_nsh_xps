#!/bin/sh
#
# Dev-mode frontend builder (fast rebuilds).
#
# Rebuilds the AnyTrack web bundle whenever UI code (or nsh.json /
# icon.png / the workspace manifest) changes, writing the result to
# `anytrack/.nsh/out/AnyTrack/` — the directory
# `run_dev_anytrack_server.sh` already serves at
# <http://127.0.0.1:8080>, which also pushes a live-reload to every
# open tab.
#
# `nsh package` always runs its own `web` Cargo profile (there is no
# --release flag — it IS the release build), which ships with LTO,
# `codegen-units = 1`, `strip = true` and opt-level ≥ 2. That bundle
# takes ~45s to re-link on a one-line change. The env vars below
# override that profile at the Cargo level (they do NOT touch
# Cargo.toml) with dev-shaped values: ~11s per incremental rebuild
# once nsh's own crates have been recompiled with the new profile
# (expect a one-off ~50s pass the FIRST time this script runs or
# after a `cargo clean`). Wasm bundle grows from ~5MB to ~9MB —
# fine for dev, not what you want to ship.
#
# For a fully-optimised build use `build_anytrack_ui.sh`, which
# unsets these vars and lets `nsh package`'s own `web` profile win.
#
# This script does NOT serve anything itself — pair it with
# `run_dev_anytrack_server.sh`. For the older workflow (nsh's own
# hot-reload dev server on its own port), run
# `nsh run anytrack --target web` directly instead.

set -eu

# Dev-profile overrides for nsh's `web` Cargo profile, dev loop only.
# `CARGO_PROFILE_WEB_*` env vars map onto the matching keys in that
# profile and win over the defaults nsh bakes in, for the subcommands
# this script runs:
# - LTO off + 16 codegen units: skip the slow link-time optimise pass
#   that `lto + codegen-units = 1` triggers on every rebuild.
# - opt-level = 1: enough optimisation to keep the wasm loadable
#   quickly, without the cost of opt-level 2/3.
# - debug = false: no debug info; cuts both compile time and wasm
#   size. Rust panics still carry function names through wasm-bindgen.
# - strip = none: wasm-bindgen warns otherwise ("target_features
#   custom section is missing"); harmless, but keeps the log clean.
export CARGO_PROFILE_WEB_LTO=off
export CARGO_PROFILE_WEB_CODEGEN_UNITS=16
export CARGO_PROFILE_WEB_OPT_LEVEL=1
export CARGO_PROFILE_WEB_DEBUG=false
export CARGO_PROFILE_WEB_STRIP=none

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
