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
    │       └── io.rs            # web-sys download helper (wasm32 only)
    └── anytrack-sqlite/         # SQLite-backed Store (native only; see below)
        └── src/
            └── lib.rs           # SqliteStore, rusqlite + bundled sqlite3
```

The split lets the core crate compile and test with vanilla `cargo` on any
machine; the UI crate needs the NSH toolchain to serve the web build; and
the SQLite crate targets native hosts only, since `rusqlite` does not
build for `wasm32-unknown-unknown` (the web app keeps using NSH's
localStorage-backed `Storage`).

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

## Roadmap

- [x] Domain model: `Entry`, `EntryKind` (Time / Money / Count), `Category`
- [x] In-memory `Store` behind a trait
- [x] SQLite store (native-only `anytrack-sqlite` crate, `rusqlite` + bundled sqlite3)
- [x] Richer summaries (by day / week / month, per currency)
- [x] Import / export (CSV, JSON)
- [x] Persist in the browser (`localStorage` via NSH's `Storage` API)
