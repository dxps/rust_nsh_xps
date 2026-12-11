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

### Dev loop — two terminals, one URL, auto-reloading browser

The sibling scripts at the repo root split the two jobs:

```bash
# Terminal 1 — rebuild the UI on every code change with a fast dev
# profile (LTO off, more codegen units, opt-level 1); writes to
# anytrack/.nsh/out/AnyTrack/. Expect ~11s per incremental rebuild
# after a one-off ~50s pass the first time (nsh's own crates
# recompile under the new profile). Bundle: ~9MB vs the ~5MB shipping
# bundle — fine for dev, not what you ship.
./run_dev_anytrack_ui.sh

# Terminal 2 — run the backend with live-reload compiled in;
# cargo-watch restarts it on backend-code changes under
# anytrack/crates/{anytrack-server,anytrack-sqlite,anytrack-core}.
./run_dev_anytrack_server.sh
```

Then open <http://127.0.0.1:8080>. The page served by the backend and
the `GET`/`PUT /api/state` calls share the origin, so the frontend just
calls `/api/state` — no CORS preflight, no config.

#### What happens from a saved `.rs` file to a reloaded tab

The UI script and the backend's `live-reload` feature form a small pipe
that a single save flows through, with no manual action in between:

1. **Save a `.rs` file under `anytrack/crates/anytrack-app/src/` (or
   `anytrack-core/src/`).** Terminal 1's `cargo watch` sees the write
   and reruns `nsh package . --target web` — Cargo's incremental cache
   means the rebuild is usually a few seconds, not the first-build
   minute.
2. **`nsh package` writes the hashed bundle to
   `anytrack/.nsh/out/AnyTrack/`** — `index.html`, `nsh.<hash>.wasm`,
   `nsh.<hash>.js`, …, plus pre-compressed `.br`/`.gz` siblings. The
   filenames of every asset but `index.html` carry a content hash, so
   the new build and the old can coexist on disk mid-swap.
3. **The backend's watcher sees the writes.** In Terminal 2, the
   `notify` watcher attached to `--static-dir` emits a burst of
   file-system events; a 300 ms debounce collapses them into one
   "something changed" signal per build.
4. **The server broadcasts a reload over SSE.** Every tab holding
   `GET /__live_reload` open receives a `event: reload` message. The
   server's log records it as `live-reload: reloading N tab(s)`.
5. **The `<script src="/__live_reload.js" defer>` the server spliced
   into `index.html` runs `location.reload()`.** The browser requests
   `/` again, the server serves the fresh `index.html` (with
   `Cache-Control: no-cache, must-revalidate` so it never comes from
   the cache), and the new hashed asset filenames in it pull down the
   new `nsh.<new-hash>.wasm` and friends while the stale ones stay
   quietly cached.
6. **The app boots on the new bundle, re-syncs `GET /api/state`** —
   the backend's SQLite still has whatever you were working with, so
   the data you added before the reload is right there.

Backend-only changes (editing `anytrack-server`, `anytrack-sqlite` or
`anytrack-core`) take a different path: Terminal 2's own `cargo watch`
rebuilds and restarts the binary. Open tabs don't reload for this on
their own — the SSE connection just drops and `EventSource` reconnects
once the server is back; the next UI build will reload them as usual.

The `live-reload` feature is compiled in only for the dev script (which
passes `--features live-reload` to `cargo run`). The default build —
including the `cargo run -p anytrack-server --release` line in the next
section — pulls in none of this code and none of its deps (`notify`,
`tokio-stream`).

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
