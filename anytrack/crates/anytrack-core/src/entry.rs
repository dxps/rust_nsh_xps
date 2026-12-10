use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::category::CategoryId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntryId(pub Uuid);

impl EntryId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for EntryId {
    fn default() -> Self {
        Self::new()
    }
}

/// A span of time in whole seconds. Kept as its own type so the domain isn't
/// tied to `chrono::Duration` (which is signed and allocating).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TimeSpan {
    pub seconds: u64,
}

impl TimeSpan {
    pub const ZERO: Self = Self { seconds: 0 };

    pub const fn from_seconds(seconds: u64) -> Self {
        Self { seconds }
    }

    pub const fn from_minutes(minutes: u64) -> Self {
        Self { seconds: minutes * 60 }
    }

    pub const fn from_hours(hours: u64) -> Self {
        Self { seconds: hours * 3600 }
    }

    pub fn saturating_add(self, other: TimeSpan) -> TimeSpan {
        TimeSpan { seconds: self.seconds.saturating_add(other.seconds) }
    }
}

/// A money amount in a given currency. The currency is a free-form ISO 4217
/// style string ("EUR", "USD", "RON") — validation is a UI concern.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    pub amount: Decimal,
    pub currency: String,
}

impl Money {
    pub fn new(amount: Decimal, currency: impl Into<String>) -> Self {
        Self { amount, currency: currency.into() }
    }
}

/// What a single entry measures. New kinds can be added without touching the
/// store or UI shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EntryKind {
    /// Time spent on something.
    Time { duration: TimeSpan },
    /// Money in or out. Positive amounts are incoming, negative outgoing.
    Money { value: Money },
    /// A plain counter (coffees drunk, pushups done, pages read).
    Count { value: u64, unit: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: EntryId,
    pub category_id: CategoryId,
    pub kind: EntryKind,
    pub note: String,
    pub at: DateTime<Utc>,
}

impl Entry {
    pub fn new(category_id: CategoryId, kind: EntryKind, note: impl Into<String>) -> Self {
        Self {
            id: EntryId::new(),
            category_id,
            kind,
            note: note.into(),
            at: Utc::now(),
        }
    }
}
