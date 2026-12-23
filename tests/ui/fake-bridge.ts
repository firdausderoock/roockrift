// Fake bridge returning real response shapes (taken from rift-core output for the example pair).
import type { Bridge } from '../../src/lib/bridge';
import type { JobEvent, JobInfo, MappingCheck, Page, PageRow, PairInfo, Preferences, Preview, Profile, SourceHandle } from '../../src/lib/types';
import profileJson from '../../fixtures/example/profile.json';
import expected from '../../fixtures/example/expected.json';
import workbookJson from './fixtures/workbook-info.json';
import { cloneDefaults } from '../../src/lib/settings';

export const exampleProfile = profileJson as Profile;

const beforeHandle: SourceHandle = { id: 's1', name: 'before.csv', format: 'csv', sheets: [] };
const afterHandle: SourceHandle = { id: 's2', name: 'after.csv', format: 'csv', sheets: [] };
const xlsxBefore: SourceHandle = { id: 'x1', name: 'config-before.xlsx', format: 'xlsx', sheets: ['Summary', '1_server Alpha', '2_Server Beta'] };
const xlsxAfter: SourceHandle = { id: 'x2', name: 'config-after.xlsx', format: 'xlsx', sheets: ['Summary', '01_server Alpha', '2_Server Beta'] };

const cols = (names: string[]) => names.map((name, i) => ({ index: i + 1, letter: String.fromCharCode(65 + i), name, duplicate: false }));

export const previews: Record<string, Preview> = {
  s1: { name: 'before.csv', format: 'csv', sheets: [], sheet: null, headerRow: 1, delimiter: ',', columns: cols(['Site', 'SKU', 'Qty', 'UnitPrice', 'Note']), rows: [['A', '001', '2', '10.00', 'old']], warnings: [] },
  s2: { name: 'after.csv', format: 'csv', sheets: [], sheet: null, headerRow: 1, delimiter: ',', columns: cols(['Site', 'SKU', 'Quantity', 'UnitPrice', 'Note']), rows: [['B', '001', '4', '10.005', 'new note']], warnings: [] },
  x1: { name: 'config-before.xlsx', format: 'xlsx', sheets: xlsxBefore.sheets, sheet: null, headerRow: 1, delimiter: null, columns: cols(['Product Number', 'Qty', 'Description', 'Unit Price(IDR)', 'Extended Price(IDR)']), rows: [['P-100', '1', 'Server', '70', '70']], warnings: [] },
  x2: { name: 'config-after.xlsx', format: 'xlsx', sheets: xlsxAfter.sheets, sheet: null, headerRow: 1, delimiter: null, columns: cols(['Product Number', 'Qty', 'Description', 'Unit Price(IDR)', 'Extended Price(IDR)']), rows: [['P-100', '1', 'Server', '90', '90']], warnings: [] },
};

export const exampleInfo: JobInfo = {
  summary: expected.summary,
  schemaChanges: [],
  warnings: [],
  keyFields: ['Site', 'SKU'],
  fields: [['Qty', 'Quantity'], ['UnitPrice', 'UnitPrice']],
  sources: [{ side: 'Before', name: 'before.csv', sheet: null }, { side: 'After', name: 'after.csv', sheet: null }],
};

export const exampleRows: PageRow[] = (expected.rows as Omit<PageRow, 'rowId' | 'values'>[]).map((r, i) => ({
  ...r,
  rowId: i,
  changes: r.changes.map((c) => ({ ...c, reason: 'text changed' })),
  values: [[r.beforeRow ? '1' : null, r.afterRow ? '1' : null], [null, null]],
}));

export interface FakeOptions { delayDone?: boolean; prefs?: Preferences; holdStart?: boolean; workbook?: JobInfo; xlsx?: boolean }

/** Workbook result from the synthetic config fixtures (crates/rift-core/examples/boq), as the shell sends it. */
export const workbookInfo = workbookJson as unknown as JobInfo;
const ws = (n: number, s: string) => Array.from({ length: n }, () => s);

/** Rows that agree with a pair's summary counts; keys name the pair so tests can tell sheets apart. */
export function pairRows(p: PairInfo, pair: number): PageRow[] {
  const st = [...ws(p.summary.added, 'added'), ...ws(p.summary.removed, 'removed'), ...ws(p.summary.modified, 'modified'), ...ws(p.summary.unchanged, 'unchanged')] as PageRow['status'][];
  return st.map((status, i) => ({
    status, key: [`P${pair}-${i}`], beforeRow: status === 'added' ? null : 11 + i, afterRow: status === 'removed' ? null : 11 + i,
    beforeRows: [], afterRows: [], rowId: i, values: p.fields.map(() => [status === 'added' ? null : '1', status === 'removed' ? null : '1'] as [string | null, string | null]),
    changes: status === 'modified' ? [{ field: 'Qty', before: '1', after: '2', beforeCell: `B${11 + i}`, afterCell: `B${11 + i}`, reason: 'number changed' }] : [],
  }));
}

export function fakeBridge(opts: FakeOptions = {}) {
  const calls: string[] = [];
  let listener: ((e: JobEvent) => void) | null = null;
  const listeners = new Map<string, (e: JobEvent) => void>();
  const held: Array<() => void> = [];
  let jobs = 0;
  const menuHandlers: Array<(id: string) => void> = [];
  const store: { saved: Preferences | null } = { saved: null };
  const workbooks = new Map<string, JobInfo>();
  const bridge: Bridge & { emit(e: JobEvent): void; emitTo(e: JobEvent): void; releaseStart(): void; menu(id: string): void } = {
    appVersion: async () => '0.1.0',
    chooseSource: async (side) => (calls.push(`choose:${side}`), opts.xlsx ? (side === 'before' ? xlsxBefore : xlsxAfter) : side === 'before' ? beforeHandle : afterHandle),
    registerPath: async () => beforeHandle,
    exampleSources: async () => ({ before: beforeHandle, after: afterHandle, profile: structuredClone(exampleProfile) }),
    preview: async (spec) => ({ ...structuredClone(previews[spec.id]!), sheet: spec.sheet, headerRow: spec.headerRow }),
    validateMapping: async (): Promise<MappingCheck> => ({ errors: [], warnings: [], provisional: true, suggestedMap: { Site: 'Site', SKU: 'SKU', UnitPrice: 'UnitPrice', Note: 'Note' } }),
    startCompare: async (_b, _a, _p, onEvent) => {
      const id = `job-${++jobs}`;
      listener = onEvent;
      listeners.set(id, onEvent);
      calls.push(`start:${id}`);
      if (opts.holdStart) await new Promise<void>((r) => held.push(r));
      if (!opts.delayDone) queueMicrotask(() => onEvent({ kind: 'done', jobId: id, info: exampleInfo }));
      return id;
    },
    readPage: async (jobId, filter, offset, limit, pair = 0): Promise<Page> => {
      calls.push(`page:${jobId}:${filter.statuses.join('|')}:${filter.search}${pair ? `:pair${pair}` : ''}`);
      const wbPair = workbooks.get(jobId)?.workbook?.pairs[pair];
      const all = wbPair ? pairRows(wbPair, pair) : exampleRows;
      const rows = all.filter((r) => filter.statuses.length === 0 || filter.statuses.includes(r.status))
        .filter((r) => !filter.search || r.key.join(' ').toLowerCase().includes(filter.search.toLowerCase()));
      const slice = rows.slice(offset, offset + limit);
      return { total: rows.length, offset, rows: slice, nextOffset: offset + slice.length < rows.length ? offset + slice.length : null };
    },
    readDetail: async (jobId, rowId, field, _o, _l, pair = 0) => {
      calls.push(`detail:${jobId}:${pair}:${rowId}:${field}`);
      const wbPair = workbooks.get(jobId)?.workbook?.pairs[pair];
      const c = (wbPair ? pairRows(wbPair, pair) : exampleRows)[rowId]!.changes.find((x) => x.field === field);
      return { field, beforeName: field, afterName: field === 'Qty' && !wbPair ? 'Quantity' : field, before: c?.before ?? '', after: c?.after ?? '', beforeCell: c?.beforeCell ?? null, afterCell: c?.afterCell ?? null, reason: c?.reason ?? 'equal', totalChars: 1, offset: 0 };
    },
    startWorkbook: async (before, after, onEvent) => {
      const id = `job-${++jobs}`;
      listener = onEvent;
      listeners.set(id, onEvent);
      calls.push(`workbook:${id}:${before}:${after}`);
      const info = structuredClone(opts.workbook ?? workbookInfo);
      workbooks.set(id, info);
      queueMicrotask(() => onEvent({ kind: 'done', jobId: id, info: structuredClone(info) }));
      return id;
    },
    /** Sum by part folds the modified duplicate into one unchanged row; the other pair is untouched. */
    rerunPair: async (jobId, pair, before, after, profile) => {
      calls.push(`rerun:${jobId}:${pair}:${before.sheet}@${before.headerRow}:${after.sheet}@${after.headerRow}:${profile.name}:${profile.comparison.duplicateMode}:${profile.key.join('+')}`);
      const info = workbooks.get(jobId)!;
      const p = structuredClone(info.workbook!.pairs[pair]!);
      const mode = profile.comparison.duplicateMode ?? 'occurrence';
      const base = (opts.workbook ?? workbookInfo).workbook!.pairs[pair]!.summary;
      p.profile = profile;
      p.keyFields = profile.key;
      p.beforeDetection.mode = p.afterDetection.mode = mode;
      p.summary = mode === 'aggregate' ? { ...base, modified: 0, unchanged: base.unchanged + base.modified, changedCells: 0 } : { ...base };
      info.workbook!.pairs[pair] = p;
      return structuredClone(p);
    },
    exportReport: async (jobId, format, filter) => (calls.push(`export:${jobId}:${format}:${filter ? `visible:${filter.statuses.join('|')}:${filter.search}` : 'full'}`), format === 'json' ? 'report.json' : 'report.md'),
    cancelJob: async (id) => void calls.push(`cancel:${id}`),
    closeJob: async (id) => void calls.push(`close:${id}`),
    loadPreferences: async () => opts.prefs ?? { settings: cloneDefaults(), profiles: [], warnings: [] },
    savePreferences: async (settings, profiles) => {
      calls.push('save');
      // Store what the shell would write, so a test can relaunch with it.
      store.saved = structuredClone({ settings, profiles, warnings: [] });
    },
    importProfile: async () => null,
    exportProfile: async () => null,
    onMenu: async (h) => { menuHandlers.push(h); return () => {}; },
    onDrop: async () => () => {},
    emit: (e) => listener?.(e),
    /** Deliver an event through the channel of the job it names (late events from old jobs). */
    emitTo: (e) => listeners.get(e.jobId)?.(e),
    releaseStart: () => held.splice(0).forEach((r) => r()),
    menu: (id) => menuHandlers.forEach((h) => h(id)),
  };
  return { bridge, calls, store };
}
