#!/bin/sh
#
# One-shot, fully-optimised frontend build.
#
# Runs `nsh package . --target web` once with the workspace's own
# `[profile.release]` (LTO, single codegen unit, symbols stripped),
# writing the bundle to `anytrack/.nsh/out/AnyTrack/`. Use this before
# shipping or before starting `anytrack-server` in release mode.
#
# The dev counterpart `run_dev_anytrack_ui.sh` overrides those settings
# via environment variables for faster incremental rebuilds, which trade
# bundle size and runtime speed for ~5-10s iteration instead of ~45s.
# This script deliberately leaves those env vars UNSET so that inheriting
# them from a parent shell can't silently turn a release build into a
# fast-release one.

set -eu

if ! command -v nsh >/dev/null 2>&1; then
    echo "nsh CLI is not on PATH; follow the Prerequisites in anytrack/readme.md." >&2
    exit 1
fi

unset CARGO_PROFILE_WEB_LTO
unset CARGO_PROFILE_WEB_CODEGEN_UNITS
unset CARGO_PROFILE_WEB_OPT_LEVEL
unset CARGO_PROFILE_WEB_DEBUG
unset CARGO_PROFILE_WEB_STRIP

SCRIPT_DIR=$(cd -- "$(dirname -- "$0")" && pwd)
cd "$SCRIPT_DIR/anytrack"

exec nsh package . --target web "$@"
