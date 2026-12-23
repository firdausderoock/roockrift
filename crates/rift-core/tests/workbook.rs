use rift_core::*;
#[path = "../examples/boq/mod.rs"]
mod boq;

fn auto(b: &Source, a: &Source, opts: &WorkbookOptions) -> WorkbookComparison {
    compare_workbooks(b, a, opts, &Limits::default(), &Control::default()).unwrap()
}

#[test]
fn detects_offset_boq_and_replays_profile() {
    let b = bytes("b.xlsx", boq::list(false));
    let a = bytes("a.xlsx", boq::list(true));
    let mut opts = WorkbookOptions::default();
    let result = auto(&b, &a, &opts);
    let pair = &result.pairs[0];
    let d = &pair.before_detection;
    assert_eq!(
        (d.header_row, d.start_column, d.key_column, d.mode),
        (5, 2, 2, DuplicateMode::Occurrence)
    );
    let c = &pair.comparison;
    assert_eq!(
        (
            c.summary.modified,
            c.summary.unchanged,
            c.summary.schema_changes
        ),
        (1, 2, 0)
    );
    assert_eq!(c.rows[2].changes[0].before_cell, "C8");
    assert_eq!(c.rows[1].key, ["FX-81      X2"]);
    let mut profile = Profile::from_json(&pair.profile.to_json()).unwrap();
    profile.comparison.duplicate_mode = Some(DuplicateMode::Aggregate);
    opts.profile = Some(profile);
    let result = auto(&b, &a, &opts);
    let p = &result.pairs[0];
    assert_eq!(p.comparison.rows.len(), 2);
    assert_eq!(p.comparison.rows[0].changes[0].before, "5");
    assert_eq!(p.after.rows[0].get(2).display(), "6");
}

#[test]
fn config_skips_summary_but_keeps_metadata_and_compares_totals() {
    let b = bytes("b.xlsx", boq::config(false));
    let a = bytes("a.xlsx", boq::config(true));
    let result = auto(&b, &a, &WorkbookOptions::default());
    assert_eq!(result.pairs.len(), 2);
    let skipped = &result.skipped[0];
    assert_eq!(skipped.before.as_deref(), Some("Summary"));
    assert!(skipped
        .header_fields
        .iter()
        .any(|f| f.field == "Export Date" && f.changed));
    let p = &result.pairs[0];
    assert_eq!(p.paired_by, "name");
    assert_eq!(p.after.sheet.as_deref(), Some("01_server Alpha"));
    assert_eq!(
        (p.before.header_row, p.before.rows.len(), p.after.rows.len()),
        (10, 3, 4)
    );
    assert_eq!(p.before_detection.key_column, 1);
    assert_eq!(p.totals[0].delta.as_deref(), Some("20"));
    let c = &p.comparison.summary;
    assert_eq!(
        (
            c.added,
            c.removed,
            c.modified,
            c.unchanged,
            c.unresolved_groups
        ),
        (2, 1, 1, 1, 0)
    );
    assert_eq!(result.pairs[1].comparison.summary.unchanged, 3);
}

fn bytes(name: &str, data: Vec<u8>) -> Source {
    Source::Bytes {
        name: name.into(),
        data: data.into(),
    }
}
fn csv(text: &str) -> Source {
    bytes("list.csv", text.as_bytes().to_vec())
}
use rift_core::testutil::{n, s, workbook, Sheet};

#[test]
fn aggregate_sums_native_amounts_not_rates_or_csv_text() {
    let p = Profile::from_json(
        r#"{"version":1,"name":"Parts","key":["SKU"],"comparison":{"duplicateMode":"aggregate"}}"#,
    )
    .unwrap();
    let wb = |qty: &str, price: &str| {
        bytes(
            "parts.xlsx",
            workbook(&[Sheet::dense(
                "Data",
                vec![
                    vec![s("SKU"), s("Qty"), s("Unit Price"), s("Extended Price")],
                    vec![s("A1"), n("1"), n("0.1"), n("0.1")],
                    vec![s("a1"), n(qty), n("0.1"), n(price)],
                ],
            )]),
        )
    };
    let run = |b: &Source, a: &Source| {
        let read = |src| {
            read_table(
                src,
                &ReadOptions::default(),
                &Limits::default(),
                &Control::default(),
            )
            .unwrap()
        };
        let (b, a) = (read(b), read(a));
        compare(
            &b,
            &a,
            &plan(&b.headers, &a.headers, &p).unwrap(),
            &Control::default(),
        )
        .unwrap()
    };
    let c = run(&wb("2", "0.2"), &wb("3", "0.3"));
    assert_eq!(c.rows.len(), 1);
    assert_eq!(c.rows[0].before_rows, [2, 3]);
    assert_eq!(c.rows[0].changes[0].before, "3");
    assert_eq!(c.rows[0].changes[1].after, "0.4");
    let c = run(&csv("SKU,Qty\nP,01\nP,2\n"), &csv("SKU,Qty\nP,1\nP,2\n"));
    assert_eq!((c.summary.modified, c.summary.unchanged), (1, 1));
}

#[test]
fn profile_occurrences_keep_source_values_and_pair_reordered_duplicates() {
    let profile = Profile::from_json(
        r#"{"version":1,"name":"Parts","key":["SKU"],"comparison":{"duplicateMode":"occurrence"}}"#,
    )
    .unwrap();
    let read = |text| {
        read_table(
            &csv(text),
            &ReadOptions::default(),
            &Limits::default(),
            &Control::default(),
        )
        .unwrap()
    };
    let b = read(
        "SKU,Qty,Description\n Fa1   X ,1,Bay\nB2,4,Bay\nFA1 X,2,Shelf\nFA1 X,2,Bay\n,3,Blank\n",
    );
    let a=read("SKU,Qty,Description\nfa1 X,2,Bay\nFA1 X,3,Shelf\nB2,4,bay\nfa1 x,1,Bay\nFA1 X,4,Other\n,3,Blank\n");
    let p = plan(&b.headers, &a.headers, &profile).unwrap();
    let c = compare(&b, &a, &p, &Control::default()).unwrap();
    assert_eq!(c.rows[0].key, [" Fa1   X "]);
    assert_eq!(
        c.rows
            .iter()
            .map(|r| r.after_row.unwrap())
            .collect::<Vec<_>>(),
        [5, 4, 3, 2, 7, 6]
    );
    assert_eq!(c.summary.modified, 2);
    assert_eq!(c.summary.unchanged, 2);
    assert_eq!(c.summary.unresolved_groups, 1);
    assert_eq!(c.summary.added, 1);
}
