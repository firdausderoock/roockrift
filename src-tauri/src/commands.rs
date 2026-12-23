//! Narrow Tauri commands. Validate handles, requests and response bounds.
//! Paths stay in Rust; the UI only sees session-scoped IDs and base names.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rift_core::matching::{plan, sample_collisions, suggest_map, FormulaMode, Profile};
use rift_core::readers::csv::parse_delimiter;
use rift_core::readers::xlsx;
use rift_core::report::{md, SourceInfo};
use rift_core::{
    compare_workbooks, example, Control, Filter, Format, Limits, ReadOptions, Report, Source,
    Warning, WorkbookOptions,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::fsutil::{is_same_file_as_any, write_atomic};
use crate::jobs::{
    pair_done, pair_info, total, CmdError, Detail, Detect, Done, Field, JobEvent, Jobs, Page,
    PairInfo, SideInput, WorkbookInput, WorkbookMeta,
};

const ALLOWED_EXT: &[&str] = &["csv", "tsv", "txt", "xlsx", "xlsm"];

struct SourceEntry {
    source: Source,
    format: Format,
    sheets: Vec<String>,
}

#[derive(Default)]
pub struct AppState {
    sources: Mutex<HashMap<String, Arc<SourceEntry>>>,
    next: AtomicU64,
    pub jobs: Jobs,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceHandle {
    id: String,
    name: String,
    format: Format,
    sheets: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSpec {
    id: String,
    sheet: Option<String>,
    header_row: u32,
    delimiter: Option<String>,
}

type CmdResult<T> = Result<T, CmdError>;

impl AppState {
    fn register(&self, source: Source) -> CmdResult<SourceHandle> {
        let limits = Limits::default();
        let format = source.detect_format()?;
        let sheets = match format {
            Format::Xlsx => xlsx::sheet_names(&source, &limits)?,
            Format::Csv => Vec::new(),
        };
        let id = format!("src-{}", self.next.fetch_add(1, Ordering::SeqCst) + 1);
        let handle = SourceHandle {
            id: id.clone(),
            name: source.display_name(),
            format,
            sheets: sheets.clone(),
        };
        self.sources.lock().unwrap().insert(
            id,
            Arc::new(SourceEntry {
                source,
                format,
                sheets,
            }),
        );
        Ok(handle)
    }

    fn entry(&self, id: &str) -> CmdResult<Arc<SourceEntry>> {
        self.sources
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| {
                CmdError::new("stale", "That file is no longer selected. Choose it again.")
            })
    }

    fn input_paths(&self) -> Vec<PathBuf> {
        self.sources
            .lock()
            .unwrap()
            .values()
            .filter_map(|e| match &e.source {
                Source::Path(p) => Some(p.clone()),
                Source::Bytes { .. } => None,
            })
            .collect()
    }
}

fn options(entry: &SourceEntry, spec: &SourceSpec, formulas: bool) -> CmdResult<ReadOptions> {
    if spec.header_row == 0 || spec.header_row > 1_000_000 {
        return Err(CmdError::new(
            "request",
            "Header row must be between 1 and 1,000,000.",
        ));
    }
    let delimiter = match &spec.delimiter {
        None => None,
        Some(d) => Some(parse_delimiter(d).ok_or_else(|| {
            CmdError::new("request", "Delimiter must be comma, semicolon or tab.")
        })?),
    };
    let sheet = match (&entry.format, &spec.sheet) {
        (Format::Xlsx, Some(s)) if !entry.sheets.contains(s) => {
            return Err(CmdError::new(
                "request",
                format!("Sheet \"{s}\" was not found."),
            ))
        }
        (Format::Xlsx, s) => s.clone(),
        (Format::Csv, _) => None,
    };
    Ok(ReadOptions {
        sheet,
        header_row: spec.header_row,
        delimiter,
        formulas,
    })
}

fn side_info(side: &str, entry: &SourceEntry, opts: &ReadOptions) -> SourceInfo {
    SourceInfo {
        side: side.into(),
        name: entry.source.display_name(),
        format: entry.format,
        sheet: opts.sheet.clone().or_else(|| {
            if entry.format == Format::Xlsx {
                entry.sheets.first().cloned()
            } else {
                None
            }
        }),
        header_row: opts.header_row,
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| CmdError::new("internal", "Worker failed."))?
}

#[tauri::command]
pub async fn choose_source(
    app: AppHandle,
    state: State<'_, AppState>,
    side: String,
) -> CmdResult<Option<SourceHandle>> {
    let title = if side == "after" {
        "Choose the After table"
    } else {
        "Choose the Before table"
    };
    let picked = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter("Tables", ALLOWED_EXT)
        .blocking_pick_file();
    let Some(fp) = picked else { return Ok(None) };
    let path = fp
        .into_path()
        .map_err(|_| CmdError::new("request", "Unsupported file location."))?;
    state.register(Source::Path(path)).map(Some)
}

/// Desktop drop events go through the same validation as the picker.
#[tauri::command]
pub async fn register_path(state: State<'_, AppState>, path: String) -> CmdResult<SourceHandle> {
    let p = PathBuf::from(path);
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !ALLOWED_EXT.contains(&ext.as_str()) {
        return Err(CmdError::new(
            "format",
            "Drop a .csv, .tsv, .txt or .xlsx file.",
        ));
    }
    if !p.is_file() {
        return Err(CmdError::new("io", "That item is not a readable file."));
    }
    state.register(Source::Path(p))
}

#[derive(Serialize)]
pub struct ExampleSources {
    before: SourceHandle,
    after: SourceHandle,
    profile: Profile,
}

#[tauri::command]
pub async fn example_sources(state: State<'_, AppState>) -> CmdResult<ExampleSources> {
    let mk = |name: &str, text: &str| Source::Bytes {
        name: name.into(),
        data: Arc::new(text.as_bytes().to_vec()),
    };
    Ok(ExampleSources {
        before: state.register(mk(example::BEFORE_NAME, example::BEFORE_CSV))?,
        after: state.register(mk(example::AFTER_NAME, example::AFTER_CSV))?,
        profile: example::profile(),
    })
}

#[tauri::command]
pub async fn preview(
    state: State<'_, AppState>,
    spec: SourceSpec,
) -> CmdResult<rift_core::readers::Preview> {
    let entry = state.entry(&spec.id)?;
    let opts = options(&entry, &spec, true)?;
    blocking(move || {
        Ok(rift_core::preview(
            &entry.source,
            &opts,
            &Limits::default(),
        )?)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingCheck {
    errors: Vec<String>,
    warnings: Vec<Warning>,
    provisional: bool,
    suggested_map: std::collections::BTreeMap<String, String>,
}

#[tauri::command]
pub async fn validate_mapping(
    state: State<'_, AppState>,
    before: SourceSpec,
    after: SourceSpec,
    profile: Profile,
) -> CmdResult<MappingCheck> {
    let (be, ae) = (state.entry(&before.id)?, state.entry(&after.id)?);
    let formulas = profile.comparison.formula_mode == FormulaMode::Expression;
    let (bo, ao) = (
        options(&be, &before, formulas)?,
        options(&ae, &after, formulas)?,
    );
    blocking(move || {
        let limits = Limits {
            preview_rows: 200,
            ..Limits::default()
        };
        let read = |e: &SourceEntry, o: &ReadOptions| match e.format {
            Format::Csv => rift_core::readers::csv::read(
                &e.source,
                o,
                &limits,
                &Control::default(),
                Some(limits.preview_rows),
            ),
            Format::Xlsx => xlsx::read(
                &e.source,
                o,
                &limits,
                &Control::default(),
                Some(limits.preview_rows),
            ),
        };
        let (b, a) = (read(&be, &bo)?, read(&ae, &ao)?);
        let suggested_map = suggest_map(&b.headers, &a.headers);
        Ok(match plan(&b.headers, &a.headers, &profile) {
            Ok(p) => MappingCheck {
                errors: vec![],
                warnings: sample_collisions(&b.rows, &a.rows, &p),
                provisional: true,
                suggested_map,
            },
            Err(rift_core::Error::Mapping(errors)) => MappingCheck {
                errors,
                warnings: vec![],
                provisional: true,
                suggested_map,
            },
            Err(e) => return Err(e.into()),
        })
    })
    .await
}

#[tauri::command]
pub async fn start_compare(
    state: State<'_, AppState>,
    before: SourceSpec,
    after: SourceSpec,
    profile: Profile,
    on_event: Channel<JobEvent>,
) -> CmdResult<String> {
    let (be, ae) = (state.entry(&before.id)?, state.entry(&after.id)?);
    let formulas = profile.comparison.formula_mode == FormulaMode::Expression;
    let (bo, ao) = (
        options(&be, &before, formulas)?,
        options(&ae, &after, formulas)?,
    );
    let b = SideInput {
        source: be.source.clone(),
        info: side_info("Before", &be, &bo),
        options: bo,
    };
    let a = SideInput {
        source: ae.source.clone(),
        info: side_info("After", &ae, &ao),
        options: ao,
    };
    state
        .jobs
        .start(b, a, profile, Limits::default(), move |ev| {
            let _ = on_event.send(ev);
        })
}

#[tauri::command]
pub async fn read_page(
    state: State<'_, AppState>,
    job_id: String,
    pair: Option<u32>,
    filter: Filter,
    offset: u64,
    limit: u64,
) -> CmdResult<Page> {
    if filter.search.len() > 1000 {
        return Err(CmdError::new("request", "Search text is too long."));
    }
    state
        .jobs
        .page(&job_id, pair.unwrap_or(0) as usize, &filter, offset, limit)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn read_detail(
    state: State<'_, AppState>,
    job_id: String,
    pair: Option<u32>,
    row_id: u32,
    field: String,
    offset: u64,
    limit: u64,
) -> CmdResult<Detail> {
    state.jobs.detail(
        &job_id,
        pair.unwrap_or(0) as usize,
        row_id,
        &field,
        offset,
        limit,
    )
}

/// Detect tables in every sheet of both sources and compare each pair. No setup needed.
#[tauri::command]
pub async fn start_workbook(
    state: State<'_, AppState>,
    before: String,
    after: String,
    on_event: Channel<JobEvent>,
) -> CmdResult<String> {
    let (be, ae) = (state.entry(&before)?, state.entry(&after)?);
    state
        .jobs
        .start_workbook(workbook_input(&be, &ae), Limits::default(), move |ev| {
            let _ = on_event.send(ev);
        })
}

fn workbook_input(be: &SourceEntry, ae: &SourceEntry) -> WorkbookInput {
    let info = |side: &str, e: &SourceEntry| SourceInfo {
        side: side.into(),
        name: e.source.display_name(),
        format: e.format,
        sheet: None,
        header_row: 0,
    };
    WorkbookInput {
        before: be.source.clone(),
        after: ae.source.clone(),
        infos: [info("Before", be), info("After", ae)],
    }
}

/// Sheet and header row for one side of a pair re-run. Header row 0 detects.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetSpec {
    sheet: Option<String>,
    header_row: u32,
}

/// Re-run one workbook pair (duplicate mode, profile or manual sheet/header/key) in place.
#[tauri::command]
pub async fn rerun_pair(
    state: State<'_, AppState>,
    job_id: String,
    pair: u32,
    before: SheetSpec,
    after: SheetSpec,
    profile: Profile,
) -> CmdResult<PairInfo> {
    let results = state.jobs.results(&job_id)?;
    let wb = results
        .workbook
        .clone()
        .ok_or_else(|| CmdError::new("request", "Not a workbook comparison."))?;
    let pair = pair as usize;
    if pair >= results.pairs.len() {
        return Err(CmdError::new("range", "No such sheet pair."));
    }
    let done = blocking(move || rerun(&wb.input, &before, &after, profile)).await?;
    let info = pair_info(&done).ok_or_else(|| CmdError::new("internal", "Missing pair."))?;
    state.jobs.replace_pair(&job_id, pair, done)?;
    Ok(info)
}

fn rerun(
    input: &WorkbookInput,
    before: &SheetSpec,
    after: &SheetSpec,
    profile: Profile,
) -> CmdResult<crate::jobs::Done> {
    let read = |s: &SheetSpec| {
        if s.header_row > 1_000_000 {
            return Err(CmdError::new(
                "request",
                "Header row must be between 1 and 1,000,000.",
            ));
        }
        Ok(ReadOptions {
            sheet: s.sheet.clone(),
            header_row: s.header_row,
            ..ReadOptions::default()
        })
    };
    let options = WorkbookOptions {
        before: read(before)?,
        after: read(after)?,
        profile: Some(profile),
    };
    let mut out = compare_workbooks(
        &input.before,
        &input.after,
        &options,
        &Limits::default(),
        &Control::default(),
    )?;
    if out.pairs.len() != 1 {
        let why = out
            .skipped
            .first()
            .map(|s| format!(" {}.", s.reason))
            .unwrap_or_default();
        return Err(CmdError::new(
            "format",
            format!("Those sheets do not form one comparable pair.{why}"),
        ));
    }
    Ok(pair_done(out.pairs.remove(0), &input.infos))
}

#[tauri::command]
pub async fn export_report(
    app: AppHandle,
    state: State<'_, AppState>,
    job_id: String,
    format: String,
    filter: Option<Filter>,
) -> CmdResult<Option<String>> {
    if filter.as_ref().is_some_and(|f| f.search.len() > 1000) {
        return Err(CmdError::new("request", "Search text is too long."));
    }
    let state_results = state.jobs.results(&job_id)?;
    let (ext, label) = match format.as_str() {
        "json" => ("json", "JSON report"),
        "markdown" => ("md", "Markdown report"),
        _ => return Err(CmdError::new("request", "Format must be json or markdown.")),
    };
    let default_name = format!(
        "rift-report{}.{ext}",
        if filter.is_some() { "-filtered" } else { "" }
    );
    // The native save panel confirms overwriting an existing file.
    let picked = app
        .dialog()
        .file()
        .set_title("Export RIFT report")
        .set_file_name(&default_name)
        .add_filter(label, &[ext])
        .blocking_save_file();
    let Some(fp) = picked else { return Ok(None) };
    let dest = fp
        .into_path()
        .map_err(|_| CmdError::new("request", "Unsupported file location."))?;
    if is_same_file_as_any(&dest, &state.input_paths()) {
        return Err(CmdError::new(
            "io",
            "Refusing to overwrite an input file. Choose another name.",
        ));
    }
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    blocking(move || {
        let results = state_results;
        let body = match &results.workbook {
            Some(wb) => workbook_body(&results.pairs, wb, ext, filter.as_ref()),
            None => report_body(&results.pairs[0], ext, filter.as_ref()),
        };
        write_atomic(&dest, body.as_bytes())
            .map_err(|e| CmdError::new("io", format!("Could not save the report: {}", e.kind())))?;
        Ok(Some(name))
    })
    .await
}

/// Report text for a finished job. `filter = None` is the full report.
fn report_body(done: &Done, ext: &str, filter: Option<&Filter>) -> String {
    let report = Report::build(&done.cmp, done.sources.clone(), &done.profile, filter);
    if ext == "json" {
        report.to_json()
    } else {
        report.to_markdown()
    }
}

pub const WORKBOOK_REPORT_FORMAT: &str = "roockrift-workbook-report";

/// Every sheet pair with its detection, header fields and totals, plus added, removed and
/// skipped sheets. A filter scopes the rows of every pair; counts stay full-run.
fn workbook_body(
    pairs: &[Arc<Done>],
    wb: &WorkbookMeta,
    ext: &str,
    filter: Option<&Filter>,
) -> String {
    let reports: Vec<Report> = pairs
        .iter()
        .map(|d| Report::build(&d.cmp, d.sources.clone(), &d.profile, filter))
        .collect();
    let rows: u64 = reports.iter().map(|r| r.scope.rows_included).sum();
    let summary = total(pairs);
    let kind = if filter.is_some() { "filtered" } else { "full" };
    if ext == "json" {
        let sheets: Vec<_> = pairs
            .iter()
            .zip(&reports)
            .map(|(d, r)| {
                let m = d.meta.as_ref();
                serde_json::json!({
                    "before": d.sources[0].sheet,
                    "after": d.sources[1].sheet,
                    "pairedBy": m.map(|m| &m.paired_by),
                    "beforeDetection": m.map(|m| &m.before_detection),
                    "afterDetection": m.map(|m| &m.after_detection),
                    "headerFields": m.map(|m| &m.header_fields),
                    "totals": m.map(|m| &m.totals),
                    "report": r,
                })
            })
            .collect();
        let v = serde_json::json!({
            "format": WORKBOOK_REPORT_FORMAT,
            "version": 1,
            "generator": {"name": "Roockrift", "shortName": "RIFT", "version": rift_core::ENGINE_VERSION},
            "sources": wb.input.infos,
            "scope": {"kind": kind, "filter": filter, "rowsIncluded": rows},
            "summary": summary,
            "addedSheets": wb.added,
            "removedSheets": wb.removed,
            "skippedSheets": wb.skipped,
            "sheets": sheets,
        });
        return serde_json::to_string_pretty(&v).unwrap_or_default() + "\n";
    }
    let mut o = format!(
        "# RIFT workbook report\n\nGenerated by Roockrift {} (RIFT — Revision Inspector for Tables).\n\n- Report: {} version 1\n- Files: {} → {}\n- Scope: {kind}, {rows} rows included across {} sheet pairs\n\n",
        md(rift_core::ENGINE_VERSION),
        md(WORKBOOK_REPORT_FORMAT),
        md(&wb.input.infos[0].name),
        md(&wb.input.infos[1].name),
        pairs.len()
    );
    o.push_str("## Sheet pairs\n\n| Before sheet | After sheet | Paired by | Header row | Start column | Key column | Mode | Confidence | Added | Removed | Modified | Unresolved |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for d in pairs {
        let s = &d.cmp.summary;
        let both = |f: fn(&Detect) -> String| {
            d.meta.as_ref().map_or("—".into(), |m| {
                let (b, a) = (f(&m.before_detection), f(&m.after_detection));
                if b == a {
                    b
                } else {
                    format!("{b} → {a}")
                }
            })
        };
        o.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            md(d.sources[0].sheet.as_deref().unwrap_or("—")),
            md(d.sources[1].sheet.as_deref().unwrap_or("—")),
            md(d.meta.as_ref().map_or("—", |m| m.paired_by.as_str())),
            both(|x| x.header_row.to_string()),
            both(|x| rift_core::col_letters(x.start_column as usize - 1)),
            both(|x| rift_core::col_letters(x.key_column as usize - 1)),
            both(|x| format!("{:?}", x.mode).to_lowercase()),
            both(|x| x.confidence.to_string()),
            s.added,
            s.removed,
            s.modified,
            s.unresolved_groups
        ));
    }
    for (title, names) in [
        ("Sheets only in Before", &wb.removed),
        ("Sheets only in After", &wb.added),
    ] {
        if !names.is_empty() {
            o.push_str(&format!("\n## {title}\n\n"));
            for n in names {
                o.push_str(&format!("- {}\n", md(n)));
            }
        }
    }
    if !wb.skipped.is_empty() {
        o.push_str("\n## Skipped sheets\n\n");
        for s in &wb.skipped {
            o.push_str(&format!(
                "- {}: {}\n",
                md(&sheet_pair(s.before.as_deref(), s.after.as_deref())),
                md(&s.reason)
            ));
            if !s.header_fields.is_empty() {
                o.push('\n');
                o.push_str(&field_table(&s.header_fields));
            }
        }
    }
    for (d, r) in pairs.iter().zip(&reports) {
        o.push_str(&format!(
            "\n## Sheet: {}\n\n",
            md(&sheet_pair(
                d.sources[0].sheet.as_deref(),
                d.sources[1].sheet.as_deref()
            ))
        ));
        if let Some(m) = &d.meta {
            for (title, fields) in [("Header fields", &m.header_fields), ("Totals", &m.totals)] {
                if !fields.is_empty() {
                    o.push_str(&format!("### {title}\n\n{}\n", field_table(fields)));
                }
            }
        }
        // Nest the pair report under this sheet heading. Escaped cell text never starts a line with '#'.
        for line in r.to_markdown().lines() {
            if line.starts_with('#') {
                o.push_str("##");
            }
            o.push_str(line);
            o.push('\n');
        }
    }
    o
}

fn sheet_pair(b: Option<&str>, a: Option<&str>) -> String {
    format!("{} ↔ {}", b.unwrap_or("—"), a.unwrap_or("—"))
}

fn field_table(fields: &[Field]) -> String {
    let cell = |c: &Option<rift_core::Cell>| c.as_ref().map_or("—".into(), |c| md(&c.display()));
    let mut o = String::from(
        "| Field | Before | After | Delta | Changed |\n| --- | --- | --- | --- | --- |\n",
    );
    for f in fields {
        o.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            md(&f.field),
            cell(&f.before),
            cell(&f.after),
            md(f.delta.as_deref().unwrap_or("—")),
            if f.changed { "yes" } else { "no" }
        ));
    }
    o
}

#[tauri::command]
pub async fn cancel_job(state: State<'_, AppState>, job_id: String) -> CmdResult<()> {
    state.jobs.cancel(&job_id);
    Ok(())
}

#[tauri::command]
pub async fn close_job(state: State<'_, AppState>, job_id: String) -> CmdResult<()> {
    state.jobs.close(&job_id);
    Ok(())
}

#[cfg(test)]
#[path = "../../crates/rift-core/examples/boq/mod.rs"]
#[allow(dead_code)]
mod boq;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn example_inputs(state: &AppState) -> (SideInput, SideInput) {
        let mk = |name: &str, text: &str| Source::Bytes {
            name: name.into(),
            data: Arc::new(text.as_bytes().to_vec()),
        };
        let b = state
            .register(mk("before.csv", example::BEFORE_CSV))
            .unwrap();
        let a = state.register(mk("after.csv", example::AFTER_CSV)).unwrap();
        let side = |h: &SourceHandle, label: &str| {
            let e = state.entry(&h.id).unwrap();
            let o = options(
                &e,
                &SourceSpec {
                    id: h.id.clone(),
                    sheet: None,
                    header_row: 1,
                    delimiter: None,
                },
                true,
            )
            .unwrap();
            SideInput {
                source: e.source.clone(),
                info: side_info(label, &e, &o),
                options: o,
            }
        };
        (side(&b, "Before"), side(&a, "After"))
    }

    fn wait(rx: &mpsc::Receiver<JobEvent>) -> JobEvent {
        loop {
            match rx.recv_timeout(Duration::from_secs(30)).unwrap() {
                JobEvent::Progress { .. } => continue,
                other => return other,
            }
        }
    }

    #[test]
    fn example_job_pages_and_details() {
        let state = AppState::default();
        let (b, a) = example_inputs(&state);
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let id = state
            .jobs
            .start(b, a, example::profile(), Limits::default(), move |e| {
                let _ = tx.lock().unwrap().send(e);
            })
            .unwrap();
        let JobEvent::Done { job_id, info } = wait(&rx) else {
            panic!("expected done")
        };
        assert_eq!(job_id, id);
        assert_eq!(
            (
                info.summary.added,
                info.summary.removed,
                info.summary.modified,
                info.summary.unchanged
            ),
            (1, 1, 1, 1)
        );
        let all = state
            .jobs
            .page(&id, 0, &Filter::default(), 0, 1000)
            .unwrap();
        assert_eq!(all.total, 4);
        let keys: Vec<String> = all.rows.iter().map(|r| r.row.key.join("/")).collect();
        assert_eq!(keys, ["A/001", "B/001", "A/002", "A/003"]);
        assert_eq!(all.rows[0].values[0], (Some("2".into()), Some("3".into())));
        let p = state.jobs.page(&id, 0, &Filter::default(), 1, 2).unwrap();
        assert_eq!((p.rows.len(), p.next_offset), (2, Some(3)));
        let d = state.jobs.detail(&id, 0, 0, "Qty", 0, 100).unwrap();
        assert_eq!(
            (
                d.before.as_str(),
                d.after.as_str(),
                d.before_cell.as_deref(),
                d.after_cell.as_deref()
            ),
            ("2", "3", Some("C2"), Some("C4"))
        );
        let d = state.jobs.detail(&id, 0, 1, "UnitPrice", 0, 100).unwrap();
        assert_eq!(d.reason, "equal under the comparison rules");
        state.jobs.close(&id);
        assert_eq!(
            state
                .jobs
                .page(&id, 0, &Filter::default(), 0, 10)
                .unwrap_err()
                .kind,
            "stale"
        );
    }

    #[test]
    fn canceled_job_never_completes_and_next_job_is_clean() {
        let state = AppState::default();
        let big: String = std::iter::once("K,V\n".to_string())
            .chain((0..400_000).map(|i| format!("k{i},v\n")))
            .collect();
        let mk = |name: &str| Source::Bytes {
            name: name.into(),
            data: Arc::new(big.as_bytes().to_vec()),
        };
        let opts = ReadOptions::default();
        let info = |s: &str| SourceInfo {
            side: s.into(),
            name: "big.csv".into(),
            format: Format::Csv,
            sheet: None,
            header_row: 1,
        };
        let profile = Profile {
            version: 1,
            name: "t".into(),
            key: vec!["K".into()],
            column_map: Default::default(),
            ignore: vec![],
            comparison: Default::default(),
            sheets: vec![],
        };
        let (tx, rx) = mpsc::channel();
        let tx2 = tx.clone();
        let tx = Mutex::new(tx);
        let id = state
            .jobs
            .start(
                SideInput {
                    source: mk("b.csv"),
                    options: opts.clone(),
                    info: info("Before"),
                },
                SideInput {
                    source: mk("a.csv"),
                    options: opts,
                    info: info("After"),
                },
                profile,
                Limits::default(),
                move |e| {
                    let _ = tx.lock().unwrap().send(e);
                },
            )
            .unwrap();
        let t0 = std::time::Instant::now();
        state.jobs.cancel(&id);
        let ev = wait(&rx);
        let stopped = t0.elapsed();
        assert!(matches!(ev, JobEvent::Canceled { .. }), "got {ev:?}");
        assert!(state.jobs.page(&id, 0, &Filter::default(), 0, 10).is_err());
        eprintln!("worker stop after cancel: {stopped:?}");
        // A new small job right after shows only its own results.
        let (b, a) = example_inputs(&state);
        let tx2 = Mutex::new(tx2);
        let id2 = state
            .jobs
            .start(b, a, example::profile(), Limits::default(), move |e| {
                let _ = tx2.lock().unwrap().send(e);
            })
            .unwrap();
        let JobEvent::Done { job_id, .. } = wait(&rx) else {
            panic!()
        };
        assert_eq!(job_id, id2);
        assert_eq!(
            state
                .jobs
                .page(&id2, 0, &Filter::default(), 0, 10)
                .unwrap()
                .total,
            4
        );
    }

    #[test]
    fn page_bounds_are_enforced() {
        let state = AppState::default();
        let rows: String = std::iter::once("K,V\n".to_string())
            .chain((0..1000).map(|i| format!("k{i},{}\n", "x".repeat(2000))))
            .collect();
        let rows2 = rows.replace(",x", ",y");
        let mk = |t: &str| Source::Bytes {
            name: "t.csv".into(),
            data: Arc::new(t.as_bytes().to_vec()),
        };
        let info = |s: &str| SourceInfo {
            side: s.into(),
            name: "t.csv".into(),
            format: Format::Csv,
            sheet: None,
            header_row: 1,
        };
        let profile = Profile {
            version: 1,
            name: "t".into(),
            key: vec!["K".into()],
            column_map: Default::default(),
            ignore: vec![],
            comparison: Default::default(),
            sheets: vec![],
        };
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let id = state
            .jobs
            .start(
                SideInput {
                    source: mk(&rows),
                    options: ReadOptions::default(),
                    info: info("Before"),
                },
                SideInput {
                    source: mk(&rows2),
                    options: ReadOptions::default(),
                    info: info("After"),
                },
                profile,
                Limits::default(),
                move |e| {
                    let _ = tx.lock().unwrap().send(e);
                },
            )
            .unwrap();
        assert!(matches!(wait(&rx), JobEvent::Done { .. }));
        let p = state
            .jobs
            .page(&id, 0, &Filter::default(), 0, 10_000)
            .unwrap();
        assert!(p.rows.len() <= crate::jobs::MAX_PAGE_ROWS);
        assert!(serde_json::to_vec(&p).unwrap().len() <= crate::jobs::MAX_PAGE_BYTES + 4096);
        assert!(
            p.rows[0].row.changes[0].before.chars().count() <= 121,
            "previews are truncated"
        );
        let d = state.jobs.detail(&id, 0, 0, "V", 0, 500).unwrap();
        assert_eq!((d.before.chars().count(), d.total_chars), (500, 2000));
    }

    fn csv_side(name: &str, text: String, label: &str) -> SideInput {
        SideInput {
            source: Source::Bytes {
                name: name.into(),
                data: Arc::new(text.into_bytes()),
            },
            options: ReadOptions::default(),
            info: SourceInfo {
                side: label.into(),
                name: name.into(),
                format: Format::Csv,
                sheet: None,
                header_row: 1,
            },
        }
    }

    fn run_done(b: SideInput, a: SideInput, profile: Profile) -> (AppState, String) {
        let state = AppState::default();
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let id = state
            .jobs
            .start(b, a, profile, Limits::default(), move |e| {
                let _ = tx.lock().unwrap().send(e);
            })
            .unwrap();
        match wait(&rx) {
            JobEvent::Done { .. } => (state, id),
            other => panic!("expected done, got {other:?}"),
        }
    }

    fn keyed(key: &str) -> Profile {
        Profile::from_json(&format!(r#"{{"version":1,"name":"t","key":["{key}"]}}"#)).unwrap()
    }

    /// Independent oracle: resolve an A1-style reference against the parsed table.
    fn at(t: &rift_core::Table, cell: &str) -> String {
        let split = cell.find(|c: char| c.is_ascii_digit()).unwrap();
        let col = cell[..split]
            .bytes()
            .fold(0usize, |n, b| n * 26 + (b - b'A' + 1) as usize)
            - 1;
        let row: u32 = cell[split..].parse().unwrap();
        let r = t.rows.iter().find(|r| r.source_row == row).unwrap();
        r.get(col).display()
    }

    /// For every row and compared field: the inspector's coordinates point at the
    /// exact raw value it shows, and agree with the change list.
    fn assert_details_match_sources(state: &AppState, id: &str) {
        let done = state.jobs.pair(id, 0).unwrap();
        for (i, row) in done.cmp.rows.iter().enumerate() {
            for f in &done.plan.fields {
                let d = state
                    .jobs
                    .detail(id, 0, i as u32, &f.before_name, 0, 1 << 20)
                    .unwrap();
                assert_eq!(d.before_cell.is_some(), row.before_row.is_some());
                assert_eq!(d.after_cell.is_some(), row.after_row.is_some());
                if let Some(c) = &d.before_cell {
                    assert_eq!(at(&done.before, c), d.before, "before {c}");
                }
                if let Some(c) = &d.after_cell {
                    assert_eq!(at(&done.after, c), d.after, "after {c}");
                }
                if let Some(ch) = row.changes.iter().find(|c| c.field == f.before_name) {
                    assert_eq!(d.before_cell.as_deref(), Some(ch.before_cell.as_str()));
                    assert_eq!(d.after_cell.as_deref(), Some(ch.after_cell.as_str()));
                    assert_eq!((&d.before, &d.after), (&ch.before, &ch.after));
                    assert_eq!(d.reason, ch.reason);
                }
            }
        }
    }

    fn detail_of(state: &AppState, id: &str, key: &str, field: &str) -> Detail {
        let done = state.jobs.pair(id, 0).unwrap();
        let i = done.cmp.rows.iter().position(|r| r.key == [key]).unwrap();
        state
            .jobs
            .detail(id, 0, i as u32, field, 0, 1 << 20)
            .unwrap()
    }

    #[test]
    fn inspector_coordinates_and_raw_values_match_csv_sources() {
        let (a200, b200) = ("a".repeat(200), "b".repeat(200));
        // Header on row 2; a quoted newline keeps k1 as one logical record (row 3).
        let before = format!(
            "Inventory export\nId,Code,Text,Long\nk1,007,\"line one\nline two\",{a200}\nk2,010,Zoë,short\n"
        );
        // Columns permuted and rows moved on the After side.
        let after =
            format!("Long,Id,Text,Code\nshort,k2,Zoë!,010\n{b200},k1,\"line one\r\nline 2\",007\n");
        let mut b = csv_side("before.csv", before, "Before");
        b.options.header_row = 2;
        b.info.header_row = 2;
        let a = csv_side("after.csv", after, "After");
        let (state, id) = run_done(b, a, keyed("Id"));
        assert_details_match_sources(&state, &id);

        let d = detail_of(&state, &id, "k1", "Text");
        assert_eq!(
            (
                d.before.as_str(),
                d.after.as_str(),
                d.before_cell.as_deref(),
                d.after_cell.as_deref()
            ),
            (
                "line one\nline two",
                "line one\r\nline 2",
                Some("C3"),
                Some("C3")
            )
        );
        let d = detail_of(&state, &id, "k1", "Long");
        assert_eq!((d.before, d.after), (a200.clone(), b200));
        assert_eq!(
            (d.before_cell.as_deref(), d.after_cell.as_deref()),
            (Some("D3"), Some("A3"))
        );
        // Leading zeros survive and unchanged cells still report both positions.
        let d = detail_of(&state, &id, "k1", "Code");
        assert_eq!(
            (
                d.before.as_str(),
                d.after.as_str(),
                d.before_cell.as_deref(),
                d.after_cell.as_deref(),
                d.reason.as_str()
            ),
            ("007", "007", Some("B3"), Some("D3"), "equal")
        );
        let d = detail_of(&state, &id, "k2", "Text");
        assert_eq!(
            (
                d.before.as_str(),
                d.after.as_str(),
                d.before_cell.as_deref(),
                d.after_cell.as_deref()
            ),
            ("Zoë", "Zoë!", Some("C4"), Some("C2"))
        );
        // The grid gets a truncated preview; the inspector gets the full raw value.
        let page = state.jobs.page(&id, 0, &Filter::default(), 0, 10).unwrap();
        let k1 = page.rows.iter().find(|r| r.row.key == ["k1"]).unwrap();
        let long = k1.row.changes.iter().find(|c| c.field == "Long").unwrap();
        assert!(long.before.chars().count() < 200);
        // Chunked reads concatenate back to the raw value.
        let i = k1.row_id;
        let first = state.jobs.detail(&id, 0, i, "Long", 0, 150).unwrap();
        let rest = state.jobs.detail(&id, 0, i, "Long", 150, 150).unwrap();
        assert_eq!((first.total_chars, rest.offset), (200, 150));
        assert_eq!(first.before + &rest.before, a200);
    }

    #[test]
    fn inspector_coordinates_and_raw_values_match_xlsx_sources() {
        use rift_core::testutil::{n, s, workbook, Sheet, XCell};
        let f = |e: &str, v: &str| XCell::F(e.into(), Some(v.into()));
        // Table starts at B3, so column letters and rows are absolute sheet positions.
        let before = workbook(&[Sheet {
            name: "Data".into(),
            rows: vec![
                (1, 0, vec![s("Title")]),
                (3, 1, vec![s("Id"), s("Val"), s("Calc")]),
                (4, 1, vec![s("k1"), n("1"), f("C4*2", "2")]),
                (9, 1, vec![s("k2"), n("5"), f("C9*2", "10")]),
            ],
        }]);
        let after = workbook(&[Sheet::dense(
            "Data",
            vec![
                vec![s("Id"), s("Val"), s("Calc")],
                vec![s("k2"), n("5"), n("10")],
                vec![s("k1"), n("7"), f("B3*2", "14")],
            ],
        )]);
        let side = |name: &str, data: Vec<u8>, label: &str, header_row: u32| SideInput {
            source: Source::Bytes {
                name: name.into(),
                data: Arc::new(data),
            },
            options: ReadOptions {
                header_row,
                formulas: true,
                ..ReadOptions::default()
            },
            info: SourceInfo {
                side: label.into(),
                name: name.into(),
                format: Format::Xlsx,
                sheet: Some("Data".into()),
                header_row,
            },
        };
        let mut p = keyed("Id");
        p.column_map = [("Id", "Id"), ("Val", "Val"), ("Calc", "Calc")]
            .map(|(a, b)| (a.into(), b.into()))
            .into();
        let (state, id) = run_done(
            side("before.xlsx", before, "Before", 3),
            side("after.xlsx", after, "After", 1),
            p,
        );
        assert_details_match_sources(&state, &id);
        let cells = |d: &Detail| {
            (
                d.before.clone(),
                d.after.clone(),
                d.before_cell.clone().unwrap_or_default(),
                d.after_cell.clone().unwrap_or_default(),
            )
        };
        let own = |a: &str, b: &str, c: &str, d: &str| {
            (a.to_string(), b.to_string(), c.to_string(), d.to_string())
        };
        assert_eq!(
            cells(&detail_of(&state, &id, "k1", "Val")),
            own("1", "7", "C4", "B3")
        );
        assert_eq!(
            cells(&detail_of(&state, &id, "k1", "Calc")),
            own("=C4*2", "=B3*2", "D4", "C3")
        );
        let d = detail_of(&state, &id, "k2", "Calc");
        assert_eq!(cells(&d), own("=C9*2", "10", "D9", "C2"));
        assert!(d.reason.contains("formula"), "{}", d.reason);
        assert_eq!(
            cells(&detail_of(&state, &id, "k2", "Val")),
            own("5", "5", "C9", "B2")
        );
    }

    #[test]
    fn full_and_filtered_exports_in_json_and_markdown() {
        use rift_core::Status;
        let (state, id) = {
            let (b, a) = example_inputs(&AppState::default());
            let mut p = example::profile();
            p.name = "Inventory <by> site".into();
            run_done(
                SideInput {
                    info: SourceInfo {
                        name: "before_*v1*|draft.csv".into(),
                        ..b.info
                    },
                    ..b
                },
                a,
                p,
            )
        };
        let done = state.jobs.pair(&id, 0).unwrap();
        let keys = |r: &Report| r.rows.iter().map(|x| x.key.join("/")).collect::<Vec<_>>();
        // The UI's default view: changed and unresolved rows.
        let visible = Filter {
            statuses: vec![
                Status::Added,
                Status::Removed,
                Status::Modified,
                Status::Unresolved,
            ],
            search: String::new(),
        };
        let narrow = Filter {
            statuses: vec![],
            search: "003".into(),
        };
        // Viewing a filter first must not leak into a full export.
        state.jobs.page(&id, 0, &visible, 0, 10).unwrap();

        let full = Report::from_json(&report_body(&done, "json", None)).unwrap();
        assert_eq!(full.scope.kind, "full");
        assert_eq!(full.scope.filter, None);
        assert_eq!(keys(&full), ["A/001", "B/001", "A/002", "A/003"]);
        assert_eq!(full.rows, done.cmp.rows);
        assert_eq!(full.summary, done.cmp.summary);
        assert_eq!(full.sources[0].name, "before_*v1*|draft.csv");

        let vis = Report::from_json(&report_body(&done, "json", Some(&visible))).unwrap();
        assert_eq!(vis.scope.kind, "filtered");
        assert_eq!(vis.scope.filter.as_ref(), Some(&visible));
        assert_eq!(vis.scope.rows_included, 3);
        assert_eq!(keys(&vis), ["A/001", "A/002", "A/003"]);
        assert_eq!(vis.summary, full.summary, "filters never change counts");
        assert_eq!(vis.rows[0], full.rows[0], "row details are not trimmed");
        let one = Report::from_json(&report_body(&done, "json", Some(&narrow))).unwrap();
        assert_eq!(keys(&one), ["A/003"]);
        assert_eq!(one.summary, full.summary);

        let md_full = report_body(&done, "md", None);
        let md_vis = report_body(&done, "md", Some(&visible));
        for k in ["A / 001", "B / 001", "A / 002", "A / 003"] {
            let esc = rift_core::report::md(k);
            assert!(md_full.contains(&format!("| {esc} |")), "full has {k}");
            assert_eq!(
                md_vis.contains(&format!("| {esc} |")),
                k != "B / 001",
                "visible has {k}"
            );
        }
        assert!(md_full.contains("- Scope: full, 4 rows included"));
        assert!(!md_full.contains("Filtered export"));
        assert!(md_vis.contains("- Scope: filtered, 3 rows included"));
        assert!(md_vis.contains(
            "> Filtered export: 3 of the rows above (statuses: added, removed, modified, unresolved; search: none)"
        ));
        let summary_row = "| 1 | 1 | 1 | 1 | 0 | 0 | 0 | 1 |";
        assert!(md_full.contains(summary_row) && md_vis.contains(summary_row));
        // Cell coordinates and raw values in the row details, with renamed columns shown.
        assert!(
            md_full.contains("Qty\\: “2” → “3” \\(C2 → C4\\)"),
            "{md_full}"
        );
        assert!(md_full.contains("Qty → Quantity"));
        // Source names and profile text are escaped; no raw HTML or table breaks.
        assert!(md_full.contains("before\\_\\*v1\\*\\|draft\\.csv"));
        assert!(md_full.contains("Inventory &lt;by&gt; site"));
        assert!(!md_full.contains("<by>"));

        // Through the same atomic write as the command, into a path with spaces and Unicode.
        let dir = std::env::temp_dir().join(format!("rift-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("rapport é 1.json");
        std::fs::write(&dest, "old").unwrap();
        write_atomic(&dest, report_body(&done, "json", Some(&visible)).as_bytes()).unwrap();
        let back = Report::from_json(&std::fs::read_to_string(&dest).unwrap()).unwrap();
        assert_eq!(back, vis);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn large_job_pages_every_filtered_row_once() {
        use crate::jobs::MAX_PAGE_ROWS;
        use rift_core::testutil::{bench_rows, rows_csv};
        use rift_core::Status;
        let state = AppState::default();
        let (h, b, a) = bench_rows(100_000, 42);
        let profile = Profile::from_json(r#"{"version":1,"name":"Bench","key":["Key"]}"#).unwrap();
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let id = state
            .jobs
            .start(
                csv_side("b.csv", rows_csv(&h, &b), "Before"),
                csv_side("a.csv", rows_csv(&h, &a), "After"),
                profile.clone(),
                Limits::default(),
                move |e| {
                    let _ = tx.lock().unwrap().send(e);
                },
            )
            .unwrap();
        let JobEvent::Done { info, .. } = wait(&rx) else {
            panic!("expected done")
        };
        let s = &info.summary;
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
        // Walk the continuation chain: capped pages, every modified row exactly once, in order.
        let f = Filter {
            statuses: vec![Status::Modified],
            search: String::new(),
        };
        let (mut offset, mut seen, mut pages) = (Some(0u64), Vec::new(), 0);
        while let Some(o) = offset {
            let p = state.jobs.page(&id, 0, &f, o, 10_000).unwrap();
            assert_eq!(p.total, 10_000);
            assert!(p.rows.len() <= MAX_PAGE_ROWS);
            assert!(p.rows.iter().all(|r| r.row.status == Status::Modified));
            seen.extend(p.rows.iter().map(|r| r.row_id));
            offset = p.next_offset;
            pages += 1;
        }
        assert_eq!((seen.len(), pages), (10_000, 50));
        assert!(seen.windows(2).all(|w| w[0] < w[1]));
        // Search narrows the total; offsets past the end return an empty final page.
        let one = Filter {
            statuses: vec![],
            search: "K0099990".into(),
        };
        assert_eq!(state.jobs.page(&id, 0, &one, 0, 10).unwrap().total, 1);
        let end = state.jobs.page(&id, 0, &f, 20_000, 10).unwrap();
        assert_eq!((end.rows.len(), end.next_offset), (0, None));

        // Closing a running job: terminal event is Canceled, never Done, and reads are stale.
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let id2 = state
            .jobs
            .start(
                csv_side("b.csv", rows_csv(&h, &b), "Before"),
                csv_side("a.csv", rows_csv(&h, &a), "After"),
                profile,
                Limits::default(),
                move |e| {
                    let _ = tx.lock().unwrap().send(e);
                },
            )
            .unwrap();
        state.jobs.close(&id2);
        assert!(matches!(wait(&rx), JobEvent::Canceled { .. }));
        let err = state.jobs.page(&id2, 0, &f, 0, 10).unwrap_err();
        assert_eq!(err.kind, "stale");
    }

    use super::boq;

    #[test]
    fn workbook_job_pairs_reruns_one_pair_and_exports_everything() {
        let state = AppState::default();
        let mk = |name: &str, data: Vec<u8>| Source::Bytes {
            name: name.into(),
            data: Arc::new(data),
        };
        let b = state
            .register(mk("config-before.xlsx", boq::config(false)))
            .unwrap();
        let a = state
            .register(mk("config-after.xlsx", boq::config(true)))
            .unwrap();
        let (be, ae) = (state.entry(&b.id).unwrap(), state.entry(&a.id).unwrap());
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let id = state
            .jobs
            .start_workbook(workbook_input(&be, &ae), Limits::default(), move |e| {
                let _ = tx.lock().unwrap().send(e);
            })
            .unwrap();
        let JobEvent::Done { info, .. } = wait(&rx) else {
            panic!("workbook job failed")
        };
        let wb = info.workbook.as_ref().unwrap();
        assert_eq!(wb.pairs.len(), 2);
        assert_eq!(wb.skipped[0].before.as_deref(), Some("Summary"));
        assert_eq!(wb.pairs[0].info.warnings.len(), 1, "duplicate scope note");
        assert!(wb.pairs[0].meta.totals.iter().any(|t| t.delta.is_some()));
        let pair_total: u64 = wb.pairs.iter().map(|p| p.info.summary.added).sum();
        assert_eq!(info.summary.added, pair_total);
        // Paths never reach the UI: only base names.
        let json = serde_json::to_string(&*info).unwrap();
        assert!(json.contains("config-before.xlsx") && !json.contains('/'));
        // Each pair pages on its own.
        let p1 = state.jobs.page(&id, 1, &Filter::default(), 0, 10).unwrap();
        assert_eq!(p1.total, wb.pairs[1].info.summary.unchanged);
        assert_eq!(
            state
                .jobs
                .page(&id, 2, &Filter::default(), 0, 10)
                .unwrap_err()
                .kind,
            "range"
        );

        // Re-run pair 0 in aggregate mode; pair 1 is untouched.
        let before_p1 = state.jobs.pair(&id, 1).unwrap();
        let mut profile = wb.pairs[0].profile.clone();
        profile.comparison.duplicate_mode = Some(rift_core::DuplicateMode::Aggregate);
        let side = |s: &Option<String>| SheetSpec {
            sheet: s.clone(),
            header_row: 0,
        };
        let src = &wb.pairs[0].info.sources;
        let results = state.jobs.results(&id).unwrap();
        let input = &results.workbook.as_ref().unwrap().input;
        let done = rerun(input, &side(&src[0].sheet), &side(&src[1].sheet), profile).unwrap();
        let info0 = pair_info(&done).unwrap();
        assert_eq!(
            info0.meta.before_detection.mode,
            rift_core::DuplicateMode::Aggregate
        );
        state.jobs.replace_pair(&id, 0, done).unwrap();
        assert!(Arc::ptr_eq(&before_p1, &state.jobs.pair(&id, 1).unwrap()));
        let bad = SheetSpec {
            sheet: Some("Nope".into()),
            header_row: 0,
        };
        assert!(rerun(input, &bad, &bad, wb.pairs[0].profile.clone()).is_err());

        // Reports cover every pair, detection, header fields, totals and skipped sheets.
        let results = state.jobs.results(&id).unwrap();
        let meta = results.workbook.as_ref().unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&workbook_body(&results.pairs, meta, "json", None)).unwrap();
        assert_eq!(v["format"], WORKBOOK_REPORT_FORMAT);
        assert_eq!(v["sheets"].as_array().unwrap().len(), 2);
        assert_eq!(v["sheets"][0]["beforeDetection"]["mode"], "aggregate");
        assert!(v["sheets"][0]["totals"]
            .as_array()
            .is_some_and(|t| !t.is_empty()));
        assert_eq!(v["skippedSheets"][0]["before"], "Summary");
        assert!(v["skippedSheets"][0]["headerFields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["field"] == "Export Date"));
        let added_only = Filter {
            statuses: vec![rift_core::Status::Added],
            search: String::new(),
        };
        let fv: serde_json::Value = serde_json::from_str(&workbook_body(
            &results.pairs,
            meta,
            "json",
            Some(&added_only),
        ))
        .unwrap();
        assert_eq!(fv["scope"]["kind"], "filtered");
        for s in fv["sheets"].as_array().unwrap() {
            assert!(s["report"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["status"] == "added"));
        }
        let md = workbook_body(&results.pairs, meta, "md", None);
        for needle in [
            "## Sheet pairs",
            "## Skipped sheets",
            "Export Date",
            "### Totals",
            "aggregate",
        ] {
            assert!(md.contains(needle), "markdown lacks {needle}");
        }
    }
}
