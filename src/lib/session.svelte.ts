import { toError, type Bridge } from './bridge';
import type { Filter, Page, PageRow, RiftError, Status } from './types';

export const PAGE_SIZE = 100;
const MAX_PAGES = 5;
export const DEFAULT_STATUSES: Status[] = ['added', 'removed', 'modified', 'unresolved'];

/** Job ID, filter, visible pages and selection. Stale pages and replies are discarded. */
export class Session {
  jobId = $state<string | null>(null);
  /** Workbook sheet pair being paged; always 0 for table comparisons. */
  pair = $state(0);
  filter = $state<Filter>({ statuses: [...DEFAULT_STATUSES], search: '' });
  total = $state(0);
  selected = $state<{ index: number; field: string | null } | null>(null);
  version = $state(0);
  /** Last page read failure for the current generation (e.g. the job was closed). */
  error = $state<RiftError | null>(null);
  #generation = 0;
  #pages = new Map<number, Page>();
  #inflight = new Map<number, Promise<void>>();

  constructor(private bridge: Bridge) {}

  /** Start a new job or filter: bump the generation so late replies are dropped. */
  async reset(jobId: string | null, filter?: Filter, pair = 0): Promise<void> {
    this.jobId = jobId;
    this.pair = pair;
    if (filter) this.filter = filter;
    this.#generation++;
    this.#pages.clear();
    this.#inflight.clear();
    this.selected = null;
    this.total = 0;
    this.error = null;
    this.version++;
    if (jobId) await this.load(0);
  }

  get generation(): number {
    return this.#generation;
  }

  get cachedPages(): number {
    return this.#pages.size;
  }

  row(index: number): PageRow | undefined {
    const start = Math.floor(index / PAGE_SIZE) * PAGE_SIZE;
    const page = this.#pages.get(start);
    if (!page) {
      void this.load(start);
      return undefined;
    }
    return page.rows[index - start];
  }

  async load(offset: number): Promise<void> {
    const start = Math.floor(offset / PAGE_SIZE) * PAGE_SIZE;
    const jobId = this.jobId;
    if (!jobId || this.#pages.has(start)) return;
    const existing = this.#inflight.get(start);
    if (existing) return existing;
    const gen = this.#generation;
    const p = this.bridge
      .readPage(jobId, $state.snapshot(this.filter) as Filter, start, PAGE_SIZE, this.pair)
      .then((page) => {
        if (gen !== this.#generation) return; // stale reply
        this.#pages.set(start, page);
        while (this.#pages.size > MAX_PAGES) {
          // Evict the page furthest from the one just loaded.
          let far = start;
          for (const k of this.#pages.keys()) if (Math.abs(k - start) > Math.abs(far - start)) far = k;
          this.#pages.delete(far);
        }
        this.total = page.total;
        this.error = null;
        this.version++;
      })
      .catch((e: unknown) => {
        if (gen === this.#generation) this.error = toError(e); // stale failures are dropped
      })
      .finally(() => {
        if (gen === this.#generation) this.#inflight.delete(start);
      });
    this.#inflight.set(start, p);
    return p;
  }
}
