//! Deterministic comparison: hash join on typed keys, stable order, full counts.

use std::collections::HashMap;

use crate::matching::{
    canonical, is_blank, normalize, parse_decimal, FieldPlan, FormulaMode, Key, Plan,
};
use crate::model::{cell_ref, Cell, Change, Comparison, RowResult, Status, Summary, Table};
use crate::{Control, Result};

const CHECK_EVERY: usize = 8192;

/// Compare two tables with a validated plan.
pub fn compare(before: &Table, after: &Table, plan: &Plan, ctl: &Control) -> Result<Comparison> {
    if plan.duplicate_mode == Some(crate::DuplicateMode::Aggregate) {
        return compare_owned(&mut before.clone(), &mut after.clone(), plan, ctl);
    }
    join(before, after, plan, ctl)
}

pub(crate) fn compare_owned(
    before: &mut Table,
    after: &mut Table,
    plan: &Plan,
    ctl: &Control,
) -> Result<Comparison> {
    use crate::DuplicateMode;
    if plan.duplicate_mode != Some(DuplicateMode::Aggregate) {
        return join(before, after, plan, ctl);
    }
    let amounts: Vec<_> = plan
        .fields
        .iter()
        .filter(|f| {
            matches!(
                canonical(&f.before_name).as_str(),
                "qty" | "extendedprice" | "amount" | "total"
            )
        })
        .collect();
    let mut groups: HashMap<Key, [Vec<usize>; 2]> = HashMap::new();
    for (side, table) in [(&*before), (&*after)].iter().enumerate() {
        for (i, r) in table.rows.iter().enumerate() {
            if i % CHECK_EVERY == 0 {
                ctl.check()?;
            }
            let k = plan.row_key(r, side == 1);
            if !is_blank(&k) {
                groups.entry(k).or_default()[side].push(i);
            }
        }
    }
    let mut sources = [HashMap::new(), HashMap::new()];
    let mut drop_rows = [
        vec![false; before.rows.len()],
        vec![false; after.rows.len()],
    ];
    let mut fallback = false;
    for (i, [bs, as_]) in groups.into_values().enumerate() {
        if i % CHECK_EVERY == 0 {
            ctl.check()?;
        }
        if bs.len() < 2 && as_.len() < 2 {
            continue;
        }
        let totals = |table: &Table, ids: &[usize], right: bool| -> Option<Vec<(usize, Cell)>> {
            if amounts.is_empty() {
                return None;
            }
            amounts
                .iter()
                .map(|f| {
                    let col = if right { f.after } else { f.before };
                    let sum = ids
                        .iter()
                        .try_fold(rust_decimal::Decimal::ZERO, |acc, &idx| {
                            let Cell::Number(v) = table.rows[idx].get(col) else {
                                return None;
                            };
                            acc.checked_add(parse_decimal(v, '.')?)
                        })?;
                    Some((col, Cell::Number(sum.normalize().to_string())))
                })
                .collect()
        };
        let (Some(b), Some(a)) = (totals(before, &bs, false), totals(after, &as_, true)) else {
            fallback = true;
            continue;
        };
        for (side, (table, ids, sums)) in [(&mut *before, bs, b), (&mut *after, as_, a)]
            .into_iter()
            .enumerate()
        {
            let Some(&first) = ids.first() else { continue };
            sources[side].insert(
                table.rows[first].source_row,
                ids.iter()
                    .map(|&idx| table.rows[idx].source_row)
                    .collect::<Vec<_>>(),
            );
            for &idx in &ids[1..] {
                drop_rows[side][idx] = true;
            }
            // Rates and descriptions belong to individual occurrences, not to the sum.
            let cells = &mut table.rows[first].cells;
            for field in &plan.fields {
                let col = if side == 0 { field.before } else { field.after };
                if let Some(cell) = cells.get_mut(col) {
                    *cell = Cell::Empty;
                }
            }
            for (col, value) in sums {
                cells[col] = value;
            }
        }
    }
    for (table, skip) in [(&mut *before), (&mut *after)].into_iter().zip(drop_rows) {
        let mut skip = skip.into_iter();
        table.rows.retain(|_| !skip.next().unwrap());
    }
    let mut c = join(before, after, plan, ctl)?;
    if fallback {
        c.warnings.push(crate::Warning::new(
            "aggregate-fallback",
            "Some parts lack summable native amounts; matched their occurrences instead.",
            None,
            None,
        ));
    }
    for row in &mut c.rows {
        if let Some(ids) = row.before_row.and_then(|r| sources[0].remove(&r)) {
            row.before_rows = ids;
        }
        if let Some(ids) = row.after_row.and_then(|r| sources[1].remove(&r)) {
            row.after_rows = ids;
        }
    }
    Ok(c)
}

fn join(before: &Table, after: &Table, plan: &Plan, ctl: &Control) -> Result<Comparison> {
    ctl.check()?;
    let bkeys: Vec<Key> = before.rows.iter().map(|r| plan.row_key(r, false)).collect();
    let akeys: Vec<Key> = after.rows.iter().map(|r| plan.row_key(r, true)).collect();
    ctl.check()?;
    let bidx = index(&bkeys);
    let aidx = index(&akeys);
    ctl.report("indexing", (bkeys.len() + akeys.len()) as u64);

    let mut rows = Vec::new();
    let mut s = Summary::default();
    let auto = plan.duplicate_mode.is_some();
    let mut matches = vec![None; before.rows.len()];
    let mut used = vec![false; after.rows.len()];
    let all_fields: Vec<_> = plan.fields.iter().collect();
    let ties: Vec<_> = plan
        .fields
        .iter()
        .filter(|f| matches!(canonical(&f.before_name).as_str(), "qty" | "description"))
        .collect();
    let descriptions: Vec<_> = ties
        .iter()
        .copied()
        .filter(|f| canonical(&f.before_name) == "description")
        .collect();
    let display = |k: &Key, i: usize, right: bool| {
        if !auto {
            return k.iter().map(Cell::display).collect::<Vec<_>>();
        }
        plan.key
            .iter()
            .map(|&(b, a)| {
                if right {
                    after.rows[i].get(a)
                } else {
                    before.rows[i].get(b)
                }
                .display()
            })
            .collect()
    };
    let src = |t: &Table, idx: &[usize]| {
        idx.iter()
            .map(|&i| t.rows[i].source_row)
            .collect::<Vec<_>>()
    };

    for (i, k) in bkeys.iter().enumerate() {
        if i % CHECK_EVERY == 0 {
            ctl.check()?;
            ctl.report("comparing", i as u64);
        }
        let bs = &bidx[k];
        let a = aidx.get(k).map(Vec::as_slice).unwrap_or_default();
        let repeated = bs.len() > 1 || a.len() > 1;
        if is_blank(k) || (!auto && repeated) {
            if bs[0] != i {
                continue;
            }
            rows.push(unresolved(
                display(k, i, false),
                is_blank(k),
                src(before, bs),
                src(after, a),
            ));
            s.unresolved_groups += 1;
            s.unresolved_source_rows += (bs.len() + a.len()) as u64;
            continue;
        }
        if bs[0] == i && !a.is_empty() {
            if !repeated {
                matches[i] = Some(a[0]);
                used[a[0]] = true;
            } else {
                // Reserve unchanged occurrences first so an insertion cannot shift every duplicate.
                for cols in [&all_fields[..], &ties, &descriptions, &[]] {
                    ctl.check()?;
                    let mut slots: HashMap<Vec<&Cell>, Vec<usize>> = HashMap::new();
                    for &j in a.iter().rev() {
                        if !used[j] {
                            let key = cols.iter().map(|f| after.rows[j].get(f.after)).collect();
                            slots.entry(key).or_default().push(j);
                        }
                    }
                    for &b in bs {
                        if matches[b].is_some() {
                            continue;
                        }
                        let key: Vec<_> =
                            cols.iter().map(|f| before.rows[b].get(f.before)).collect();
                        if let Some(j) = slots.get_mut(&key).and_then(Vec::pop) {
                            matches[b] = Some(j);
                            used[j] = true;
                        }
                    }
                }
            }
        }
        let br = &before.rows[i];
        let key = display(k, i, false);
        match matches[i] {
            None => {
                s.removed += 1;
                rows.push(simple(key, Status::Removed, Some(br.source_row), None));
            }
            Some(j) => {
                let ar = &after.rows[j];
                let changes: Vec<Change> = plan
                    .fields
                    .iter()
                    .filter_map(|f| {
                        let (b, a) = (br.get(f.before), ar.get(f.after));
                        diff_cell(b, a, f, plan).map(|reason| Change {
                            field: f.before_name.clone(),
                            before: b.display(),
                            after: a.display(),
                            before_cell: cell_ref(f.before, br.source_row),
                            after_cell: cell_ref(f.after, ar.source_row),
                            reason,
                        })
                    })
                    .collect();
                let status = if changes.is_empty() {
                    Status::Unchanged
                } else {
                    Status::Modified
                };
                if changes.is_empty() {
                    s.unchanged += 1;
                } else {
                    s.modified += 1;
                    s.changed_cells += changes.len() as u64;
                }
                let mut r = simple(key, status, Some(br.source_row), Some(ar.source_row));
                r.changes = changes;
                rows.push(r);
            }
        }
    }
    for (j, k) in akeys.iter().enumerate() {
        if j % CHECK_EVERY == 0 {
            ctl.check()?;
        }
        if used[j] {
            continue;
        }
        let as_ = &aidx[k];
        if is_blank(k) || (!auto && (as_.len() > 1 || bidx.contains_key(k))) {
            if as_[0] != j || bidx.contains_key(k) {
                continue;
            }
            rows.push(unresolved(
                display(k, j, true),
                is_blank(k),
                Vec::new(),
                src(after, as_),
            ));
            s.unresolved_groups += 1;
            s.unresolved_source_rows += as_.len() as u64;
        } else {
            s.added += 1;
            rows.push(simple(
                display(k, j, true),
                Status::Added,
                None,
                Some(after.rows[j].source_row),
            ));
        }
    }
    s.schema_changes = plan.schema_changes.len() as u64;
    ctl.report("done", rows.len() as u64);
    let mut warnings = before.warnings.clone();
    warnings.extend(after.warnings.iter().cloned());
    Ok(Comparison {
        summary: s,
        schema_changes: plan.schema_changes.clone(),
        rows,
        warnings,
        fields: plan
            .fields
            .iter()
            .map(|f| (f.before_name.clone(), f.after_name.clone()))
            .collect(),
        key_fields: plan.key_names.clone(),
    })
}

fn index(keys: &[Key]) -> HashMap<&Key, Vec<usize>> {
    let mut m: HashMap<&Key, Vec<usize>> = HashMap::with_capacity(keys.len());
    for (i, k) in keys.iter().enumerate() {
        m.entry(k).or_default().push(i);
    }
    m
}

fn simple(
    key: Vec<String>,
    status: Status,
    before_row: Option<u32>,
    after_row: Option<u32>,
) -> RowResult {
    RowResult {
        key,
        status,
        before_row,
        after_row,
        changes: Vec::new(),
        reason: None,
        before_rows: Vec::new(),
        after_rows: Vec::new(),
    }
}

fn unresolved(
    key: Vec<String>,
    blank: bool,
    before_rows: Vec<u32>,
    after_rows: Vec<u32>,
) -> RowResult {
    RowResult {
        key,
        status: Status::Unresolved,
        before_row: before_rows.first().copied(),
        after_row: after_rows.first().copied(),
        changes: Vec::new(),
        reason: Some(if blank { "blank key" } else { "duplicate key" }.into()),
        before_rows,
        after_rows,
    }
}

/// `None` when equal under the plan, otherwise the reason for the difference.
pub fn diff_cell(b: &Cell, a: &Cell, f: &FieldPlan, plan: &Plan) -> Option<String> {
    let (bf, af) = (matches!(b, Cell::Formula(_)), matches!(a, Cell::Formula(_)));
    if plan.formula_mode == FormulaMode::Expression && bf != af {
        return Some(
            if bf {
                "formula replaced by literal"
            } else {
                "literal replaced by formula"
            }
            .into(),
        );
    }
    if bf && af {
        return (b != a).then(|| "formula expression changed".into());
    }
    if let Some(num) = &f.numeric {
        if b.is_empty() && a.is_empty() {
            return None;
        }
        if b.is_empty() != a.is_empty() {
            return Some(
                if b.is_empty() {
                    "blank became a value"
                } else {
                    "value became blank"
                }
                .into(),
            );
        }
        let (bs, as_) = (b.display(), a.display());
        let (bs, as_) = if plan.trim {
            (bs.trim().to_string(), as_.trim().to_string())
        } else {
            (bs, as_)
        };
        let sep = |c: &Cell| {
            if matches!(c, Cell::Number(_)) {
                '.'
            } else {
                num.separator
            }
        };
        return match (parse_decimal(&bs, sep(b)), parse_decimal(&as_, sep(a))) {
            (Some(x), Some(y)) => match x.checked_sub(y).map(|d| d.abs()) {
                Some(d) if d <= num.tolerance => None,
                Some(d) => Some(format!(
                    "numeric difference {} exceeds tolerance {}",
                    d.normalize(),
                    num.tolerance.normalize()
                )),
                None => Some("numeric values out of range".into()),
            },
            _ if bs == as_ => None,
            _ => Some("incompatible values: not a number under the numeric rule".into()),
        };
    }
    if let (Cell::Number(x), Cell::Number(y)) = (b, a) {
        return match (parse_decimal(x, '.'), parse_decimal(y, '.')) {
            (Some(p), Some(q)) => (p != q).then(|| "number changed".into()),
            _ => (x != y).then(|| "number changed".into()),
        };
    }
    let (nb, na) = (
        normalize(&Cell::Text(b.display()), plan.trim, plan.case_sensitive),
        normalize(&Cell::Text(a.display()), plan.trim, plan.case_sensitive),
    );
    if nb == na {
        None
    } else if b.is_empty() {
        Some("blank became a value".into())
    } else if a.is_empty() {
        Some("value became blank".into())
    } else {
        Some("text changed".into())
    }
}

/// Convenience for tests and the shell: read nothing, just ensure Status ordering helpers exist.
pub fn status_label(s: Status) -> &'static str {
    match s {
        Status::Added => "added",
        Status::Removed => "removed",
        Status::Modified => "modified",
        Status::Unchanged => "unchanged",
        Status::Unresolved => "unresolved",
    }
}
