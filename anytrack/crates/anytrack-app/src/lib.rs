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

use anytrack_core::{
    Category, CategoryId, CategoryTotals, Entry, EntryId, EntryKind, Money, PeriodBucket,
    Snapshot, TimeSpan, export_csv, export_json, import_csv, import_json, summarize,
    summarize_by_period,
};
use nsh_base::{button, theme};
use nsh_core::{
    element::desktop::window as app_window, element::input, file_dialog::FileFilter,
    picker::{FilePickRequest, PickedStatus}, prelude::*, storage::Storage,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

mod io;
#[cfg(target_arch = "wasm32")]
mod net;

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

/// Namespace UUID used to derive deterministic ids for the seeded
/// categories. Picking a fixed namespace means "Work" always resolves
/// to the same `CategoryId` on every device, so the frontend's first
/// boot and the backend's first bootstrap don't fight over a brand-new
/// random id on each reload.
const SEED_NAMESPACE: uuid::Uuid =
    uuid::Uuid::from_bytes([0xa2, 0x7f, 0xa4, 0xbc, 0x3b, 0x6d, 0x4f, 0x1c, 0x9a, 0x44, 0x1d, 0x7e, 0xf0, 0x11, 0x2a, 0x33]);

impl AppState {
    fn seeded() -> Self {
        let categories = [
            ("Work", "#3b82f6"),
            ("Personal", "#10b981"),
            ("Coffee", "#a855f7"),
            ("Groceries", "#f59e0b"),
        ]
        .into_iter()
        .map(|(name, color)| Category {
            id: CategoryId(uuid::Uuid::new_v5(&SEED_NAMESPACE, name.as_bytes())),
            name: name.to_string(),
            color: color.to_string(),
        })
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

/// Whether we've seen a live backend during this session. Flipped on
/// after a successful `GET /api/state` (data or empty); once true,
/// [`persist`] also fires a best-effort `PUT`. Lives in `global::<_>()`
/// so helpers can read it without plumbing a signal through every call.
#[derive(Clone, Copy, Default)]
struct BackendAvailable(bool);

fn backend_available() -> Signal<BackendAvailable> {
    global::<BackendAvailable>()
}

/// Serializes the current state and writes it to `Storage`; silently
/// ignored on quota failures (we can't recover in-flight anyway). When
/// the backend has been seen alive this session, also fire a best-effort
/// `PUT /api/state` so SQLite stays in sync.
fn persist() {
    // One `state().with(...)` call: subscribes to state once and
    // captures both the localStorage blob and the Snapshot the backend
    // expects. Doing two separate reads would subscribe twice and add
    // a harmless but wasteful rerun on every change.
    let (json, _snapshot) = state().with(|s| {
        let json = serde_json::to_string(s).ok();
        let snap = anytrack_core::Snapshot::new(s.categories.clone(), s.entries.clone());
        (json, snap)
    });
    let Some(json) = json else { return };
    let _ = Storage::set_item(STORAGE_KEY, json);
    #[cfg(target_arch = "wasm32")]
    {
        // `get_untracked` on purpose: a change in `backend_available`
        // should not re-trigger persist (the state hasn't changed, and
        // we'd double-PUT on every boot).
        if backend_available().with_untracked(|b| b.0) {
            spawn(async move {
                if let Err(e) = net::put_state(_snapshot).await {
                    log::warn!("backend PUT failed: {e}");
                }
            });
        }
    }
}

/// Returns a Snapshot of the current AppState, ready for an API PUT or
/// JSON export. Only the wasm `boot_sync` path calls this today; keep
/// it `cfg`-gated to that target so the host build has no dead code.
#[cfg(target_arch = "wasm32")]
fn current_snapshot() -> anytrack_core::Snapshot {
    state()
        .with_untracked(|s| anytrack_core::Snapshot::new(s.categories.clone(), s.entries.clone()))
}

#[cfg(target_arch = "wasm32")]
fn boot_sync() {
    spawn(async move {
        match net::get_state().await {
            net::LoadOutcome::Loaded(snap) => {
                state().update(|s| {
                    s.categories = snap.categories;
                    s.entries = snap.entries;
                });
                backend_available().set(BackendAvailable(true));
                log::info!("backend loaded: synced local state");
            }
            net::LoadOutcome::EmptyBackend => {
                backend_available().set(BackendAvailable(true));
                // Push the seeded/localStorage state so the backend has
                // something to serve on the next boot.
                let snap = current_snapshot();
                if let Err(e) = net::put_state(snap).await {
                    log::warn!("initial bootstrap PUT failed: {e}");
                } else {
                    log::info!("backend was empty: bootstrapped from local state");
                }
            }
            net::LoadOutcome::Unavailable => {
                log::info!("backend unavailable: staying in local-only mode");
            }
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn boot_sync() {}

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

// ---- summary grouping ------------------------------------------------------

/// How to group entries in the summary card. `All` is the flat roll-up
/// over every entry; the rest delegate to [`anytrack_core::PeriodBucket`]
/// for a per-day / per-ISO-week / per-calendar-month timeline.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    All,
    Day,
    Week,
    Month,
}

/// Cap on buckets rendered in a timeline view, so a long history doesn't
/// paint the whole card. Newest buckets win.
const TIMELINE_LIMIT: usize = 12;

impl Group {
    fn label(self) -> &'static str {
        match self {
            Group::All => "All",
            Group::Day => "Day",
            Group::Week => "Week",
            Group::Month => "Month",
        }
    }

    fn as_bucket(self) -> Option<PeriodBucket> {
        match self {
            Group::All => None,
            Group::Day => Some(PeriodBucket::Day),
            Group::Week => Some(PeriodBucket::Week),
            Group::Month => Some(PeriodBucket::Month),
        }
    }
}

/// One rendered block of the summary: a header label (`None` for the
/// flat "All" view) and the per-category rollups to show under it.
type SummarySection = (Option<String>, Vec<(Category, CategoryTotals)>);

// ---- root component --------------------------------------------------------

#[component]
pub fn App() -> impl IntoElement {
    // Re-serialize and save on every AppState change. `state().with(...)`
    // subscribes to the signal, so this runs again each time the store
    // mutates (add_entry, future edit/remove). The first firing writes
    // the initial state — seeded on a fresh browser, or the restored
    // blob — which is harmless and idempotent.
    effect(|| persist());

    // Kick off a one-shot backend sync. On success it may replace the
    // seeded/localStorage state with whatever the SQLite backend holds
    // (or bootstrap the backend from the local state when the backend
    // is empty). After the sync completes, `backend_available` flips to
    // true and `persist()` starts PUT-ing changes too. See net.rs for
    // how the URL and port are computed.
    boot_sync();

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
            .child(summary_card())
            .child(io_bar())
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

// ---- summary card ----------------------------------------------------------

fn summary_card() -> impl IntoElement {
    let group = signal(Group::All);
    view()
        .flex_col()
        .gap_3()
        .p_4()
        .bg(rgb(0xffffff))
        .rounded(px(8.0))
        .border_1()
        .border_color(rgb(0xe5e7eb))
        .child(text("Summary").text_lg())
        .child(group_tabs(group))
        .child(view().flex_col().gap_4().child(each(
            move || state().with(|s| build_sections(s, group.get())),
            // Prefix the key with the group so switching groups forces
            // every section to re-mount instead of trying to map "All" to
            // "2026-12-11" and so on.
            |(label, _): &SummarySection| {
                label.clone().unwrap_or_else(|| "__all__".to_string())
            },
            // `dynamic(...)` is the reactive-child escape hatch: `each`
            // reuses a row whose key is unchanged and hands us a signal
            // that follows its data; without `dynamic` we'd build the
            // view from an initial snapshot and never re-render when
            // rows under the same key change (e.g. adding an entry while
            // the `All` section's key stays "__all__").
            |section: ReadSignal<SummarySection>, _| {
                dynamic(move || {
                    let (label, rows) = section.get();
                    render_section(label, rows)
                })
            },
        )))
}

fn build_sections(state: &AppState, group: Group) -> Vec<SummarySection> {
    match group.as_bucket() {
        None => {
            let totals = summarize(state.entries.iter().cloned());
            let rows = per_category_rows(&state.categories, |cid| totals.get(cid).cloned());
            vec![(None, rows)]
        }
        Some(bucket) => summarize_by_period(state.entries.iter().cloned(), bucket)
            .into_iter()
            .take(TIMELINE_LIMIT)
            .map(|(label, per_cat)| {
                let rows = per_category_rows(&state.categories, |cid| per_cat.get(cid).cloned());
                (Some(label), rows)
            })
            .collect(),
    }
}

/// Filters out categories with nothing to show in the given bucket and
/// returns the rest in seeded order, so the UI stays stable as entries
/// come and go.
fn per_category_rows<F>(categories: &[Category], mut totals_for: F) -> Vec<(Category, CategoryTotals)>
where
    F: FnMut(&CategoryId) -> Option<CategoryTotals>,
{
    categories
        .iter()
        .filter_map(|c| totals_for(&c.id).map(|t| (c.clone(), t)))
        .collect()
}

fn render_section(label: Option<String>, rows: Vec<(Category, CategoryTotals)>) -> impl IntoElement {
    let mut block = view().flex_col().gap_2();
    if let Some(l) = label {
        block = block.child(text(l).text_color(rgb(0x6b7280)));
    }
    if rows.is_empty() {
        block = block.child(
            text("(no entries)")
                .text_color(rgb(0x9ca3af)),
        );
    } else {
        for (c, t) in rows {
            block = block.child(summary_row(&c, &t));
        }
    }
    block
}

fn group_tabs(group: Signal<Group>) -> impl IntoElement {
    let groups = [Group::All, Group::Day, Group::Week, Group::Month];
    let mut row = view().flex_row().gap_2();
    for g in groups {
        row = row.child(
            button()
                .selected(move || group.get() == g)
                .on_press(move || group.set(g))
                .px_3()
                .py_1()
                .rounded(px(6.0))
                .border_1()
                .border_color(rgb(0xd1d5db))
                .selected_style(|s| s.bg(rgb(0x111827)).border_color(rgb(0x111827)))
                .child(
                    text(g.label()).text_color(move || {
                        if group.get() == g {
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

fn summary_row(c: &Category, t: &CategoryTotals) -> impl IntoElement {
    let mut lines: Vec<String> = Vec::new();
    if t.time.seconds > 0 {
        lines.push(format!("Time: {}", format_duration(t.time)));
    }
    // One line per currency reads better than a comma-joined list once
    // more than one currency shows up. Sort for stable order; core sorts
    // too for the timeline, but `summarize` keeps insertion order.
    if !t.money.is_empty() {
        let mut moneys = t.money.clone();
        moneys.sort_by(|a, b| a.0.cmp(&b.0));
        for (cur, amt) in moneys {
            lines.push(format!("Money ({cur}): {amt}"));
        }
    }
    if t.count > 0 {
        lines.push(format!("Count: {}", t.count));
    }
    let mut row = view()
        .flex_col()
        .gap_1()
        .px_3()
        .py_2()
        .bg(rgb(0xf9fafb))
        .border_1()
        .border_color(rgb(0xe5e7eb))
        .rounded(px(6.0))
        .child(text(c.name.clone()));
    for line in lines {
        row = row.child(text(line).text_color(rgb(0x4b5563)));
    }
    row
}

// ---- import / export -------------------------------------------------------

/// Row of Export / Import buttons. Export writes the current state to a
/// downloaded file; import replaces (not merges) the current state with
/// the picked file's contents, so round-tripping through CSV loses
/// categories that have no entries.
fn io_bar() -> impl IntoElement {
    view()
        .flex_col()
        .gap_3()
        .p_4()
        .bg(rgb(0xffffff))
        .rounded(px(8.0))
        .border_1()
        .border_color(rgb(0xe5e7eb))
        .child(text("Import / export").text_lg())
        .child(
            text("Importing REPLACES your current data; export a backup first.")
                .text_color(rgb(0x6b7280)),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .flex_wrap()
                .child(io_button("Export JSON", on_export_json))
                .child(io_button("Export CSV", on_export_csv))
                .child(io_button("Import JSON", on_import_json))
                .child(io_button("Import CSV", on_import_csv)),
        )
}

fn io_button(label: &'static str, on_press: fn()) -> impl IntoElement {
    button()
        .on_press(move || on_press())
        .px_3()
        .py_2()
        .rounded(px(6.0))
        .border_1()
        .border_color(rgb(0xd1d5db))
        .child(text(label).text_color(rgb(0x111827)))
}

fn on_export_json() {
    let snap = state().with_untracked(|s| {
        Snapshot::new(s.categories.clone(), s.entries.clone())
    });
    let body = export_json(&snap);
    download("anytrack.json", "application/json", &body);
}

fn on_export_csv() {
    let body = state().with_untracked(|s| export_csv(&s.categories, &s.entries));
    download("anytrack.csv", "text/csv", &body);
}

fn on_import_json() {
    pick_and_apply(
        FileFilter::new("JSON", ["json"]),
        |text| {
            import_json(text)
                .map(|snap| (snap.categories, snap.entries))
                .map_err(|e| e.to_string())
        },
    );
}

fn on_import_csv() {
    pick_and_apply(
        FileFilter::new("CSV", ["csv"]),
        |text| import_csv(text).map_err(|e| e.to_string()),
    );
}

/// Shared pick-then-replace flow: pop the platform file picker, decode
/// the first picked file as UTF-8 text, hand it to `parse`, and on
/// success swap the whole `AppState` for the result. `parse` owns the
/// format-specific decoding so this helper doesn't know JSON from CSV.
fn pick_and_apply(
    filter: FileFilter,
    parse: fn(&str) -> Result<(Vec<Category>, Vec<Entry>), String>,
) {
    let request = FilePickRequest::new(false, 1).filter(filter);
    spawn(async move {
        let picked = pick_files(request).await;
        let Some(file) = picked.into_iter().next() else {
            return;
        };
        if file.status != PickedStatus::Read {
            log::error!("import: file too large to read");
            return;
        }
        let Ok(text) = std::str::from_utf8(file.data.bytes()) else {
            log::error!("import: file is not UTF-8");
            return;
        };
        match parse(text) {
            Ok((categories, entries)) => {
                state().update(|s| {
                    s.categories = categories;
                    s.entries = entries;
                });
            }
            Err(e) => log::error!("import failed: {e}"),
        }
    });
}

/// Wraps [`io::download_text`] so callers don't have to `#[cfg]` it.
/// Non-wasm builds just log — the dev server is wasm-only but
/// `cargo test` on the host target still has to compile this file.
fn download(filename: &str, mime: &str, body: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        io::download_text(filename, mime, body);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (filename, mime, body);
        log::warn!("download is a no-op off wasm32");
    }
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
