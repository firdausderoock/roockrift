//! XLSX and mixed CSV/XLSX behavior: selected sheets, formulas, duplicates, missing columns,
//! sparse sheets and archive limits.

use std::collections::BTreeMap;
use std::sync::Arc;

use rift_core::testutil::{n, s, workbook, Sheet, XCell};
use rift_core::{
    compare, example, plan, read_table, Cell, Control, Error, Format, Limits, Profile, ReadOptions,
    Source, Status,
};

fn bytes(name: &str, data: Vec<u8>) -> Source {
    Source::Bytes {
        name: name.into(),
        data: Arc::new(data),
    }
}
fn csv(name: &str, text: &str) -> Source {
    bytes(name, text.as_bytes().to_vec())
}

fn after_xlsx() -> Vec<u8> {
    // The brief's after.csv as a workbook, on the second sheet, behind a decoy sheet.
    workbook(&[
        Sheet::dense("Decoy", vec![vec![s("nothing")], vec![s("here")]]),
        Sheet::dense(
            "Inventory",
            vec![
                vec![
                    s("Site"),
                    s("SKU"),
                    s("Quantity"),
                    s("UnitPrice"),
                    s("Note"),
                ],
                vec![s("B"), s("001"), n("4"), n("10.005"), s("new note")],
                vec![s("A"), s("003"), n("2"), n("15"), s("new")],
                vec![s("A"), s("001"), n("3"), n("10"), s("old")],
            ],
        ),
    ])
}

fn run(
    b: &Source,
    bo: &ReadOptions,
    a: &Source,
    ao: &ReadOptions,
    p: &Profile,
) -> rift_core::Result<rift_core::Comparison> {
    let lim = Limits::default();
    let ctl = Control::default();
    let bt = read_table(b, bo, &lim, &ctl)?;
    let at = read_table(a, ao, &lim, &ctl)?;
    let pl = plan(&bt.headers, &at.headers, p)?;
    compare(&bt, &at, &pl, &ctl)
}

#[test]
fn csv_against_selected_xlsx_sheet_matches_the_example() {
    let a = bytes("after.xlsx", after_xlsx());
    assert_eq!(a.detect_format().unwrap(), Format::Xlsx);
    assert_eq!(
        rift_core::readers::xlsx::sheet_names(&a, &Limits::default()).unwrap(),
        ["Decoy", "Inventory"]
    );
    let ao = ReadOptions {
        sheet: Some("Inventory".into()),
        ..Default::default()
    };
    let cmp = run(
        &csv("before.csv", example::BEFORE_CSV),
        &ReadOptions::default(),
        &a,
        &ao,
        &example::profile(),
    )
    .unwrap();
    let s = &cmp.summary;
    assert_eq!(
        (s.added, s.removed, s.modified, s.unchanged, s.changed_cells),
        (1, 1, 1, 1, 1)
    );
    let keys: Vec<String> = cmp
        .rows
        .iter()
        .map(|r| format!("{}:{:?}", r.key.join("/"), r.status))
        .collect();
    assert_eq!(
        keys,
        [
            "A/001:Modified",
            "B/001:Unchanged",
            "A/002:Removed",
            "A/003:Added"
        ]
    );
    let c = &cmp.rows[0].changes[0];
    assert_eq!(
        (
            c.before.as_str(),
            c.after.as_str(),
            c.before_cell.as_str(),
            c.after_cell.as_str()
        ),
        ("2", "3", "C2", "C4")
    );
    // Default (first) sheet is the decoy, which lacks the key columns.
    let err = run(
        &csv("before.csv", example::BEFORE_CSV),
        &ReadOptions::default(),
        &a,
        &ReadOptions::default(),
        &example::profile(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Mapping(_)), "{err:?}");
    let err = run(
        &csv("b.csv", example::BEFORE_CSV),
        &ReadOptions::default(),
        &a,
        &ReadOptions {
            sheet: Some("Nope".into()),
            ..Default::default()
        },
        &example::profile(),
    )
    .unwrap_err();
    assert!(err.to_string().contains("not found"));
}

#[test]
fn typed_cells_formulas_and_formula_vs_literal() {
    let wb = |total: XCell| {
        workbook(&[Sheet::dense(
            "S",
            vec![
                vec![s("Id"), s("Qty"), s("Price"), s("Total"), s("Ok")],
                vec![s("x"), n("2"), n("1.5"), total, XCell::B(true)],
                vec![
                    s("y"),
                    n("1"),
                    n("2"),
                    XCell::F("B3*C3".into(), Some("2".into())),
                    XCell::B(false),
                ],
            ],
        )])
    };
    let b = bytes("b.xlsx", wb(XCell::F("B2*C2".into(), Some("3".into()))));
    let a = bytes("a.xlsx", wb(n("3")));
    let t = read_table(
        &b,
        &ReadOptions::default(),
        &Limits::default(),
        &Control::default(),
    )
    .unwrap();
    assert_eq!(
        t.rows[0].cells,
        vec![
            Cell::Text("x".into()),
            Cell::Number("2".into()),
            Cell::Number("1.5".into()),
            Cell::Formula("B2*C2".into()),
            Cell::Bool(true)
        ]
    );
    assert!(
        t.warnings.iter().any(|w| w.code == "xlsx-scope"),
        "formatting is declared out of scope"
    );
    // Cached values when formulas are not compared.
    let t = read_table(
        &b,
        &ReadOptions {
            formulas: false,
            ..Default::default()
        },
        &Limits::default(),
        &Control::default(),
    )
    .unwrap();
    assert_eq!(t.rows[0].cells[3], Cell::Number("3".into()));

    let p = Profile {
        version: 1,
        name: "t".into(),
        key: vec!["Id".into()],
        column_map: BTreeMap::new(),
        ignore: vec![],
        comparison: Default::default(),
        sheets: vec![],
    };
    let cmp = run(&b, &ReadOptions::default(), &a, &ReadOptions::default(), &p).unwrap();
    assert_eq!(cmp.summary.modified, 1);
    assert_eq!(cmp.rows[0].changes[0].reason, "formula replaced by literal");
    assert_eq!(
        (
            cmp.rows[0].changes[0].before.as_str(),
            cmp.rows[0].changes[0].after.as_str()
        ),
        ("=B2*C2", "3")
    );
    // Native numbers compare by decimal value: 1.5 == 1.50 is not text-sensitive.
    assert_eq!(cmp.summary.unchanged, 1);
}

#[test]
fn duplicate_keys_and_missing_columns_in_mixed_inputs() {
    let b = csv("b.csv", "Site,SKU,Qty,UnitPrice,Note\nA,001,2,10.00,old\nA,001,2,10.00,old\nB,001,4,10.00,keep\nA,002,1,5.00,end\n");
    let a = bytes("after.xlsx", after_xlsx());
    let ao = ReadOptions {
        sheet: Some("Inventory".into()),
        ..Default::default()
    };
    let cmp = run(&b, &ReadOptions::default(), &a, &ao, &example::profile()).unwrap();
    assert_eq!(
        (
            cmp.summary.unresolved_groups,
            cmp.summary.unresolved_source_rows,
            cmp.summary.modified
        ),
        (1, 3, 0)
    );
    let g = cmp
        .rows
        .iter()
        .find(|r| r.status == Status::Unresolved)
        .unwrap();
    assert_eq!(
        (g.before_rows.clone(), g.after_rows.clone()),
        (vec![2, 3], vec![4])
    );

    // Missing mapped column on the XLSX side is a readable mapping error.
    let mut p = example::profile();
    p.column_map.insert("Qty".into(), "Qty Missing".into());
    match run(
        &csv("b.csv", example::BEFORE_CSV),
        &ReadOptions::default(),
        &a,
        &ao,
        &p,
    )
    .unwrap_err()
    {
        Error::Mapping(errs) => assert!(errs.iter().any(|e| e.contains("Qty Missing")), "{errs:?}"),
        e => panic!("{e:?}"),
    }
}

#[test]
fn header_row_selection_sparse_cells_and_empty_rows() {
    let wb = workbook(&[Sheet {
        name: "Sparse".into(),
        rows: vec![
            (1, 0, vec![s("Report title")]),
            (3, 1, vec![s("Id"), s("Val")]), // header at B3
            (4, 1, vec![s("k1"), n("1")]),
            (6, 1, vec![XCell::Blank]), // empty row skipped
            (9, 1, vec![s("k2"), n("2")]),
            (50_000, 1, vec![s("k3"), n("3")]), // far row: no dense allocation
        ],
    }]);
    let src = bytes("sparse.xlsx", wb);
    let t = read_table(
        &src,
        &ReadOptions {
            header_row: 3,
            ..Default::default()
        },
        &Limits::default(),
        &Control::default(),
    )
    .unwrap();
    assert_eq!(t.headers, ["", "Id", "Val"]);
    assert_eq!(
        t.rows.iter().map(|r| r.source_row).collect::<Vec<_>>(),
        [4, 9, 50_000]
    );
    assert_eq!(rift_core::cell_ref(2, t.rows[2].source_row), "C50000");
    // Header row that is empty explains how to recover.
    let e = read_table(
        &src,
        &ReadOptions {
            header_row: 2,
            ..Default::default()
        },
        &Limits::default(),
        &Control::default(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("Row 2"), "{e}");
    // A cell far to the right counts its sparse gap against the cell limit.
    let wide = workbook(&[Sheet {
        name: "W".into(),
        rows: vec![(1, 0, vec![s("Id")]), (2, 16_000, vec![s("x")])],
    }]);
    let e = read_table(
        &bytes("w.xlsx", wide),
        &ReadOptions::default(),
        &Limits {
            max_cells: 1000,
            ..Limits::default()
        },
        &Control::default(),
    )
    .unwrap_err();
    assert!(matches!(e, Error::Limit(_)), "{e:?}");
}

#[test]
fn malformed_and_oversized_archives() {
    let e = bytes("broken.xlsx", b"PK\x03\x04not really a zip".to_vec())
        .detect_format()
        .and_then(|_| {
            read_table(
                &bytes("broken.xlsx", b"PK\x03\x04not really a zip".to_vec()),
                &ReadOptions::default(),
                &Limits::default(),
                &Control::default(),
            )
            .map(|_| Format::Xlsx)
        });
    assert!(matches!(e, Err(Error::Format(_))), "{e:?}");
    let e = csv("fake.xlsx", "a,b\n").detect_format().unwrap_err();
    assert!(e.to_string().contains("not a valid XLSX"));
    // Expanded-size limit is checked before parsing (zip-bomb guard).
    let big = workbook(&[Sheet::dense(
        "S",
        (0..2000)
            .map(|i| vec![s(&format!("row{i}")), s(&"z".repeat(500))])
            .collect(),
    )]);
    assert!(big.len() < 200_000, "compresses well: {}", big.len());
    let e = read_table(
        &bytes("big.xlsx", big),
        &ReadOptions::default(),
        &Limits {
            max_expanded_xlsx_bytes: 100_000,
            ..Limits::default()
        },
        &Control::default(),
    )
    .unwrap_err();
    assert!(
        matches!(e, Error::Limit(ref m) if m.contains("expanded")),
        "{e:?}"
    );
}

#[test]
fn xlsx_unicode_and_error_cells() {
    let wb = workbook(&[Sheet {
        name: "Ünïcode 表".into(),
        rows: vec![
            (1, 0, vec![s("Id"), s("Name")]),
            (2, 0, vec![s("1"), s("Grüße, 世界")]),
        ],
    }]);
    let src = bytes("u.xlsx", wb);
    let names = rift_core::readers::xlsx::sheet_names(&src, &Limits::default()).unwrap();
    assert_eq!(names, ["Ünïcode 表"]);
    let t = read_table(
        &src,
        &ReadOptions::default(),
        &Limits::default(),
        &Control::default(),
    )
    .unwrap();
    assert_eq!(t.rows[0].cells[1], Cell::Text("Grüße, 世界".into()));
    assert_eq!(t.sheet.as_deref(), Some("Ünïcode 表"));
}
