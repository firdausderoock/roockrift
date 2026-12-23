use rift_core::testutil::{n, s, workbook, Sheet};
use rift_core::*;

fn xlsx(sheets: &[Sheet]) -> Source {
    Source::Bytes {
        name: "example.xlsx".into(),
        data: workbook(sheets).into(),
    }
}
fn csv(text: &str) -> Source {
    Source::Bytes {
        name: "other.csv".into(),
        data: text.as_bytes().to_vec().into(),
    }
}
fn run(b: &Source, a: &Source) -> WorkbookComparison {
    compare_workbooks(
        b,
        a,
        &WorkbookOptions::default(),
        &Limits::default(),
        &Control::default(),
    )
    .unwrap()
}
fn parts(name: &str, id: &str) -> Sheet {
    Sheet::dense(
        name,
        vec![
            vec![s("Icon ID:"), s(id)],
            vec![s("Part Number"), s("Qty")],
            vec![s("P1"), n("1")],
        ],
    )
}

#[test]
fn reserves_names_and_icon_ids_before_position_and_lists_extras() {
    let b = xlsx(&[
        parts("Old", "X"),
        parts("1_ A A", "Y"),
        parts("Extra", "Z"),
        Sheet::dense("Readme", vec![vec![s("Only text")]]),
    ]);
    let a = xlsx(&[parts("02_aa", "X"), parts("New", "X")]);
    let result = run(&b, &a);
    assert_eq!(result.pairs[0].paired_by, "signature + icon ID");
    assert_eq!(result.pairs[0].after.sheet.as_deref(), Some("New"));
    assert_eq!(result.pairs[1].paired_by, "name");
    assert!(result.pairs[1].header_fields[0].changed);
    assert_eq!(result.removed, ["Extra"]);
    assert_eq!(result.skipped[0].before.as_deref(), Some("Readme"));
    assert!(!result.skipped[0].reason.is_empty());
    let reversed = run(&a, &b);
    assert_eq!(reversed.added, ["Extra"]);
    assert_eq!(reversed.skipped[0].after.as_deref(), Some("Readme"));
}

#[test]
fn mixed_formats_synonyms_unmatched_columns_and_no_implicit_text_numbers() {
    let b=csv("SKU,Quantity,Description,Unit Price,Ext Price,Notes\nP1,01,Part,2,2,ok\nSubtotal,,,,2,\nOther,1,no,1,1,no\n");
    let a = xlsx(&[Sheet::dense(
        "Parts",
        vec![
            vec![
                s("Product #"),
                s("Qty"),
                s("Product Description"),
                s("Unit Price(IDR)"),
                s("Extended Price(IDR)"),
            ],
            vec![s("p1"), n("1"), s("Part"), n("2"), n("2")],
            vec![s("Grand Total"), s(""), s(""), s(""), n("2")],
        ],
    )]);
    let result = run(&b, &a);
    let p = &result.pairs[0];
    assert_eq!(p.paired_by, "position");
    assert_eq!(p.comparison.rows.len(), 1);
    assert_eq!(p.comparison.rows[0].changes[0].before, "01");
    assert_eq!(p.comparison.fields.len(), 4);
    assert_eq!(p.comparison.schema_changes.len(), 1);
    assert_eq!(p.comparison.schema_changes[0].column, "Notes");
    assert_eq!(p.totals.len(), 1);
    assert!(p.totals[0].delta.is_none());
}

#[test]
fn identical_normalized_names_use_metadata_as_tiebreaker() {
    let b = xlsx(&[parts("1_Rack", "A"), parts("2_Rack", "B")]);
    let a = xlsx(&[parts("01_Rack", "B"), parts("02_Rack", "A")]);
    let result = run(&b, &a);
    assert_eq!(result.pairs[0].after.sheet.as_deref(), Some("02_Rack"));
}

#[test]
fn csv_gap_before_unterminated_last_record() {
    let b = csv("SKU,Qty\nX,1\n\nY,2");
    assert_eq!(run(&b, &b).pairs[0].before.rows.len(), 1);
}

#[test]
fn unknown_codes_with_suffixes_and_leading_metadata() {
    let b = csv("Prepared by,Team\nReference,Qty\nXX-01    X1,1\nXY-02    X2,1\n");
    assert_eq!(run(&b, &b).pairs[0].comparison.summary.unchanged, 2);
}

#[test]
fn known_product_key_beats_item_sequence() {
    let b = csv("Item,Product Number,Qty\n1,X,1\n2,Y,2\n");
    let a = csv("Item,SKU,Qty\n1,Y,2\n2,X,1\n");
    let result = run(&b, &a);
    assert_eq!(result.pairs[0].before_detection.key_column, 2);
    assert_eq!(result.pairs[0].comparison.rows[0].after_row, Some(3));
}

#[test]
fn csv_stops_at_empty_lines_not_quoted_newlines() {
    let b = csv("SKU,Qty,Description\r\nX,1,\"two\r\nlines\"\r\nY,1,last\r\n\r\nZ,1,outside\r\n");
    let result = run(&b, &b);
    assert_eq!(result.pairs[0].comparison.summary.unchanged, 2);
}

#[test]
fn metadata_alone_is_not_a_table() {
    let b = xlsx(&[Sheet::dense(
        "Summary",
        vec![
            vec![s("Prepared by"), s("Example")],
            vec![s("Export Date"), s("2026-01-02")],
        ],
    )]);
    let result = run(&b, &b);
    assert_eq!(result.skipped.len(), 1);
    assert_eq!(result.skipped[0].header_fields.len(), 2);
}

#[test]
fn total_labels_outside_first_column_and_consecutive_totals() {
    let b=csv("SKU,Qty,Description,Total Price\nA1,1,part,3\n,1,Subtotal,3\n,,Grand Total,4\nDisclaimer:,outside,,\n");
    let result = run(&b, &b);
    let p = &result.pairs[0];
    assert_eq!(p.comparison.rows.len(), 1);
    assert_eq!(p.totals.len(), 3);
}

#[test]
fn fallback_code_column_and_sparse_end() {
    let mut sh = Sheet::dense(
        "End",
        vec![
            vec![s("Label"), s("Ref")],
            vec![s("Box"), s("A-01")],
            vec![s("Box"), s("A-02")],
        ],
    );
    sh.rows.push((5, 0, vec![s("Footer"), s("X-03")]));
    let b = xlsx(&[sh]);
    let a = csv("Label,Ref\nBox,A-01\nBox,A-02\nDisclaimer:,ignore\nMore,X-03\n");
    let result = run(&b, &a);
    let p = &result.pairs[0];
    assert_eq!(p.before_detection.key_column, 2);
    assert_eq!(p.comparison.summary.unchanged, 2);
    assert_eq!(p.comparison.rows.len(), 2);
}

#[test]
fn manual_selection_map_key_and_validation() {
    let b = xlsx(&[
        parts("Auto", "X"),
        Sheet::dense(
            "Other",
            vec![
                vec![s("Title")],
                vec![s("Flag"), s("Name")],
                vec![s("ok"), s("Blue")],
            ],
        ),
    ]);
    let a = csv("Hue,Note\nblue,ok\n");
    let mut opts = WorkbookOptions::default();
    opts.before.sheet = Some("Other".into());
    opts.before.header_row = 2;
    opts.after.header_row = 1;
    opts.profile=Some(Profile::from_json(r#"{"version":1,"name":"Manual","key":["Name"],"columnMap":{"Name":"Hue","Flag":"Note"}}"#).unwrap());
    let compare = |opts: &WorkbookOptions| {
        compare_workbooks(&b, &a, opts, &Limits::default(), &Control::default())
    };
    let r = compare(&opts).unwrap();
    assert_eq!(r.pairs.len(), 1);
    assert_eq!(r.pairs[0].comparison.summary.unchanged, 1);
    opts.profile.as_mut().unwrap().key = vec!["Bad".into()];
    assert!(matches!(compare(&opts), Err(Error::Mapping(_))));
    opts.before.header_row = 60;
    assert!(matches!(compare(&opts), Err(Error::Parse { .. })));
    opts.before.sheet = Some("Missing".into());
    assert!(matches!(compare(&opts), Err(Error::Format(_))));
}

#[test]
fn budgets_apply_across_sheets_and_cancellation_precedes_read() {
    let book = xlsx(&[parts("First", "X"), parts("Second", "Y")]);
    let limits = Limits {
        max_cells: 10,
        ..Default::default()
    };
    let compare =
        |ctl: &Control| compare_workbooks(&book, &book, &WorkbookOptions::default(), &limits, ctl);
    assert!(matches!(compare(&Control::default()), Err(Error::Limit(_))));
    let cancel = std::sync::atomic::AtomicBool::new(true);
    assert!(matches!(
        compare(&Control {
            cancel: Some(&cancel),
            progress: None
        }),
        Err(Error::Canceled)
    ));
}

#[test]
fn aggregate_is_insensitive_to_reordering_different_descriptions() {
    let make = |flip| {
        let mut rows = vec![
            vec![s("SKU"), s("Qty"), s("Description")],
            vec![s("X"), n("1"), s("base")],
            vec![s("X"), n("2"), s("shelf")],
        ];
        if flip {
            rows.swap(1, 2)
        }
        xlsx(&[Sheet::dense("Parts", rows)])
    };
    let opts = WorkbookOptions {
        profile: Some(
            Profile::from_json(
                r#"{"version":1,"name":"Sum","key":[],"comparison":{"duplicateMode":"aggregate"}}"#,
            )
            .unwrap(),
        ),
        ..Default::default()
    };
    let r = compare_workbooks(
        &make(false),
        &make(true),
        &opts,
        &Limits::default(),
        &Control::default(),
    )
    .unwrap();
    assert_eq!(r.pairs[0].comparison.summary.unchanged, 1);
}

#[test]
fn saved_profile_keeps_a_forced_header_row() {
    let make = |count: &str| {
        let row = |code: &str, c: &str| vec![s(code), n(c), s("part")];
        xlsx(&[Sheet::dense(
            "Data",
            vec![
                vec![s("SKU"), s("Qty"), s("Description")],
                vec![s("X-1"), n("1"), s("decoy")],
                vec![],
                vec![],
                vec![],
                vec![s("Part"), s("Count"), s("Text")],
                row("P-100", "1"),
                row("P-200", count),
                row("P-300", "3"),
            ],
        )])
    };
    let (b, a) = (make("2"), make("5"));
    let go = |options: &WorkbookOptions| {
        compare_workbooks(&b, &a, options, &Limits::default(), &Control::default())
    };
    // 1. Auto picks the decoy.
    let auto = go(&WorkbookOptions::default()).unwrap();
    assert_eq!(auto.pairs[0].before_detection.header_row, 1);
    assert!(auto.pairs[0].profile.sheets.is_empty());
    // 2. Adjust: sheet Data, header row 6, key Part (what rerun_pair sends).
    let side = ReadOptions {
        sheet: Some("Data".into()),
        header_row: 6,
        ..Default::default()
    };
    let mut key = auto.pairs[0].profile.clone();
    key.key = vec!["Part".into()];
    key.column_map.clear();
    let adjusted = go(&WorkbookOptions {
        before: side.clone(),
        after: side,
        profile: Some(key),
    })
    .unwrap();
    let pair = &adjusted.pairs[0];
    assert_eq!(pair.comparison.summary.modified, 1);
    // 3. Save the pair profile and start over with auto header.
    let saved = Profile::from_json(&pair.profile.to_json()).unwrap();
    assert_eq!(saved.sheets[0].sheet.as_deref(), Some("Data"));
    let again = go(&WorkbookOptions {
        profile: Some(saved.clone()),
        ..Default::default()
    })
    .unwrap();
    let pair = &again.pairs[0];
    assert_eq!(pair.before_detection.header_row, 6);
    assert_eq!(pair.after_detection.header_row, 6);
    assert_eq!(pair.comparison.summary.modified, 1);
    assert_eq!(pair.comparison.summary.unchanged, 2);
    // A saved row that is now empty falls back to detection.
    let mut gone = saved;
    gone.sheets[0].header_row = 4;
    gone.key = vec![];
    gone.column_map.clear();
    let fallback = go(&WorkbookOptions {
        profile: Some(gone),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(fallback.pairs[0].before_detection.header_row, 1);
    // Old profiles without `sheets` still load.
    assert!(
        Profile::from_json(r#"{"version":1,"name":"Old","key":["Part"]}"#)
            .unwrap()
            .sheets
            .is_empty()
    );
}
