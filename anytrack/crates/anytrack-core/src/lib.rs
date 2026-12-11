//! AnyTrack domain: entries, categories, a store trait and an in-memory
//! implementation. Pure Rust; the UI crate depends on this one.

pub mod category;
pub mod entry;
pub mod io;
pub mod store;
pub mod summary;

pub use category::{Category, CategoryId};
pub use entry::{Entry, EntryId, EntryKind, Money, TimeSpan};
pub use io::{IoError, Snapshot, export_csv, export_json, import_csv, import_json};
pub use store::{CategoryTotals, InMemoryStore, Store, StoreError, summarize};
pub use summary::{PeriodBucket, bucket_label, summarize_by_period};
