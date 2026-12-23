//! Engine-only benchmark on the generated 100k fixtures (not the packaged app).
//!
//!   cargo run -p rift-core --release --example gen_fixtures -- bench target/bench
//!   cargo run -p rift-core --release --example bench_compare -- target/bench
//!
//! Prints full-run counts, the first run and the median of five warm runs per format.

use std::path::Path;
use std::time::{Duration, Instant};

use rift_core::{compare, plan, read_table, Control, Limits, Profile, ReadOptions, Source};

fn once(dir: &Path, ext: &str, profile: &Profile) -> (Duration, rift_core::Summary) {
    let t = Instant::now();
    let read = |side: &str| {
        let src = Source::Path(dir.join(format!("bench-{side}.{ext}")));
        read_table(
            &src,
            &ReadOptions::default(),
            &Limits::default(),
            &Control::default(),
        )
        .expect("read fixture")
    };
    let (b, a) = (read("before"), read("after"));
    let p = plan(&b.headers, &a.headers, profile).expect("plan");
    let c = compare(&b, &a, &p, &Control::default()).expect("compare");
    (t.elapsed(), c.summary)
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/bench".into());
    let dir = Path::new(&dir);
    let profile = Profile::from_json(
        &std::fs::read_to_string(dir.join("bench-profile.json")).expect("profile"),
    )
    .expect("valid profile");
    for ext in ["csv", "xlsx"] {
        let (first, s) = once(dir, ext, &profile);
        let mut warm: Vec<Duration> = (0..5).map(|_| once(dir, ext, &profile).0).collect();
        warm.sort();
        println!(
            "{ext}: added={} removed={} modified={} unchanged={} unresolved={} changed_cells={} | first={first:?} warm_median={:?}",
            s.added, s.removed, s.modified, s.unchanged, s.unresolved_groups, s.changed_cells, warm[2]
        );
    }
}
