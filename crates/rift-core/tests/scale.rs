//! 100,000-row correctness counts from the performance plan, plus cancellation mid-compare.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use rift_core::matching::{plan, Profile};
use rift_core::testutil::{bench_rows, rows_csv, rows_xlsx};
use rift_core::{
    compare, read_table, Comparison, Control, Error, Limits, ReadOptions, Source, Status, Table,
};

const N: usize = 100_000;

fn bytes(name: &str, data: Vec<u8>) -> Source {
    Source::Bytes {
        name: name.into(),
        data: Arc::new(data),
    }
}

fn read(s: &Source) -> Table {
    read_table(
        s,
        &ReadOptions::default(),
        &Limits::default(),
        &Control::default(),
    )
    .unwrap()
}

fn profile() -> Profile {
    Profile::from_json(r#"{"version":1,"name":"Bench","key":["Key"]}"#).unwrap()
}

fn run(b: &Source, a: &Source) -> Comparison {
    let t = Instant::now();
    let (b, a) = (read(b), read(a));
    let p = plan(&b.headers, &a.headers, &profile()).unwrap();
    let c = compare(&b, &a, &p, &Control::default()).unwrap();
    eprintln!("100k compare incl. parsing: {:?}", t.elapsed());
    c
}

fn assert_counts(c: &Comparison) {
    let s = &c.summary;
    assert_eq!(
        (
            s.added,
            s.removed,
            s.modified,
            s.unchanged,
            s.unresolved_groups
        ),
        (0, 0, 10_000, 90_000, 0)
    );
    assert_eq!(s.changed_cells, 10_000);
    assert_eq!(c.rows.len(), N);
    // Stable order follows the before side; coordinates follow each source.
    assert_eq!(c.rows[0].key, ["K0000000"]);
    assert_eq!(c.rows[N - 1].key, [format!("K{:07}", N - 1)]);
    let r = &c.rows[0];
    assert_eq!(r.status, Status::Modified);
    assert_eq!((r.before_row, r.after_row), (Some(2), Some(N as u32 + 1)));
    assert_eq!(
        (
            r.changes[0].before_cell.as_str(),
            r.changes[0].after_cell.as_str()
        ),
        ("B2", "B100001")
    );
    for (i, r) in c.rows.iter().enumerate() {
        let want = if i % 10 == 0 { 1 } else { 0 };
        assert_eq!(r.changes.len(), want, "row {i}");
    }
}

#[test]
fn csv_100k_counts() {
    let (h, b, a) = bench_rows(N, 42);
    let c = run(
        &bytes("b.csv", rows_csv(&h, &b).into_bytes()),
        &bytes("a.csv", rows_csv(&h, &a).into_bytes()),
    );
    assert_counts(&c);
}

#[test]
fn xlsx_100k_counts() {
    let (h, b, a) = bench_rows(N, 42);
    let c = run(
        &bytes("b.xlsx", rows_xlsx(&h, &b)),
        &bytes("a.xlsx", rows_xlsx(&h, &a)),
    );
    assert_counts(&c);
}

#[test]
fn cancel_during_matching_stops_compare() {
    let (h, b, a) = bench_rows(N, 42);
    let (b, a) = (
        read(&bytes("b.csv", rows_csv(&h, &b).into_bytes())),
        read(&bytes("a.csv", rows_csv(&h, &a).into_bytes())),
    );
    let p = plan(&b.headers, &a.headers, &profile()).unwrap();
    let flag = AtomicBool::new(false);
    let progress = |phase: &str, _rows: u64| {
        if phase == "comparing" {
            flag.store(true, Ordering::SeqCst);
        }
    };
    let ctl = Control {
        cancel: Some(&flag),
        progress: Some(&progress),
    };
    assert_eq!(compare(&b, &a, &p, &ctl).unwrap_err(), Error::Canceled);
}
