//! Deterministic synthetic fixture generator (seed 42). No customer data.
//!
//!   cargo run -p rift-core --example gen_fixtures -- mixed fixtures/mixed
//!   cargo run -p rift-core --release --example gen_fixtures -- bench target/bench
//!
//! `bench`: two 100,000-row tables, 10 columns (unique text key + nine 8-char fields),
//! after side in reverse order with exactly one field changed on every tenth row.
//! Expected: 10,000 modified, 90,000 unchanged. Written as CSV and XLSX pairs.

use std::fs;
use std::path::Path;

use rift_core::testutil::{bench_rows, n, rows_csv, rows_xlsx, s, workbook, Sheet, XCell};

fn mixed(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    let after = workbook(&[
        Sheet::dense("Notes", vec![vec![s("This sheet is not the data")]]),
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
                vec![
                    s("A"),
                    s("003"),
                    n("2"),
                    XCell::F("10+5".into(), Some("15".into())),
                    s("new"),
                ],
                vec![s("A"), s("001"), n("3"), n("10"), s("old")],
            ],
        ),
    ]);
    fs::write(dir.join("after.xlsx"), after).unwrap();
    fs::write(dir.join("before-duplicate-key.csv"), "Site,SKU,Qty,UnitPrice,Note\nA,001,2,10.00,old\nA,001,2,10.00,old\nB,001,4,10.00,keep\nA,002,1,5.00,end\n").unwrap();
    fs::write(dir.join("before-semicolon.csv"), "\u{feff}Site;SKU;Qty;UnitPrice;Note\r\nA;001;2;10.00;\"multi\r\nline\"\r\nB;001;4;10.00;keep\r\nA;002;1;5.00;Grüße\r\n").unwrap();
    println!("wrote {}", dir.display());
}

fn bench(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    let (header, before, after) = bench_rows(100_000, 42);
    fs::write(dir.join("bench-before.csv"), rows_csv(&header, &before)).unwrap();
    fs::write(dir.join("bench-after.csv"), rows_csv(&header, &after)).unwrap();
    fs::write(dir.join("bench-before.xlsx"), rows_xlsx(&header, &before)).unwrap();
    fs::write(dir.join("bench-after.xlsx"), rows_xlsx(&header, &after)).unwrap();
    fs::write(
        dir.join("bench-profile.json"),
        r#"{"version":1,"name":"Bench","key":["Key"]}"#,
    )
    .unwrap();
    println!("wrote {}", dir.display());
}

mod boq;

fn generate_boq(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    for (side, after) in [("before", false), ("after", true)] {
        fs::write(dir.join(format!("config-{side}.xlsx")), boq::config(after)).unwrap();
        fs::write(dir.join(format!("boq-{side}.xlsx")), boq::list(after)).unwrap();
    }
    println!("wrote {}", dir.display());
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("mixed"), Some(d)) => mixed(Path::new(d)),
        (Some("bench"), Some(d)) => bench(Path::new(d)),
        (Some("boq"), Some(d)) => generate_boq(Path::new(d)),
        _ => eprintln!("usage: gen_fixtures (mixed|bench|boq) <dir>"),
    }
}
