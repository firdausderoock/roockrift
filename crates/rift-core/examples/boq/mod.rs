use rift_core::testutil::{n, s, workbook, Sheet, XCell::Blank};

pub fn list(after: bool) -> Vec<u8> {
    workbook(&[Sheet {
        name: "Sheet1".into(),
        rows: vec![
            (
                5,
                1,
                vec![s("Product #"), s("Qty"), s("Product Description")],
            ),
            (6, 1, vec![s("FX-81"), n("2"), s("Supply, base")]),
            (
                7,
                1,
                vec![
                    s(if after { "fx-81 X2" } else { "FX-81      X2" }),
                    n("1"),
                    s("X2 Factory Integrated"),
                ],
            ),
            (
                8,
                1,
                vec![
                    s("FX-81"),
                    n(if after { "4" } else { "3" }),
                    s("Supply, shelf"),
                ],
            ),
        ],
    }])
}

pub fn config(after: bool) -> Vec<u8> {
    let disclaimer = vec![
        s("Disclaimer:"),
        s(&"Synthetic example. No products or prices offered. ".repeat(12)),
    ];
    let first = if after {
        "01_server Alpha"
    } else {
        "1_server Alpha"
    };
    let second = "2_Server Beta";
    let total = if after { "90" } else { "70" };
    let summary = Sheet::dense(
        "Summary",
        vec![
            vec![s("Prepared by"), s("Example")],
            vec![
                s("Export Date"),
                s(if after { "2026-02-02" } else { "2026-02-01" }),
            ],
            vec![s("Country"), s("Example")],
            vec![s("Configuration Summary")],
            vec![s("Configuration"), s("Price")],
            vec![s(first), n(total)],
            vec![s(second), n("70")],
            vec![s("Total"), n(if after { "160" } else { "140" })],
            vec![],
            disclaimer.clone(),
        ],
    );
    let sheet = |name: &str, id: &str, changed: bool| {
        let cost = if changed { total } else { "70" };
        let mut rows = vec![
            vec![s("Icon Name"), s(name)],
            vec![s("Icon ID"), s(id)],
            vec![s("Price Breakdown by Product Type")],
            vec![s("Hardware"), n(cost)],
            vec![s("Software"), n("0")],
            vec![s("Support"), n("0")],
            vec![s("Services"), n("0")],
            vec![s("Total"), n(cost)],
            vec![],
            vec![
                s("Product Number"),
                s("Qty"),
                s("Description"),
                s("Unit Price(IDR)"),
                s("Extended Price(IDR)"),
            ],
            vec![
                s("FA-1"),
                n(if changed { "2" } else { "1" }),
                s("Chassis"),
                n("20"),
                n(if changed { "40" } else { "20" }),
            ],
            vec![
                s(if changed { "FB-3" } else { "FB-2" }),
                n("1"),
                s("Drive"),
                n("40"),
                n("40"),
            ],
            vec![s("FC-4"), n("1"), s("Cable"), n("10"), n("10")],
        ];
        if changed {
            let cable = rows.pop().unwrap();
            rows.insert(10, cable);
            rows.push(vec![
                s("FA-1     X2"),
                n("1"),
                s("X2 Factory Integrated"),
                n("0"),
                n("0"),
            ]);
        }
        rows.extend([
            vec![Blank, Blank, s("Total"), Blank, n(cost)],
            vec![],
            vec![],
            disclaimer.clone(),
        ]);
        Sheet::dense(name, rows)
    };
    workbook(&[
        summary,
        sheet(first, "I-01", after),
        sheet(second, "I-02", false),
    ])
}
