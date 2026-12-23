//! Profiles, column maps, composite keys, normalization and ambiguity checks.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::model::{Cell, Row, SchemaChange, Warning};
use crate::{Error, Result};

pub const PROFILE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    pub name: String,
    /// Ordered key columns, named on the Before side (or `#N` by position).
    pub key: Vec<String>,
    /// Before column -> After column. Empty means exact header matches.
    #[serde(default)]
    pub column_map: BTreeMap<String, String>,
    #[serde(default)]
    pub ignore: Vec<String>,
    #[serde(default)]
    pub comparison: CompareOptions,
    /// Workbook header rows that override detection, per sheet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheets: Vec<SheetLocator>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SheetLocator {
    /// Sheet name, compared like sheet pairing (case, spaces, `N_` prefix). Absent for CSV.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// 1-based header row on both sides.
    pub header_row: u32,
    /// After side row when it differs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_header_row: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompareOptions {
    #[serde(default)]
    pub trim: bool,
    #[serde(default = "yes")]
    pub case_sensitive: bool,
    #[serde(default)]
    pub numeric: BTreeMap<String, NumericRule>,
    #[serde(default)]
    pub formula_mode: FormulaMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_mode: Option<DuplicateMode>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DuplicateMode {
    #[default]
    Occurrence,
    Aggregate,
}

pub(crate) fn folded(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(crate) fn canonical(header: &str) -> String {
    let name = folded(header).replace(' ', "");
    match name.strip_suffix("(idr)").unwrap_or(&name) {
        "productnumber" | "product#" | "productno" | "partnumber" | "part#" | "partno" | "part"
        | "sku" => "sku".into(),
        "itemcode" | "itemnumber" | "item#" => "item".into(),
        "quantity" | "qty" => "qty".into(),
        "productdescription" | "description" => "description".into(),
        "extendedprice" | "extprice" | "totalprice" => "extendedprice".into(),
        "unitprice" => "unitprice".into(),
        _ => name,
    }
}

fn yes() -> bool {
    true
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            trim: false,
            case_sensitive: true,
            numeric: BTreeMap::new(),
            formula_mode: FormulaMode::Expression,
            duplicate_mode: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NumericRule {
    #[serde(default = "dot")]
    pub decimal_separator: String,
    #[serde(default = "zero")]
    pub absolute_tolerance: String,
}

fn dot() -> String {
    ".".into()
}
fn zero() -> String {
    "0".into()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FormulaMode {
    /// Compare stored formula expressions; flag formula versus literal.
    #[default]
    Expression,
    /// Compare cached results stored in the file (never recalculated).
    Value,
}

impl Profile {
    /// Parse and validate the version. Unknown versions get a readable error.
    pub fn from_json(s: &str) -> Result<Profile> {
        let v: serde_json::Value = serde_json::from_str(s)
            .map_err(|e| Error::Format(format!("Profile is not valid JSON: {e}")))?;
        match v.get("version").and_then(|x| x.as_u64()) {
            Some(1) => {}
            Some(n) => {
                return Err(Error::Format(format!(
                    "Unsupported profile version {n}. This RIFT reads version {PROFILE_VERSION}."
                )))
            }
            None => return Err(Error::Format("Profile has no version field.".into())),
        }
        serde_json::from_value(v).map_err(|e| Error::Format(format!("Invalid profile: {e}")))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumPlan {
    pub separator: char,
    pub tolerance: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldPlan {
    pub before_name: String,
    pub after_name: String,
    pub before: usize,
    pub after: usize,
    pub numeric: Option<NumPlan>,
}

/// A validated mapping ready for comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// (before index, after index) per key column, in key order.
    pub key: Vec<(usize, usize)>,
    pub key_names: Vec<String>,
    /// Compared fields in Before column order (keys and ignored excluded).
    pub fields: Vec<FieldPlan>,
    pub schema_changes: Vec<SchemaChange>,
    pub trim: bool,
    pub case_sensitive: bool,
    pub formula_mode: FormulaMode,
    pub duplicate_mode: Option<DuplicateMode>,
}

impl Plan {
    pub(crate) fn row_key(&self, row: &Row, after: bool) -> Key {
        let cols = self.key.iter().map(|p| if after { p.1 } else { p.0 });
        if self.duplicate_mode.is_none() {
            return key_of(row, cols, self.trim, self.case_sensitive);
        }
        cols.map(|i| match row.get(i) {
            Cell::Text(s) => Cell::Text(folded(s)),
            Cell::Number(s) => Cell::Number(
                parse_decimal(s, '.')
                    .map(|d| d.normalize().to_string())
                    .unwrap_or_else(|| s.clone()),
            ),
            c => c.clone(),
        })
        .collect()
    }
}

/// Resolve a column spec: exact, case-sensitive header or `#N` (1-based position).
pub fn resolve(spec: &str, headers: &[String], side: &str) -> std::result::Result<usize, String> {
    if let Some(n) = spec.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()) {
        return if n >= 1 && n <= headers.len() {
            Ok(n - 1)
        } else {
            Err(format!("{side} has no column #{n}"))
        };
    }
    let hits: Vec<usize> = headers
        .iter()
        .enumerate()
        .filter(|(_, h)| *h == spec)
        .map(|(i, _)| i)
        .collect();
    match hits.as_slice() {
        [i] if !spec.is_empty() => Ok(*i),
        [] | [_] => Err(format!("Column \"{spec}\" was not found in {side}")),
        many => Err(format!(
            "Column \"{spec}\" appears {} times in {side}; choose it by position ({})",
            many.len(),
            many.iter()
                .map(|i| format!("#{}", i + 1))
                .collect::<Vec<_>>()
                .join(" or ")
        )),
    }
}

/// Exact, unique header matches (the default suggestion).
pub fn suggest_map(before: &[String], after: &[String]) -> BTreeMap<String, String> {
    before
        .iter()
        .filter(|h| !h.is_empty() && before.iter().filter(|x| x == h).count() == 1)
        .filter(|h| after.iter().filter(|x| x == h).count() == 1)
        .map(|h| (h.clone(), h.clone()))
        .collect()
}

fn parse_tolerance(s: &str) -> Option<Decimal> {
    Decimal::from_str_exact(s.trim())
        .ok()
        .filter(|d| !d.is_sign_negative())
}

/// Validate a profile against both header rows. All errors are returned together.
pub fn plan(before: &[String], after: &[String], profile: &Profile) -> Result<Plan> {
    let mut errs = Vec::new();
    if profile.version != PROFILE_VERSION {
        errs.push(format!("Unsupported profile version {}", profile.version));
    }
    if profile.key.is_empty() {
        errs.push("Choose at least one key column".into());
    }
    let map = if profile.column_map.is_empty() {
        suggest_map(before, after)
    } else {
        profile.column_map.clone()
    };

    // Resolve the one-to-one map.
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (b, a) in &map {
        match (resolve(b, before, "Before"), resolve(a, after, "After")) {
            (Ok(bi), Ok(ai)) => {
                if let Some((_, prev)) = pairs.iter().find(|(x, _)| *x == bi) {
                    errs.push(format!(
                        "Before column \"{b}\" is mapped twice (to {} and {a})",
                        after[*prev]
                    ));
                } else if let Some((prev, _)) = pairs.iter().find(|(_, y)| *y == ai) {
                    errs.push(format!(
                        "After column \"{a}\" is mapped from both \"{}\" and \"{b}\"",
                        before[*prev]
                    ));
                } else {
                    pairs.push((bi, ai));
                }
            }
            (Err(e), _) | (_, Err(e)) => errs.push(e),
        }
    }

    // Ignored columns: Before names (with their mapped After column) or unmapped After names.
    let mut ignored_b = Vec::new();
    let mut ignored_a = Vec::new();
    for spec in &profile.ignore {
        match resolve(spec, before, "Before") {
            Ok(bi) => {
                ignored_b.push(bi);
                if let Some((_, ai)) = pairs.iter().find(|(x, _)| *x == bi) {
                    ignored_a.push(*ai);
                }
            }
            Err(_) => match resolve(spec, after, "After") {
                Ok(ai) => ignored_a.push(ai),
                Err(_) => errs.push(format!(
                    "Ignored column \"{spec}\" was not found in either table"
                )),
            },
        }
    }

    let mut key = Vec::new();
    for spec in &profile.key {
        match resolve(spec, before, "Before") {
            Ok(bi) => {
                if ignored_b.contains(&bi) {
                    errs.push(format!("Key column \"{spec}\" cannot also be ignored"));
                } else if key.iter().any(|(x, _)| *x == bi) {
                    errs.push(format!("Key column \"{spec}\" is listed twice"));
                } else if let Some(p) = pairs.iter().find(|(x, _)| *x == bi) {
                    key.push(*p);
                } else {
                    errs.push(format!(
                        "Key column \"{spec}\" is not mapped to an After column"
                    ));
                }
            }
            Err(e) => errs.push(format!("Key: {e}")),
        }
    }

    let mut numeric = BTreeMap::new();
    for (spec, rule) in &profile.comparison.numeric {
        let bi = match resolve(spec, before, "Before") {
            Ok(i) => i,
            Err(e) => {
                errs.push(format!("Numeric rule: {e}"));
                continue;
            }
        };
        let sep = match rule.decimal_separator.as_str() {
            "." => '.',
            "," => ',',
            other => {
                errs.push(format!("Numeric rule for \"{spec}\": decimal separator must be \".\" or \",\", not \"{other}\""));
                continue;
            }
        };
        match parse_tolerance(&rule.absolute_tolerance) {
            Some(t) => {
                numeric.insert(
                    bi,
                    NumPlan {
                        separator: sep,
                        tolerance: t,
                    },
                );
            }
            None => errs.push(format!(
                "Numeric rule for \"{spec}\": tolerance must be a non-negative decimal"
            )),
        }
    }

    if !errs.is_empty() {
        return Err(Error::Mapping(errs));
    }

    pairs.sort_by_key(|(b, _)| *b);
    let key_b: Vec<usize> = key.iter().map(|(b, _)| *b).collect();
    let fields = pairs
        .iter()
        .filter(|(b, _)| !key_b.contains(b) && !ignored_b.contains(b))
        .map(|&(b, a)| FieldPlan {
            before_name: label(before, b),
            after_name: label(after, a),
            before: b,
            after: a,
            numeric: numeric.get(&b).cloned(),
        })
        .collect();
    let mut schema_changes = Vec::new();
    for (i, _) in before.iter().enumerate() {
        if !pairs.iter().any(|(b, _)| *b == i) && !ignored_b.contains(&i) {
            schema_changes.push(SchemaChange {
                kind: "removed".into(),
                column: label(before, i),
                position: i as u32 + 1,
            });
        }
    }
    for (i, _) in after.iter().enumerate() {
        if !pairs.iter().any(|(_, a)| *a == i) && !ignored_a.contains(&i) {
            schema_changes.push(SchemaChange {
                kind: "added".into(),
                column: label(after, i),
                position: i as u32 + 1,
            });
        }
    }
    Ok(Plan {
        key_names: key.iter().map(|(b, _)| label(before, *b)).collect(),
        key,
        fields,
        schema_changes,
        trim: profile.comparison.trim,
        case_sensitive: profile.comparison.case_sensitive,
        formula_mode: profile.comparison.formula_mode,
        duplicate_mode: profile.comparison.duplicate_mode,
    })
}

/// Header name, or `#N` when empty or duplicated.
pub fn label(headers: &[String], i: usize) -> String {
    let h = &headers[i];
    if h.is_empty() || headers.iter().filter(|x| *x == h).count() > 1 {
        format!("#{}", i + 1)
    } else {
        h.clone()
    }
}

/// Typed composite key: an ordered tuple of normalized cells. Never concatenated.
pub type Key = Vec<Cell>;

pub fn normalize(cell: &Cell, trim: bool, case_sensitive: bool) -> Cell {
    match cell {
        Cell::Text(s) => {
            let t = if trim { s.trim() } else { s.as_str() };
            let t = if case_sensitive {
                t.to_string()
            } else {
                t.to_lowercase()
            };
            if t.is_empty() {
                Cell::Empty
            } else {
                Cell::Text(t)
            }
        }
        other => other.clone(),
    }
}

pub fn key_of(
    row: &Row,
    cols: impl Iterator<Item = usize>,
    trim: bool,
    case_sensitive: bool,
) -> Key {
    cols.map(|c| normalize(row.get(c), trim, case_sensitive))
        .collect()
}

pub fn is_blank(key: &Key) -> bool {
    key.iter().any(Cell::is_empty)
}

/// Sampled collision preview (provisional; compare detects all collisions).
pub fn sample_collisions(before: &[Row], after: &[Row], plan: &Plan) -> Vec<Warning> {
    let mut out = Vec::new();
    for (side, rows, pick) in [("Before", before, 0usize), ("After", after, 1usize)] {
        let mut seen: std::collections::HashMap<Key, u32> = std::collections::HashMap::new();
        for r in rows {
            let k = plan.row_key(r, pick == 1);
            if plan.duplicate_mode.is_some() && !is_blank(&k) {
                continue;
            }
            if is_blank(&k) {
                out.push(Warning::new(
                    "blank-key",
                    format!("{side} row {} has a blank key (sample).", r.source_row),
                    Some(r.source_row),
                    None,
                ));
            } else if let Some(first) = seen.get(&k) {
                out.push(Warning::new(
                    "duplicate-key",
                    format!(
                        "{side} rows {first} and {} share a key (sample).",
                        r.source_row
                    ),
                    Some(r.source_row),
                    None,
                ));
            } else {
                seen.insert(k, r.source_row);
            }
        }
    }
    out
}

/// Parse a decimal with an explicit separator. No thousands separators, no locale guessing.
pub fn parse_decimal(s: &str, sep: char) -> Option<Decimal> {
    if s.is_empty() || (sep == ',' && s.contains('.')) {
        return None;
    }
    let s = if sep == ',' {
        s.replace(',', ".")
    } else {
        s.to_string()
    };
    if s.contains(['e', 'E']) {
        Decimal::from_scientific(&s).ok()
    } else {
        Decimal::from_str_exact(&s).ok()
    }
}
