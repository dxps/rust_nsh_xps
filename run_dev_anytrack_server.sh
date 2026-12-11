#!/bin/sh
#
# Dev-mode launcher for the AnyTrack backend.
#
# Uses `cargo watch` to rebuild and restart `anytrack-server` whenever
# a `.rs` file under the backend crate or its direct dependencies
# (anytrack-core, anytrack-sqlite) changes. Any extra arguments after
# the script name are passed through to the server binary, so you can
# override its flags without editing this file:
#
#   ./run_dev_anytrack_server.sh                # defaults below
#   ./run_dev_anytrack_server.sh --port 9000    # different port
#   ./run_dev_anytrack_server.sh --db /tmp/at.db --static-dir /some/dir

set -eu

# Default server flags, overridable by argv passed to this script.
# `DB` and `STATIC_DIR` are relative to the Cargo workspace root
# (`anytrack/`) because this script `cd`s there before running the
# server; override them with absolute paths to pin a location.
PORT=8080
DB=./anytrack.db
# `nsh package` writes the site under `.nsh/out/<display-name>/`; for
# this app that's "AnyTrack" (see `nsh.json`). Only used as a fallback
# when --proxy-to isn't in effect.
STATIC_DIR=./.nsh/out/AnyTrack
# Upstream the dev-proxy forwards non-/api/* to. This matches the port
# that `run_dev_anytrack_ui.sh` passes to `nsh run`.
PROXY_TO=http://127.0.0.1:8790

if ! command -v cargo-watch >/dev/null 2>&1; then
    echo "cargo-watch is not installed; this script needs it." >&2
    echo "Install it once with:" >&2
    echo "  cargo install cargo-watch --locked" >&2
    exit 1
fi

# Run from the Cargo workspace root so cargo-watch finds a `Cargo.toml`
# — this parent folder has none. Using the script's own location keeps
# it working whether you invoke it from here or from somewhere else.
SCRIPT_DIR=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$SCRIPT_DIR/anytrack"

# Build the default server argv. If the caller passed any args, forward
# them verbatim instead of the defaults — simpler than trying to merge.
if [ "$#" -eq 0 ]; then
    set -- --port "$PORT" --db "$DB" --static-dir "$STATIC_DIR" --proxy-to "$PROXY_TO"
fi

# `-w` paths are relative to where cargo watch starts (the workspace
# root). Watching each crate's `src/` keeps rebuilds scoped to Rust
# code; `target/` is on cargo-watch's default ignore list already.
exec cargo watch \
    -w crates/anytrack-server/src \
    -w crates/anytrack-sqlite/src \
    -w crates/anytrack-core/src \
    -w crates/anytrack-server/Cargo.toml \
    -w Cargo.toml \
    -x "run -p anytrack-server --features live-reload,dev-proxy -- $*"
