//! NSH entry point for AnyTrack.
//!
//! The `nsh` CLI reads `nsh.json`, loads this crate's `native_module`, and
//! mounts `App` as the root component. The real work happens in the sibling
//! modules; this file just wires them together.

use nsh_base::prelude::*;
use nsh_core::prelude::*;

use anytrack_core::{Category, InMemoryStore, Store};

mod entry_form;
mod entry_list;
mod nav;
mod shell;
mod summary;

#[native_module("anytrack/native")]
fn native(registry: &mut Registry) {
    let _ = env_logger::try_init();
    registry.register::<App>();
}

/// Root component. Builds the single app window and hands its body to `shell`.
#[component]
pub fn App() -> impl IntoElement {
    let store = use_state(|| {
        let s = InMemoryStore::new();
        seed(&s);
        s
    });

    let content = view()
        .flex_1()
        .bg(theme().background)
        .child(shell::shell(store.clone()));

    app_window().id("main").title("AnyTrack").content(content)
}

/// Starter data so the first run isn't empty.
fn seed(store: &InMemoryStore) {
    for (name, color) in [
        ("Work", "#3b82f6"),
        ("Personal", "#10b981"),
        ("Coffee", "#a855f7"),
        ("Groceries", "#f59e0b"),
    ] {
        let _ = store.add_category(Category::new(name, color));
    }
}
