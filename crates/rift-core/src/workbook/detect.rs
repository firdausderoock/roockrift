use crate::matching::{canonical, folded, FormulaMode};
use crate::{
    readers, Cell, Control, Error, Format, Limits, Profile, ReadOptions, Result, Row, Source,
    Table, Warning,
};
use std::collections::HashSet;

pub(super) type Fields = Vec<(String, Cell)>;
pub(super) struct Sheet {
    pub table: Table,
    pub name: String,
    pub signature: Vec<String>,
    pub key: Option<usize>,
    pub start: usize,
    pub fields: Fields,
    pub totals: Fields,
    pub reason: String,
    pub confidence: u8,
    /// Header row was given (options or profile), not detected.
    pub manual: bool,
}

fn present(c: &Cell) -> bool {
    !c.is_empty() && !matches!(c,Cell::Text(s) if s.trim().is_empty())
}

fn footer(row: &Row) -> Option<(usize, bool)> {
    for (idx, cell) in row.cells.iter().enumerate() {
        let Cell::Text(text) = cell else { continue };
        let label = text.trim();
        if label
            .get(..10)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("disclaimer"))
            && (label.len() == 10 || label[10..].starts_with(':'))
        {
            return Some((idx, false));
        }
        if label.len() <= 32
            && matches!(
                folded(label.trim_end_matches(':')).as_str(),
                "total" | "subtotal" | "grand total"
            )
        {
            return Some((idx, true));
        }
        if label.chars().any(char::is_alphabetic) {
            break;
        }
    }
    None
}

fn metadata(rows: &[Row]) -> Fields {
    let mut fields = Vec::new();
    for row in rows.iter().take(50) {
        if footer(row).is_some() {
            break;
        }
        let mut cells = row.cells.iter().filter(|c| present(c));
        if let (Some(Cell::Text(label)), Some(value), None) =
            (cells.next(), cells.next(), cells.next())
        {
            if label.eq_ignore_ascii_case("Configuration") {
                break;
            }
            if label.len() <= 100 {
                fields.push((label.trim().trim_end_matches(':').into(), value.clone()));
            }
        }
    }
    fields
}

fn code_column(headers: &[String], sample: &[Row]) -> Option<usize> {
    headers.iter().enumerate().find_map(|(i, h)| {
        if h.is_empty()
            || matches!(
                canonical(h).as_str(),
                "qty" | "description" | "unitprice" | "extendedprice" | "price"
            )
        {
            return None;
        }
        let codes: HashSet<_> = sample
            .iter()
            .filter_map(|r| match r.get(i) {
                Cell::Text(t)
                    if t.len() <= 64
                        && t.split_whitespace()
                            .next()
                            .is_some_and(|base| base.bytes().any(|b| b.is_ascii_digit()))
                        && t.split_whitespace().count() <= 2 =>
                {
                    Some(folded(t))
                }
                _ => None,
            })
            .collect();
        (!sample.is_empty() && codes.len() * 5 >= sample.len() * 4).then_some(i)
    })
}

struct Candidate {
    index: usize,
    headers: Vec<String>,
    key: Option<usize>,
    score: usize,
    named: bool,
}

fn candidate(rows: &[Row], index: usize, manual: bool, explicit_key: bool) -> Option<Candidate> {
    let row = &rows[index];
    let end = row.cells.iter().rposition(present)? + 1;
    let start = row.cells.iter().position(present)?;
    let cells = &row.cells[start..end];
    let short = cells
        .iter()
        .filter(|c| matches!(c,Cell::Text(t) if !t.trim().is_empty() && t.len()<=100))
        .count();
    if !manual
        && (short < 2
            || short * 3 < cells.len() * 2
            || footer(row).is_some()
            || matches!(
                canonical(&cells[0].display()).trim_end_matches(':'),
                "preparedby" | "exportdate" | "country" | "iconname" | "iconid" | "configuration"
            ))
    {
        return None;
    }
    let headers: Vec<_> = row.cells[..end].iter().map(Cell::display).collect();
    let names: Vec<_> = headers.iter().map(|h| canonical(h)).collect();
    let named = names.iter().position(|h| h == "sku").or_else(|| {
        names
            .iter()
            .position(|h| matches!(h.as_str(), "item" | "code" | "key" | "id"))
    });
    let known = names
        .iter()
        .filter(|h| {
            matches!(
                h.as_str(),
                "sku"
                    | "key"
                    | "id"
                    | "qty"
                    | "description"
                    | "unitprice"
                    | "extendedprice"
                    | "unit"
                    | "price"
                    | "extended"
                    | "total"
            )
        })
        .count();
    let count = rows[index + 1..]
        .iter()
        .take(10)
        .enumerate()
        .take_while(|(j, r)| {
            r.source_row == row.source_row.saturating_add(*j as u32 + 1)
                && footer(r).is_none()
                && r.cells.iter().any(present)
        })
        .count();
    let sample = &rows[index + 1..][..count];
    if !manual && count == 0 && (named.is_none() || known < 2) {
        return None;
    }
    let key = named.or_else(|| code_column(&headers, sample));
    if key.is_none() && !explicit_key && !manual {
        return None;
    }
    let consistent = (start..end)
        .filter(|&col| {
            let mut kinds = sample
                .iter()
                .map(|r| r.get(col))
                .filter(|c| present(c))
                .map(Cell::kind);
            kinds
                .next()
                .is_some_and(|first| kinds.all(|other| other == first))
        })
        .count();
    let score = usize::from(named.is_some()) * 40
        + known.min(5) * 10
        + short.min(10)
        + consistent * 10 / cells.len()
        + count;
    Some(Candidate {
        index,
        headers,
        key,
        score,
        named: named.is_some(),
    })
}

fn detect(mut table: Table, header: u32, explicit_key: bool, ctl: &Control) -> Result<Sheet> {
    let name = table.sheet.clone().unwrap_or_else(|| table.name.clone());
    let manual = header != 0;
    let best = table
        .rows
        .iter()
        .enumerate()
        .take_while(|(_, r)| manual || r.source_row <= 50)
        .filter(|(_, r)| !manual || r.source_row == header)
        .filter_map(|(i, _)| candidate(&table.rows, i, manual, explicit_key))
        .max_by_key(|c| (c.score, std::cmp::Reverse(c.index)));
    let Some(c) = best else {
        if manual {
            return Err(Error::Parse {
                message: "Selected header row is empty or missing".into(),
                row: Some(header),
                column: None,
            });
        }
        let fields = metadata(&table.rows);
        table.rows.clear();
        return Ok(Sheet {
            table,
            name,
            signature: vec![],
            key: None,
            start: 0,
            fields,
            totals: vec![],
            reason: "No comparable table or key found".into(),
            confidence: 0,
            manual,
        });
    };
    let fields = metadata(&table.rows[..c.index]);
    table.header_row = table.rows[c.index].source_row;
    table.headers = c.headers;
    let start = table
        .headers
        .iter()
        .position(|s| !s.trim().is_empty())
        .unwrap_or(0);
    readers::header_warnings(&table.headers, table.header_row, &mut table.warnings);
    table
        .warnings
        .retain(|w| w.code != "empty-header" || w.column.is_some_and(|col| col as usize > start));
    table.rows.drain(..=c.index);
    let mut totals = vec![];
    let mut end = table.rows.len();
    for (i, row) in table.rows.iter().enumerate() {
        if i % 4096 == 0 {
            ctl.check()?;
        }
        if row.source_row != table.header_row.saturating_add(i as u32 + 1)
            || !row.cells.iter().any(present)
        {
            end = end.min(i);
            break;
        }
        if let Some((label, total)) = footer(row) {
            end = end.min(i);
            if !total {
                break;
            }
            for (j, cell) in row.cells.iter().enumerate() {
                if j != label && present(cell) {
                    let field = table
                        .headers
                        .get(j)
                        .filter(|h| !h.is_empty())
                        .cloned()
                        .unwrap_or_else(|| format!("#{}", j + 1));
                    totals.push((field, cell.clone()));
                }
            }
        } else if end <= i {
            break;
        }
    }
    table.rows.truncate(end);
    if let Some(r) = table
        .rows
        .iter()
        .find(|r| r.cells.iter().skip(table.headers.len()).any(present))
    {
        table.warnings.push(Warning::new(
            "field-count",
            "Values beyond the detected header are not compared.",
            Some(r.source_row),
            None,
        ));
    }
    let mut signature: Vec<_> = table.headers[start..]
        .iter()
        .map(|h| canonical(h))
        .collect();
    signature.sort();
    let reason = if manual {
        "Selected header"
    } else if c.named {
        "Recognized key header"
    } else if c.key.is_some() {
        "Distinct code-like values"
    } else {
        "Selected key"
    };
    Ok(Sheet {
        table,
        name,
        signature,
        key: c.key,
        start,
        fields,
        totals,
        reason: reason.into(),
        confidence: if manual { 100 } else { c.score.min(99) as u8 },
        manual,
    })
}

/// Saved header row for this sheet when that row still has content; 0 detects.
fn saved_header(table: &Table, profile: Option<&Profile>, after: bool) -> u32 {
    let name = table.sheet.as_deref().map(super::sheet_name);
    profile
        .and_then(|p| {
            p.sheets
                .iter()
                .find(|l| l.sheet.as_deref().map(super::sheet_name) == name)
        })
        .map(|l| match l.after_header_row {
            Some(row) if after => row,
            _ => l.header_row,
        })
        .filter(|&h| {
            table
                .rows
                .iter()
                .any(|r| r.source_row == h && r.cells.iter().any(present))
        })
        .unwrap_or(0)
}

pub(super) fn read(
    src: &Source,
    opts: &ReadOptions,
    profile: Option<&Profile>,
    after: bool,
    limits: &Limits,
    ctl: &Control,
) -> Result<Vec<Sheet>> {
    ctl.check()?;
    let mut opts = opts.clone();
    if let Some(p) = profile {
        opts.formulas = p.comparison.formula_mode == FormulaMode::Expression;
    }
    let tables = match src.detect_format()? {
        Format::Xlsx => readers::xlsx::read_sheets(src, &opts, limits, ctl)?,
        Format::Csv => {
            if opts.sheet.is_some() {
                return Err(Error::Format("CSV has no named sheets".into()));
            }
            vec![readers::csv::records(src, &opts, limits, ctl, None, 0)?]
        }
    };
    tables
        .into_iter()
        .map(|t| {
            let header = match opts.header_row {
                0 => saved_header(&t, profile, after),
                row => row,
            };
            detect(t, header, profile.is_some_and(|p| !p.key.is_empty()), ctl)
        })
        .collect()
}
