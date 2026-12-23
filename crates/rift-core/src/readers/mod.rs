//! Common row source, format detection and previews.

pub mod csv;
pub mod xlsx;

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;

use crate::model::{col_letters, Format, Table, Warning};
use crate::{Control, Error, Limits, Result};

/// A user-selected input: a file path or in-memory bytes (bundled example).
#[derive(Debug, Clone)]
pub enum Source {
    Path(PathBuf),
    Bytes { name: String, data: Arc<Vec<u8>> },
}

struct SharedBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

pub(crate) trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

impl Source {
    /// Base name only; full paths never leave the shell.
    pub fn display_name(&self) -> String {
        match self {
            Source::Path(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Source::Bytes { name, .. } => name.clone(),
        }
    }

    pub(crate) fn open(&self, limits: &Limits) -> Result<Box<dyn ReadSeek>> {
        match self {
            Source::Path(p) => {
                let f = File::open(p).map_err(|e| Error::Io(e.kind().to_string()))?;
                let len = f
                    .metadata()
                    .map_err(|e| Error::Io(e.kind().to_string()))?
                    .len();
                check_size(len, limits)?;
                Ok(Box::new(BufReader::with_capacity(256 * 1024, f)))
            }
            Source::Bytes { data, .. } => {
                check_size(data.len() as u64, limits)?;
                Ok(Box::new(Cursor::new(SharedBytes(Arc::clone(data)))))
            }
        }
    }

    /// Detect the format from content magic, falling back to the extension.
    pub fn detect_format(&self) -> Result<Format> {
        let mut head = [0u8; 4];
        let n = self
            .open(&Limits {
                max_source_bytes: u64::MAX,
                ..Limits::default()
            })?
            .read(&mut head)
            .unwrap_or(0);
        if n >= 4 && head == [0x50, 0x4B, 0x03, 0x04] {
            return Ok(Format::Xlsx);
        }
        let name = self.display_name().to_ascii_lowercase();
        if name.ends_with(".xlsx") || name.ends_with(".xlsm") {
            return Err(Error::Format(
                "This file has an Excel extension but is not a valid XLSX archive.".into(),
            ));
        }
        if name.ends_with(".xls") {
            return Err(Error::Format(
                "Legacy .xls files are not supported. Save the sheet as .xlsx or UTF-8 CSV.".into(),
            ));
        }
        Ok(Format::Csv)
    }
}

fn check_size(len: u64, limits: &Limits) -> Result<()> {
    if len > limits.max_source_bytes {
        return Err(Error::Limit(format!(
            "source is {len} bytes; the limit is {} bytes",
            limits.max_source_bytes
        )));
    }
    Ok(())
}

/// How to read one side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadOptions {
    pub sheet: Option<String>,
    /// 1-based header row (CSV: logical record).
    pub header_row: u32,
    /// CSV delimiter; `None` sniffs comma, semicolon or tab.
    pub delimiter: Option<u8>,
    /// XLSX: read stored formula expressions (true) or cached values (false).
    pub formulas: bool,
}

impl Default for ReadOptions {
    fn default() -> Self {
        Self {
            sheet: None,
            header_row: 1,
            delimiter: None,
            formulas: true,
        }
    }
}

/// Read a whole table side.
pub fn read_table(
    src: &Source,
    opts: &ReadOptions,
    limits: &Limits,
    ctl: &Control,
) -> Result<Table> {
    match src.detect_format()? {
        Format::Csv => csv::read(src, opts, limits, ctl, None),
        Format::Xlsx => xlsx::read(src, opts, limits, ctl, None),
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PreviewColumn {
    /// 1-based position.
    pub index: u32,
    pub letter: String,
    pub name: String,
    pub duplicate: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub name: String,
    pub format: Format,
    pub sheets: Vec<String>,
    pub sheet: Option<String>,
    pub header_row: u32,
    pub delimiter: Option<String>,
    pub columns: Vec<PreviewColumn>,
    pub rows: Vec<Vec<String>>,
    pub warnings: Vec<Warning>,
}

const PREVIEW_CELL_CHARS: usize = 200;

/// Header plus up to `limits.preview_rows` sample rows. Never the whole workbook.
pub fn preview(src: &Source, opts: &ReadOptions, limits: &Limits) -> Result<Preview> {
    let format = src.detect_format()?;
    let ctl = Control::default();
    let max = Some(limits.preview_rows);
    let (table, sheets, delimiter) = match format {
        Format::Csv => {
            let d = match opts.delimiter {
                Some(d) => d,
                None => csv::sniff(src, limits)?,
            };
            let o = ReadOptions {
                delimiter: Some(d),
                ..opts.clone()
            };
            (
                csv::read(src, &o, limits, &ctl, max)?,
                Vec::new(),
                Some(csv::delimiter_name(d)),
            )
        }
        Format::Xlsx => (
            xlsx::read(src, opts, limits, &ctl, max)?,
            xlsx::sheet_names(src, limits)?,
            None,
        ),
    };
    let columns = columns(&table.headers);
    let rows = table
        .rows
        .iter()
        .map(|r| {
            (0..table.headers.len().max(r.cells.len()))
                .map(|i| truncate(&r.get(i).display(), PREVIEW_CELL_CHARS))
                .collect()
        })
        .collect();
    Ok(Preview {
        name: src.display_name(),
        format,
        sheets,
        sheet: table.sheet,
        header_row: table.header_row,
        delimiter,
        columns,
        rows,
        warnings: table.warnings,
    })
}

pub fn columns(headers: &[String]) -> Vec<PreviewColumn> {
    headers
        .iter()
        .enumerate()
        .map(|(i, h)| PreviewColumn {
            index: i as u32 + 1,
            letter: col_letters(i),
            name: h.clone(),
            duplicate: h.is_empty() || headers.iter().filter(|x| *x == h).count() > 1,
        })
        .collect()
}

pub fn truncate(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// Warn about duplicate or empty headers; they need position selection (#N).
pub(crate) fn header_warnings(headers: &[String], header_row: u32, out: &mut Vec<Warning>) {
    for (i, h) in headers.iter().enumerate() {
        if h.is_empty() {
            out.push(Warning::new(
                "empty-header",
                format!(
                    "Column {} has no header; select it by position as #{}.",
                    col_letters(i),
                    i + 1
                ),
                Some(header_row),
                Some(i as u32 + 1),
            ));
        } else if headers[..i].contains(h) {
            out.push(Warning::new(
                "duplicate-header",
                format!(
                    "Header \"{h}\" appears more than once; select it by position as #{}.",
                    i + 1
                ),
                Some(header_row),
                Some(i as u32 + 1),
            ));
        }
    }
}
