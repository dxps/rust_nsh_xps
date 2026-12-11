//! Import / export for AnyTrack state.
//!
//! Two formats:
//!
//! - **JSON** — the whole [`Snapshot`] (categories + entries) round-trips,
//!   so IDs and colors are preserved. Use this for a backup/restore.
//! - **CSV** — one row per entry, with the category name denormalized in
//!   (and ISO 8601 `at`, a `kind` of `time` / `money` / `count`, and
//!   `amount` / `currency` / `unit` / `note` columns). On import, each
//!   unique category name becomes a new [`Category`] with a palette
//!   color, since the CSV carries no IDs. Use this for interop with
//!   other tools.
//!
//! Both imports produce an in-memory result that the caller substitutes
//! for the current state; they do not merge. Callers that want merging
//! can diff IDs themselves.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use thiserror::Error;

use crate::category::Category;
use crate::entry::{Entry, EntryId, EntryKind, Money, TimeSpan};

/// Portable bundle of categories + entries. Shape of the JSON import /
/// export; stays stable across minor versions so old files keep loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub version: u32,
    pub categories: Vec<Category>,
    pub entries: Vec<Entry>,
}

impl Snapshot {
    pub const CURRENT_VERSION: u32 = 1;

    pub fn new(categories: Vec<Category>, entries: Vec<Entry>) -> Self {
        Self {
            version: Self::CURRENT_VERSION,
            categories,
            entries,
        }
    }
}

#[derive(Debug, Error)]
pub enum IoError {
    #[error("malformed JSON: {0}")]
    Json(String),
    #[error("unsupported snapshot version {0}")]
    UnsupportedVersion(u32),
    #[error("malformed CSV: {0}")]
    Csv(String),
}

// ---- JSON ------------------------------------------------------------------

/// Pretty-prints a [`Snapshot`] to JSON suitable for saving to a file.
pub fn export_json(snapshot: &Snapshot) -> String {
    // Infallible for our data shape; serde_json only fails on map keys
    // that aren't strings, custom Serialize impls that error out, etc.
    serde_json::to_string_pretty(snapshot)
        .unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}"))
}

/// Parses a [`Snapshot`] from JSON text.
pub fn import_json(text: &str) -> Result<Snapshot, IoError> {
    let snapshot: Snapshot =
        serde_json::from_str(text).map_err(|e| IoError::Json(e.to_string()))?;
    if snapshot.version > Snapshot::CURRENT_VERSION {
        return Err(IoError::UnsupportedVersion(snapshot.version));
    }
    Ok(snapshot)
}

// ---- CSV -------------------------------------------------------------------

/// Columns emitted (and expected on import), in order.
const CSV_HEADER: &str = "at,category,kind,amount,currency,unit,note";

/// Serializes `entries` to a CSV string with category names in place of
/// IDs. Categories that have no entries aren't referenced in the output;
/// round-tripping through CSV therefore loses "empty" categories.
pub fn export_csv(categories: &[Category], entries: &[Entry]) -> String {
    let mut out = String::new();
    out.push_str(CSV_HEADER);
    out.push('\n');
    for e in entries {
        let category_name = categories
            .iter()
            .find(|c| c.id == e.category_id)
            .map(|c| c.name.as_str())
            .unwrap_or("");
        let (kind, amount, currency, unit) = match &e.kind {
            EntryKind::Time { duration } => (
                "time",
                duration.seconds.to_string(),
                String::new(),
                String::new(),
            ),
            EntryKind::Money { value } => (
                "money",
                value.amount.to_string(),
                value.currency.clone(),
                String::new(),
            ),
            EntryKind::Count { value, unit } => (
                "count",
                value.to_string(),
                String::new(),
                unit.clone().unwrap_or_default(),
            ),
        };
        let row = [
            e.at.to_rfc3339(),
            category_name.to_string(),
            kind.to_string(),
            amount,
            currency,
            unit,
            e.note.clone(),
        ];
        for (i, field) in row.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&csv_field(field));
        }
        out.push('\n');
    }
    out
}

/// Parses a CSV emitted by [`export_csv`]. Returns the fresh set of
/// categories (one per unique name seen, colored from a small palette)
/// together with the entries that reference them.
///
/// The header row must match [`CSV_HEADER`] exactly; this keeps the
/// importer strict enough to notice when it is fed a different file.
pub fn import_csv(text: &str) -> Result<(Vec<Category>, Vec<Entry>), IoError> {
    let mut rows = parse_csv(text)?;
    if rows.is_empty() {
        return Err(IoError::Csv("empty file".into()));
    }
    let header = rows.remove(0);
    if header.join(",") != CSV_HEADER {
        return Err(IoError::Csv(format!(
            "expected header `{CSV_HEADER}`, got `{}`",
            header.join(","),
        )));
    }
    let mut categories: Vec<Category> = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    for (line_idx, row) in rows.iter().enumerate() {
        let line_no = line_idx + 2; // header is line 1
        if row.iter().all(|f| f.is_empty()) {
            continue;
        }
        if row.len() != 7 {
            return Err(IoError::Csv(format!(
                "line {line_no}: expected 7 columns, got {}",
                row.len()
            )));
        }
        let at = DateTime::parse_from_rfc3339(&row[0])
            .map_err(|e| IoError::Csv(format!("line {line_no}: bad `at`: {e}")))?
            .with_timezone(&Utc);
        let category_name = row[1].trim();
        if category_name.is_empty() {
            return Err(IoError::Csv(format!("line {line_no}: empty category")));
        }
        let category_id = match categories.iter().find(|c| c.name == category_name) {
            Some(c) => c.id,
            None => {
                let c = Category::new(category_name, palette_color(categories.len()));
                let id = c.id;
                categories.push(c);
                id
            }
        };
        let kind = match row[2].as_str() {
            "time" => {
                let seconds = row[3]
                    .parse::<u64>()
                    .map_err(|e| IoError::Csv(format!("line {line_no}: bad `amount`: {e}")))?;
                EntryKind::Time {
                    duration: TimeSpan::from_seconds(seconds),
                }
            }
            "money" => {
                let amount = Decimal::from_str(&row[3])
                    .map_err(|e| IoError::Csv(format!("line {line_no}: bad `amount`: {e}")))?;
                let currency = row[4].trim();
                if currency.is_empty() {
                    return Err(IoError::Csv(format!(
                        "line {line_no}: money row needs a `currency`"
                    )));
                }
                EntryKind::Money {
                    value: Money::new(amount, currency),
                }
            }
            "count" => {
                let value = row[3]
                    .parse::<u64>()
                    .map_err(|e| IoError::Csv(format!("line {line_no}: bad `amount`: {e}")))?;
                let unit = if row[5].is_empty() {
                    None
                } else {
                    Some(row[5].clone())
                };
                EntryKind::Count { value, unit }
            }
            other => {
                return Err(IoError::Csv(format!(
                    "line {line_no}: unknown `kind` {other:?}"
                )));
            }
        };
        entries.push(Entry {
            id: EntryId::new(),
            category_id,
            kind,
            note: row[6].clone(),
            at,
        });
    }
    Ok((categories, entries))
}

// ---- CSV helpers -----------------------------------------------------------

/// Rotating palette for importer-synthesised categories so each one gets
/// a distinct chip color even without an authoring color.
fn palette_color(index: usize) -> &'static str {
    const PALETTE: &[&str] = &[
        "#3b82f6", "#10b981", "#a855f7", "#f59e0b", "#ef4444", "#14b8a6", "#f97316", "#6366f1",
    ];
    PALETTE[index % PALETTE.len()]
}

/// RFC 4180 quoting: wraps a field in double quotes and doubles any
/// internal quote when the field contains a comma, quote, CR, or LF.
fn csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let escaped = field.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        field.to_string()
    }
}

/// Minimal RFC 4180 CSV parser: splits a text into rows and fields,
/// handling quoted fields (with `""` as an escaped quote) and embedded
/// newlines inside quotes. Does not try to be forgiving about unclosed
/// quotes or Windows line endings outside quoted fields — both are
/// tolerated but not specifically rewritten.
fn parse_csv(text: &str) -> Result<Vec<Vec<String>>, IoError> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            match c {
                '"' => {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        field.push('"');
                    } else {
                        in_quotes = false;
                    }
                }
                _ => field.push(c),
            }
        } else {
            match c {
                '"' if field.is_empty() => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    // Swallow a lone CR, or CRLF pair.
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                _ => field.push(c),
            }
        }
    }
    if in_quotes {
        return Err(IoError::Csv("unterminated quoted field".into()));
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}
