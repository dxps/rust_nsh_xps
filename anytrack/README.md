# AnyTrack

Track anything in pure Rust: time spent on tasks, money in or out, and simple counts.
Web UI built with [NSH](https://nsh.dev) (Longbridge's Rust-native UI framework,
`v0.9.0`), no TypeScript, no Flutter.

## Layout

```
anytrack/
├── Cargo.toml                   # Cargo workspace
├── nsh.json                     # NSH app manifest
└── crates/
    ├── anytrack-core/           # Pure-Rust domain & store (no NSH)
    │   └── src/
    │       ├── entry.rs         # Entry + EntryKind (Time | Money | Count)
    │       ├── category.rs      # Category
    │       └── store.rs         # In-memory Store behind a trait
    └── anytrack-app/            # NSH UI (web app, components, nav)
        └── src/
            ├── lib.rs           # #[native_module] + App root
            ├── shell.rs         # App chrome
            ├── nav.rs           # NavStack wiring
            ├── entry_list.rs    # List of tracked entries
            ├── entry_form.rs    # New-entry form
            └── summary.rs       # Totals by category / period
```

The split lets the core crate compile and test with vanilla `cargo` on any
machine, while the UI crate needs the NSH toolchain to serve the web build.

<br/>

## Prerequisites

- **Rust** (stable). Install from <https://rustup.rs>. This project's
  [`rust-toolchain.toml`](rust-toolchain.toml) auto-installs the
  `wasm32-unknown-unknown` target and the `llvm-tools-preview` component on
  first `cargo` invocation.
- **`llvm-ar` on `PATH`.** NSH's wasm build calls `llvm-ar` (see
  `AR_wasm32_unknown_unknown=llvm-ar` in its Cargo config) to pack native
  deps such as `zstd-sys`. Apple's Xcode CLT ships `ar` but no `llvm-ar`,
  and most Linux distros don't put it on `PATH` by default either. Pick one
  of the options below.

  **Cross-platform (recommended): use the one bundled with Rust.**
  `rust-toolchain.toml` already requests the `llvm-tools-preview` component,
  so rustup installs `llvm-ar` into the toolchain's sysroot. Put that
  directory on `PATH`:

  ```bash
  export PATH="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin:$PATH"
  ```

  Add that line to your shell rc (`~/.zshrc` on macOS default, `~/.bashrc`
  on most Linux shells). Verify with `command -v llvm-ar`.

  **macOS (Homebrew alternative).** A full LLVM from Homebrew works too:

  ```bash
  brew install llvm
  export PATH="$(brew --prefix llvm)/bin:$PATH"
  ```

  Apple Silicon installs under `/opt/homebrew/opt/llvm/bin`, Intel under
  `/usr/local/opt/llvm/bin`; the `brew --prefix` form handles both.

  **Linux (distro packages).** Install LLVM through your package manager:

  ```bash
  # Debian / Ubuntu
  sudo apt install llvm
  # Fedora / RHEL
  sudo dnf install llvm
  # Arch
  sudo pacman -S llvm
  # Alpine
  sudo apk add llvm
  ```

  Debian/Ubuntu's `llvm` package installs versioned binaries
  (`llvm-ar-18`, etc.); either symlink `llvm-ar` into `~/.local/bin` or
  use the rustup sysroot option above, which already exposes a plain
  `llvm-ar` name.
- **NSH CLI** (`v0.9.0` or newer), installed and on your `PATH`. Pick one:
  - install script: `curl -fsSL https://nsh.dev/install.sh | sh`
  - Homebrew: `brew install longbridge/tap/nsh`
  - mise: `mise use -g github:longbridge/nsh@0.9.0`

  Verify with `nsh --version`.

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

## Roadmap

- [x] Domain model: `Entry`, `EntryKind` (Time / Money / Count), `Category`
- [x] In-memory `Store` behind a trait
- [ ] SQLite store (swap behind the same trait, e.g. `rusqlite`)
- [ ] Richer summaries (by day / week / month, per currency)
- [ ] Import / export (CSV, JSON)
- [ ] Persist in the browser (IndexedDB or `localStorage`) for the web target
