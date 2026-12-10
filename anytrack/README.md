# AnyTrack

Track anything in pure Rust: time spent on tasks, money in or out, and simple counts.
Desktop UI built with [NSH](https://nsh.dev) (Longbridge's Rust-native UI framework,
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
    └── anytrack-app/            # NSH UI (desktop window, components, nav)
        └── src/
            ├── lib.rs           # #[native_module] + App root
            ├── shell.rs         # App chrome
            ├── nav.rs           # NavStack wiring
            ├── entry_list.rs    # List of tracked entries
            ├── entry_form.rs    # New-entry form
            └── summary.rs       # Totals by category / period
```

The split lets the core crate compile and test with vanilla `cargo` on any
machine, while the UI crate needs the NSH toolchain to launch a window.

## Build & test the domain (no NSH toolchain needed)

```bash
cargo test -p anytrack-core
```

## Run the desktop app

NSH drives the desktop build through its own CLI. Install it first
(see <https://nsh.dev> for the current install line), then from the repo root:

```bash
nsh run anytrack --target macos
```

Swap `--target macos` for `windows`, `linux`, or `gpui` as needed.

The first build pulls the `nsh-*` crates from <https://github.com/longbridge/nsh>
at the `v0.9.0` tag and compiles the GPUI backend, which takes a while.

## Roadmap

- [x] Domain model: `Entry`, `EntryKind` (Time / Money / Count), `Category`
- [x] In-memory `Store` behind a trait
- [ ] SQLite store (swap behind the same trait, e.g. `rusqlite`)
- [ ] Richer summaries (by day / week / month, per currency)
- [ ] Import / export (CSV, JSON)
- [ ] Mobile targets (iOS / Android via `nsh run --target ios|android`)
