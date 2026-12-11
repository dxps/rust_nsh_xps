# AnyTrack

Track anything in pure Rust: time spent on tasks, money in or out, and simple counts.<br/>
Web UI is built with [NSH](https://nsh.dev) (Longbridge's Rust-native UI framework,
`v0.9.0`), no TypeScript, no Flutter.

<br/>

## Layout

```
anytrack/
├── Cargo.toml                   # Cargo workspace
├── nsh.json                     # NSH app manifest (name, id, icon, root)
├── icon.png                     # App icon (NSH generates favicon sizes from it)
├── rust-toolchain.toml          # Pins stable + wasm target + llvm-tools-preview
└── crates/
    ├── anytrack-core/           # Pure-Rust domain & store (no NSH)
    │   └── src/
    │       ├── entry.rs         # Entry + EntryKind (Time | Money | Count)
    │       ├── category.rs      # Category
    │       ├── store.rs         # In-memory Store behind a trait
    │       ├── summary.rs       # Per-day / week / month rollups
    │       └── io.rs            # JSON + CSV import / export
    ├── anytrack-app/            # NSH UI (web app)
    │   └── src/
    │       ├── lib.rs           # #[native_module], App root, form, list, summary
    │       ├── io.rs            # web-sys download helper (wasm32 only)
    │       └── net.rs           # fetch client for the backend (wasm32 only)
    ├── anytrack-sqlite/         # SQLite-backed Store (native only; see below)
    │   └── src/
    │       └── lib.rs           # SqliteStore, rusqlite + bundled sqlite3
    └── anytrack-server/         # axum backend: SQLite + static files
        └── src/
            └── main.rs          # GET/PUT /api/state, ServeDir, CORS
```

The split lets the core crate compile and test with vanilla `cargo` on
any machine; the UI crate needs the NSH toolchain to serve the web
build; the SQLite and server crates target native hosts only, since
`rusqlite` does not build for `wasm32-unknown-unknown`. The web app
persists through localStorage on its own, and syncs that state to
`anytrack-server` whenever one is running (see Backend below).

<br/>

## Prerequisites

These are the prerequisites for building, starting, and releasing this project.

- **Rust** (stable). Install from <https://rustup.rs>. This project's
  [`rust-toolchain.toml`](rust-toolchain.toml) auto-installs the
  `wasm32-unknown-unknown` target and the `llvm-tools-preview` component on
  first `cargo` invocation.<br/>
- **`llvm-ar` on `PATH`.** NSH's wasm build calls `llvm-ar` (see
  `AR_wasm32_unknown_unknown=llvm-ar` in its Cargo config) to pack native
  deps such as `zstd-sys`. Apple's Xcode CLT ships `ar` but no `llvm-ar`,
  and most Linux distros don't put it on `PATH` by default either. Use the
  one bundled with Rust: `rust-toolchain.toml` already requests the
  `llvm-tools-preview` component, so rustup installs `llvm-ar` into the
  toolchain's sysroot. Put that directory on `PATH`:

  ```bash
  export PATH="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin:$PATH"
  ```

  Add that line to your shell rc (`~/.zshrc` on macOS default, `~/.bashrc`
  on most Linux shells). Verify with `command -v llvm-ar`.<br/>
- **NSH CLI** (`v0.9.0` or newer), installed and on your `PATH`. Pick one:
  - install script: `curl -fsSL https://nsh.dev/install.sh | sh`
  - Homebrew: `brew install longbridge/tap/nsh`
  - mise: `mise use -g github:longbridge/nsh@0.9.0`

  Verify with `nsh --version`.<br/>
- **`wasm-bindgen-cli`**, pinned to the exact version of the
  `wasm-bindgen` crate in [`Cargo.lock`](Cargo.lock). After the Rust
  build, NSH shells out to `wasm-bindgen` to generate the JS glue; the CLI
  and the crate share an internal schema, so **any version mismatch — down
  to the patch — fails the build** with a message naming the required
  version. A newer CLI will not work with an older crate, so bump this only
  after bumping the crate (`cargo update -p wasm-bindgen`). Find today's
  pinned version:

  ```bash
  grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | awk -F'"' '/version/ {print $2; exit}'
  ```

  Install that exact version (replace `0.2.130` with what the command
  above prints):

  ```bash
  cargo install wasm-bindgen-cli --version 0.2.130 --locked
  ```

  Verify with `wasm-bindgen --version`.

<br/>

## Build & test the domain

No NSH toolchain needed — plain Cargo:

```bash
cargo test -p anytrack-core
```

<br/>

## Run the web app

Run `nsh` from the **parent** of this folder and pass `anytrack` as the app
name (it matches the directory holding `nsh.json`):

```bash
cd ..                           # parent of anytrack/
nsh run anytrack --target web
```

NSH builds the UI crate to WebAssembly, serves it on a local port and watches
the Rust sources. Saving a `.rs` file triggers a rebuild and the open browser
page loads the new runtime on its own. The in-memory store is wiped on every
restart, so entries reset between saves (until a browser-persistent store
lands — see the roadmap).

The first build pulls the `nsh-*` crates from <https://github.com/longbridge/nsh>
at the `v0.9.0` tag and compiles the WebAssembly bundle, which takes a while.

<br/>

## Release build

The dev server at `nsh run` ships a ~30 MB wasm bundle with hot-reload
scaffolding and debug symbols. For a shippable site, use `nsh package`,
again from the **parent** of this folder:

```bash
cd ..                           # parent of anytrack/
nsh package anytrack --target web
```

This emits a hashed static site to `anytrack/.nsh/out/`:
`index.html`, `nsh.js`, the release `nsh.wasm`, the `/icons/*.png`
favicons auto-generated from [`icon.png`](icon.png) (declared in
[`nsh.json`](nsh.json)), and `manifest.webmanifest`. Every file except
`index.html` is content-hashed, so a static host can cache them forever.
There is no `--release` flag — `nsh package` is always a release build
(minified, debug info stripped).

Useful flags:
- `--run` serves the result locally once it's built and prints the
  address — one command from source to a browsable release build.
- `-o <dir>` picks a different output directory (default `.nsh/out`).
- `--asset-url <URL>` rewrites asset references for a CDN
  (e.g. `https://cdn.example.com/anytrack/`); `index.html` still goes to
  the page's address.

### Serve the release build

With `--run` NSH serves it itself. To serve the already-built
`anytrack/.nsh/out/` with any static web server, for example:

```bash
cd anytrack/.nsh/out
python3 -m http.server 8080     # or: npx serve -l 8080, caddy file-server, nginx, …
```

Then open <http://127.0.0.1:8080>. In production, drop `anytrack/.nsh/out/`
on any static host (Netlify, Cloudflare Pages, S3+CloudFront, nginx,
Caddy) — the hashed filenames mean a long `Cache-Control: max-age`
is safe for everything but `index.html`.

<br/>

## Backend: SQLite persistence + static file serving

The `anytrack-server` crate is a single axum binary with two jobs:

1. Persist the app's state in a SQLite file through the native
   `anytrack-sqlite` crate — `GET /api/state` returns the current
   [`Snapshot`](crates/anytrack-core/src/io.rs) (same shape as the JSON
   import/export), `PUT /api/state` replaces it.
2. Serve the frontend's packaged build at `/`, so the UI and the API
   live on the same origin (no CORS, no second port to remember).

### Configuration

The binary expects to run from `anytrack/` (the workspace root), so
every path default below is relative to that. The sibling dev scripts
already `cd` there for you.

#### CLI flags

| Flag | Default | Purpose |
|---|---|---|
| `--port <u16>` | `8080` | TCP port the backend binds (`127.0.0.1:<port>`). |
| `--db <path>` | `anytrack.db` | SQLite file; created if missing. See [`anytrack-sqlite`](crates/anytrack-sqlite/) for the schema. |
| `--static-dir <path>` | `.nsh/out/AnyTrack` | Directory served at `/`. Matches where `nsh package .` writes — the app's display name (`AnyTrack`) is the subdir. |
| `--proxy-to <url>` | *(unset)* | Dev-only (needs `--features dev-proxy`). When set, every request that isn't `/api/*` is forwarded to this upstream (typically an `nsh run` session on 8790). Accepted but logged as ignored on a binary built without the feature. |

Any flag overrides its default. For example:

```bash
cd anytrack
./target/release/anytrack-server \
    --port 9000 \
    --db /var/lib/anytrack/state.db \
    --static-dir /srv/anytrack/web
```

#### Cargo features

| Feature | Default | What it does |
|---|---|---|
| `live-reload` | off | Watch `--static-dir` and tell every open tab to reload when the UI bundle changes (SSE at `/__live_reload`, client spliced into `index.html`). Dev-only. |
| `dev-proxy` | off | Forward every non-`/api/*` request to `--proxy-to`. Dev-only. |

A plain `cargo build -p anytrack-server --release` includes neither,
along with none of their deps (`notify`, `tokio-stream`,
`axum-reverse-proxy`, `tower`). Enable them explicitly in dev builds:

```bash
cargo run -p anytrack-server --release --features live-reload,dev-proxy -- \
    --proxy-to http://127.0.0.1:8790
```

#### Log level (startup only)

The backend uses `tracing_subscriber::EnvFilter`, read once from
`RUST_LOG` on startup. Standard envfilter syntax applies: a bare level
for everything, or `<target>=<level>` pairs comma-separated. Unset
default is `anytrack_server=info,tower_http=info`.

```bash
# Everything at debug
RUST_LOG=debug ./target/release/anytrack-server --port 8080

# Just the proxy module at debug, keep the rest at info
RUST_LOG='anytrack_server=info,anytrack_server::dev_proxy=debug' \
    ./target/release/anytrack-server --port 8080

# Silence tower-http (hides the "response failed" lines for other 5xx)
RUST_LOG='anytrack_server=info,tower_http=off' \
    ./target/release/anytrack-server --port 8080
```

Proxy upstream 502s log at `debug`, not `error` (see commit on
`chore(server): quiet proxy-upstream 502s`), so a browser pounding
at a down nsh doesn't flood stderr. To see them again on demand:
`RUST_LOG=anytrack_server=debug`.

**Runtime log-level change is not supported** — the filter is read
once from `RUST_LOG` at startup and never re-read. Changing the level
means stopping and restarting the binary (which the dev script's
`cargo watch` makes a one-save operation).

### Dev loop — two terminals, one URL, auto-reloading browser

The sibling scripts at the repo root split the two jobs:

```bash
# Terminal 1 — run the nsh dev server on :8790. It does ~3s
# incremental wasm rebuilds and its own WebSocket-based hot-reload.
./run_dev_anytrack_ui.sh

# Terminal 2 — run the backend on :8080 with the dev proxy on; it
# serves /api/* from SQLite and forwards everything else to :8790.
# cargo-watch restarts it on backend-code changes under
# anytrack/crates/{anytrack-server,anytrack-sqlite,anytrack-core}.
./run_dev_anytrack_server.sh
```

Then open <http://127.0.0.1:8080>. The page and the `GET`/`PUT /api/state`
calls share one origin, so the frontend just calls `/api/state` —
no CORS preflight, no config. The dev proxy keeps nsh's hot-reload
working through the backend (including the WebSocket upgrade), so
you edit a `.rs` file and a few seconds later the tab updates on its
own.

#### What happens from a saved `.rs` file to an updated tab

With the dev-proxy wiring, a save flows through the two terminals
without any manual action on your part:

1. **Save a `.rs` file under `anytrack/crates/anytrack-app/src/` (or
   `anytrack-core/src/`).** Terminal 1's `nsh run` sees the write and
   does an incremental wasm rebuild — typically ~2-3 seconds,
   whatever Cargo's incremental cache can skip.
2. **nsh tells the browser via WebSocket.** nsh holds a `ws://.../ws`
   from every connected tab for its hot-reload. On rebuild it sends a
   message and the page updates — either in place or with a short
   reload, depending on what changed.
3. **That WebSocket is tunnelled through the backend.** The browser's
   WS connection opens against `ws://127.0.0.1:8080/ws`; the backend's
   `dev-proxy` feature sees the upgrade request, rewrites the `Origin`
   header to match the upstream (nsh enforces a same-origin check),
   and forwards it to `ws://127.0.0.1:8790/ws`. The same applies to
   every plain HTTP request for `/`, `/nsh.js`, `/nsh.wasm`, etc.
4. **`/api/*` stays on the backend.** Anything matching the API
   routes is handled locally by axum, not forwarded. The frontend's
   `net.rs` calls `location.origin + /api/state`, so same-origin just
   works — no CORS preflight, no explicit backend URL.
5. **Backend code changes take a different path.** Terminal 2's own
   `cargo watch` rebuilds and restarts the binary; nsh's WebSocket
   hiccups while that happens and silently reconnects.

#### When to use the older `live-reload` workflow instead

The `live-reload` feature from the previous commit still works — the
backend watches `--static-dir`, serves an SSE endpoint at
`/__live_reload`, and splices a reload client into `index.html` —
and the two features coexist in the dev build. Use it instead of the
proxy when:

- nsh's dev server isn't working on your machine (version mismatch,
  port conflict, …) — run `./build_anytrack_ui.sh` on each change
  and the backend serves the packaged output from
  `anytrack/.nsh/out/AnyTrack/`, reloading tabs via SSE when it sees
  the new files.
- You want the backend to stay fully self-contained (no second
  process to launch).

Both features are compiled in by `run_dev_anytrack_server.sh`
(`--features live-reload,dev-proxy`). The proxy takes precedence
when `--proxy-to` is set; otherwise the live-reload path is used.
The default (release) build pulls in neither, together with none of
their deps (`notify`, `tokio-stream`, `axum-reverse-proxy`, `tower`).

Both scripts need [`cargo-watch`](https://crates.io/crates/cargo-watch)
(`cargo install cargo-watch --locked`) and the frontend one also needs
the `nsh` CLI from the Prerequisites.

### One-off / production run

Build the frontend once with the fully-optimised profile (`nsh
package` with nsh's own `web` profile — LTO, single codegen unit,
`strip = true`, opt-level ≥ 2), then run the backend without the
live-reload feature:

```bash
./build_anytrack_ui.sh         # ~45s cold, ~5MB wasm bundle
cd anytrack
cargo run -p anytrack-server --release -- \
  --port 8080 --db ./anytrack.db --static-dir ./.nsh/out/AnyTrack
```

`build_anytrack_ui.sh` deliberately unsets the `CARGO_PROFILE_WEB_*`
env vars first, so inheriting them from a parent shell that also ran
the dev script can't silently turn the shipping build into a fast-dev
one.

Open <http://127.0.0.1:8080>. The entries you add are PUT to the
backend, written to SQLite, and come back on the next page load, from
any browser that reaches the same URL. No watcher, no SSE endpoint, no
injected script — the binary is the API plus `ServeDir` and nothing
else.

If the backend is unreachable (page served from somewhere else, backend
down), the frontend silently falls back to localStorage only — the app
keeps working and nothing is lost beyond that session.

`--db` picks the SQLite file path (created if missing); `--port` picks
the HTTP port; `--static-dir` is the directory served at `/`.

<br/>

## Roadmap

- [x] Domain model: `Entry`, `EntryKind` (Time / Money / Count), `Category`
- [x] In-memory `Store` behind a trait
- [x] SQLite store (native `anytrack-sqlite` crate + `anytrack-server` axum backend that persists the web app through it)
- [x] Richer summaries (by day / week / month, per currency)
- [x] Import / export (CSV, JSON)
- [x] Persist in the browser (`localStorage` via NSH's `Storage` API)
