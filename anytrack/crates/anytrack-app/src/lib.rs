//! NSH entry point for AnyTrack.
//!
//! Minimal scaffold: one `App` component mounts a window, seeds the
//! in-memory store with four categories and lists their names. The UI is
//! purposely small — grow it (entry list, new-entry form, summary) once
//! this baseline runs with `nsh run anytrack --target web`.

use anytrack_core::{Category, InMemoryStore, Store};
use nsh_core::{element::desktop::window as app_window, prelude::*};

#[native_module("anytrack/native")]
fn native(registry: &mut Registry) {
    let _ = env_logger::try_init();
    // Register `App` so NSH can resolve `"root": "App"` from nsh.json.
    registry.register::<App>();
}

#[component]
pub fn App() -> impl IntoElement {
    let store = InMemoryStore::new();
    seed(&store);
    let categories = store.categories().unwrap_or_default();

    let content = move || {
        view()
            .flex_1()
            .flex_col()
            .bg(rgb(0xf3f4f6))
            .text_color(rgb(0x111827))
            .p_6()
            .gap_2()
            .child(text("AnyTrack").text_2xl())
            .children(
                categories
                    .iter()
                    .map(|c| text(c.name.clone()))
                    .collect::<Vec<_>>(),
            )
    };

    app_window().id("main").title("AnyTrack").content(content)
}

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
