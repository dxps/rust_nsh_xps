#!/bin/sh
#
# Dev-mode frontend server (nsh run).
#
# Starts `nsh run anytrack --target web` on port 8790. nsh does its
# own incremental wasm rebuilds (~2-3s) and WebSocket-based hot-reload
# from there, so this script neither watches nor packages anything —
# nsh covers both.
#
# Pair with `run_dev_anytrack_server.sh`, which runs the backend on
# port 8080 with `--features dev-proxy --proxy-to http://127.0.0.1:8790`.
# You then only ever open <http://127.0.0.1:8080> — the backend handles
# `/api/*` from SQLite and forwards everything else here, so the page
# stays same-origin and hot-reload keeps working.
#
# For a shippable bundle (no watcher, full optimisations, written to
# `anytrack/.nsh/out/AnyTrack/`) use `build_anytrack_ui.sh` instead.

set -eu

if ! command -v nsh >/dev/null 2>&1; then
    echo "nsh CLI is not on PATH; follow the Prerequisites in anytrack/readme.md." >&2
    exit 1
fi

SCRIPT_DIR=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$SCRIPT_DIR"

# --port 8790 is nsh's own default; pin it here so the backend's
# --proxy-to argument stays in sync. Any extra argv (e.g. --release,
# --host) is forwarded.
exec nsh run anytrack --target web --port 8790 "$@"
