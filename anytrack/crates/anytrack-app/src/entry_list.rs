//! List of tracked entries, newest first.

use nsh_base::prelude::*;
use nsh_core::prelude::*;

use anytrack_core::{Entry, EntryKind, InMemoryStore, Store};

pub fn view(store: State<InMemoryStore>) -> impl IntoElement {
    let entries = store.entries().unwrap_or_default();

    when(entries.is_empty(), empty_state)
        .otherwise(move || list(entries.clone()))
}

fn empty_state() -> impl IntoElement {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .child(text("No entries yet. Tap Add to track something."))
}

fn list(entries: Vec<Entry>) -> impl IntoElement {
    list_view().children(each(entries, row))
}

fn row(entry: Entry) -> impl IntoElement {
    view()
        .px_4()
        .py_2()
        .flex()
        .flex_row()
        .items_center()
        .child(view().flex_1().child(text(label(&entry.kind))))
        .child(text(entry.at.format("%Y-%m-%d %H:%M").to_string()))
}

fn label(kind: &EntryKind) -> String {
    match kind {
        EntryKind::Time { duration } => {
            let hours = duration.seconds / 3600;
            let minutes = (duration.seconds % 3600) / 60;
            format!("{hours}h {minutes:02}m")
        }
        EntryKind::Money { value } => format!("{} {}", value.amount, value.currency),
        EntryKind::Count { value, unit } => match unit {
            Some(u) => format!("{value} {u}"),
            None => value.to_string(),
        },
    }
}
