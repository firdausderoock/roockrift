//! Delimited (CSV, semicolon, tab) record reader with diagnostics.

use std::io::Read;

use super::{header_warnings, Source};
use crate::model::{Cell, Format, Row, Table, Warning};
use crate::{Control, Error, Limits, Result};

const MAX_ROW_WARNINGS: usize = 50;

pub fn delimiter_name(d: u8) -> String {
    match d {
        b'\t' => "tab".into(),
        other => (other as char).to_string(),
    }
}

pub fn parse_delimiter(s: &str) -> Option<u8> {
    match s {
        "," | "comma" => Some(b','),
        ";" | "semicolon" => Some(b';'),
        "\t" | "tab" => Some(b'\t'),
        _ => None,
    }
}

/// Pick comma, semicolon or tab by counting them in the first line outside quotes.
pub fn sniff(src: &Source, limits: &Limits) -> Result<u8> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut r = src.open(limits)?;
    let n = r
        .read(&mut buf)
        .map_err(|e| Error::Io(e.kind().to_string()))?;
    let mut counts = [0usize; 3];
    let mut quoted = false;
    for &b in &buf[..n] {
        match b {
            b'"' => quoted = !quoted,
            b'\n' | b'\r' if !quoted => break,
            b',' if !quoted => counts[0] += 1,
            b';' if !quoted => counts[1] += 1,
            b'\t' if !quoted => counts[2] += 1,
            _ => {}
        }
    }
    let best = (0..3).max_by_key(|&i| (counts[i], 3 - i)).unwrap_or(0);
    Ok(b",;\t"[best])
}

/// Read records. `max_rows` limits data rows (for previews).
pub fn read(
    src: &Source,
    opts: &ReadOptions,
    limits: &Limits,
    ctl: &Control,
    max_rows: Option<usize>,
) -> Result<Table> {
    records(src, opts, limits, ctl, max_rows, opts.header_row.max(1))
}

pub(crate) fn records(
    src: &Source,
    opts: &ReadOptions,
    limits: &Limits,
    ctl: &Control,
    max_rows: Option<usize>,
    header_row: u32,
) -> Result<Table> {
    let delimiter = match opts.delimiter {
        Some(d) => d,
        None => sniff(src, limits)?,
    };
    let raw_sheet = header_row == 0;
    let mut rdr = ::csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        // Terminate the last record too, so line counts below include its newline.
        .from_reader(
            src.open(limits)?
                .chain(if raw_sheet { &b"\n"[..] } else { &[] }),
        );
    let mut warnings = Vec::new();
    let mut headers: Option<Vec<String>> = raw_sheet.then(Vec::new);
    let mut rows = Vec::new();
    let mut cells: u64 = 0;
    let mut skipped_empty = 0u32;
    let mut row_warnings = 0usize;
    let mut record = ::csv::ByteRecord::new();
    loop {
        let more = rdr
            .read_byte_record(&mut record)
            .map_err(|e| csv_error(&e))?;
        if !more {
            break;
        }
        let rec_no = record
            .position()
            .map(|p| p.record() as u32 + 1)
            .unwrap_or(0);
        if rec_no.is_multiple_of(4096) {
            ctl.check()?;
            ctl.report("reading", rows.len() as u64);
        }
        // csv skips blank lines. Mark the gap without changing logical record numbers.
        if raw_sheet && rec_no > 1 {
            let lines = rdr.position().line() - record.position().unwrap().line();
            if lines > 1
                && lines > 1 + record.as_slice().iter().filter(|&&b| b == b'\n').count() as u64
            {
                rows.push(Row {
                    source_row: rec_no,
                    cells: vec![],
                });
            }
        }
        if rec_no < header_row {
            continue;
        }
        let mut fields = Vec::with_capacity(record.len());
        for (i, raw) in record.iter().enumerate() {
            let raw = if rec_no == 1 && i == 0 {
                raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(raw)
            } else {
                raw
            };
            if raw.len() > limits.max_field_bytes {
                return Err(Error::Limit(format!(
                    "field at row {rec_no}, column {} is {} bytes; the limit is {} bytes",
                    i + 1,
                    raw.len(),
                    limits.max_field_bytes
                )));
            }
            let s = std::str::from_utf8(raw).map_err(|_| Error::Parse {
                message: "Text is not valid UTF-8. Save the file as UTF-8 CSV and try again".into(),
                row: Some(rec_no),
                column: Some(i as u32 + 1),
            })?;
            fields.push(s.to_string());
        }
        match &headers {
            None => {
                header_warnings(&fields, rec_no, &mut warnings);
                headers = Some(fields);
            }
            Some(h) => {
                if fields.iter().all(|f| f.is_empty()) {
                    skipped_empty += 1;
                    continue;
                }
                if !raw_sheet && fields.len() != h.len() && row_warnings < MAX_ROW_WARNINGS {
                    row_warnings += 1;
                    let msg = if fields.len() > h.len() {
                        format!("Row has {} fields but the header has {}; extra values are not compared.", fields.len(), h.len())
                    } else {
                        format!("Row has {} fields but the header has {}; missing values are treated as empty.", fields.len(), h.len())
                    };
                    warnings.push(Warning::new("field-count", msg, Some(rec_no), None));
                }
                cells += fields.len() as u64;
                if cells > limits.max_cells {
                    return Err(Error::Limit(format!(
                        "more than {} cells",
                        limits.max_cells
                    )));
                }
                let cells = fields
                    .into_iter()
                    .map(|f| {
                        if f.is_empty() {
                            Cell::Empty
                        } else {
                            Cell::Text(f)
                        }
                    })
                    .collect();
                rows.push(Row {
                    source_row: rec_no,
                    cells,
                });
                if max_rows.is_some_and(|m| rows.len() >= m) {
                    break;
                }
            }
        }
    }
    if row_warnings == MAX_ROW_WARNINGS {
        warnings.push(Warning::new(
            "field-count",
            "More rows have inconsistent field counts; only the first 50 are listed.",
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
    let headers = headers.ok_or_else(|| Error::Parse {
        message: format!("No header found at row {header_row}. Choose an earlier header row or check the delimiter"),
        row: Some(header_row),
        column: None,
    })?;
    ctl.report("reading", rows.len() as u64);
    Ok(Table {
        name: src.display_name(),
        format: Format::Csv,
        sheet: None,
        header_row,
        headers,
        rows,
        warnings,
    })
}

use super::ReadOptions;

fn csv_error(e: &::csv::Error) -> Error {
    let row = e.position().map(|p| p.record() as u32 + 1);
    match e.kind() {
        ::csv::ErrorKind::Io(io) => Error::Io(io.kind().to_string()),
        _ => Error::Parse {
            message: format!("Malformed CSV: {e}. Check quoting and the delimiter"),
            row,
            column: None,
        },
    }
}
