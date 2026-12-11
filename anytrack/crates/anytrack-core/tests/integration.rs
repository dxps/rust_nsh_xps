use anytrack_core::io::{export_csv, export_json, import_csv, import_json, IoError, Snapshot};
use anytrack_core::store::{summarize, CategoryTotals};
use anytrack_core::summary::{bucket_label, summarize_by_period, PeriodBucket};
use anytrack_core::{
    Category, Entry, EntryId, EntryKind, InMemoryStore, Money, Store, StoreError, TimeSpan,
};
use chrono::{TimeZone, Utc};
use rust_decimal_macros::dec;

fn setup() -> (InMemoryStore, Category, Category) {
    let store = InMemoryStore::new();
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
            EntryKind::Time { duration: TimeSpan::from_minutes(45) },
            "wrote tests",
        ))
        .unwrap();
    store
        .add_entry(Entry::new(
            work.id,
            EntryKind::Money { value: Money::new(dec!(-12.50), "EUR") },
            "domain book",
        ))
        .unwrap();

    let entries = store.entries().unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries[0].at >= entries[1].at);
}

#[test]
fn rejects_entry_for_unknown_category() {
    let store = InMemoryStore::new();
    let orphan_cat = Category::new("ghost", "#000");

    let err = store
        .add_entry(Entry::new(
            orphan_cat.id,
            EntryKind::Count { value: 1, unit: None },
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
            EntryKind::Time { duration: TimeSpan::from_hours(1) },
            "",
        ))
        .unwrap();
    store
        .add_entry(Entry::new(
            coffee.id,
            EntryKind::Count { value: 3, unit: Some("cup".into()) },
            "",
        ))
        .unwrap();

    assert_eq!(store.entries_in(work.id).unwrap().len(), 1);
    assert_eq!(store.entries_in(coffee.id).unwrap().len(), 1);
}

#[test]
fn summarize_rolls_up_by_kind_and_currency() {
    let (store, work, _) = setup();
    store
        .add_entry(Entry::new(
            work.id,
            EntryKind::Time { duration: TimeSpan::from_hours(2) },
            "",
        ))
        .unwrap();
    store
        .add_entry(Entry::new(
            work.id,
            EntryKind::Time { duration: TimeSpan::from_minutes(30) },
            "",
        ))
        .unwrap();
    store
        .add_entry(Entry::new(
            work.id,
            EntryKind::Money { value: Money::new(dec!(100), "EUR") },
            "",
        ))
        .unwrap();
    store
        .add_entry(Entry::new(
            work.id,
            EntryKind::Money { value: Money::new(dec!(-20), "EUR") },
            "",
        ))
        .unwrap();
    store
        .add_entry(Entry::new(
            work.id,
            EntryKind::Money { value: Money::new(dec!(50), "USD") },
            "",
        ))
        .unwrap();

    let totals = summarize(store.entries().unwrap());
    let CategoryTotals { time, money, count } = totals.get(&work.id).cloned().unwrap();
    assert_eq!(time, TimeSpan::from_minutes(150));
    assert!(money.contains(&("EUR".to_string(), dec!(80))));
    assert!(money.contains(&("USD".to_string(), dec!(50))));
    assert_eq!(count, 0);
}

#[test]
fn bucket_label_formats_day_week_month() {
    let t = Utc.with_ymd_and_hms(2026, 1, 1, 10, 30, 0).unwrap();
    assert_eq!(bucket_label(t, PeriodBucket::Day), "2026-01-01");
    // 2026-01-01 is a Thursday, so it belongs to ISO week 2026-W01.
    assert_eq!(bucket_label(t, PeriodBucket::Week), "2026-W01");
    assert_eq!(bucket_label(t, PeriodBucket::Month), "2026-01");
}

#[test]
fn bucket_label_week_year_crosses_calendar_year() {
    // 2026-12-31 is a Thursday, still in ISO week 2026-W53.
    let dec31 = Utc.with_ymd_and_hms(2026, 12, 31, 12, 0, 0).unwrap();
    assert_eq!(bucket_label(dec31, PeriodBucket::Week), "2026-W53");
    // 2027-01-01 is a Friday; still 2026-W53.
    let jan1 = Utc.with_ymd_and_hms(2027, 1, 1, 12, 0, 0).unwrap();
    assert_eq!(bucket_label(jan1, PeriodBucket::Week), "2026-W53");
}

#[test]
fn summarize_by_period_groups_and_sorts_newest_first() {
    let work = Category::new("Work", "#3b82f6");
    let mk = |y, m, d, kind| Entry {
        id: EntryId::new(),
        category_id: work.id,
        kind,
        note: String::new(),
        at: Utc.with_ymd_and_hms(y, m, d, 9, 0, 0).unwrap(),
    };

    let entries = vec![
        mk(2026, 1, 10, EntryKind::Time { duration: TimeSpan::from_hours(2) }),
        mk(2026, 1, 10, EntryKind::Money { value: Money::new(dec!(10), "EUR") }),
        mk(2026, 1, 11, EntryKind::Money { value: Money::new(dec!(5), "USD") }),
        mk(2026, 2, 1, EntryKind::Count { value: 3, unit: None }),
    ];

    let by_day = summarize_by_period(entries.clone(), PeriodBucket::Day);
    // 3 distinct days, newest first.
    assert_eq!(
        by_day.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(),
        vec!["2026-02-01", "2026-01-11", "2026-01-10"],
    );
    let jan10 = &by_day.iter().find(|(k, _)| k == "2026-01-10").unwrap().1;
    let jan10_work = jan10.get(&work.id).cloned().unwrap();
    assert_eq!(jan10_work.time, TimeSpan::from_hours(2));
    assert_eq!(jan10_work.money, vec![("EUR".to_string(), dec!(10))]);

    let by_month = summarize_by_period(entries, PeriodBucket::Month);
    assert_eq!(
        by_month.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(),
        vec!["2026-02", "2026-01"],
    );
    let jan_work = by_month
        .iter()
        .find(|(k, _)| k == "2026-01")
        .unwrap()
        .1
        .get(&work.id)
        .cloned()
        .unwrap();
    // Two currencies in the same month, sorted (EUR before USD).
    assert_eq!(
        jan_work.money,
        vec![("EUR".to_string(), dec!(10)), ("USD".to_string(), dec!(5))],
    );
}

#[test]
fn json_snapshot_round_trips() {
    let work = Category::new("Work", "#3b82f6");
    let coffee = Category::new("Coffee", "#a855f7");
    let entries = vec![
        Entry {
            id: EntryId::new(),
            category_id: work.id,
            kind: EntryKind::Time {
                duration: TimeSpan::from_minutes(45),
            },
            note: "wrote tests".into(),
            at: Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
        },
        Entry {
            id: EntryId::new(),
            category_id: coffee.id,
            kind: EntryKind::Count {
                value: 3,
                unit: Some("cup".into()),
            },
            note: String::new(),
            at: Utc.with_ymd_and_hms(2026, 12, 11, 9, 5, 0).unwrap(),
        },
    ];
    let snap = Snapshot::new(vec![work, coffee], entries);
    let text = export_json(&snap);
    let round = import_json(&text).unwrap();
    assert_eq!(round, snap);
}

#[test]
fn json_import_rejects_future_versions() {
    let text = r#"{"version":9999,"categories":[],"entries":[]}"#;
    let err = import_json(text).unwrap_err();
    assert!(matches!(err, IoError::UnsupportedVersion(9999)));
}

#[test]
fn csv_export_and_import_denormalizes_categories_by_name() {
    let work = Category::new("Work", "#3b82f6");
    let coffee = Category::new("Coffee", "#a855f7");
    let entries = vec![
        Entry {
            id: EntryId::new(),
            category_id: work.id,
            kind: EntryKind::Time {
                duration: TimeSpan::from_seconds(1500),
            },
            note: "note, with comma".into(),
            at: Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
        },
        Entry {
            id: EntryId::new(),
            category_id: work.id,
            kind: EntryKind::Money {
                value: Money::new(dec!(12.50), "EUR"),
            },
            note: "domain book".into(),
            at: Utc.with_ymd_and_hms(2026, 12, 11, 9, 5, 0).unwrap(),
        },
        Entry {
            id: EntryId::new(),
            category_id: coffee.id,
            kind: EntryKind::Count {
                value: 3,
                unit: Some("cup".into()),
            },
            note: String::new(),
            at: Utc.with_ymd_and_hms(2026, 12, 11, 10, 0, 0).unwrap(),
        },
    ];
    let csv = export_csv(&[work.clone(), coffee.clone()], &entries);
    assert!(csv.starts_with("at,category,kind,amount,currency,unit,note\n"));
    assert!(csv.contains("\"note, with comma\""));
    assert!(csv.contains("Work,time,1500,,,"));
    assert!(csv.contains("Coffee,count,3,,cup,"));

    let (cats, imported) = import_csv(&csv).unwrap();
    // Two distinct names, in the order they first appeared.
    assert_eq!(cats.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["Work", "Coffee"]);
    assert_eq!(imported.len(), 3);
    let work_import = &cats.iter().find(|c| c.name == "Work").unwrap().id;
    let work_rows: Vec<&Entry> = imported.iter().filter(|e| &e.category_id == work_import).collect();
    assert_eq!(work_rows.len(), 2);
    let time_row = work_rows
        .iter()
        .find(|e| matches!(e.kind, EntryKind::Time { .. }))
        .unwrap();
    assert_eq!(time_row.note, "note, with comma");
    let EntryKind::Time { duration } = &time_row.kind else {
        unreachable!();
    };
    assert_eq!(*duration, TimeSpan::from_seconds(1500));
}

#[test]
fn csv_import_rejects_unknown_kind() {
    let bad = "at,category,kind,amount,currency,unit,note\n\
               2026-12-11T09:00:00Z,Work,fishing,1,,,\n";
    let err = import_csv(bad).unwrap_err();
    assert!(matches!(err, IoError::Csv(_)));
}

#[test]
fn csv_import_rejects_wrong_header() {
    let bad = "at,category,kind\n2026-12-11T09:00:00Z,Work,time\n";
    let err = import_csv(bad).unwrap_err();
    assert!(matches!(err, IoError::Csv(_)));
}

#[test]
fn remove_entry_reports_missing_ids() {
    let (store, work, _) = setup();
    let entry = Entry::new(
        work.id,
        EntryKind::Count { value: 1, unit: None },
        "",
    );
    let id = entry.id;
    store.add_entry(entry).unwrap();
    store.remove_entry(id).unwrap();
    let err = store.remove_entry(id).unwrap_err();
    assert!(matches!(err, StoreError::EntryNotFound(_)));
}
