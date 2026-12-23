//! Comparison workers: cancellation, throttled progress, paging and disposal.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rift_core::diff::diff_cell;
use rift_core::matching::{plan, Plan, Profile};
use rift_core::readers::truncate;
use rift_core::report::SourceInfo;
use rift_core::{
    compare, compare_workbooks, read_table, Cell, Comparison, Control, DuplicateMode, Error,
    Filter, Limits, ReadOptions, RowResult, SheetPair, Source, Summary, Table, WorkbookOptions,
};
use serde::Serialize;

pub const MAX_PAGE_ROWS: usize = 200;
pub const MAX_PAGE_BYTES: usize = 1024 * 1024;
pub const MAX_DETAIL_CHARS: usize = 256 * 1024;
const PREVIEW_CHARS: usize = 120;
const MAX_ACTIVE: usize = 2;
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CmdError {
    pub kind: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

impl CmdError {
    pub fn new(kind: &str, message: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
            row: None,
            column: None,
        }
    }
}

impl From<Error> for CmdError {
    fn from(e: Error) -> Self {
        let kind = match &e {
            Error::Io(_) => "io",
            Error::Parse { .. } => "parse",
            Error::Limit(_) => "limit",
            Error::Mapping(_) => "mapping",
            Error::Format(_) => "format",
            Error::Canceled => "canceled",
        };
        let (row, column, message) = match &e {
            Error::Parse {
                message,
                row,
                column,
            } => (*row, *column, message.clone()),
            other => (None, None, other.to_string()),
        };
        CmdError {
            kind: kind.into(),
            message,
            row,
            column,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobInfo {
    pub summary: rift_core::Summary,
    pub schema_changes: Vec<rift_core::SchemaChange>,
    pub warnings: Vec<rift_core::Warning>,
    pub key_fields: Vec<String>,
    pub fields: Vec<(String, String)>,
    pub sources: Vec<SourceInfo>,
    /// Workbook runs only: one entry per sheet pair; `summary` above is the workbook total.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workbook: Option<WorkbookInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbookInfo {
    pub pairs: Vec<PairInfo>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairInfo {
    #[serde(flatten)]
    pub info: JobInfo,
    pub profile: Profile,
    pub before_headers: Vec<String>,
    pub after_headers: Vec<String>,
    #[serde(flatten)]
    pub meta: PairMeta,
}

/// Owned, cloneable copies of rift-core's detection output for the UI and reports.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub field: String,
    pub before: Option<Cell>,
    pub after: Option<Cell>,
    pub changed: bool,
    pub delta: Option<String>,
}

impl From<rift_core::FieldDiff> for Field {
    fn from(f: rift_core::FieldDiff) -> Self {
        Self {
            field: f.field,
            before: f.before,
            after: f.after,
            changed: f.changed,
            delta: f.delta,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Detect {
    pub header_row: u32,
    pub start_column: u32,
    pub key_column: u32,
    pub mode: DuplicateMode,
    pub confidence: u8,
    pub reasons: Vec<String>,
}

impl From<rift_core::Detection> for Detect {
    fn from(d: rift_core::Detection) -> Self {
        Self {
            header_row: d.header_row,
            start_column: d.start_column,
            key_column: d.key_column,
            mode: d.mode,
            confidence: d.confidence,
            reasons: d.reasons,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Skipped {
    pub before: Option<String>,
    pub after: Option<String>,
    pub reason: String,
    pub header_fields: Vec<Field>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairMeta {
    pub before_detection: Detect,
    pub after_detection: Detect,
    pub paired_by: String,
    pub header_fields: Vec<Field>,
    pub totals: Vec<Field>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum JobEvent {
    Progress {
        job_id: String,
        phase: String,
        rows: u64,
    },
    Done {
        job_id: String,
        info: Box<JobInfo>,
    },
    Failed {
        job_id: String,
        error: CmdError,
    },
    Canceled {
        job_id: String,
    },
}

/// One side of a comparison request, resolved by the shell.
pub struct SideInput {
    pub source: Source,
    pub options: ReadOptions,
    pub info: SourceInfo,
}

pub struct Done {
    pub cmp: Comparison,
    pub before: Table,
    pub after: Table,
    pub plan: Plan,
    pub profile: Profile,
    pub sources: Vec<SourceInfo>,
    /// Workbook pairs only.
    pub meta: Option<PairMeta>,
    filtered: Mutex<Option<(Filter, Arc<Vec<u32>>)>>,
}

/// Both workbook sources, kept so one pair can be re-run without the UI seeing paths.
pub struct WorkbookInput {
    pub before: Source,
    pub after: Source,
    /// Base names and formats; sheet and header row are per pair.
    pub infos: [SourceInfo; 2],
}

pub struct WorkbookMeta {
    pub input: WorkbookInput,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub skipped: Vec<Skipped>,
}

/// A finished job: one pair for table comparisons, one per sheet pair for workbooks.
#[derive(Clone)]
pub struct Results {
    pub pairs: Vec<Arc<Done>>,
    pub workbook: Option<Arc<WorkbookMeta>>,
}

struct Job {
    cancel: Arc<AtomicBool>,
    done: Mutex<Option<Results>>,
}

#[derive(Default)]
pub struct Jobs {
    map: Mutex<HashMap<String, Arc<Job>>>,
    active: Arc<AtomicUsize>,
    next: AtomicU64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PageRow {
    pub row_id: u32,
    #[serde(flatten)]
    pub row: RowResult,
    pub values: Vec<(Option<String>, Option<String>)>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub total: u64,
    pub offset: u64,
    pub rows: Vec<PageRow>,
    pub next_offset: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub field: String,
    pub before_name: String,
    pub after_name: String,
    pub before: String,
    pub after: String,
    pub before_cell: Option<String>,
    pub after_cell: Option<String>,
    pub reason: String,
    pub total_chars: u64,
    pub offset: u64,
}

impl Jobs {
    /// Start a comparison on a bounded worker thread. Returns the job ID immediately.
    pub fn start<F>(
        &self,
        before: SideInput,
        after: SideInput,
        profile: Profile,
        limits: Limits,
        sink: F,
    ) -> Result<String, CmdError>
    where
        F: Fn(JobEvent) + Send + Sync + 'static,
    {
        self.spawn(sink, move |ctl, offset| {
            run(before, after, profile, limits, ctl, offset).map(|d| Results {
                pairs: vec![Arc::new(d)],
                workbook: None,
            })
        })
    }

    /// Detect and compare every sheet pair with automatic settings.
    pub fn start_workbook<F>(
        &self,
        input: WorkbookInput,
        limits: Limits,
        sink: F,
    ) -> Result<String, CmdError>
    where
        F: Fn(JobEvent) + Send + Sync + 'static,
    {
        self.spawn(sink, move |ctl, _| {
            let out = compare_workbooks(
                &input.before,
                &input.after,
                &WorkbookOptions::default(),
                &limits,
                ctl,
            )?;
            ctl.check()?;
            let skipped = out
                .skipped
                .into_iter()
                .map(|s| Skipped {
                    before: s.before,
                    after: s.after,
                    reason: s.reason,
                    header_fields: s.header_fields.into_iter().map(Field::from).collect(),
                })
                .collect();
            Ok(Results {
                pairs: out
                    .pairs
                    .into_iter()
                    .map(|p| Arc::new(pair_done(p, &input.infos)))
                    .collect(),
                workbook: Some(Arc::new(WorkbookMeta {
                    input,
                    added: out.added,
                    removed: out.removed,
                    skipped,
                })),
            })
        })
    }

    fn spawn<F, W>(&self, sink: F, work: W) -> Result<String, CmdError>
    where
        F: Fn(JobEvent) + Send + Sync + 'static,
        W: FnOnce(&Control, &AtomicU64) -> rift_core::Result<Results> + Send + 'static,
    {
        if self.active.load(Ordering::SeqCst) >= MAX_ACTIVE {
            return Err(CmdError::new(
                "busy",
                "Earlier comparisons are still stopping. Try again in a moment.",
            ));
        }
        let id = format!("job-{}", self.next.fetch_add(1, Ordering::SeqCst) + 1);
        let job = Arc::new(Job {
            cancel: Arc::new(AtomicBool::new(false)),
            done: Mutex::new(None),
        });
        self.map
            .lock()
            .unwrap()
            .insert(id.clone(), Arc::clone(&job));
        self.active.fetch_add(1, Ordering::SeqCst);
        let active = Arc::clone(&self.active);
        let jid = id.clone();
        std::thread::Builder::new()
            .name(format!("rift-{id}"))
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let last = Mutex::new(Instant::now() - PROGRESS_EVERY);
                    let phase_offset = AtomicU64::new(0);
                    let progress = |phase: &str, rows: u64| {
                        let mut l = last.lock().unwrap();
                        if l.elapsed() >= PROGRESS_EVERY && !job.cancel.load(Ordering::Relaxed) {
                            *l = Instant::now();
                            sink(JobEvent::Progress {
                                job_id: jid.clone(),
                                phase: phase.into(),
                                rows: rows + phase_offset.load(Ordering::Relaxed),
                            });
                        }
                    };
                    let ctl = Control {
                        cancel: Some(&job.cancel),
                        progress: Some(&progress),
                    };
                    work(&ctl, &phase_offset)
                }));
                let event = match result {
                    Ok(Ok(done)) => {
                        let info = done_info(&done);
                        *job.done.lock().unwrap() = Some(done);
                        JobEvent::Done {
                            job_id: jid.clone(),
                            info: Box::new(info),
                        }
                    }
                    Ok(Err(Error::Canceled)) => JobEvent::Canceled {
                        job_id: jid.clone(),
                    },
                    Ok(Err(e)) => JobEvent::Failed {
                        job_id: jid.clone(),
                        error: e.into(),
                    },
                    Err(_) => JobEvent::Failed {
                        job_id: jid.clone(),
                        error: CmdError::new(
                            "internal",
                            "The comparison stopped unexpectedly. The input may be malformed.",
                        ),
                    },
                };
                // Never report a canceled run as complete.
                let event = if job.cancel.load(Ordering::SeqCst) {
                    JobEvent::Canceled {
                        job_id: jid.clone(),
                    }
                } else {
                    event
                };
                if job.cancel.load(Ordering::SeqCst) {
                    job.done.lock().unwrap().take();
                }
                active.fetch_sub(1, Ordering::SeqCst);
                sink(event);
            })
            .map_err(|e| CmdError::new("internal", format!("Could not start worker: {e}")))?;
        Ok(id)
    }

    pub fn cancel(&self, id: &str) {
        if let Some(j) = self.map.lock().unwrap().get(id) {
            j.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Cancel and release everything for a job. Later events and reads are ignored.
    pub fn close(&self, id: &str) {
        if let Some(j) = self.map.lock().unwrap().remove(id) {
            j.cancel.store(true, Ordering::SeqCst);
            j.done.lock().unwrap().take();
        }
    }

    pub fn results(&self, id: &str) -> Result<Results, CmdError> {
        let map = self.map.lock().unwrap();
        let job = map
            .get(id)
            .ok_or_else(|| CmdError::new("stale", "This comparison was closed."))?;
        let done = job.done.lock().unwrap().clone();
        done.ok_or_else(|| CmdError::new("pending", "This comparison has not finished."))
    }

    pub fn pair(&self, id: &str, pair: usize) -> Result<Arc<Done>, CmdError> {
        self.results(id)?
            .pairs
            .get(pair)
            .cloned()
            .ok_or_else(|| CmdError::new("range", "No such sheet pair."))
    }

    /// Swap in a re-run pair. Readers holding the old `Arc` finish on the old data.
    pub fn replace_pair(&self, id: &str, pair: usize, done: Done) -> Result<(), CmdError> {
        let map = self.map.lock().unwrap();
        let job = map
            .get(id)
            .ok_or_else(|| CmdError::new("stale", "This comparison was closed."))?;
        let mut guard = job.done.lock().unwrap();
        let slot = guard
            .as_mut()
            .and_then(|r| r.pairs.get_mut(pair))
            .ok_or_else(|| CmdError::new("range", "No such sheet pair."))?;
        *slot = Arc::new(done);
        Ok(())
    }

    pub fn page(
        &self,
        id: &str,
        pair: usize,
        filter: &Filter,
        offset: u64,
        limit: u64,
    ) -> Result<Page, CmdError> {
        let d = self.pair(id, pair)?;
        let idx = d.filtered(filter);
        let total = idx.len() as u64;
        let limit = (limit as usize).clamp(1, MAX_PAGE_ROWS);
        let start = (offset as usize).min(idx.len());
        let mut rows = Vec::new();
        let mut bytes = 0usize;
        for &i in idx[start..].iter().take(limit) {
            let r = d.page_row(i);
            bytes += serde_json::to_vec(&r).map(|v| v.len()).unwrap_or(0);
            if bytes > MAX_PAGE_BYTES && !rows.is_empty() {
                break;
            }
            rows.push(r);
        }
        let end = start + rows.len();
        Ok(Page {
            total,
            offset: start as u64,
            rows,
            next_offset: (end < idx.len()).then_some(end as u64),
        })
    }

    pub fn detail(
        &self,
        id: &str,
        pair: usize,
        row_id: u32,
        field: &str,
        offset: u64,
        limit: u64,
    ) -> Result<Detail, CmdError> {
        let d = self.pair(id, pair)?;
        d.detail(
            row_id,
            field,
            offset as usize,
            (limit as usize).clamp(1, MAX_DETAIL_CHARS),
        )
    }
}

fn run(
    before: SideInput,
    after: SideInput,
    profile: Profile,
    limits: Limits,
    ctl: &Control,
    phase_offset: &AtomicU64,
) -> rift_core::Result<Done> {
    let b = read_table(&before.source, &before.options, &limits, ctl)?;
    phase_offset.store(b.rows.len() as u64, Ordering::Relaxed);
    let a = read_table(&after.source, &after.options, &limits, ctl)?;
    phase_offset.store(0, Ordering::Relaxed);
    let p = plan(&b.headers, &a.headers, &profile)?;
    let cmp = compare(&b, &a, &p, ctl)?;
    ctl.check()?;
    Ok(Done {
        cmp,
        before: b,
        after: a,
        plan: p,
        profile,
        sources: vec![before.info, after.info],
        meta: None,
        filtered: Mutex::new(None),
    })
}

/// One compared sheet pair as a pageable result. Sources carry the pair's sheet and header row.
pub fn pair_done(p: SheetPair, infos: &[SourceInfo; 2]) -> Done {
    let source = |i: &SourceInfo, t: &Table| SourceInfo {
        sheet: t.sheet.clone(),
        header_row: t.header_row,
        ..i.clone()
    };
    Done {
        sources: vec![source(&infos[0], &p.before), source(&infos[1], &p.after)],
        meta: Some(PairMeta {
            before_detection: p.before_detection.into(),
            after_detection: p.after_detection.into(),
            paired_by: p.paired_by.into(),
            header_fields: p.header_fields.into_iter().map(Field::from).collect(),
            totals: p.totals.into_iter().map(Field::from).collect(),
        }),
        cmp: p.comparison,
        before: p.before,
        after: p.after,
        plan: p.plan,
        profile: p.profile,
        filtered: Mutex::new(None),
    }
}

fn pair_job_info(d: &Done) -> JobInfo {
    // Both sides of a sheet pair report the same xlsx scope note; show it once.
    let mut warnings = d.cmp.warnings.clone();
    warnings.dedup();
    JobInfo {
        summary: d.cmp.summary.clone(),
        schema_changes: d.cmp.schema_changes.clone(),
        warnings,
        key_fields: d.cmp.key_fields.clone(),
        fields: d.cmp.fields.clone(),
        sources: d.sources.clone(),
        workbook: None,
    }
}

/// UI description of one workbook pair. Table comparisons have no pair metadata.
pub fn pair_info(d: &Done) -> Option<PairInfo> {
    Some(PairInfo {
        info: pair_job_info(d),
        profile: d.profile.clone(),
        before_headers: d.before.headers.clone(),
        after_headers: d.after.headers.clone(),
        meta: d.meta.clone()?,
    })
}

pub fn total(pairs: &[Arc<Done>]) -> Summary {
    let mut t = Summary::default();
    for s in pairs.iter().map(|d| &d.cmp.summary) {
        t.added += s.added;
        t.removed += s.removed;
        t.modified += s.modified;
        t.unchanged += s.unchanged;
        t.unresolved_groups += s.unresolved_groups;
        t.unresolved_source_rows += s.unresolved_source_rows;
        t.schema_changes += s.schema_changes;
        t.changed_cells += s.changed_cells;
    }
    t
}

fn done_info(r: &Results) -> JobInfo {
    let Some(wb) = &r.workbook else {
        return pair_job_info(&r.pairs[0]);
    };
    JobInfo {
        summary: total(&r.pairs),
        schema_changes: vec![],
        warnings: vec![],
        key_fields: vec![],
        fields: vec![],
        sources: wb.input.infos.to_vec(),
        workbook: Some(WorkbookInfo {
            pairs: r.pairs.iter().filter_map(|d| pair_info(d)).collect(),
            added: wb.added.clone(),
            removed: wb.removed.clone(),
            skipped: wb.skipped.clone(),
        }),
    }
}

fn row_index(t: &Table, source_row: Option<u32>) -> Option<usize> {
    let r = source_row?;
    t.rows.binary_search_by_key(&r, |x| x.source_row).ok()
}

impl Done {
    /// Indices of rows matching `filter`, cached for the last filter.
    pub fn filtered(&self, filter: &Filter) -> Arc<Vec<u32>> {
        let mut cache = self.filtered.lock().unwrap();
        if let Some((f, idx)) = cache.as_ref() {
            if f == filter {
                return Arc::clone(idx);
            }
        }
        let idx: Arc<Vec<u32>> = Arc::new(
            self.cmp
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| filter.matches(r))
                .map(|(i, _)| i as u32)
                .collect(),
        );
        *cache = Some((filter.clone(), Arc::clone(&idx)));
        idx
    }

    fn page_row(&self, i: u32) -> PageRow {
        let r = &self.cmp.rows[i as usize];
        let bi = row_index(&self.before, r.before_row);
        let ai = row_index(&self.after, r.after_row);
        let mut row = r.clone();
        for c in &mut row.changes {
            c.before = truncate(&c.before, PREVIEW_CHARS);
            c.after = truncate(&c.after, PREVIEW_CHARS);
        }
        let values = self
            .plan
            .fields
            .iter()
            .map(|f| {
                (
                    bi.map(|x| {
                        truncate(&self.before.rows[x].get(f.before).display(), PREVIEW_CHARS)
                    }),
                    ai.map(|x| truncate(&self.after.rows[x].get(f.after).display(), PREVIEW_CHARS)),
                )
            })
            .collect();
        PageRow {
            row_id: i,
            row,
            values,
        }
    }

    fn detail(
        &self,
        row_id: u32,
        field: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Detail, CmdError> {
        let r = self
            .cmp
            .rows
            .get(row_id as usize)
            .ok_or_else(|| CmdError::new("range", "No such row."))?;
        let f = self
            .plan
            .fields
            .iter()
            .find(|f| f.before_name == field)
            .ok_or_else(|| CmdError::new("range", "No such field."))?;
        let bi = row_index(&self.before, r.before_row);
        let ai = row_index(&self.after, r.after_row);
        let bc = bi.map(|x| self.before.rows[x].get(f.before).clone());
        let ac = ai.map(|x| self.after.rows[x].get(f.after).clone());
        let reason = match (&bc, &ac) {
            (Some(b), Some(a)) => diff_cell(b, a, f, &self.plan).unwrap_or_else(|| {
                if b == a {
                    "equal".into()
                } else {
                    "equal under the comparison rules".into()
                }
            }),
            (Some(_), None) => "row removed".into(),
            (None, Some(_)) => "row added".into(),
            (None, None) => "no single source row (unresolved key)".into(),
        };
        let bs = bc.map(|c| c.display()).unwrap_or_default();
        let as_ = ac.map(|c| c.display()).unwrap_or_default();
        let total = bs.chars().count().max(as_.chars().count()) as u64;
        let chunk = |s: &str| s.chars().skip(offset).take(limit).collect::<String>();
        Ok(Detail {
            field: f.before_name.clone(),
            before_name: f.before_name.clone(),
            after_name: f.after_name.clone(),
            before: chunk(&bs),
            after: chunk(&as_),
            before_cell: bi.map(|_| rift_core::cell_ref(f.before, r.before_row.unwrap_or(0))),
            after_cell: ai.map(|_| rift_core::cell_ref(f.after, r.after_row.unwrap_or(0))),
            reason,
            total_chars: total,
            offset: offset as u64,
        })
    }
}
