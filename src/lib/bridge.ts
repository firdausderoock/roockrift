// The only frontend module that talks to Tauri. Everything else uses `Bridge`.
import type {
  Detail, Filter, JobEvent, MappingCheck, Page, PairInfo, Preferences, Preview, Profile, RiftError,
  Settings, SheetSpec, Side, SourceHandle, SourceSpec,
} from './types';

export interface Bridge {
  appVersion(): Promise<string>;
  chooseSource(side: Side): Promise<SourceHandle | null>;
  registerPath(path: string): Promise<SourceHandle>;
  exampleSources(): Promise<{ before: SourceHandle; after: SourceHandle; profile: Profile }>;
  preview(spec: SourceSpec): Promise<Preview>;
  validateMapping(before: SourceSpec, after: SourceSpec, profile: Profile): Promise<MappingCheck>;
  startCompare(before: SourceSpec, after: SourceSpec, profile: Profile, onEvent: (e: JobEvent) => void): Promise<string>;
  readPage(jobId: string, filter: Filter, offset: number, limit: number, pair?: number): Promise<Page>;
  readDetail(jobId: string, rowId: number, field: string, offset: number, limit: number, pair?: number): Promise<Detail>;
  /** Detect a table in every sheet of both sources and compare each pair; no setup. */
  startWorkbook(before: string, after: string, onEvent: (e: JobEvent) => void): Promise<string>;
  /** Re-run one workbook pair in place; other pairs keep their results. */
  rerunPair(jobId: string, pair: number, before: SheetSpec, after: SheetSpec, profile: Profile): Promise<PairInfo>;
  exportReport(jobId: string, format: 'json' | 'markdown', filter: Filter | null): Promise<string | null>;
  cancelJob(jobId: string): Promise<void>;
  closeJob(jobId: string): Promise<void>;
  loadPreferences(): Promise<Preferences>;
  savePreferences(settings: Settings, profiles: Profile[]): Promise<void>;
  importProfile(): Promise<Profile | null>;
  exportProfile(profile: Profile): Promise<string | null>;
  onMenu(handler: (id: string) => void): Promise<() => void>;
  onDrop(handler: (paths: string[]) => void): Promise<() => void>;
}

/** Normalize any thrown value into a typed RiftError. */
export function toError(e: unknown): RiftError {
  if (e && typeof e === 'object' && 'message' in e) {
    const o = e as Partial<RiftError>;
    return { kind: o.kind ?? 'error', message: String(o.message), row: o.row, column: o.column };
  }
  return { kind: 'error', message: String(e) };
}

export async function createTauriBridge(): Promise<Bridge> {
  const { invoke, Channel } = await import('@tauri-apps/api/core');
  const { listen } = await import('@tauri-apps/api/event');
  const { getVersion } = await import('@tauri-apps/api/app');
  const { getCurrentWebview } = await import('@tauri-apps/api/webview');
  const call = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
    try {
      return await invoke<T>(cmd, args);
    } catch (e) {
      throw toError(e);
    }
  };
  return {
    appVersion: () => getVersion(),
    chooseSource: (side) => call('choose_source', { side }),
    registerPath: (path) => call('register_path', { path }),
    exampleSources: () => call('example_sources'),
    preview: (spec) => call('preview', { spec }),
    validateMapping: (before, after, profile) => call('validate_mapping', { before, after, profile }),
    startCompare: (before, after, profile, onEvent) => {
      const channel = new Channel<JobEvent>();
      channel.onmessage = onEvent;
      return call('start_compare', { before, after, profile, onEvent: channel });
    },
    readPage: (jobId, filter, offset, limit, pair = 0) => call('read_page', { jobId, pair, filter, offset, limit }),
    readDetail: (jobId, rowId, field, offset, limit, pair = 0) => call('read_detail', { jobId, pair, rowId, field, offset, limit }),
    startWorkbook: (before, after, onEvent) => {
      const channel = new Channel<JobEvent>();
      channel.onmessage = onEvent;
      return call('start_workbook', { before, after, onEvent: channel });
    },
    rerunPair: (jobId, pair, before, after, profile) => call('rerun_pair', { jobId, pair, before, after, profile }),
    exportReport: (jobId, format, filter) => call('export_report', { jobId, format, filter }),
    cancelJob: (jobId) => call('cancel_job', { jobId }),
    closeJob: (jobId) => call('close_job', { jobId }),
    loadPreferences: () => call('load_preferences'),
    savePreferences: (settings, profiles) => call('save_preferences', { settings, profiles }),
    importProfile: () => call('import_profile'),
    exportProfile: (profile) => call('export_profile', { profile }),
    onMenu: (handler) => listen<string>('rift://menu', (e) => handler(e.payload)),
    onDrop: (handler) =>
      getCurrentWebview().onDragDropEvent((e) => {
        if (e.payload.type === 'drop') handler(e.payload.paths);
      }),
  };
}
