// Workbook auto-detect UI against the fake bridge (synthetic config fixtures only).
import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/svelte';
import App from '../../src/App.svelte';
import { cloneDefaults } from '../../src/lib/settings';
import type { JobInfo, PairInfo, Profile } from '../../src/lib/types';
import { BOQ_PRESET_NAME, boqKey, chooseProfile, colLetters, rerunSpecs, signed } from '../../src/lib/workbook';
import { fakeBridge, workbookInfo, type FakeOptions } from './fake-bridge';

const ALPHA = '1_server Alpha ↔ 01_server Alpha';
const pairs = () => workbookInfo.workbook!.pairs;

async function openWorkbook(opts: FakeOptions = {}) {
  const fake = fakeBridge({ xlsx: true, ...opts });
  render(App, { bridge: fake.bridge, initialPrefs: opts.prefs ?? null });
  await fireEvent.click(screen.getByRole('button', { name: 'Choose Before file…' }));
  expect(fake.calls.some((c) => c.startsWith('workbook:'))).toBe(false);
  await fireEvent.click(screen.getByRole('button', { name: 'Choose After file…' }));
  await screen.findByRole('tablist', { name: 'Sheets' });
  await settle();
  return fake;
}
const settle = () => new Promise((r) => setTimeout(r, 20));
const tab = (name: RegExp) => screen.getByRole('tab', { name });
const withChanges = (): JobInfo => {
  const wb = structuredClone(workbookInfo);
  wb.workbook!.pairs[1]!.summary = { ...wb.workbook!.pairs[1]!.summary, modified: 1, unchanged: 2, changedCells: 1 };
  return wb;
};

describe('Detected panel', () => {
  it('detects on choosing both workbooks and shows every guess', async () => {
    const { calls } = await openWorkbook();
    expect(calls).toContain('workbook:job-1:x1:x2');
    const panel = screen.getByText('Detected').closest('details')!;
    const row = within(panel).getByRole('button', { name: ALPHA }).closest('tr')!;
    const cells = within(row).getAllByRole('cell').map((c) => c.textContent!.trim());
    // Header row, start column, key, duplicate mode, confidence, profile.
    expect(cells.slice(0, 3)).toEqual(['10', 'A', 'Product Number']);
    expect(within(row).getByRole('combobox', { name: `Duplicates for ${ALPHA}` })).toHaveValue('occurrence');
    expect(cells[4]).toBe('99/100');
    expect(cells[5]).toBe(BOQ_PRESET_NAME);
    expect(within(row).getByText('paired by name')).toBeInTheDocument();
    expect(within(row).getByRole('button', { name: `Adjust ${ALPHA}` })).toBeInTheDocument();
    // Skipped sheet keeps its header fields.
    expect(within(panel).getByText(/No comparable table or key found, compared as header fields/)).toBeInTheDocument();
    expect(within(panel).getByText('Export Date')).toBeInTheDocument();
    // The preset matched what was detected, so nothing re-ran.
    expect(calls.some((c) => c.startsWith('rerun:'))).toBe(false);
  });

  it('lists sheets only in one file', async () => {
    const wb = structuredClone(workbookInfo);
    wb.workbook!.added = ['3_Storage'];
    wb.workbook!.removed = ['Old quote'];
    await openWorkbook({ workbook: wb });
    expect(screen.getByText('Only in After:').parentElement).toHaveTextContent('3_Storage');
    expect(screen.getByText('Only in Before:').parentElement).toHaveTextContent('Old quote');
    expect(screen.getByText(/1 only in Before · 1 only in After/)).toBeInTheDocument();
  });

  it('shows header-field diffs and a totals strip for the active sheet', async () => {
    await openWorkbook();
    const fields = within(screen.getByRole('tabpanel')).getByRole('table', { name: 'Header fields' });
    const icon = within(fields).getByRole('rowheader', { name: 'Icon Name' }).closest('tr')!;
    expect(icon).toHaveTextContent('1_server Alpha');
    expect(icon).toHaveTextContent('changed');
    const totals = screen.getByRole('list', { name: 'Totals' });
    expect(totals.textContent!.replace(/\s+/g, ' ')).toContain('Extended Price(IDR) 70 → 90 (+20)');
  });

  it('does not auto-run for CSV files', async () => {
    const { bridge, calls } = fakeBridge();
    render(App, { bridge });
    await fireEvent.click(screen.getByRole('button', { name: 'Choose Before file…' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Choose After file…' }));
    await settle();
    expect(calls.some((c) => c.startsWith('workbook:'))).toBe(false);
    expect(screen.getByRole('button', { name: 'Continue to mapping' })).toBeEnabled();
  });
});

describe('Sheet tabs', () => {
  it('follows the ARIA tab pattern with readable counts and a workbook total', async () => {
    const { calls } = await openWorkbook();
    const alpha = tab(/1_server Alpha/);
    const beta = tab(/2_Server Beta/);
    expect(alpha).toHaveAccessibleName(/1_server Alpha ↔ 01_server Alpha\s*, 4 changes/);
    expect(beta).toHaveAccessibleName(/2_Server Beta\s*, 0 changes/);
    expect(alpha).toHaveAttribute('aria-selected', 'true');
    expect(alpha).toHaveAttribute('tabindex', '0');
    expect(beta).toHaveAttribute('tabindex', '-1');
    expect(screen.getByRole('tabpanel')).toHaveAttribute('aria-labelledby', alpha.id);
    expect(screen.getByText('Workbook: 4 changes')).toBeInTheDocument();

    alpha.focus();
    await fireEvent.keyDown(alpha, { key: 'ArrowRight' });
    await settle();
    expect(beta).toHaveAttribute('aria-selected', 'true');
    expect(document.activeElement).toBe(beta);
    expect(calls.some((c) => c.endsWith(':pair1'))).toBe(true);
    expect(screen.getByRole('tabpanel')).toHaveAttribute('aria-labelledby', beta.id);

    await fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true });
    await settle();
    expect(alpha).toHaveAttribute('aria-selected', 'true');
    await fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true, shiftKey: true });
    await settle();
    expect(beta).toHaveAttribute('aria-selected', 'true');
    await fireEvent.keyDown(window, { key: 'ArrowLeft', metaKey: true, altKey: true });
    await settle();
    expect(alpha).toHaveAttribute('aria-selected', 'true');
    await fireEvent.keyDown(beta, { key: 'End' });
    await settle();
    expect(beta).toHaveAttribute('aria-selected', 'true');
  });

  it('F8 continues into the next sheet with changes and the inspector reads that pair', async () => {
    const { calls } = await openWorkbook({ workbook: withChanges() });
    for (let i = 0; i < 4; i++) {
      await fireEvent.keyDown(window, { key: 'F8' });
      await settle();
    }
    expect(tab(/1_server Alpha/)).toHaveAttribute('aria-selected', 'true');
    await fireEvent.keyDown(window, { key: 'F8' });
    await settle();
    expect(tab(/2_Server Beta/)).toHaveAttribute('aria-selected', 'true');
    expect(calls.some((c) => c.startsWith('detail:job-1:1:0:Qty'))).toBe(true);
    // Shift+F8 walks back into the previous sheet's last change.
    await fireEvent.keyDown(window, { key: 'F8', shiftKey: true });
    await settle();
    expect(tab(/1_server Alpha/)).toHaveAttribute('aria-selected', 'true');
  });
});

describe('Per-pair re-runs', () => {
  it('duplicate-mode toggle re-runs that pair only and updates counts', async () => {
    const { calls } = await openWorkbook();
    await fireEvent.change(screen.getByRole('combobox', { name: `Duplicates for ${ALPHA}` }), { target: { value: 'aggregate' } });
    await settle();
    const reruns = calls.filter((c) => c.startsWith('rerun:'));
    expect(reruns).toEqual(['rerun:job-1:0:1_server Alpha@10:01_server Alpha@10:Detected:aggregate:Product Number']);
    expect(tab(/1_server Alpha/)).toHaveAccessibleName(/, 3 changes/);
    expect(screen.getByText('Workbook: 3 changes')).toBeInTheDocument();
    expect(screen.getByRole('combobox', { name: `Duplicates for ${ALPHA}` })).toHaveValue('aggregate');
  });

  it('Adjust opens the sheet/header and key screens for that pair and re-runs it in place', async () => {
    const { calls } = await openWorkbook();
    await fireEvent.click(screen.getByRole('button', { name: `Adjust ${ALPHA}` }));
    await settle();
    expect(screen.getByText(/Adjusting 1_server Alpha ↔ 01_server Alpha/)).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Continue to mapping' }));
    await settle();
    await fireEvent.click(screen.getByRole('button', { name: 'Compare' }));
    await settle();
    expect(calls.filter((c) => c.startsWith('rerun:'))).toEqual(['rerun:job-1:0:1_server Alpha@10:01_server Alpha@10:Detected:occurrence:Product Number']);
    expect(calls.some((c) => c.startsWith('start:'))).toBe(false);
    expect(await screen.findByRole('tablist', { name: 'Sheets' })).toBeInTheDocument();
    expect(screen.queryByText(/Adjusting/)).toBeNull();
  });
});

describe('Profiles', () => {
  it('picks a saved profile whose headers fit and re-runs each pair with it', async () => {
    const saved: Profile = { ...structuredClone(pairs()[0]!.profile), name: 'Alpha parts', comparison: { ...pairs()[0]!.profile.comparison, duplicateMode: 'aggregate' } };
    const { calls } = await openWorkbook({ prefs: { settings: cloneDefaults(), profiles: [saved], warnings: [] } });
    await settle();
    expect(calls.filter((c) => c.startsWith('rerun:')).map((c) => c.split(':').slice(2, 3).concat(c.split(':').slice(-3)))).toEqual([
      ['0', 'Alpha parts', 'aggregate', 'Product Number'],
      ['1', 'Alpha parts', 'aggregate', 'Product Number'],
    ]);
    const panel = screen.getByText('Detected').closest('details')!;
    expect(within(panel).getAllByText('Alpha parts')).toHaveLength(2);
  });

  it('applies a saved header row even when the detected headers do not fit the key', async () => {
    const pinned: Profile = { ...structuredClone(pairs()[0]!.profile), name: 'Pinned', key: ['Part'], columnMap: {}, sheets: [{ sheet: 'Server  alpha', headerRow: 6 }] };
    const { calls } = await openWorkbook({ prefs: { settings: cloneDefaults(), profiles: [pinned], warnings: [] } });
    await settle();
    expect(calls.filter((c) => c.includes(':Pinned:'))).toEqual(['rerun:job-1:0:1_server Alpha@6:01_server Alpha@6:Pinned:occurrence:Part']);
  });

  it('saves the detected settings as a profile and keeps the preset read-only', async () => {
    const { store } = await openWorkbook();
    const name = screen.getByRole('textbox', { name: /Save 1_server Alpha ↔ 01_server Alpha as profile/ });
    await fireEvent.input(name, { target: { value: BOQ_PRESET_NAME } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save as profile' }));
    expect(store.saved).toBeNull();
    expect(screen.getByText(/built in and read-only/)).toBeInTheDocument();
    await fireEvent.input(name, { target: { value: 'My BoQ' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save as profile' }));
    await settle();
    expect(store.saved!.profiles.map((p) => [p.name, p.key, p.comparison.duplicateMode])).toEqual([['My BoQ', ['Product Number'], 'occurrence']]);
  });
});

describe('Export', () => {
  it('exports the workbook job in full or scoped to the visible filter', async () => {
    const { calls } = await openWorkbook();
    expect(calls.filter((c) => c.startsWith('workbook:'))).toEqual(['workbook:job-1:x1:x2']);
    await fireEvent.click(screen.getByRole('button', { name: 'Export JSON' }));
    await fireEvent.change(screen.getByRole('combobox', { name: 'Export scope' }), { target: { value: 'visible' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Export Markdown' }));
    expect(calls.filter((c) => c.startsWith('export:'))).toEqual([
      'export:job-1:json:full',
      'export:job-1:markdown:visible:added|removed|modified|unresolved:',
    ]);
  });

  it('workbook results carry base names only, never paths', () => {
    expect(JSON.stringify(workbookInfo)).not.toMatch(/[/\\]/);
  });
});

describe('workbook helpers', () => {
  const pair = (b: string[], a: string[]): PairInfo => ({ ...structuredClone(pairs()[0]!), beforeHeaders: b, afterHeaders: a });
  it('BoQ key synonyms ignore case and whitespace, and must be unique', () => {
    expect(boqKey(['Product  number', 'Qty'])).toBe('Product  number');
    expect(boqKey(['Product #', 'Qty'])).toBe('Product #');
    expect(boqKey(['Product #', 'Product Number'])).toBeNull();
    expect(boqKey(['SKU'])).toBeNull();
  });
  it('saved profiles win over the preset; no match keeps detection', () => {
    expect(chooseProfile(pair(['Product #', 'Qty'], ['Product Number', 'Qty']), [])?.key).toEqual(['Product #']);
    expect(chooseProfile(pair(['SKU'], ['SKU']), [])).toBeNull();
    const own = { ...pairs()[0]!.profile, name: 'Mine', key: ['Product #'], columnMap: {} };
    expect(chooseProfile(pair(['Product #'], ['Product #']), [own])?.name).toBe('Mine');
  });
  it('a saved header row picks the profile by sheet name and sets both re-run rows', () => {
    const p = { ...pairs()[0]!.profile, name: 'Rows', key: ['Part'], columnMap: {}, sheets: [{ sheet: 'SERVER ALPHA', headerRow: 6, afterHeaderRow: 7 }] };
    const wrong = pair(['SKU'], ['SKU']);
    expect(chooseProfile(wrong, [p])?.name).toBe('Rows');
    expect(rerunSpecs(wrong, p).map((s) => s.headerRow)).toEqual([6, 7]);
    expect(rerunSpecs(wrong, { ...p, sheets: [{ sheet: 'Other', headerRow: 6 }] }).map((s) => s.headerRow)).toEqual([10, 10]);
    expect(chooseProfile(wrong, [{ ...p, sheets: [] }])).toBeNull();
  });
  it('formats deltas and columns', () => {
    expect([signed('20'), signed('-3.5'), signed('0')]).toEqual(['+20', '-3.5', '0']);
    expect([colLetters(1), colLetters(26), colLetters(27), colLetters(703)]).toEqual(['A', 'Z', 'AA', 'AAA']);
  });
});
