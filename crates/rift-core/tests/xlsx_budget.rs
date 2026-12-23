//! Actual decoded XLSX bytes stay within the expanded-size budget, even when an archive
//! under-declares an entry's size. Own test binary so the peak-heap counter sees only this test.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

use rift_core::testutil::{s, workbook, Sheet};
use rift_core::{read_table, Control, Error, Limits, ReadOptions, Source};

struct Peak;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Peak {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            PEAK.fetch_max(LIVE.fetch_add(l.size(), Relaxed) + l.size(), Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        LIVE.fetch_sub(l.size(), Relaxed);
    }
}

#[global_allocator]
static A: Peak = Peak;

/// Rewrite the uncompressed size of `entry` in its local header and central directory record.
fn forge_size(zip: &mut [u8], entry: &str, size: u32) -> u32 {
    let le32 = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let le16 = |b: &[u8], at: usize| u16::from_le_bytes(b[at..at + 2].try_into().unwrap()) as usize;
    let cd = (0..zip.len() - 4)
        .find(|&i| {
            le32(zip, i) == 0x0201_4b50
                && &zip[i + 46..i + 46 + le16(zip, i + 28)] == entry.as_bytes()
        })
        .expect("central directory record");
    let real = le32(zip, cd + 24);
    let local = le32(zip, cd + 42) as usize;
    assert_eq!(le32(zip, local), 0x0403_4b50, "local header");
    zip[cd + 24..cd + 28].copy_from_slice(&size.to_le_bytes());
    zip[local + 22..local + 26].copy_from_slice(&size.to_le_bytes());
    real
}

#[test]
fn under_declared_entry_hits_limit_before_excess_allocation() {
    let rows = (0..40_000)
        .map(|i| vec![s(&format!("r{i}")), s(&"z".repeat(500))])
        .collect();
    let mut data = workbook(&[Sheet::dense("S", rows)]);
    let real = forge_size(&mut data, "xl/worksheets/sheet1.xml", 1_000);
    assert!(
        real > 20_000_000 && data.len() < 1_000_000,
        "{real} expands from {}",
        data.len()
    );

    let src = Source::Bytes {
        name: "bomb.xlsx".into(),
        data: Arc::new(data),
    };
    // Declared total is a few KB, well under this budget; the real sheet is ~100x over it.
    let limits = Limits {
        max_expanded_xlsx_bytes: 200_000,
        ..Limits::default()
    };
    let base = LIVE.load(Relaxed);
    PEAK.store(base, Relaxed);
    let e = read_table(&src, &ReadOptions::default(), &limits, &Control::default()).unwrap_err();
    let grew = PEAK.load(Relaxed) - base;

    assert!(
        matches!(e, Error::Limit(ref m) if m.contains("declared size")),
        "{e:?}"
    );
    assert!(
        grew < 2_000_000,
        "peak heap grew {grew} bytes for a {real}-byte sheet"
    );
}
