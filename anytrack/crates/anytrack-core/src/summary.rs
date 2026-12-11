//! Period-bucketed summaries: roll a set of entries up per calendar
//! day / ISO week / calendar month, then per category inside each bucket.
//!
//! This sits alongside [`crate::store::summarize`], which does a single
//! flat roll-up over whatever entries it's handed. Use that one when you
//! want one set of totals; use [`summarize_by_period`] when you want a
//! timeline (newest bucket first).

use std::collections::HashMap;

use chrono::{DateTime, Datelike, Utc};

use crate::category::CategoryId;
use crate::entry::{Entry, EntryKind};
use crate::store::CategoryTotals;

/// How to group entries along the time axis in a period summary.
///
/// All buckets are computed in UTC: a user in a non-UTC timezone may see
/// an entry land in the previous or next bucket near the day boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PeriodBucket {
    /// One bucket per UTC calendar day (`YYYY-MM-DD`).
    Day,
    /// One bucket per ISO 8601 week (`YYYY-Www`, Monday-starting).
    ///
    /// The ISO *week-year* is the one containing the week's Thursday, so
    /// late-December entries can land in the next year's `W01` and early
    /// January entries in the previous year's `W52` / `W53`.
    Week,
    /// One bucket per UTC calendar month (`YYYY-MM`).
    Month,
}

/// Returns the chronologically-sortable label of the bucket that `at`
/// falls into. Lexicographic ordering of these strings matches
/// chronological ordering, so callers can sort by the raw label.
pub fn bucket_label(at: DateTime<Utc>, bucket: PeriodBucket) -> String {
    match bucket {
        PeriodBucket::Day => format!("{:04}-{:02}-{:02}", at.year(), at.month(), at.day()),
        PeriodBucket::Week => {
            let iso = at.iso_week();
            format!("{:04}-W{:02}", iso.year(), iso.week())
        }
        PeriodBucket::Month => format!("{:04}-{:02}", at.year(), at.month()),
    }
}

/// Roll `entries` up into per-bucket, per-category totals. The outer
/// `Vec` is newest-bucket-first; within each [`CategoryTotals::money`]
/// the currencies are sorted so UI output is stable across renders.
pub fn summarize_by_period<I: IntoIterator<Item = Entry>>(
    entries: I,
    bucket: PeriodBucket,
) -> Vec<(String, HashMap<CategoryId, CategoryTotals>)> {
    let mut map: HashMap<String, HashMap<CategoryId, CategoryTotals>> = HashMap::new();
    for entry in entries {
        let key = bucket_label(entry.at, bucket);
        let per_cat = map.entry(key).or_default();
        let totals = per_cat.entry(entry.category_id).or_default();
        accumulate(totals, entry.kind);
    }
    for per_cat in map.values_mut() {
        for totals in per_cat.values_mut() {
            totals.money.sort_by(|a, b| a.0.cmp(&b.0));
        }
    }
    let mut out: Vec<_> = map.into_iter().collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

fn accumulate(totals: &mut CategoryTotals, kind: EntryKind) {
    match kind {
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
