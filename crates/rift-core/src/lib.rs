//! rift-core: the portable comparison engine behind Roockrift (RIFT).
//!
//! It owns parsing, typed records, key indexing, comparison and report export.
//! It has no desktop or platform dependencies.

pub mod diff;
pub mod matching;
pub mod model;
pub mod readers;
pub mod report;
mod workbook;
pub use workbook::*;
#[doc(hidden)]
pub mod testutil;

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

pub use diff::compare;
pub use matching::{plan, DuplicateMode, Plan, Profile, SheetLocator};
pub use model::*;
pub use readers::{preview, read_table, ReadOptions, Source};
pub use report::{Filter, Report};

pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Io(String),
    /// Malformed input with a 1-based location and a recovery hint.
    Parse {
        message: String,
        row: Option<u32>,
        column: Option<u32>,
    },
    Limit(String),
    Mapping(Vec<String>),
    Format(String),
    Canceled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(m) => write!(f, "Could not read the file: {m}"),
            Error::Parse {
                message,
                row,
                column,
            } => {
                write!(f, "{message}")?;
                match (row, column) {
                    (Some(r), Some(c)) => write!(f, " (row {r}, column {c})"),
                    (Some(r), None) => write!(f, " (row {r})"),
                    _ => Ok(()),
                }
            }
            Error::Limit(m) => write!(f, "Limit exceeded: {m}"),
            Error::Mapping(errs) => write!(f, "Invalid mapping: {}", errs.join("; ")),
            Error::Format(m) => write!(f, "{m}"),
            Error::Canceled => write!(f, "Canceled"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Documented, testable resource limits (see docs/formats.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_source_bytes: u64,
    pub max_expanded_xlsx_bytes: u64,
    pub max_cells: u64,
    pub max_field_bytes: usize,
    pub preview_rows: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_source_bytes: 512 * 1024 * 1024,
            max_expanded_xlsx_bytes: 1024 * 1024 * 1024,
            max_cells: 50_000_000,
            max_field_bytes: 1024 * 1024,
            preview_rows: 20,
        }
    }
}

/// Progress callback: phase name and rows processed.
pub type Progress<'a> = dyn Fn(&str, u64) + Sync + 'a;

/// Cooperative cancellation plus optional progress reporting.
#[derive(Default, Clone, Copy)]
pub struct Control<'a> {
    pub cancel: Option<&'a AtomicBool>,
    pub progress: Option<&'a Progress<'a>>,
}

impl Control<'_> {
    pub fn check(&self) -> Result<()> {
        match self.cancel {
            Some(c) if c.load(Ordering::Relaxed) => Err(Error::Canceled),
            _ => Ok(()),
        }
    }

    pub fn report(&self, phase: &str, rows: u64) {
        if let Some(p) = self.progress {
            p(phase, rows);
        }
    }
}

/// The reference comparison from the product brief, used by "Try example".
pub mod example {
    pub const BEFORE_NAME: &str = "before.csv";
    pub const AFTER_NAME: &str = "after.csv";
    pub const BEFORE_CSV: &str = include_str!("../../../fixtures/example/before.csv");
    pub const AFTER_CSV: &str = include_str!("../../../fixtures/example/after.csv");
    pub const PROFILE_JSON: &str = include_str!("../../../fixtures/example/profile.json");

    pub fn profile() -> crate::Profile {
        crate::Profile::from_json(PROFILE_JSON).expect("bundled example profile is valid")
    }
}
