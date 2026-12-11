use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use rust_decimal::Decimal;
use thiserror::Error;

use crate::category::{Category, CategoryId};
use crate::entry::{Entry, EntryId, EntryKind, TimeSpan};

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("category {0:?} not found")]
    CategoryNotFound(CategoryId),

    #[error("entry {0:?} not found")]
    EntryNotFound(EntryId),

    #[error("store lock poisoned")]
    Poisoned,

    /// Carrier for backend-specific errors (SQLite row failures, I/O,
    /// schema mismatches, …) so a [`Store`] implementation can surface
    /// them without each backend widening the enum.
    #[error("store backend error: {0}")]
    Backend(String),
}

impl<T> From<PoisonError<T>> for StoreError {
    fn from(_: PoisonError<T>) -> Self {
        StoreError::Poisoned
    }
}

/// The persistence seam. The in-memory implementation ships here; a SQLite
/// one can replace it without touching the UI.
pub trait Store: Send + Sync {
    fn add_category(&self, category: Category) -> Result<(), StoreError>;
    fn categories(&self) -> Result<Vec<Category>, StoreError>;

    fn add_entry(&self, entry: Entry) -> Result<(), StoreError>;
    fn remove_entry(&self, id: EntryId) -> Result<(), StoreError>;
    fn entries(&self) -> Result<Vec<Entry>, StoreError>;
    fn entries_in(&self, category_id: CategoryId) -> Result<Vec<Entry>, StoreError>;
}

#[derive(Default)]
pub struct InMemoryStore {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    categories: HashMap<CategoryId, Category>,
    entries: HashMap<EntryId, Entry>,
}

impl InMemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Store for InMemoryStore {
    fn add_category(&self, category: Category) -> Result<(), StoreError> {
        let mut inner = self.inner.lock()?;
        inner.categories.insert(category.id, category);
        Ok(())
    }

    fn categories(&self) -> Result<Vec<Category>, StoreError> {
        let inner = self.inner.lock()?;
        let mut out: Vec<Category> = inner.categories.values().cloned().collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn add_entry(&self, entry: Entry) -> Result<(), StoreError> {
        let mut inner = self.inner.lock()?;
        if !inner.categories.contains_key(&entry.category_id) {
            return Err(StoreError::CategoryNotFound(entry.category_id));
        }
        inner.entries.insert(entry.id, entry);
        Ok(())
    }

    fn remove_entry(&self, id: EntryId) -> Result<(), StoreError> {
        let mut inner = self.inner.lock()?;
        inner
            .entries
            .remove(&id)
            .ok_or(StoreError::EntryNotFound(id))
            .map(|_| ())
    }

    fn entries(&self) -> Result<Vec<Entry>, StoreError> {
        let inner = self.inner.lock()?;
        let mut out: Vec<Entry> = inner.entries.values().cloned().collect();
        out.sort_by(|a, b| b.at.cmp(&a.at));
        Ok(out)
    }

    fn entries_in(&self, category_id: CategoryId) -> Result<Vec<Entry>, StoreError> {
        let inner = self.inner.lock()?;
        let mut out: Vec<Entry> = inner
            .entries
            .values()
            .filter(|e| e.category_id == category_id)
            .cloned()
            .collect();
        out.sort_by(|a, b| b.at.cmp(&a.at));
        Ok(out)
    }
}

/// Totals rolled up per category and kind. Returned by `summarize`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CategoryTotals {
    pub time: TimeSpan,
    pub money: Vec<(String, Decimal)>,
    pub count: u64,
}

pub fn summarize<I: IntoIterator<Item = Entry>>(entries: I) -> HashMap<CategoryId, CategoryTotals> {
    let mut out: HashMap<CategoryId, CategoryTotals> = HashMap::new();
    for entry in entries {
        let totals = out.entry(entry.category_id).or_default();
        match entry.kind {
            EntryKind::Time { duration } => {
                totals.time = totals.time.saturating_add(duration);
            }
            EntryKind::Money { value } => {
                if let Some(bucket) = totals.money.iter_mut().find(|(c, _)| c == &value.currency) {
                    bucket.1 += value.amount;
                } else {
                    totals.money.push((value.currency, value.amount));
                }
            }
            EntryKind::Count { value, .. } => {
                totals.count = totals.count.saturating_add(value);
            }
        }
    }
    out
}
