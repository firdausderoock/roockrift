//! Selected XLSX sheet reader: typed cells, stored formulas and allocation limits.
//!
//! Cells are streamed in sheet order (no dense range is materialized), so sparse sheets
//! with far-away cells cost only what they contain. Coordinates are absolute sheet
//! positions: column A is index 0 and rows are 1-based sheet rows.

use std::io::{Read, Seek};

use calamine::{DataRef, Reader, Xlsx};

use super::{header_warnings, ReadOptions, Source};
use crate::model::{Cell, Format, Row, Table, Warning};
use crate::{Control, Error, Limits, Result};

const MAX_ROW_WARNINGS: usize = 50;
const MAX_ENTRIES: usize = 10_000;
/// zip >= 9.0.1 fails any read past an entry's declared uncompressed size (zip2 #1022), so the
/// declared total checked in `check_archive` also bounds the bytes actually decoded.
/// tests/xlsx_budget.rs pins this with a forged archive.
const OVER_DECLARED: &str = "larger than its declared uncompressed size";

/// Map the zip over-declared-size failure to a limit error; anything else goes to `other`.
fn limit_or<E: std::fmt::Display>(e: E, other: impl FnOnce(E) -> Error) -> Error {
    if e.to_string().contains(OVER_DECLARED) {
        Error::Limit(
            "an archive entry expands beyond its declared size (corrupt file or zip bomb)".into(),
        )
    } else {
        other(e)
    }
}

/// Reject archives whose declared expanded size exceeds the limit before any parsing.
fn check_archive<R: Read + Seek>(reader: R, limits: &Limits) -> Result<()> {
    let mut zip = zip::ZipArchive::new(reader)
        .map_err(|_| Error::Format("This file is not a valid XLSX archive.".into()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(Error::Limit(format!(
            "archive has {} entries; the limit is {MAX_ENTRIES}",
            zip.len()
        )));
    }
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let f = zip
            .by_index_raw(i)
            .map_err(|_| Error::Format("This XLSX archive is damaged.".into()))?;
        total = total.saturating_add(f.size());
        if total > limits.max_expanded_xlsx_bytes {
            return Err(Error::Limit(format!(
                "expanded workbook exceeds {} bytes",
                limits.max_expanded_xlsx_bytes
            )));
        }
    }
    Ok(())
}

fn open(src: &Source, limits: &Limits) -> Result<Xlsx<Box<dyn super::ReadSeek>>> {
    check_archive(src.open(limits)?, limits)?;
    Xlsx::new(src.open(limits)?).map_err(|e| {
        limit_or(e, |e| {
            Error::Format(format!("Could not open the workbook: {e}"))
        })
    })
}

pub fn sheet_names(src: &Source, limits: &Limits) -> Result<Vec<String>> {
    Ok(open(src, limits)?.sheet_names())
}

fn to_cell(v: DataRef<'_>) -> Cell {
    match v {
        DataRef::Empty => Cell::Empty,
        DataRef::String(s) => {
            if s.is_empty() {
                Cell::Empty
            } else {
                Cell::Text(s)
            }
        }
        DataRef::SharedString(s) => {
            if s.is_empty() {
                Cell::Empty
            } else {
                Cell::Text(s.to_string())
            }
        }
        DataRef::Int(i) => Cell::Number(i.to_string()),
        DataRef::Float(f) if f.is_finite() => Cell::Number(format!("{f}")),
        DataRef::Float(f) => Cell::Unsupported(format!("non-finite number {f}")),
        DataRef::Bool(b) => Cell::Bool(b),
        DataRef::DateTime(d) => {
            let (y, mo, da, h, mi, s, ms) = d.to_ymd_hms_milli();
            let mut t = format!("{y:04}-{mo:02}-{da:02}");
            if (h, mi, s, ms) != (0, 0, 0, 0) {
                t.push_str(&format!("T{h:02}:{mi:02}:{s:02}"));
                if ms != 0 {
                    t.push_str(&format!(".{ms:03}"));
                }
            }
            Cell::Text(t)
        }
        DataRef::DateTimeIso(s) | DataRef::DurationIso(s) => Cell::Text(s),
        DataRef::Error(e) => Cell::Error(e.to_string()),
    }
}

pub fn read(
    src: &Source,
    opts: &ReadOptions,
    limits: &Limits,
    ctl: &Control,
    max_rows: Option<usize>,
) -> Result<Table> {
    let mut wb = open(src, limits)?;
    let names = wb.sheet_names();
    let sheet = match &opts.sheet {
        Some(s) if names.contains(s) => s.clone(),
        Some(s) => {
            return Err(Error::Format(format!(
                "Sheet \"{s}\" was not found in this workbook."
            )))
        }
        None => names
            .first()
            .cloned()
            .ok_or_else(|| Error::Format("This workbook has no worksheets.".into()))?,
    };
    read_sheet(
        &mut wb,
        src,
        &ReadOptions {
            sheet: Some(sheet),
            header_row: opts.header_row.max(1),
            ..opts.clone()
        },
        limits,
        ctl,
        max_rows,
        &mut 0,
    )
}

pub(crate) fn read_sheets(
    src: &Source,
    opts: &ReadOptions,
    limits: &Limits,
    ctl: &Control,
) -> Result<Vec<Table>> {
    let mut wb = open(src, limits)?;
    let names = wb.sheet_names();
    if let Some(sheet) = &opts.sheet {
        if !names.contains(sheet) {
            return Err(Error::Format(format!(
                "Sheet \"{sheet}\" was not found in this workbook."
            )));
        }
    }
    let mut allocated = 0;
    names
        .into_iter()
        .filter(|s| opts.sheet.as_ref().is_none_or(|name| name == s))
        .map(|sheet| {
            ctl.check()?;
            read_sheet(
                &mut wb,
                src,
                &ReadOptions {
                    sheet: Some(sheet),
                    header_row: 0,
                    ..opts.clone()
                },
                limits,
                ctl,
                None,
                &mut allocated,
            )
        })
        .collect()
}

fn read_sheet(
    wb: &mut Xlsx<Box<dyn super::ReadSeek>>,
    src: &Source,
    opts: &ReadOptions,
    limits: &Limits,
    ctl: &Control,
    max_rows: Option<usize>,
    allocated: &mut u64,
) -> Result<Table> {
    let sheet = opts.sheet.clone().expect("resolved sheet");
    // Header zero keeps the typed preamble for workbook detection, including sparse origins.
    let header_row = opts.header_row;
    let mut cells_reader = wb.worksheet_cells_reader(&sheet).map_err(|e| {
        limit_or(e, |e| {
            Error::Format(format!("Could not read sheet \"{sheet}\": {e}"))
        })
    })?;

    let mut warnings = vec![Warning::new(
        "xlsx-scope",
        "Formatting, charts, comments and styles are not compared.",
        None,
        None,
    )];
    let mut headers: Option<Vec<String>> = (header_row == 0).then(Vec::new);
    let mut rows: Vec<Row> = Vec::new();
    let mut cur: Option<Row> = None;
    let mut skipped_empty = 0u32;
    let mut extra_warnings = 0usize;
    let mut unsupported = 0usize;
    let mut last_row: u32 = header_row;
    let mut seen: u64 = 0;
    let mut done = false;

    // Finish a row: header row becomes headers, data rows are kept unless entirely empty.
    let mut flush = |row: Row,
                     headers: &mut Option<Vec<String>>,
                     rows: &mut Vec<Row>,
                     warnings: &mut Vec<Warning>|
     -> bool {
        if row.source_row == header_row {
            let h: Vec<String> = row.cells.iter().map(|c| c.display()).collect();
            header_warnings(&h, header_row, warnings);
            *headers = Some(h);
            return false;
        }
        if row.cells.iter().all(Cell::is_empty) {
            skipped_empty += 1;
            return false;
        }
        if let Some(h) = headers.as_ref() {
            if header_row != 0
                && row.cells.len() > h.len()
                && row.cells[h.len()..].iter().any(|c| !c.is_empty())
                && extra_warnings < MAX_ROW_WARNINGS
            {
                extra_warnings += 1;
                warnings.push(Warning::new(
                    "field-count",
                    format!(
                        "Row has values beyond the {} header columns; they are not compared.",
                        h.len()
                    ),
                    Some(row.source_row),
                    None,
                ));
            }
        }
        rows.push(row);
        max_rows.is_some_and(|m| rows.len() >= m)
    };

    loop {
        let next = cells_reader.next_cell_with_formula().map_err(|e| {
            limit_or(e, |e| Error::Parse {
                message: format!("Malformed worksheet XML: {e}"),
                row: None,
                column: None,
            })
        })?;
        let Some(rec) = next else { break };
        seen += 1;
        if seen.is_multiple_of(8192) {
            ctl.check()?;
            ctl.report("reading", rows.len() as u64);
        }
        let (r0, c0) = rec.pos;
        let row_no = r0 + 1;
        if row_no < header_row {
            continue;
        }
        if c0 as usize >= 16_384 {
            return Err(Error::Parse {
                message: "Cell column is outside the XLSX grid".into(),
                row: Some(row_no),
                column: Some(c0 + 1),
            });
        }
        if cur.as_ref().is_some_and(|r| r.source_row != row_no) {
            let r = cur.take().unwrap();
            if headers.is_none() && r.source_row > header_row {
                break; // header row was empty: handled below
            }
            if flush(r, &mut headers, &mut rows, &mut warnings) {
                done = true;
                break;
            }
        }
        if headers.is_none() && row_no > header_row {
            break;
        }
        let row = cur.get_or_insert_with(|| Row {
            source_row: row_no,
            cells: Vec::new(),
        });
        let cell = match (opts.formulas, rec.formula) {
            (true, Some(f)) if !f.is_empty() => Cell::Formula(f),
            _ => to_cell(rec.value),
        };
        if matches!(cell, Cell::Unsupported(_)) {
            unsupported += 1;
        }
        if let Cell::Text(s) | Cell::Formula(s) = &cell {
            if s.len() > limits.max_field_bytes {
                return Err(Error::Limit(format!(
                    "cell at row {row_no}, column {} is {} bytes; the limit is {} bytes",
                    c0 + 1,
                    s.len(),
                    limits.max_field_bytes
                )));
            }
        }
        let col = c0 as usize;
        if row.cells.len() <= col {
            *allocated += (col + 1 - row.cells.len()) as u64;
            if *allocated > limits.max_cells {
                return Err(Error::Limit(format!(
                    "more than {} cells (including sparse gaps)",
                    limits.max_cells
                )));
            }
            row.cells.resize(col + 1, Cell::Empty);
        }
        row.cells[col] = cell;
        last_row = row_no;
    }
    if !done {
        if let Some(r) = cur.take() {
            if headers.is_some() || r.source_row == header_row {
                flush(r, &mut headers, &mut rows, &mut warnings);
            }
        }
    }
    let _ = last_row;
    let headers = headers.ok_or_else(|| Error::Parse {
        message: format!("Row {header_row} of sheet \"{sheet}\" is empty. Choose the row that holds the column names"),
        row: Some(header_row),
        column: None,
    })?;
    if extra_warnings == MAX_ROW_WARNINGS {
        warnings.push(Warning::new(
            "field-count",
            "More rows have values beyond the header; only the first 50 are listed.",
            None,
            None,
        ));
    }
    if skipped_empty > 0 {
        warnings.push(Warning::new(
            "empty-rows",
            format!("Skipped {skipped_empty} entirely empty data rows."),
            None,
            None,
        ));
    }
    if unsupported > 0 {
        warnings.push(Warning::new("unsupported", format!("{unsupported} cells hold content RIFT cannot represent; they are shown as unsupported values."), None, None));
    }
    ctl.report("reading", rows.len() as u64);
    Ok(Table {
        name: src.display_name(),
        format: Format::Xlsx,
        sheet: Some(sheet),
        header_row,
        headers,
        rows,
        warnings,
    })
}
