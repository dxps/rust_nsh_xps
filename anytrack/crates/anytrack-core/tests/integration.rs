use anytrack_core::store::{summarize, CategoryTotals};
use anytrack_core::{
    Category, Entry, EntryKind, InMemoryStore, Money, Store, StoreError, TimeSpan,
};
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
