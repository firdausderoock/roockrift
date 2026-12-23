// Response shapes mirror the Rust structs (serde camelCase).

export type Side = 'before' | 'after';
export type Format = 'csv' | 'xlsx';
export type Status = 'added' | 'removed' | 'modified' | 'unchanged' | 'unresolved';

export interface Warning { code: string; message: string; row?: number; column?: number }

export interface SourceHandle { id: string; name: string; format: Format; sheets: string[] }

export interface PreviewColumn { index: number; letter: string; name: string; duplicate: boolean }

export interface Preview {
  name: string; format: Format; sheets: string[]; sheet: string | null; headerRow: number;
  delimiter: string | null; columns: PreviewColumn[]; rows: string[][]; warnings: Warning[];
}

export interface SourceSpec { id: string; sheet: string | null; headerRow: number; delimiter: string | null }

export interface NumericRule { decimalSeparator: string; absoluteTolerance: string }

export interface Profile {
  version: 1; name: string; key: string[]; columnMap: Record<string, string>; ignore: string[];
  comparison: {
    trim: boolean; caseSensitive: boolean; numeric: Record<string, NumericRule>; formulaMode: 'expression' | 'value';
    duplicateMode?: DuplicateMode;
  };
  /** Workbook header rows that override detection. `sheet` absent means CSV. */
  sheets?: SheetLocator[];
}

export interface SheetLocator { sheet?: string; headerRow: number; afterHeaderRow?: number }

export interface MappingCheck { errors: string[]; warnings: Warning[]; provisional: boolean; suggestedMap: Record<string, string> }

export interface Summary {
  added: number; removed: number; modified: number; unchanged: number;
  unresolvedGroups: number; unresolvedSourceRows: number; schemaChanges: number; changedCells: number;
}

export interface Change { field: string; before: string; after: string; beforeCell: string; afterCell: string; reason: string }

export interface RowResult {
  key: string[]; status: Status; beforeRow: number | null; afterRow: number | null; changes: Change[];
  reason?: string; beforeRows?: number[]; afterRows?: number[];
}

export interface SchemaChange { kind: 'added' | 'removed'; column: string; position: number }

export interface JobInfo {
  summary: Summary; schemaChanges: SchemaChange[]; warnings: Warning[];
  keyFields: string[]; fields: [string, string][]; sources: { side: string; name: string; sheet: string | null; headerRow?: number }[];
  /** Workbook runs only; `summary` is then the workbook total. */
  workbook?: WorkbookInfo;
}

export type DuplicateMode = 'occurrence' | 'aggregate';

/** Typed cell as serialized by rift-core. */
export type Cell = { type: 'empty' } | { type: 'bool'; value: boolean } | { type: 'text' | 'number' | 'formula' | 'error' | 'unsupported'; value: string };

/** Metadata or totals value on both sides; `delta` is After minus Before as a decimal string. */
export interface FieldDiff { field: string; before: Cell | null; after: Cell | null; changed: boolean; delta: string | null }

/** 1-based coordinates of the detected table. */
export interface Detection { headerRow: number; startColumn: number; keyColumn: number; mode: DuplicateMode; confidence: number; reasons: string[] }

export interface PairInfo extends JobInfo {
  profile: Profile; beforeHeaders: string[]; afterHeaders: string[];
  beforeDetection: Detection; afterDetection: Detection; pairedBy: string;
  headerFields: FieldDiff[]; totals: FieldDiff[];
}

export interface SkippedSheet { before: string | null; after: string | null; reason: string; headerFields: FieldDiff[] }

export interface WorkbookInfo { pairs: PairInfo[]; added: string[]; removed: string[]; skipped: SkippedSheet[] }

/** One side of a pair re-run. Header row 0 detects. */
export interface SheetSpec { sheet: string | null; headerRow: number }

export type JobEvent =
  | { kind: 'progress'; jobId: string; phase: string; rows: number }
  | { kind: 'done'; jobId: string; info: JobInfo }
  | { kind: 'failed'; jobId: string; error: RiftError }
  | { kind: 'canceled'; jobId: string };

export interface Filter { statuses: Status[]; search: string }

/** Cell previews per compared field: [before, after], truncated; full values via readDetail. */
export interface PageRow extends RowResult { rowId: number; values: [string | null, string | null][] }

export interface Page { total: number; offset: number; rows: PageRow[]; nextOffset: number | null }

export interface Detail {
  field: string; beforeName: string; afterName: string; before: string; after: string;
  beforeCell: string | null; afterCell: string | null; reason: string; totalChars: number; offset: number;
}

export interface RiftError { kind: string; message: string; row?: number; column?: number }

export interface Settings {
  version: 1;
  appearance: {
    theme: 'system' | 'light' | 'dark'; highContrast: boolean; accent: string; density: 'compact' | 'comfortable';
    font: string; fontSizePx: number; inspector: 'right' | 'bottom'; splitPercent: number;
    statusColors: { added: string; removed: string; modified: string; unresolved: string };
  };
  shortcuts: Record<string, string>;
}

export interface Preferences { settings: Settings; profiles: Profile[]; warnings: string[] }
