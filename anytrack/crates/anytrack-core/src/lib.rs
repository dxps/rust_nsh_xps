//! AnyTrack domain: entries, categories, a store trait and an in-memory
//! implementation. Pure Rust; the UI crate depends on this one.

pub mod category;
pub mod entry;
pub mod store;

pub use category::{Category, CategoryId};
pub use entry::{Entry, EntryId, EntryKind, Money, TimeSpan};
pub use store::{CategoryTotals, InMemoryStore, Store, StoreError, summarize};
