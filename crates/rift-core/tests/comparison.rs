//! Golden fixtures, invariants and failure cases for rift-core.

use std::sync::Arc;

use rift_core::matching::{plan, Profile};
use rift_core::report::{md, SourceInfo};
use rift_core::{
    compare, example, read_table, Comparison, Control, Error, Filter, Format, Limits, ReadOptions,
    Report, Source, Status, Table,
};

fn src(name: &str, text: &str) -> Source {
    Source::Bytes {
        name: name.into(),
        data: Arc::new(text.as_bytes().to_vec()),
    }
}

fn table(name: &str, text: &str) -> Table {
    read_table(
        &src(name, text),
        &ReadOptions::default(),
        &Limits::default(),
        &Control::default(),
    )
    .unwrap()
}

fn run(before: &str, after: &str, profile: &Profile) -> Comparison {
    let (b, a) = (table("b.csv", before), table("a.csv", after));
    let p = plan(&b.headers, &a.headers, profile).unwrap();
    compare(&b, &a, &p, &Control::default()).unwrap()
}

fn blank() -> Profile {
    Profile {
        version: 1,
        name: "test".into(),
        key: vec![],
        column_map: Default::default(),
        ignore: vec![],
        comparison: Default::default(),
        sheets: vec![],
    }
}

fn keyed() -> Profile {
    Profile {
        key: vec!["Site".into(), "SKU".into()],
        ..blank()
    }
}

fn sources() -> Vec<SourceInfo> {
    ["Before", "After"]
        .iter()
        .zip([example::BEFORE_NAME, example::AFTER_NAME])
        .map(|(side, name)| SourceInfo {
            side: (*side).into(),
            name: name.into(),
            format: Format::Csv,
            sheet: None,
            header_row: 1,
        })
        .collect()
}

/// Swap a profile's direction: keys renamed through the map, map inverted.
fn reversed(p: &Profile) -> Profile {
    let mut r = p.clone();
    r.column_map = p
        .column_map
        .iter()
        .map(|(b, a)| (a.clone(), b.clone()))
        .collect();
    r.key = p.key.iter().map(|k| p.column_map[k].clone()).collect();
    r.ignore = p.ignore.iter().map(|k| p.column_map[k].clone()).collect();
    r.comparison.numeric = p
        .comparison
        .numeric
        .iter()
        .map(|(k, v)| (p.column_map[k].clone(), v.clone()))
        .collect();
    r
}

#[test]
fn example_matches_golden_rows_in_order() {
    let cmp = run(example::BEFORE_CSV, example::AFTER_CSV, &example::profile());
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/example/expected.json")).unwrap();
    assert_eq!(
        serde_json::to_value(&cmp.summary).unwrap(),
        expected["summary"]
    );
    let rows = expected["rows"].as_array().unwrap();
    assert_eq!(cmp.rows.len(), rows.len());
    for (got, want) in cmp.rows.iter().zip(rows) {
        let mut g = serde_json::to_value(got).unwrap();
        for c in g["changes"].as_array_mut().unwrap() {
            c.as_object_mut().unwrap().remove("reason");
        }
        assert_eq!(&g, want);
    }
}

#[test]
fn example_report_round_trips_through_json() {
    let profile = example::profile();
    let cmp = run(example::BEFORE_CSV, example::AFTER_CSV, &profile);
    let report = Report::build(&cmp, sources(), &profile, None);
    let json = report.to_json();
    let back = Report::from_json(&json).unwrap();
    assert_eq!(back, report);
    assert_eq!(back.to_json(), json);
    assert_eq!(back.scope.kind, "full");
    assert_eq!(back.rows.len(), 4);
}

#[test]
fn reversed_direction_swaps_additions_and_flips_values() {
    let p = example::profile();
    let fwd = run(example::BEFORE_CSV, example::AFTER_CSV, &p);
    let rev = run(example::AFTER_CSV, example::BEFORE_CSV, &reversed(&p));
    assert_eq!(rev.summary.added, fwd.summary.removed);
    assert_eq!(rev.summary.removed, fwd.summary.added);
    assert_eq!(rev.summary.unchanged, fwd.summary.unchanged);
    assert_eq!(rev.summary.modified, fwd.summary.modified);
    let m = rev
        .rows
        .iter()
        .find(|r| r.status == Status::Modified)
        .unwrap();
    assert_eq!(m.key, vec!["A", "001"]);
    assert_eq!(
        (m.changes[0].before.as_str(), m.changes[0].after.as_str()),
        ("3", "2")
    );
    assert_eq!(m.changes[0].field, "Quantity");
}

#[test]
fn permuted_rows_and_columns_add_no_changes() {
    let before =
        "Note,UnitPrice,SKU,Site,Qty\nend,5.00,002,A,1\nkeep,10.00,001,B,4\nold,10.00,001,A,2\n";
    let fwd = run(example::BEFORE_CSV, example::AFTER_CSV, &example::profile());
    let perm = run(before, example::AFTER_CSV, &example::profile());
    assert_eq!(perm.summary, fwd.summary);
    let keys = |c: &Comparison| {
        let mut v: Vec<_> = c
            .rows
            .iter()
            .map(|r| (r.key.clone(), r.status, r.changes.len()))
            .collect();
        v.sort();
        v
    };
    assert_eq!(keys(&perm), keys(&fwd));
}

#[test]
fn zero_tolerance_and_note_inclusion_add_changes() {
    let mut p = example::profile();
    p.comparison
        .numeric
        .get_mut("UnitPrice")
        .unwrap()
        .absolute_tolerance = "0".into();
    let cmp = run(example::BEFORE_CSV, example::AFTER_CSV, &p);
    let b = cmp.rows.iter().find(|r| r.key == ["B", "001"]).unwrap();
    assert_eq!(b.status, Status::Modified);
    assert_eq!(b.changes[0].field, "UnitPrice");
    assert!(b.changes[0].reason.contains("0.005"));

    let mut p = example::profile();
    p.ignore.clear();
    let cmp = run(example::BEFORE_CSV, example::AFTER_CSV, &p);
    assert_eq!(cmp.summary.changed_cells, 2);
    let b = cmp.rows.iter().find(|r| r.key == ["B", "001"]).unwrap();
    assert_eq!(b.changes[0].field, "Note");
    assert_eq!(
        (
            b.changes[0].before_cell.as_str(),
            b.changes[0].after_cell.as_str()
        ),
        ("E3", "E2")
    );
}

#[test]
fn duplicate_key_forms_one_unresolved_group() {
    let before = "Site,SKU,Qty,UnitPrice,Note\nA,001,2,10.00,old\nA,001,2,10.00,old\nB,001,4,10.00,keep\nA,002,1,5.00,end\n";
    let cmp = run(before, example::AFTER_CSV, &example::profile());
    let groups: Vec<_> = cmp
        .rows
        .iter()
        .filter(|r| r.status == Status::Unresolved)
        .collect();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].key, vec!["A", "001"]);
    assert_eq!(groups[0].before_rows, vec![2, 3]);
    assert_eq!(groups[0].after_rows, vec![4]);
    assert_eq!(cmp.summary.unresolved_groups, 1);
    assert_eq!(cmp.summary.unresolved_source_rows, 3);
    assert_eq!(cmp.summary.modified, 0);
}

#[test]
fn blank_keys_are_unresolved_never_paired_by_position() {
    let before = "Site,SKU,Qty,UnitPrice,Note\n,001,2,10.00,x\nB,,4,10.00,y\n";
    let after = "Site,SKU,Quantity,UnitPrice,Note\n,001,9,10.00,x\nB,,5,10.00,y\n";
    let cmp = run(before, after, &example::profile());
    assert_eq!(cmp.summary.unresolved_groups, 2);
    assert_eq!(cmp.summary.unresolved_source_rows, 4);
    assert!(cmp
        .rows
        .iter()
        .all(|r| r.reason.as_deref() == Some("blank key")));
}

#[test]
fn composite_keys_are_tuples_not_concatenations() {
    // ("a,b","c") and ("a","b,c") would collide if joined with a comma.
    let before = "K1,K2,V\n\"a,b\",c,1\na,\"b,c\",2\n";
    let after = "K1,K2,V\na,\"b,c\",2\n\"a,b\",c,1\n";
    let p = Profile {
        key: vec!["K1".into(), "K2".into()],
        ..blank()
    };
    let cmp = run(before, after, &p);
    assert_eq!(cmp.summary.unchanged, 2);
    assert_eq!(cmp.summary.unresolved_groups, 0);
}

#[test]
fn identifiers_are_not_trimmed_or_parsed() {
    let before = "K,V\n001,x\n";
    let after = "K,V\n1,x\n 001,x\n";
    let p = Profile {
        key: vec!["K".into()],
        ..blank()
    };
    let cmp = run(before, after, &p);
    assert_eq!((cmp.summary.removed, cmp.summary.added), (1, 2));
}

#[test]
fn csv_edge_cases_bom_crlf_quotes_semicolon_unicode() {
    let t = table(
        "x.csv",
        "\u{feff}Id;Name\r\n1;\"Zoë\r\nline two\"\r\n2;日本\r\n\r\n;\r\n",
    );
    assert_eq!(t.headers, vec!["Id", "Name"]);
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.rows[0].get(1).display(), "Zoë\r\nline two");
    assert_eq!(t.rows[1].source_row, 3);
    assert_eq!(t.rows[1].get(1).display(), "日本");
    assert!(t.warnings.iter().any(|w| w.code == "empty-rows"));
}

#[test]
fn tab_delimiter_and_leading_zeros() {
    let t = table("x.tsv", "Id\tCode\n1\t007\n");
    assert_eq!(t.rows[0].get(1).display(), "007");
}

#[test]
fn duplicate_headers_need_position_selection() {
    let before = "Id,Val,Val\n1,a,b\n";
    let b = table("b.csv", before);
    assert!(b.warnings.iter().any(|w| w.code == "duplicate-header"));
    let p = Profile {
        key: vec!["Id".into()],
        column_map: [("Id", "Id"), ("Val", "Val")]
            .map(|(a, b)| (a.into(), b.into()))
            .into(),
        ..blank()
    };
    let err = plan(&b.headers, &b.headers, &p).unwrap_err();
    assert!(
        err.to_string().contains("choose it by position (#2 or #3)"),
        "{err}"
    );
    let p = Profile {
        key: vec!["Id".into()],
        column_map: [("Id", "Id"), ("#2", "#3"), ("#3", "#2")]
            .map(|(a, b)| (a.into(), b.into()))
            .into(),
        ..blank()
    };
    let cmp = run(before, before, &p);
    assert_eq!(cmp.summary.modified, 1);
    assert_eq!(cmp.summary.changed_cells, 2);
}

#[test]
fn missing_columns_and_schema_changes() {
    let mut p = example::profile();
    p.column_map.insert("Missing".into(), "Quantity".into());
    p.column_map.insert("Qty".into(), "Note".into());
    let b = table("b.csv", example::BEFORE_CSV);
    let a = table("a.csv", example::AFTER_CSV);
    let err = plan(&b.headers, &a.headers, &p).unwrap_err();
    let Error::Mapping(errs) = err else { panic!() };
    assert!(errs
        .iter()
        .any(|e| e.contains("\"Missing\" was not found in Before")));
    assert!(errs.iter().any(|e| e.contains("mapped from both")));

    let mut p = example::profile();
    p.column_map.remove("UnitPrice");
    p.comparison.numeric.remove("UnitPrice");
    let cmp = run(example::BEFORE_CSV, example::AFTER_CSV, &p);
    assert_eq!(cmp.summary.schema_changes, 2);
    assert_eq!(cmp.schema_changes[0].kind, "removed");
    assert_eq!(cmp.schema_changes[1].kind, "added");
}

#[test]
fn blank_is_never_zero_and_incompatible_values_flagged() {
    let before = "K,N\na,0\nb,x\nc,\n";
    let after = "K,N\na,\nb,1\nc,\n";
    let mut p = Profile {
        key: vec!["K".into()],
        ..blank()
    };
    p.comparison.numeric.insert(
        "N".into(),
        rift_core::matching::NumericRule {
            decimal_separator: ".".into(),
            absolute_tolerance: "5".into(),
        },
    );
    let cmp = run(before, after, &p);
    assert_eq!(cmp.rows[0].changes[0].reason, "value became blank");
    assert!(cmp.rows[1].changes[0].reason.starts_with("incompatible"));
    assert_eq!(cmp.rows[2].status, Status::Unchanged);
}

#[test]
fn decimal_comma_rule() {
    let p = {
        let mut p = Profile {
            key: vec!["K".into()],
            ..blank()
        };
        p.comparison.numeric.insert(
            "N".into(),
            rift_core::matching::NumericRule {
                decimal_separator: ",".into(),
                absolute_tolerance: "0.01".into(),
            },
        );
        p
    };
    let cmp = run("K;N\na;1,005\n", "K;N\na;1,01\n", &p);
    assert_eq!(cmp.summary.unchanged, 1);
}

#[test]
fn identical_and_header_only_inputs() {
    let cmp = run(example::BEFORE_CSV, example::BEFORE_CSV, &keyed());
    assert_eq!(cmp.summary.unchanged, 3);
    assert_eq!(
        cmp.summary.added + cmp.summary.removed + cmp.summary.modified,
        0
    );
    let cmp = run("Site,SKU\n", "Site,SKU\n", &keyed());
    assert!(cmp.rows.is_empty());
}

#[test]
fn malformed_and_invalid_utf8_report_location() {
    let bad = Source::Bytes {
        name: "x.csv".into(),
        data: Arc::new(b"A,B\n1,\xff\n".to_vec()),
    };
    let err = read_table(
        &bad,
        &ReadOptions::default(),
        &Limits::default(),
        &Control::default(),
    )
    .unwrap_err();
    assert_eq!(
        err,
        Error::Parse {
            message: "Text is not valid UTF-8. Save the file as UTF-8 CSV and try again".into(),
            row: Some(2),
            column: Some(2)
        }
    );
    let empty = read_table(
        &src("e.csv", ""),
        &ReadOptions::default(),
        &Limits::default(),
        &Control::default(),
    )
    .unwrap_err();
    assert!(matches!(empty, Error::Parse { .. }));
    let ragged = table("r.csv", "A,B\n1,2,3\n4\n");
    assert_eq!(
        ragged
            .warnings
            .iter()
            .filter(|w| w.code == "field-count")
            .count(),
        2
    );
}

#[test]
fn limits_are_enforced() {
    let lim = Limits {
        max_source_bytes: 10,
        ..Limits::default()
    };
    let err = read_table(
        &src("x.csv", example::BEFORE_CSV),
        &ReadOptions::default(),
        &lim,
        &Control::default(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Limit(_)));
    let lim = Limits {
        max_field_bytes: 3,
        ..Limits::default()
    };
    let err = read_table(
        &src("x.csv", "A\nlong\n"),
        &ReadOptions::default(),
        &lim,
        &Control::default(),
    )
    .unwrap_err();
    assert!(err.to_string().contains("row 2, column 1"));
}

#[test]
fn header_row_selection() {
    let t = read_table(
        &src("x.csv", "title\nId,V\n1,a\n"),
        &ReadOptions {
            header_row: 2,
            ..Default::default()
        },
        &Limits::default(),
        &Control::default(),
    )
    .unwrap();
    assert_eq!(t.headers, vec!["Id", "V"]);
    assert_eq!(t.rows[0].source_row, 3);
}

#[test]
fn filters_never_change_counts_and_markdown_is_escaped() {
    let profile = example::profile();
    let cmp = run(example::BEFORE_CSV, example::AFTER_CSV, &profile);
    let f = Filter {
        statuses: vec![Status::Added],
        search: String::new(),
    };
    let r = Report::build(&cmp, sources(), &profile, Some(&f));
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.summary, cmp.summary);
    assert_eq!(r.scope.kind, "filtered");
    let none = Report::build(
        &cmp,
        sources(),
        &profile,
        Some(&Filter {
            statuses: vec![],
            search: "zzz".into(),
        }),
    );
    assert!(none.to_markdown().contains("No rows in this scope."));
    assert_eq!(md("<b>|*x*|</b>\n"), "&lt;b&gt;\\|\\*x\\*\\|&lt;/b&gt;<br>");
}

#[test]
fn unsupported_profile_version_is_readable() {
    let err = Profile::from_json(r#"{"version":2,"name":"x","key":["a"]}"#).unwrap_err();
    assert_eq!(
        err.to_string(),
        "Unsupported profile version 2. This RIFT reads version 1."
    );
}

#[test]
fn cancellation_stops_reading() {
    let flag = std::sync::atomic::AtomicBool::new(true);
    let ctl = Control {
        cancel: Some(&flag),
        progress: None,
    };
    let big = format!(
        "K,V\n{}",
        (0..10_000).map(|i| format!("{i},x\n")).collect::<String>()
    );
    assert_eq!(
        read_table(
            &src("x.csv", &big),
            &ReadOptions::default(),
            &Limits::default(),
            &ctl
        )
        .unwrap_err(),
        Error::Canceled
    );
}
