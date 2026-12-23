import { describe, expect, it, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import App from '../../src/App.svelte';
import { exampleInfo, fakeBridge } from './fake-bridge';

describe('Try example review', () => {
  it('reaches the review grid with full-run counts and no effect loop', async () => {
    const errors: unknown[] = [];
    const onErr = (e: ErrorEvent) => errors.push(e.error ?? e.message);
    window.addEventListener('error', onErr);
    const spy = vi.spyOn(console, 'error').mockImplementation((...a) => void errors.push(a.map(String).join(' ')));
    const { bridge, calls } = fakeBridge();
    render(App, { bridge });
    await fireEvent.click(screen.getByRole('button', { name: 'Try example' }));
    expect(await screen.findByRole('grid')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /modified 1/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /unchanged 1/ })).toBeInTheDocument();
    // Default filter hides unchanged rows but counts stay full-run.
    expect(calls.some((c) => c.startsWith('page:job-1:added|removed|modified|unresolved'))).toBe(true);
    await new Promise((r) => setTimeout(r, 50));
    window.removeEventListener('error', onErr);
    spy.mockRestore();
    expect(errors.map(String).join('\n')).not.toMatch(/effect_update_depth_exceeded/);
  });

  // Footer pluralises the changed-cell count.
  it.each([[1, '1 changed cell ·'], [0, '0 changed cells ·'], [2, '2 changed cells ·']])('footer reads %i changed cell(s)', async (n, text) => {
    const orig = exampleInfo.summary.changedCells;
    exampleInfo.summary.changedCells = n;
    try {
      const { bridge } = fakeBridge();
      render(App, { bridge });
      await fireEvent.click(screen.getByRole('button', { name: 'Try example' }));
      await screen.findByRole('grid');
      const bar = document.querySelector('.statusbar')!.textContent!.replace(/\s+/g, ' ');
      expect(bar).toContain(text);
    } finally {
      exampleInfo.summary.changedCells = orig;
    }
  });
});
