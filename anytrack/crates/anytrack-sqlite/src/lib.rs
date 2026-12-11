//! SQLite-backed [`Store`] for AnyTrack.
//!
//! This crate targets native builds only — `rusqlite` does not compile
//! for `wasm32-unknown-unknown`. The `nsh run` web app continues to
//! persist its state through NSH's `Storage` API (backed by the
//! browser's localStorage); this crate is here so a desktop host or an
//! integration test can swap out the storage layer without touching the
//! domain or the UI, which is the point of the [`Store`] trait.
//!
//! Schema (created on `open`):
//!
//! ```sql
//! CREATE TABLE IF NOT EXISTS categories (
//!     id    TEXT PRIMARY KEY,
//!     name  TEXT NOT NULL,
//!     color TEXT NOT NULL
//! );
//! CREATE TABLE IF NOT EXISTS entries (
//!     id          TEXT PRIMARY KEY,
//!     category_id TEXT NOT NULL REFERENCES categories(id) ON DELETE RESTRICT,
//!     kind_json   TEXT NOT NULL,
//!     note        TEXT NOT NULL,
//!     at          TEXT NOT NULL
//! );
//! CREATE INDEX IF NOT EXISTS idx_entries_at ON entries(at);
//! CREATE INDEX IF NOT EXISTS idx_entries_category ON entries(category_id);
//! ```
//!
//! `EntryKind` is stored as a JSON blob so new kinds can be added to the
//! domain without migrating the schema. The two indexes back the sort
//! and filter the trait does (`entries()` newest-first, `entries_in()`
//! by category).

use std::path::Path;
use std::str::FromStr;
use std::sync::Mutex;

use anytrack_core::{
    Category, CategoryId, Entry, EntryId, EntryKind, Store, StoreError,
};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

/// Converts rusqlite errors to the trait's error type without each
/// method growing a `.map_err(...)` boilerplate call.
fn be<E: std::fmt::Display>(e: E) -> StoreError {
    StoreError::Backend(e.to_string())
}

pub struct SqliteStore {
    conn: Mutex<Connection>,
}

impl SqliteStore {
    /// Opens an in-memory database. The schema is created on open; data
    /// vanishes when the store is dropped.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory().map_err(be)?;
        Self::new(conn)
    }

    /// Opens (or creates) a SQLite database file at `path`. The schema
    /// is created on open; opening the same path again attaches to the
    /// existing data.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let conn = Connection::open(path).map_err(be)?;
        Self::new(conn)
    }

    fn new(conn: Connection) -> Result<Self, StoreError> {
        // Foreign keys are off by default in SQLite; turn them on so the
        // `REFERENCES categories(id)` constraint actually fires and an
        // orphan entry row is refused before it hits disk.
        conn.execute_batch(
            r#"
            PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS categories (
                id    TEXT PRIMARY KEY,
                name  TEXT NOT NULL,
                color TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS entries (
                id          TEXT PRIMARY KEY,
                category_id TEXT NOT NULL REFERENCES categories(id) ON DELETE RESTRICT,
                kind_json   TEXT NOT NULL,
                note        TEXT NOT NULL,
                at          TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_entries_at ON entries(at);
            CREATE INDEX IF NOT EXISTS idx_entries_category ON entries(category_id);
            "#,
        )
        .map_err(be)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, StoreError> {
        self.conn.lock().map_err(|_| StoreError::Poisoned)
    }
}

impl Store for SqliteStore {
    fn add_category(&self, category: Category) -> Result<(), StoreError> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO categories (id, name, color) VALUES (?1, ?2, ?3)",
            params![category.id.0.to_string(), category.name, category.color],
        )
        .map_err(be)?;
        Ok(())
    }

    fn categories(&self) -> Result<Vec<Category>, StoreError> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, name, color FROM categories ORDER BY name")
            .map_err(be)?;
        let rows = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let name: String = row.get(1)?;
                let color: String = row.get(2)?;
                Ok((id, name, color))
            })
            .map_err(be)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, color) = row.map_err(be)?;
            out.push(Category {
                id: CategoryId(Uuid::from_str(&id).map_err(be)?),
                name,
                color,
            });
        }
        Ok(out)
    }

    fn add_entry(&self, entry: Entry) -> Result<(), StoreError> {
        let conn = self.conn()?;
        // Check category exists first so we can return the trait's own
        // `CategoryNotFound(id)` rather than a generic FK-violation
        // Backend error — matches `InMemoryStore`'s contract.
        let found: Option<String> = conn
            .query_row(
                "SELECT id FROM categories WHERE id = ?1",
                params![entry.category_id.0.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(be)?;
        if found.is_none() {
            return Err(StoreError::CategoryNotFound(entry.category_id));
        }
        let kind_json = serde_json::to_string(&entry.kind).map_err(be)?;
        conn.execute(
            "INSERT OR REPLACE INTO entries
               (id, category_id, kind_json, note, at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                entry.id.0.to_string(),
                entry.category_id.0.to_string(),
                kind_json,
                entry.note,
                entry.at.to_rfc3339(),
            ],
        )
        .map_err(be)?;
        Ok(())
    }

    fn remove_entry(&self, id: EntryId) -> Result<(), StoreError> {
        let conn = self.conn()?;
        let n = conn
            .execute(
                "DELETE FROM entries WHERE id = ?1",
                params![id.0.to_string()],
            )
            .map_err(be)?;
        if n == 0 {
            return Err(StoreError::EntryNotFound(id));
        }
        Ok(())
    }

    fn entries(&self) -> Result<Vec<Entry>, StoreError> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, category_id, kind_json, note, at FROM entries ORDER BY at DESC")
            .map_err(be)?;
        row_entries(&mut stmt, params![])
    }

    fn entries_in(&self, category_id: CategoryId) -> Result<Vec<Entry>, StoreError> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, category_id, kind_json, note, at
                   FROM entries
                  WHERE category_id = ?1
                  ORDER BY at DESC",
            )
            .map_err(be)?;
        row_entries(&mut stmt, params![category_id.0.to_string()])
    }
}

/// Runs `stmt` with `params` and maps every returned row to an [`Entry`].
/// Extracted so `entries` and `entries_in` share the row decoding.
fn row_entries(
    stmt: &mut rusqlite::Statement<'_>,
    params: impl rusqlite::Params,
) -> Result<Vec<Entry>, StoreError> {
    let rows = stmt
        .query_map(params, |row| {
            let id: String = row.get(0)?;
            let category_id: String = row.get(1)?;
            let kind_json: String = row.get(2)?;
            let note: String = row.get(3)?;
            let at: String = row.get(4)?;
            Ok((id, category_id, kind_json, note, at))
        })
        .map_err(be)?;
    let mut out = Vec::new();
    for row in rows {
        let (id, category_id, kind_json, note, at) = row.map_err(be)?;
        let kind: EntryKind = serde_json::from_str(&kind_json).map_err(be)?;
        out.push(Entry {
            id: EntryId(Uuid::from_str(&id).map_err(be)?),
            category_id: CategoryId(Uuid::from_str(&category_id).map_err(be)?),
            kind,
            note,
            at: DateTime::parse_from_rfc3339(&at)
                .map_err(be)?
                .with_timezone(&Utc),
        });
    }
    Ok(out)
}
