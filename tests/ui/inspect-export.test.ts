import { describe, expect, it, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import App from '../../src/App.svelte';
import CellDetail from '../../src/lib/components/CellDetail.svelte';
import type { Bridge } from '../../src/lib/bridge';
import type { Detail } from '../../src/lib/types';
import { exampleRows, fakeBridge } from './fake-bridge';

describe('Inspector', () => {
  it('shows the raw values at their source coordinates', async () => {
    const { bridge } = fakeBridge();
    render(CellDetail, { bridge, jobId: 'job-1', row: exampleRows[0], field: 'Qty', onclose: () => {} });
    // A / 001: Qty 2 at C2 (Before) became 3 at C4 (After), per the reference comparison.
    expect(await screen.findByRole('heading', { name: 'Qty → Quantity' })).toBeInTheDocument();
    expect(screen.getByText('A / 001')).toBeInTheDocument();
    expect(screen.getByText('Before row 2 · After row 4')).toBeInTheDocument();
    expect(screen.getByText('C2')).toBeInTheDocument();
    expect(screen.getByText('C4')).toBeInTheDocument();
    expect(screen.getByText('2', { selector: 'pre.old' })).toBeInTheDocument();
    expect(screen.getByText('3', { selector: 'pre.new' })).toBeInTheDocument();
  });

  it('pages long non-BMP values and copies the full value, not the loaded chunk', async () => {
    const TOTAL = 70_000; // more than one 64 KiB chunk
    const reads: number[] = [];
    const chunk = (offset: number, limit: number) => '😀'.repeat(Math.max(0, Math.min(limit, TOTAL - offset)));
    const bridge = {
      readDetail: async (_j: string, _r: number, field: string, offset: number, limit: number): Promise<Detail> => {
        reads.push(offset);
        return { field, beforeName: field, afterName: field, before: chunk(offset, limit), after: 'x', beforeCell: 'B7', afterCell: 'B9', reason: 'text changed', totalChars: TOTAL, offset };
      },
    } as unknown as Bridge;
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    render(CellDetail, { bridge, jobId: 'job-1', row: exampleRows[0], field: 'Qty', onclose: () => {} });
    // UTF-16 length of the first chunk exceeds TOTAL; the offer to load more must still appear.
    expect(await screen.findByRole('button', { name: /Load more \(70000 characters total\)/ })).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Copy before value' }));
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
    const copied = (writeText.mock.calls[0] as unknown as [string])[0];
    expect(Array.from(copied)).toHaveLength(TOTAL);
    expect(reads).toEqual([0, 64 * 1024]);
    expect(await screen.findByText('Before copied')).toBeInTheDocument();
  });
});

describe('Export scope', () => {
  it('exports the full report by default and the visible filter only when chosen', async () => {
    const { bridge, calls } = fakeBridge();
    render(App, { bridge });
    await fireEvent.click(screen.getByRole('button', { name: 'Try example' }));
    await screen.findByRole('grid');
    await fireEvent.click(screen.getByRole('button', { name: 'Export JSON' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Export Markdown' }));
    // Narrow the view: search plus the default changed/unresolved statuses.
    await fireEvent.input(screen.getByRole('searchbox', { name: 'Search results' }), { target: { value: '003' } });
    await waitFor(() => expect(calls.some((c) => c.startsWith('page:job-1:') && c.endsWith(':003'))).toBe(true));
    await fireEvent.click(screen.getByRole('button', { name: 'Export JSON' }));
    await fireEvent.change(screen.getByRole('combobox', { name: 'Export scope' }), { target: { value: 'visible' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Export JSON' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Export Markdown' }));
    await waitFor(() => expect(calls.filter((c) => c.startsWith('export:'))).toHaveLength(5));
    expect(calls.filter((c) => c.startsWith('export:'))).toEqual([
      'export:job-1:json:full',
      'export:job-1:markdown:full',
      'export:job-1:json:full', // filtering the view never narrows a full export
      'export:job-1:json:visible:added|removed|modified|unresolved:003',
      'export:job-1:markdown:visible:added|removed|modified|unresolved:003',
    ]);
    expect(await screen.findByText('Saved report.md')).toBeInTheDocument();
  });
});
