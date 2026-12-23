//! One comparable table per sheet. Coordinates remain absolute, including leading gaps.
mod detect;
use crate::{
    matching::{canonical, folded, label, parse_decimal},
    plan, Cell, Comparison, Control, DuplicateMode, Error, Limits, Plan, Profile, ReadOptions,
    Result, SheetLocator, Source, Table,
};
use detect::{Fields, Sheet};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct WorkbookOptions {
    pub before: ReadOptions,
    pub after: ReadOptions,
    pub profile: Option<Profile>,
}
impl Default for WorkbookOptions {
    fn default() -> Self {
        let auto = ReadOptions {
            header_row: 0,
            ..Default::default()
        };
        Self {
            before: auto.clone(),
            after: auto,
            profile: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct WorkbookComparison {
    pub pairs: Vec<SheetPair>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub skipped: Vec<SkippedSheet>,
}
#[derive(Debug)]
pub struct SheetPair {
    pub before: Table,
    pub after: Table,
    pub before_detection: Detection,
    pub after_detection: Detection,
    pub paired_by: &'static str,
    pub profile: Profile,
    pub plan: Plan,
    pub comparison: Comparison,
    pub header_fields: Vec<FieldDiff>,
    pub totals: Vec<FieldDiff>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detection {
    pub header_row: u32,
    pub start_column: u32,
    pub key_column: u32,
    pub mode: DuplicateMode,
    pub confidence: u8,
    pub reasons: Vec<String>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedSheet {
    pub before: Option<String>,
    pub after: Option<String>,
    pub reason: String,
    pub header_fields: Vec<FieldDiff>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDiff {
    pub field: String,
    pub before: Option<Cell>,
    pub after: Option<Cell>,
    pub changed: bool,
    pub delta: Option<String>,
}

fn fields(before: Fields, mut after: Fields) -> Vec<FieldDiff> {
    let diff = |field, b: Option<Cell>, a: Option<Cell>| {
        let numbers = match (&b, &a) {
            (Some(Cell::Number(x)), Some(Cell::Number(y))) => {
                parse_decimal(x, '.').zip(parse_decimal(y, '.'))
            }
            _ => None,
        };
        let changed = numbers.map_or_else(|| b != a, |(x, y)| x != y);
        let delta = numbers
            .and_then(|(x, y)| y.checked_sub(x))
            .map(|d| d.normalize().to_string());
        FieldDiff {
            field,
            before: b,
            after: a,
            changed,
            delta,
        }
    };
    let mut out = Vec::new();
    for (name, v) in before {
        let key = canonical(&name);
        let a = after
            .iter()
            .position(|(h, _)| canonical(h) == key)
            .map(|i| after.remove(i).1);
        out.push(diff(name, Some(v), a));
    }
    out.extend(after.into_iter().map(|(h, v)| diff(h, None, Some(v))));
    out
}
fn sheet_name(s: &str) -> String {
    let name = s.trim();
    let name = name
        .split_once('_')
        .filter(|(n, _)| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        .map_or(name, |(_, tail)| tail);
    folded(name).replace(' ', "")
}
fn icon(s: &Sheet) -> Option<String> {
    s.fields
        .iter()
        .find(|(h, _)| canonical(h) == "iconid")
        .map(|(_, c)| folded(&c.display()))
}

fn auto_map(b: &[String], a: &[String]) -> BTreeMap<String, String> {
    let unique = |headers: &[String]| {
        let mut map = BTreeMap::new();
        for (i, h) in headers
            .iter()
            .enumerate()
            .filter(|(_, h)| !h.trim().is_empty())
        {
            map.entry(canonical(h))
                .and_modify(|v| *v = None)
                .or_insert(Some(i));
        }
        map
    };
    let after = unique(a);
    unique(b)
        .into_iter()
        .filter_map(|(h, i)| Some((label(b, i?), label(a, after.get(&h).copied().flatten()?))))
        .collect()
}

fn compare_pair(
    mut b: Sheet,
    mut a: Sheet,
    paired_by: &'static str,
    settings: Option<&Profile>,
    ctl: &Control,
) -> Result<SheetPair> {
    let mut profile = settings.cloned().unwrap_or_else(|| Profile {
        version: 1,
        name: "Detected".into(),
        key: vec![],
        column_map: BTreeMap::new(),
        ignore: vec![],
        comparison: Default::default(),
        sheets: vec![],
    });
    // A chosen header row travels with the pair profile so a saved profile reproduces it.
    // ponytail: keyed by the Before sheet name; an After sheet with another name detects again.
    if b.manual || a.manual {
        let sheet = b.table.sheet.clone();
        let name = sheet.as_deref().map(sheet_name);
        profile
            .sheets
            .retain(|l| l.sheet.as_deref().map(sheet_name) != name);
        let (hb, ha) = (b.table.header_row, a.table.header_row);
        profile.sheets.push(SheetLocator {
            sheet,
            header_row: hb,
            after_header_row: (ha != hb).then_some(ha),
        });
    }
    let mode = *profile.comparison.duplicate_mode.get_or_insert_default();
    let manual_key = !profile.key.is_empty();
    let bh = &b.table.headers;
    let ah = &a.table.headers;
    if !manual_key {
        let col = b
            .key
            .ok_or_else(|| Error::Mapping(vec!["Select a key column".into()]))?;
        profile.key.push(label(bh, col));
    }
    if profile.column_map.is_empty() {
        profile.column_map = auto_map(bh, ah);
        if !manual_key {
            if let Some(i) = a.key {
                let target = label(ah, i);
                if !profile.column_map.values().any(|v| v == &target) {
                    profile
                        .column_map
                        .entry(profile.key[0].clone())
                        .or_insert(target);
                }
            }
        }
    }
    let mut plan = plan(bh, ah, &profile)?;
    plan.schema_changes.retain(|c| {
        c.position as usize
            > if c.kind == "removed" {
                b.start
            } else {
                a.start
            }
    });
    let (bk, ak) = plan.key[0];
    let detection = |s: &Sheet, k: usize| Detection {
        header_row: s.table.header_row,
        start_column: s.start as u32 + 1,
        key_column: k as u32 + 1,
        mode,
        confidence: s.confidence,
        reasons: vec![
            s.reason.clone(),
            if manual_key {
                "Profile key".into()
            } else {
                format!("Key: {}", s.table.headers[k])
            },
        ],
    };
    let before_detection = detection(&b, bk);
    let after_detection = detection(&a, ak);
    for (h, _) in &mut a.totals {
        if let Some(f) = plan.fields.iter().find(|f| f.after_name == *h) {
            *h = f.before_name.clone();
        }
    }
    let comparison = crate::diff::compare_owned(&mut b.table, &mut a.table, &plan, ctl)?;
    Ok(SheetPair {
        before: b.table,
        after: a.table,
        before_detection,
        after_detection,
        profile,
        plan,
        comparison,
        paired_by,
        header_fields: fields(b.fields, a.fields),
        totals: fields(b.totals, a.totals),
    })
}

pub fn compare_workbooks(
    before: &Source,
    after: &Source,
    options: &WorkbookOptions,
    limits: &Limits,
    ctl: &Control,
) -> Result<WorkbookComparison> {
    let profile = options.profile.as_ref();
    let mut out = WorkbookComparison::default();
    let mut b = detect::read(before, &options.before, profile, false, limits, ctl)?;
    let mut a = detect::read(after, &options.after, profile, true, limits, ctl)?;
    for side in 0..2 {
        let (left, right) = if side == 0 {
            (&mut b, &mut a)
        } else {
            (&mut a, &mut b)
        };
        while let Some(i) = left.iter().position(|s| s.table.headers.is_empty()) {
            let s = left.remove(i);
            let name = sheet_name(&s.name);
            let other = right
                .iter()
                .position(|t| t.table.headers.is_empty() && sheet_name(&t.name) == name)
                .map(|j| right.remove(j));
            let mut skipped = SkippedSheet {
                before: Some(s.name),
                after: other.as_ref().map(|t| t.name.clone()),
                reason: s.reason,
                header_fields: fields(s.fields, other.map(|t| t.fields).unwrap_or_default()),
            };
            if side == 1 {
                std::mem::swap(&mut skipped.before, &mut skipped.after);
                for f in &mut skipped.header_fields {
                    std::mem::swap(&mut f.before, &mut f.after);
                }
            }
            out.skipped.push(skipped);
        }
    }
    let mut pairs: Vec<_> = (0..b.len()).map(|_| None).collect();
    let mut right: Vec<_> = a.into_iter().map(Some).collect();
    // Reserve all stronger matches before spending any sheet on a positional fallback.
    let keys = |s: &Sheet| (sheet_name(&s.name), icon(s));
    let left_keys: Vec<_> = b.iter().map(keys).collect();
    let right_keys: Vec<_> = right.iter().flatten().map(keys).collect();
    for reason in [
        "name + icon ID",
        "name",
        "signature + icon ID",
        "signature",
        "position",
    ] {
        for (i, s) in b.iter().enumerate() {
            ctl.check()?;
            if pairs[i].is_some() {
                continue;
            }
            let (name, id) = &left_keys[i];
            let j = right
                .iter()
                .zip(&right_keys)
                .position(|(opt, (other, other_id))| {
                    let same_id = id.is_some() && id == other_id;
                    opt.as_ref().is_some_and(|t| match reason {
                        "name + icon ID" => name == other && same_id,
                        "name" => name == other,
                        "signature + icon ID" => s.signature == t.signature && same_id,
                        "signature" => s.signature == t.signature,
                        _ => true,
                    })
                });
            if let Some(j) = j {
                let paired_by = if reason.starts_with("name") {
                    "name"
                } else {
                    reason
                };
                pairs[i] = right[j].take().map(|t| (t, paired_by));
            }
        }
    }
    for (s, pair) in b.into_iter().zip(pairs) {
        if let Some((t, reason)) = pair {
            out.pairs.push(compare_pair(s, t, reason, profile, ctl)?);
        } else {
            out.removed.push(s.name);
        }
    }
    out.added = right.into_iter().flatten().map(|s| s.name).collect();
    Ok(out)
}
