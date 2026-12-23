# Table, profile and report formats · v1

## Limits

These are parser and transfer checks, not a memory guarantee. A comparison retains table data and results in memory. A file below the limits can still exhaust available RAM.

| Resource | Default | Enforcement |
| --- | ---: | --- |
| Source per side | 512 MiB | File size on open or in-memory input length |
| XLSX archive | 10,000 entries, 1 GiB expanded | Sum of declared entry sizes before parsing. The `zip` crate (≥ 9.0.1) stops any entry that decodes past its declared size, so the same total bounds actual decoded bytes per read pass. An under-declared entry gives a limit error ([test](../crates/rift-core/tests/xlsx_budget.rs)). |
| Cells per side | 50,000,000 | XLSX counts gaps within rows and checks before extending the row. Maximum column XFD (16,384). |
| CSV field, XLSX text or formula | 1 MiB | Byte length after reading, not characters |
| Preview | 20 sample rows, 200 characters per sample cell | Mapping uses a separate sample of up to 200 rows. Collisions remain provisional until compare. |
| Result page | 200 rows, 1 MiB | Follow `nextOffset`. Grid previews use 120 characters. |
| Detail | 262,144 characters per request | Fetch further chunks for long values. |

Sources: [defaults](../crates/rift-core/src/lib.rs), [readers](../crates/rift-core/src/readers), [commands](../src-tauri/src/commands.rs), [job limits](../src-tauri/src/jobs.rs). See [benchmarks](benchmarks.md) for a tested workload.

## Profile

Import a JSON object under Settings › Profiles. Example for the benchmark files:

```json
{"version":1,"name":"Bench","key":["Key"]}
```

`key` is an ordered list of columns. Use `columnMap` for before-to-after names, `ignore` for excluded fields and `comparison` for normalization, formula mode and per-field decimal rules. Keep numeric tolerances as decimal strings, not floating-point literals. The [inventory profile](../fixtures/example/profile.json) shows all three. Profiles do not set appearance. Reject unsupported versions rather than guessing how to interpret them.

Workbook profiles can also pin header rows with optional `sheets` locators, so a header row picked in Adjust survives a new comparison:

```json
{"version":1,"name":"Parts","key":["Part"],"sheets":[{"sheet":"Data","headerRow":6}]}
```

`sheet` matches like sheet pairing (case, whitespace and a numeric `N_` prefix are ignored); omit it for CSV. `headerRow` applies to both sides; add `afterHeaderRow` when the After side differs. The app rejects rows outside 1–1,000,000. Each side looks up its own sheet name, so in `compare_workbooks` an After sheet under another name is detected again; the app's pair re-run sends both rows explicitly. An explicit header row in `WorkbookOptions` wins over a locator. A locator row that is empty in the file falls back to detection. A pair compared with a chosen header row returns its resolved `profile` with the locator, so saving that profile keeps the row. The app picks a saved profile for a pair when its locator names the pair's Before sheet or its key and mapped columns fit the detected headers. Profiles without `sheets` load unchanged; the version stays 1.

## Workbook detection

[Portable API](api.md): `compare_workbooks` accepts CSV as one unnamed sheet or XLSX as a set of sheets. `WorkbookOptions::default()` scans rows 1–50 for one header per sheet, scoring short labels, known fields and up to ten contiguous sample rows for consistent types. Coordinates are 1-based in the original grid: B5 has `headerRow: 5`, `startColumn: 2`. An empty row, gap, Total, Subtotal, Grand Total or Disclaimer ends the table. Consecutive totals are separate from line items. Preamble label/value pairs and totals carry typed values, changed flags and decimal deltas for native numbers. Sheets without a comparable table/key are skipped with reasons; matching skipped sheets still expose header fields such as Export Date. The cell budget covers all selected sheets per source, including preambles and footers.

Pairing reserves normalized names first (ignore case, whitespace and numeric `N_` prefixes), then equal header signatures, then remaining sheets in order. Icon ID breaks ties. Added and removed sheets are separate from schema changes. Signature and column matching use aliases such as Product Number/Product #/Part Number/SKU, Qty/Quantity, Description/Product Description, Unit Price/Unit Price(IDR) and Extended Price/Ext Price/Total Price. Unmatched columns remain schema changes. Confidence is a heuristic score out of 100, not a probability. Inspect the reasons, especially for fallback keys (leftmost mostly unique text codes) and position matches.

To adjust a pair, select the two sheet names in `WorkbookOptions.before` and `.after`, set `header_row` (0 detects, positive selects), and pass a v1 profile. Nonempty `key` and `columnMap` replace inferred choices. Example:

```json
{"version":1,"name":"Parts","key":["Product #"],"comparison":{"duplicateMode":"aggregate"}}
```

- `occurrence` (workbook default): trim and collapse whitespace and lowercase text keys only. Results display original keys. Reserve exact matches, then quantity/description and description matches, pairing remaining occurrences in order. Blank keys remain unresolved. Extra occurrences are additions or removals.
- `aggregate`: for repeated keys compare native decimal sums of mapped Qty, Extended Price, Amount and Total fields. Rates and descriptions are not sums. Rolled-up rows use the first coordinate as anchor; `beforeRows` and `afterRows` list contributing rows. If amounts are missing, text, formulas or out of range, use occurrences for that key with an `aggregate-fallback` warning. Text is never implicitly parsed. Manual `compare` without `duplicateMode` retains v1 strict duplicate handling and original normalization rules.

Generate synthetic `config-{before,after}.xlsx` and `boq-{before,after}.xlsx` with `cargo run -p rift-core --example gen_fixtures -- boq target/boq`. Test with `cargo test -p rift-core --test workbook --test detection`.

## Report

Use JSON for downstream checks. The root has `format: "roockrift-report"`, `version: 1`, `generator`, two `sources` (basenames, formats, sheets and 1-based header rows), `rules`, `keyFields`, `comparedFields`, `scope`, `summary`, `schemaChanges`, `warnings` and `rows`. Example scope: `{"kind":"full","rowsIncluded":4}`. A `filtered` scope records `filter.statuses` and `filter.search`; `summary` always covers the full comparison.

Rows include the key tuple, status, source rows and cell changes. A missing side is `null`. Coordinates start at 1; CSV rows count logical records including the header. Unresolved groups are not paired by position. See [expected example fields](../fixtures/example/expected.json) and the [serializer](../crates/rift-core/src/report.rs). Markdown is for reading. Both exports can contain private values; choose the destination accordingly.
