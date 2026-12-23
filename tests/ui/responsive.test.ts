import { describe, expect, it } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import App from '../../src/App.svelte';
import type { Bridge } from '../../src/lib/bridge';
import { Session } from '../../src/lib/session.svelte';
import type { Page } from '../../src/lib/types';
import { exampleInfo, exampleRows, fakeBridge } from './fake-bridge';

/** readPage returns promises the test settles by hand, in any order. */
function manualBridge() {
  const pending: Array<{ jobId: string; offset: number; resolve(p: Page): void; reject(e: unknown): void }> = [];
  const bridge = {
    readPage: (jobId: string, _f: unknown, offset: number) =>
      new Promise<Page>((resolve, reject) => pending.push({ jobId, offset, resolve, reject })),
  } as unknown as Bridge;
  return { bridge, pending };
}

const page = (total: number, offset = 0): Page => ({ total, offset, rows: exampleRows.slice(0, 1), nextOffset: null });
const tick = () => new Promise((r) => setTimeout(r, 0));

describe('Session paging', () => {
  it('drops a reply that arrives after the filter or job changed', async () => {
    const { bridge, pending } = manualBridge();
    const s = new Session(bridge);
    void s.reset('job-1');
    void s.reset('job-2');
    expect(pending.map((p) => p.jobId)).toEqual(['job-1', 'job-2']);
    pending[0]!.resolve(page(999));
    await tick();
    expect(s.total).toBe(0);
    expect(s.cachedPages).toBe(0);
    pending[1]!.resolve(page(5));
    await tick();
    expect(s.total).toBe(5);
    expect(s.cachedPages).toBe(1);
  });

  it('keeps at most five pages while scrolling a large result', async () => {
    const reads: number[] = [];
    const bridge = {
      readPage: async (_j: string, _f: unknown, offset: number) => (reads.push(offset), page(100_000, offset)),
    } as unknown as Bridge;
    const s = new Session(bridge);
    await s.reset('job-1');
    for (let o = 100; o < 2000; o += 100) await s.load(o);
    expect(s.cachedPages).toBe(5);
    expect(s.row(1900)).toBeDefined(); // newest page kept
    await s.load(1900);
    expect(reads.filter((o) => o === 1900)).toHaveLength(1); // cached, not re-read
    expect(s.total).toBe(100_000);
  });

  it('ignores failures of stale requests and surfaces current ones', async () => {
    const { bridge, pending } = manualBridge();
    const s = new Session(bridge);
    void s.reset('job-1');
    void s.reset('job-2');
    pending[0]!.reject({ kind: 'stale', message: 'This comparison was closed.' });
    await tick();
    expect(s.error).toBeNull();
    pending[1]!.reject({ kind: 'stale', message: 'This comparison was closed.' });
    await tick();
    expect(s.error?.kind).toBe('stale');
  });
});

describe('Cancel and stale job events', () => {
  it('acknowledges cancel at once and never shows the canceled run', async () => {
    const { bridge, calls } = fakeBridge({ delayDone: true });
    render(App, { bridge });
    await fireEvent.click(screen.getByRole('button', { name: 'Try example' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }));
    expect(screen.getByText(/Comparison canceled/)).toBeInTheDocument();
    await waitFor(() => expect(calls).toContain('close:job-1'));
    expect(calls).toContain('cancel:job-1');

    // A late completion from the canceled worker changes nothing.
    bridge.emitTo({ kind: 'done', jobId: 'job-1', info: exampleInfo });
    await tick();
    expect(screen.queryByRole('grid')).toBeNull();

    // Start a new run right away; the old job's late events still cannot appear.
    await fireEvent.click(screen.getByRole('button', { name: 'Try example' }));
    await waitFor(() => expect(calls).toContain('start:job-2'));
    bridge.emitTo({ kind: 'done', jobId: 'job-1', info: exampleInfo });
    bridge.emitTo({ kind: 'progress', jobId: 'job-1', phase: 'reading', rows: 99 });
    await tick();
    expect(screen.queryByRole('grid')).toBeNull();
    expect(screen.queryByText(/99 rows/)).toBeNull();

    bridge.emitTo({ kind: 'done', jobId: 'job-2', info: exampleInfo });
    expect(await screen.findByRole('grid')).toBeInTheDocument();
    expect(calls.filter((c) => c.startsWith('page:')).every((c) => c.startsWith('page:job-2:'))).toBe(true);
  });

  it('releases a job canceled before its ID arrived', async () => {
    const { bridge, calls } = fakeBridge({ delayDone: true, holdStart: true });
    render(App, { bridge });
    await fireEvent.click(screen.getByRole('button', { name: 'Try example' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }));
    expect(screen.getByText(/Comparison canceled/)).toBeInTheDocument();
    expect(calls).not.toContain('cancel:job-1');
    bridge.releaseStart();
    await waitFor(() => expect(calls).toContain('close:job-1'));
    expect(calls).toContain('cancel:job-1');
    bridge.emitTo({ kind: 'done', jobId: 'job-1', info: exampleInfo });
    await tick();
    expect(screen.queryByRole('grid')).toBeNull();
  });
});
