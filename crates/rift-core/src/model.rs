//! Typed cells, source coordinates, tables and comparison results.

use serde::{Deserialize, Serialize};

/// One cell value. Text is never parsed into a number implicitly.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum Cell {
    Empty,
    Text(String),
    /// Native spreadsheet number, kept as its shortest round-trip text.
    Number(String),
    Bool(bool),
    /// Stored formula expression (without the leading `=`).
    Formula(String),
    /// Spreadsheet error such as `#DIV/0!`.
    Error(String),
    /// Content the engine cannot represent (reported, never dropped).
    Unsupported(String),
}

impl Cell {
    pub fn is_empty(&self) -> bool {
        match self {
            Cell::Empty => true,
            Cell::Text(s) => s.is_empty(),
            _ => false,
        }
    }

    /// Display text used in reports and the grid.
    pub fn display(&self) -> String {
        match self {
            Cell::Empty => String::new(),
            Cell::Text(s) | Cell::Number(s) | Cell::Error(s) | Cell::Unsupported(s) => s.clone(),
            Cell::Bool(b) => {
                if *b {
                    "TRUE".into()
                } else {
                    "FALSE".into()
                }
            }
            Cell::Formula(f) => format!("={f}"),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Cell::Empty => "empty",
            Cell::Text(_) => "text",
            Cell::Number(_) => "number",
            Cell::Bool(_) => "bool",
            Cell::Formula(_) => "formula",
            Cell::Error(_) => "error",
            Cell::Unsupported(_) => "unsupported",
        }
    }
}

/// Source file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Csv,
    Xlsx,
}

/// One data row with its 1-based source row (CSV: logical record incl. header).
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub source_row: u32,
    pub cells: Vec<Cell>,
}

impl Row {
    pub fn get(&self, col: usize) -> &Cell {
        static EMPTY: Cell = Cell::Empty;
        self.cells.get(col).unwrap_or(&EMPTY)
    }
}

/// A parse or read diagnostic. Locations are 1-based.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Warning {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

impl Warning {
    pub fn new(
        code: &str,
        message: impl Into<String>,
        row: Option<u32>,
        column: Option<u32>,
    ) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            row,
            column,
        }
    }
}

/// A fully read table side.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub name: String,
    pub format: Format,
    pub sheet: Option<String>,
    pub header_row: u32,
    pub headers: Vec<String>,
    pub rows: Vec<Row>,
    pub warnings: Vec<Warning>,
}

/// Spreadsheet-style column letters for a 0-based index (0 -> A, 26 -> AA).
pub fn col_letters(mut idx: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (idx % 26) as u8);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

pub fn cell_ref(col: usize, row: u32) -> String {
    format!("{}{}", col_letters(col), row)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Added,
    Removed,
    Modified,
    Unchanged,
    Unresolved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub field: String,
    pub before: String,
    pub after: String,
    pub before_cell: String,
    pub after_cell: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowResult {
    pub key: Vec<String>,
    pub status: Status,
    pub before_row: Option<u32>,
    pub after_row: Option<u32>,
    pub changes: Vec<Change>,
    /// Unresolved groups only: why the key could not be paired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before_rows: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after_rows: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaChange {
    /// "added" (after only) or "removed" (before only).
    pub kind: String,
    pub column: String,
    /// 1-based column position on the side where it exists.
    pub position: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub added: u64,
    pub removed: u64,
    pub modified: u64,
    pub unchanged: u64,
    pub unresolved_groups: u64,
    pub unresolved_source_rows: u64,
    pub schema_changes: u64,
    pub changed_cells: u64,
}

/// Full in-memory comparison result.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    pub summary: Summary,
    pub schema_changes: Vec<SchemaChange>,
    pub rows: Vec<RowResult>,
    pub warnings: Vec<Warning>,
    /// Mapped, compared fields in mapped order: (before name, after name).
    pub fields: Vec<(String, String)>,
    pub key_fields: Vec<String>,
}
