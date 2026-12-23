# Workbook comparison (portable Rust)

`rift_core::compare_workbooks(before: &Source, after: &Source, options: &WorkbookOptions, limits: &Limits, ctl: &Control) -> Result<WorkbookComparison>`

No server, network, environment variables or database. Shell owns access to both local sources. Pass `WorkbookOptions::default()` for automatic pairing. `before` and `after` are `ReadOptions` (here 0 means detect header, positive rows override; `sheet: Some(name)` selects just that worksheet). To rerun one pair, select both sheets. Optional `profile: Option<Profile>` overrides key and column map when nonempty and supplies comparison settings, including `comparison.duplicateMode` (`occurrence` by default here, or `aggregate`). Keep selectors and profiles together when saving per-sheet settings.

`WorkbookComparison` contains `pairs` (Before order), `added` and `removed` sheet names, `skipped` entries with optional Before/After names, reason and header fields. Each `SheetPair` holds `before` and `after` tables, `before_detection` and `after_detection` (1-based `header_row`, `start_column`, `key_column`, `mode`, `confidence`, `reasons`), `paired_by`, resolved `profile`, `plan`, existing `comparison`, `header_fields` and `totals`. `FieldDiff` contains `field`, optional typed `before`/`after`, `changed` and optional native decimal `delta` (After minus Before as string). Keep full tables and results in Rust; page rows as for manual comparisons. Never send paths to webview.

Errors use existing `Error` variants including `Mapping` for invalid overrides, `Format` for absent sheets, `Limit` for parser budgets and `Canceled` for cancellation. See [formats](formats.md) for rules and limits. Run `cargo test -p rift-core --test workbook`.
