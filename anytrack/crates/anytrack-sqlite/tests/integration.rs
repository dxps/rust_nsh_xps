//! Mirrors `anytrack-core/tests/integration.rs` against `SqliteStore` so
//! swapping the implementation behind the `Store` trait is proven, not
//! just asserted.

use anytrack_core::{
    Category, Entry, EntryKind, Money, Store, StoreError, TimeSpan,
};
use anytrack_sqlite::SqliteStore;
use chrono::Utc;
use rust_decimal_macros::dec;

fn setup() -> (SqliteStore, Category, Category) {
    let store = SqliteStore::open_in_memory().unwrap();
    let work = Category::new("Work", "#3b82f6");
    let coffee = Category::new("Coffee", "#a855f7");
    store.add_category(work.clone()).unwrap();
    store.add_category(coffee.clone()).unwrap();
    (store, work, coffee)
}

#[test]
fn adds_entries_and_lists_them_newest_first() {
    let (store, work, _) = setup();
    store
        .add_entry(Entry::new(
            work.id,
            EntryKind::Time {
                duration: TimeSpan::from_minutes(45),
            },
            "wrote tests",
        ))
        .unwrap();
    // chrono's second resolution is coarse; the second insert happens
    // through the SQL round-trip so the `at` values usually differ, but
    // we guard against the rare tie explicitly.
    std::thread::sleep(std::time::Duration::from_millis(2));
    store
        .add_entry(Entry::new(
            work.id,
            EntryKind::Money {
                value: Money::new(dec!(-12.50), "EUR"),
            },
            "domain book",
        ))
        .unwrap();
    let entries = store.entries().unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries[0].at >= entries[1].at);
}

#[test]
fn rejects_entry_for_unknown_category() {
    let store = SqliteStore::open_in_memory().unwrap();
    let orphan = Category::new("ghost", "#000");
    let err = store
        .add_entry(Entry::new(
            orphan.id,
            EntryKind::Count {
                value: 1,
                unit: None,
            },
            "won't land",
        ))
        .unwrap_err();
    assert!(matches!(err, StoreError::CategoryNotFound(_)));
}

#[test]
fn entries_in_filters_by_category() {
    let (store, work, coffee) = setup();
    store
        .add_entry(Entry::new(
            work.id,
            EntryKind::Time {
                duration: TimeSpan::from_hours(1),
            },
            "",
        ))
        .unwrap();
    store
        .add_entry(Entry::new(
            coffee.id,
            EntryKind::Count {
                value: 3,
                unit: Some("cup".into()),
            },
            "",
        ))
        .unwrap();
    assert_eq!(store.entries_in(work.id).unwrap().len(), 1);
    assert_eq!(store.entries_in(coffee.id).unwrap().len(), 1);
}

#[test]
fn remove_entry_reports_missing_ids() {
    let (store, work, _) = setup();
    let entry = Entry::new(
        work.id,
        EntryKind::Count {
            value: 1,
            unit: None,
        },
        "",
    );
    let id = entry.id;
    store.add_entry(entry).unwrap();
    store.remove_entry(id).unwrap();
    let err = store.remove_entry(id).unwrap_err();
    assert!(matches!(err, StoreError::EntryNotFound(_)));
}

#[test]
fn round_trips_every_kind_including_decimals_and_units() {
    let (store, work, coffee) = setup();
    let time_entry = Entry::new(
        work.id,
        EntryKind::Time {
            duration: TimeSpan::from_seconds(3723),
        },
        "with — em dash, commas, and \"quotes\"",
    );
    let money_entry = Entry::new(
        work.id,
        EntryKind::Money {
            value: Money::new(dec!(1234.5678), "USD"),
        },
        "",
    );
    let count_entry = Entry::new(
        coffee.id,
        EntryKind::Count {
            value: 7,
            unit: Some("espresso".into()),
        },
        "",
    );
    for e in [&time_entry, &money_entry, &count_entry] {
        store.add_entry(e.clone()).unwrap();
    }
    let got = store.entries().unwrap();
    assert_eq!(got.len(), 3);
    for original in [&time_entry, &money_entry, &count_entry] {
        let matching = got.iter().find(|e| e.id == original.id).unwrap();
        assert_eq!(matching.kind, original.kind);
        assert_eq!(matching.note, original.note);
        // RFC 3339 round-trip is lossless at microsecond resolution; the
        // comparison is exact by construction.
        assert_eq!(matching.at.timestamp_micros(), original.at.timestamp_micros());
    }
}

#[test]
fn file_backed_store_survives_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("anytrack.db");
    let work = Category::new("Work", "#3b82f6");
    let entry_id;
    {
        let store = SqliteStore::open(&path).unwrap();
        store.add_category(work.clone()).unwrap();
        let entry = Entry::new(
            work.id,
            EntryKind::Time {
                duration: TimeSpan::from_minutes(30),
            },
            "persisted",
        );
        entry_id = entry.id;
        store.add_entry(entry).unwrap();
    }
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(store.categories().unwrap().len(), 1);
    let got = store.entries().unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].id, entry_id);
    let _ = Utc::now(); // keep chrono::Utc referenced, avoids a warn when
                       // features change which items are used.
}
