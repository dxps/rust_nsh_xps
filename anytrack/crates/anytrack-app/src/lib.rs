//! NSH entry point for AnyTrack.
//!
//! A single-page UI: a form that adds Time / Money / Count entries
//! against one of four seeded categories, and a reactive list of what has
//! been entered so far (newest first). All state lives in
//! [`global::<AppState>()`] so the form and the list share one source of
//! truth; the `#[native_module]` fn registers [`App`] so NSH can resolve
//! `"root": "App"` from `nsh.json`.
//!
//! State is persisted via NSH's cross-platform `Storage` API, which on
//! the web target is backed by the browser's `localStorage` (inspectable
//! in DevTools under **Application → Local Storage** on the dev
//! origin). The whole `AppState` is stored as one JSON blob under
//! [`STORAGE_KEY`]; an [`effect`] re-saves it on every state change.

use std::str::FromStr;

use anytrack_core::{Category, CategoryId, Entry, EntryId, EntryKind, Money, TimeSpan};
use nsh_base::{button, theme};
use nsh_core::{
    element::desktop::window as app_window, element::input, prelude::*, storage::Storage,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// localStorage key for the single serialized `AppState` blob.
const STORAGE_KEY: &str = "anytrack.state.v1";

// ---- native module ---------------------------------------------------------

#[native_module("anytrack/native")]
fn native(registry: &mut Registry) {
    let _ = env_logger::try_init();
    registry.register::<App>();
}

// ---- global state ----------------------------------------------------------

/// All shared UI state: the seeded categories and the entries the user
/// has added, newest-first.
///
/// `Default` is NSH's lazy initializer for `global::<AppState>()` — on
/// first access it tries to restore from `Storage` and falls back to the
/// seeded state. Malformed JSON (schema change, user tampering) is
/// ignored silently so the app never fails to boot; the seed replaces it
/// at the next write.
#[derive(Clone, Serialize, Deserialize)]
struct AppState {
    categories: Vec<Category>,
    entries: Vec<Entry>,
}

impl AppState {
    fn seeded() -> Self {
        let categories = [
            ("Work", "#3b82f6"),
            ("Personal", "#10b981"),
            ("Coffee", "#a855f7"),
            ("Groceries", "#f59e0b"),
        ]
        .into_iter()
        .map(|(name, color)| Category::new(name, color))
        .collect();
        Self {
            categories,
            entries: Vec::new(),
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Storage::get_item(STORAGE_KEY)
            .and_then(|json| serde_json::from_str::<AppState>(&json).ok())
            .unwrap_or_else(Self::seeded)
    }
}

fn state() -> Signal<AppState> {
    global::<AppState>()
}

/// Serializes the current state and writes it to `Storage`; silently
/// ignored on quota failures (we can't recover in-flight anyway).
fn persist() {
    let json = state().with(|s| serde_json::to_string(s).ok());
    if let Some(json) = json {
        let _ = Storage::set_item(STORAGE_KEY, json);
    }
}

// ---- form state ------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum KindTab {
    Time,
    Money,
    Count,
}

impl KindTab {
    fn label(self) -> &'static str {
        match self {
            KindTab::Time => "Time",
            KindTab::Money => "Money",
            KindTab::Count => "Count",
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            KindTab::Time => "seconds (e.g. 1500)",
            KindTab::Money => "amount (e.g. 12.50)",
            KindTab::Count => "count (e.g. 3)",
        }
    }
}

// ---- root component --------------------------------------------------------

#[component]
pub fn App() -> impl IntoElement {
    // Re-serialize and save on every AppState change. `state().with(...)`
    // subscribes to the signal, so this runs again each time the store
    // mutates (add_entry, future edit/remove). The first firing writes
    // the initial state — seeded on a fresh browser, or the restored
    // blob — which is harmless and idempotent.
    effect(|| persist());

    let content = || {
        view()
            .flex_1()
            .flex_col()
            .bg(rgb(0xf3f4f6))
            .text_color(rgb(0x111827))
            .p_6()
            .gap_6()
            .child(text("AnyTrack").text_2xl())
            .child(entry_form())
            .child(entries_list())
    };
    app_window().id("main").title("AnyTrack").content(content)
}

// ---- entry form ------------------------------------------------------------

fn entry_form() -> impl IntoElement {
    // Default to the first seeded category so a user can hit Add without
    // touching the picker first.
    let first_cat = state().with_untracked(|s| s.categories.first().map(|c| c.id));
    let selected_cat = signal::<Option<CategoryId>>(first_cat);
    let kind = signal(KindTab::Time);
    let value = signal(String::new());
    let note = signal(String::new());

    let submit = move || {
        let Some(cat_id) = selected_cat.get_untracked() else {
            return;
        };
        let Some(entry_kind) = value.with_untracked(|v| build_kind(kind.get_untracked(), v)) else {
            return;
        };
        let entry = Entry::new(cat_id, entry_kind, note.get_untracked());
        state().update(|s| s.entries.insert(0, entry));
        value.set(String::new());
        note.set(String::new());
    };

    view()
        .flex_col()
        .gap_3()
        .p_4()
        .bg(rgb(0xffffff))
        .rounded(px(8.0))
        .border_1()
        .border_color(rgb(0xe5e7eb))
        .child(kind_tabs(kind))
        .child(category_chips(selected_cat))
        .child(
            input()
                .value(move || value.get())
                .on_change(move |v: &str| value.set(v.to_owned()))
                .placeholder(move || kind.get().placeholder().to_string())
                .px_3()
                .py_2()
                .border_1()
                .border_color(rgb(0xd1d5db))
                .rounded(px(6.0))
                .bg(rgb(0xffffff))
                .text_color(rgb(0x111827)),
        )
        .child(
            input()
                .value(move || note.get())
                .on_change(move |v: &str| note.set(v.to_owned()))
                .placeholder("note (optional)")
                .px_3()
                .py_2()
                .border_1()
                .border_color(rgb(0xd1d5db))
                .rounded(px(6.0))
                .bg(rgb(0xffffff))
                .text_color(rgb(0x111827)),
        )
        .child(
            button()
                .disabled(move || {
                    selected_cat.get().is_none()
                        || value.with(|v| build_kind(kind.get(), v).is_none())
                })
                .on_press(submit)
                .px_4()
                .py_2()
                .rounded(px(6.0))
                .bg(move || theme().primary)
                .active(|s| s.opacity(0.6))
                .disabled_style(|s| s.opacity(0.4))
                .child(text("Add entry").text_color(move || theme().primary_foreground)),
        )
}

fn kind_tabs(kind: Signal<KindTab>) -> impl IntoElement {
    let tabs = [KindTab::Time, KindTab::Money, KindTab::Count];
    let mut row = view().flex_row().gap_2();
    for k in tabs {
        row = row.child(
            button()
                .selected(move || kind.get() == k)
                .on_press(move || kind.set(k))
                .px_3()
                .py_1()
                .rounded(px(6.0))
                .border_1()
                .border_color(rgb(0xd1d5db))
                .selected_style(|s| s.bg(rgb(0x111827)).border_color(rgb(0x111827)))
                .child(
                    text(k.label())
                        .text_color(move || if kind.get() == k { rgb(0xffffff) } else { rgb(0x111827) }),
                ),
        );
    }
    row
}

fn category_chips(selected: Signal<Option<CategoryId>>) -> impl IntoElement {
    let cats = state().with_untracked(|s| s.categories.clone());
    let mut row = view().flex_row().gap_2().flex_wrap();
    for c in cats {
        let cid = c.id;
        let name = c.name.clone();
        row = row.child(
            button()
                .selected(move || selected.get() == Some(cid))
                .on_press(move || selected.set(Some(cid)))
                .px_3()
                .py_1()
                .rounded(px(999.0))
                .border_1()
                .border_color(rgb(0xd1d5db))
                .selected_style(|s| s.bg(rgb(0x111827)).border_color(rgb(0x111827)))
                .child(
                    text(name.clone()).text_color(move || {
                        if selected.get() == Some(cid) {
                            rgb(0xffffff)
                        } else {
                            rgb(0x111827)
                        }
                    }),
                ),
        );
    }
    row
}

// ---- entries list ----------------------------------------------------------

fn entries_list() -> impl IntoElement {
    view()
        .flex_col()
        .gap_2()
        .child(text("Entries").text_lg())
        .child(each(
            move || state().with(|s| s.entries.clone()),
            |e: &Entry| e.id,
            |e: ReadSignal<Entry>, _| entry_row(e.get()),
        ))
}

fn entry_row(e: Entry) -> impl IntoElement {
    let cat_name = state()
        .with_untracked(|s| {
            s.categories
                .iter()
                .find(|c| c.id == e.category_id)
                .map(|c| c.name.clone())
        })
        .unwrap_or_default();
    let kind_str = format_kind(&e.kind);
    let note = if e.note.is_empty() {
        String::new()
    } else {
        format!(" — {}", e.note)
    };
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .px_3()
        .py_2()
        .bg(rgb(0xffffff))
        .border_1()
        .border_color(rgb(0xe5e7eb))
        .rounded(px(6.0))
        .child(text(format!("{cat_name} · {kind_str}{note}")))
}

// ---- helpers ---------------------------------------------------------------

fn build_kind(tab: KindTab, raw: &str) -> Option<EntryKind> {
    let v = raw.trim();
    if v.is_empty() {
        return None;
    }
    match tab {
        KindTab::Time => v.parse::<u64>().ok().map(|seconds| EntryKind::Time {
            duration: TimeSpan::from_seconds(seconds),
        }),
        KindTab::Money => Decimal::from_str(v)
            .ok()
            .map(|amount| EntryKind::Money {
                value: Money::new(amount, "USD"),
            }),
        KindTab::Count => v.parse::<u64>().ok().map(|value| EntryKind::Count {
            value,
            unit: None,
        }),
    }
}

fn format_kind(kind: &EntryKind) -> String {
    match kind {
        EntryKind::Time { duration } => format_duration(*duration),
        EntryKind::Money { value } => format!("{} {}", value.amount, value.currency),
        EntryKind::Count { value, unit } => match unit {
            Some(u) => format!("{value} {u}"),
            None => format!("{value}"),
        },
    }
}

fn format_duration(d: TimeSpan) -> String {
    let s = d.seconds;
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {sec}s")
    } else {
        format!("{sec}s")
    }
}

// Silence the dead-code warning on EntryId while nothing inspects it.
#[allow(dead_code)]
fn _touch_id(e: &Entry) -> EntryId {
    e.id
}
