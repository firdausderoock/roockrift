# Benchmarks

## Status

Tested 2026-12-20 on MacBook Air (Mac17,3), Apple M5, 16 GB, macOS 27.0.1 (26A434), AC power, `lowpowermode 0`. Native arm64 release, v0.1.0 at `37df532`, Vite stopped. See [parser and transfer limits](formats.md) and [QA evidence](qa/rift08-report.md). Desktop comparison timings: see [Desktop comparison](#desktop-comparison-round-3). Engine timings below exclude IPC and rendering. Idle memory was re-measured later at `445fcb2`; see [Packaged app](#packaged-app) for that run's conditions.

## Fixture

Generated with seed 42:

```sh
cargo run -p rift-core --release --example gen_fixtures -- bench target/bench
```

- Two UTF-8 CSVs, each with 100,000 data rows and 10 columns: a unique text key `Key` plus nine
  fields of 8 ASCII characters (`F1`…`F9`). There is an equivalent XLSX pair with sheet `Data`.
- The after side is in reverse order, and exactly one field changes on every tenth row.
- Profile: `{"version":1,"name":"Bench","key":["Key"]}`.
- CSV files: 9,000,031 bytes each. XLSX files: 9,689,344 bytes before and 9,751,063 bytes after.
- SHA-256 of `bench-before.csv`: `229f1b7d4b42996e66e9b102f0c338951840ef7ef8f04b5785337b8f17addfb1`
- SHA-256 of `bench-after.csv`: `e6ca468a1adfe89af023b5bd2b2040bc6707a30942cfdc07347809a8b19b0d52`

## Correctness counts (verified)

| Input | Added | Removed | Modified | Unchanged | Unresolved | Changed cells |
| --- | --- | --- | --- | --- | --- | --- |
| CSV pair | 0 | 0 | 10,000 | 90,000 | 0 | 10,000 |
| XLSX pair | 0 | 0 | 10,000 | 90,000 | 0 | 10,000 |

These counts are enforced by tests:

- `crates/rift-core/tests/scale.rs` (`csv_100k_counts`, `xlsx_100k_counts`) checks the counts, stable
  order, one change on every tenth row and source coordinates. For example, key `K0000000` maps
  to `B2` before and `B100001` after.
- `src-tauri/src/commands.rs` (`large_job_pages_every_filtered_row_once`) runs the CSV pair
  through the job worker. It then follows `nextOffset` across 50 capped pages of 200 rows and sees
  each modified row exactly once, in order.

## Engine-only timings (indicative)

Command: `cargo run -p rift-core --release --example bench_compare -- target/bench`. The time
covers reading both files, planning and comparing. It does not include transfer or rendering.

| Input | First run | Median of 5 warm runs |
| --- | --- | --- |
| CSV pair | 167.53 ms | 113.28 ms |
| XLSX pair | 744.49 ms | 731.23 ms |

Those runs were at `37df532` (macOS 27.0.1, AC power). Re-run at `0fe2b70` (macOS 27.3, battery, `lowpowermode 0`), three invocations, first run / warm median: CSV 146.07/95.19, 102.84/94.81, 102.07/95.48 ms; XLSX 591.58/635.78, 601.77/591.84, 618.50/596.73 ms. Same counts each time.

`std::time::Instant` measured the release engine on existing seed-42 files, without flushing disk caches. Separate in-memory XLSX read probe: 447,952 bytes, one header plus 100,000 formulas (`1+1`, cached value `2`). Expression mode took 50.79 ms first, 47.77 ms warm median; cached mode 53.45 ms first, 52.94 ms warm median (five warm reads each). Both modes use the same cell reader. These are whole-sheet read times, not isolated formula overhead. No recalculation.

## Cancellation

- The worker checks for cancellation every 4,096 CSV records, every 8,192 XLSX cell records and every 8,192
  keys while matching. Tests: `cancellation_stops_reading` and `cancel_during_matching_stops_compare`.
- A canceled or closed job always ends with `canceled`, never `done`. After that, `read_page`
  returns `stale`.
- In a debug test, the worker stopped 2.6 ms after cancel (`canceled_job_never_completes_and_next_job_is_clean`).
- The UI shows "Comparison canceled" as soon as Cancel is pressed. It does not wait for the
  worker. Late events from an old job are dropped by a compare generation, and late page replies
  are dropped by a session generation (`tests/ui/responsive.test.ts`).

## Packaged app

| Measurement | First | Warm | Proposed budget |
| --- | ---: | ---: | ---: |
| LaunchServices request until Accessibility finds Try example | 1,011 ms | 417 ms median of 5 | ≤1,500 ms |
| Idle process tree, physical footprint (gate) | 120.0 MiB | 97.0 MiB median of 5 | ≤150 MiB, pass |
| Idle process tree, summed RSS (information only) | 250.8 MiB | 213.2 MiB median of 5 | not a gate |
| Release ZIP | 2,940,092 bytes at `0fe2b70` (2,840,312 at `37df532`) | not applicable | ≤20 MiB |

`NSWorkspace.openApplication` launched the bundle, not a Finder double-click. The first window appeared at 743 ms. Launch includes polling for the button, not a direct measurement of first paint. Warm launches: 438, 428, 417, 414, 385 ms. Quit menu invocation through process exit took 97 ms median (63–496 ms, five trials, including probe startup and polling). `du -sk` reported 6,392 KiB allocated uncompressed. ZIP made with `ditto -c -k --keepParent`.

**Idle memory metric (lead decision, 2026-12-20):** the ≤150 MiB budget is the summed physical footprint (`proc_pid_rusage` `ri_phys_footprint`, Activity Monitor's "Memory" column) of the app plus every process macOS attributes to it, including WebKit. Summed RSS counts shared WebKit pages once per process, so it is recorded for information only.

Idle run: 2026-12-20, `445fcb2` rebuilt with `npm run tauri -- build --bundles app`, same Mac17,3, macOS 27.3 (26C62), **battery power**, `lowpowermode 0`, Vite stopped. The first launch after the rebuild was followed by five warm launches. Each launch waited for **Try example**, then left the picker idle for 30 s before one sample of the app and its attributed processes (WebKit WebContent, GPU and Networking, plus small system helpers). Script and raw output: `target/rift08/idle.py`, `target/rift08/idle-445fcb2.log`.

| Run | Footprint | RSS | WebContent footprint | GPU footprint |
| --- | ---: | ---: | ---: | ---: |
| First | 120.0 MiB | 250.8 MiB | 32.0 MiB | 10.6 MiB |
| Warm 1 | 199.4 MiB | 241.3 MiB | 92.5 MiB | 55.6 MiB |
| Warm 2 | 121.5 MiB | 251.4 MiB | 57.9 MiB | 12.2 MiB |
| Warm 3 | 97.0 MiB | 213.2 MiB | 32.7 MiB | 14.0 MiB |
| Warm 4 | 93.4 MiB | 211.4 MiB | 32.7 MiB | 11.0 MiB |
| Warm 5 | 93.2 MiB | 211.6 MiB | 32.6 MiB | 10.9 MiB |

The warm footprint median is 97.0 MiB, under the 150 MiB budget, so no profile was taken. The main process stayed at 28.8–30.4 MiB in every run, and the steady WebContent footprint was about 32.6 MiB. Warm 1 went over budget at 199.4 MiB: WebContent and GPU footprints were high, and the main process still showed 2.5% CPU at 30 s, while every other snapshot showed 0.0%. The first run included `MTLCompilerService` (27.6 MiB), so warm 1 was probably still settling after the rebuilt binary's first shader compile. A single snapshot cannot rule out other causes. Warm 3–5 match the earlier `37df532` run (warm footprints 96.4, 94.0, 98.0 MiB; three samples, AC power, macOS 27.0.1).

### Desktop comparison (round 3)

2026-12-20, bundle built from `0fe2b70`, same Mac and macOS 27.3, battery power, `lowpowermode 0`, Vite stopped. Bench pairs from seed 42, key `Key`, launched with `open -n`, UI driven through Accessibility. Times run from the Compare press until the footer `… rows shown` appears. Peak memory is the summed tree footprint, sampled every 50 ms. Raw logs: `target/rift08c/`.

| Measurement | First | Warm (5 runs) | Budget |
| --- | ---: | ---: | ---: |
| CSV Compare to first page, new process | 241 ms | 254 ms median (244–296) | ≤3 s, pass |
| CSV peak tree footprint, new process | 415.9 MiB | 399.6 MiB median, 421.2 max | ≤500 MiB, pass |
| XLSX Compare to first page | 751 ms | 736 ms median (718–747) | none |
| XLSX peak tree footprint | 533.8 MiB | 398.7 MiB max | none |
| Cancel to "Comparison canceled" (XLSX, mid-run) | — | 40 ms median of 5 (39–50) | ≤100 ms, pass |
| Launch to **Try example** (`open`) | 331 ms | 336 ms median | ≤1,500 ms, pass |
| Idle tree footprint, 30 s | 95.7 MiB | — | ≤150 MiB, pass |

#### CSV memory recheck · 2026-12-20

The 100k CSV peak tree budget is ≤500 MiB. A fresh launch of the same `0fe2b70` bundle compared `bench-before.csv` and `bench-after.csv` 25 times with `Key` alone. Each run used `mem peak <pid> 5` starting about 300 ms before Compare, then returned to match rules after sampling. The tree includes the file panel service (24.3–24.4 MiB). WebContent peaks are separate measurements, not added to the tree totals.

| Runs | Peak tree per run (MiB) | Peak WebContent per run (MiB) |
| --- | --- | --- |
| 1–5 | 439.1, 353.4, 342.2, 373.9, 385.2 | 141.5, 139.7, 140.4, 156.1, 150.6 |
| 6–10 | 404.2, 400.9, 422.9, 405.0, 420.4 | 155.2, 140.0, 149.0, 133.2, 134.6 |
| 11–15 | 396.7, 414.2, 384.9, 394.2, 366.7 | 139.0, 142.3, 139.2, 135.7, 133.9 |
| 16–20 | 381.3, 355.1, 368.4, 368.1, 380.9 | 134.6, 135.0, 135.1, 134.8, 133.9 |
| 21–25 | 356.6, 368.4, 355.7, 370.2, 356.4 | 135.0, 133.4, 134.4, 135.1, 135.2 |

All 25 tree peaks passed (maximum 439.1 MiB). WebContent peaked at 156.1 MiB on run 4 and settled at 133.4–135.2 MiB over the last ten runs. An earlier single 748.2 MiB tree peak is unexplained and did not recur.

### Measurements still needed

Scroll: a 10-second trackpad scroll on the 100k result, measured with Instruments on a 60 Hz display (p95 frame interval ≤20 ms). This needs full Xcode and a person at the trackpad. Job thread exit time after Cancel was not measured.
