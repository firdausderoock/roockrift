import { describe, expect, it } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import App from '../../src/App.svelte';
import { fakeBridge, previews } from './fake-bridge';

describe('Default key', () => {
  // suggestedMap keys arrive sorted (Rust BTreeMap); the key must follow header order.
  it('proposes the first Before column, not the alphabetically first', async () => {
    const orig = structuredClone(previews);
    for (const id of ['s1', 's2']) previews[id]!.columns = previews[id]!.columns.slice(0, 2).map((c, i) => ({ ...c, name: ['Key', 'F1'][i]! }));
    try {
      const { bridge } = fakeBridge();
      bridge.validateMapping = async () => ({ errors: [], warnings: [], provisional: true, suggestedMap: { F1: 'F1', Key: 'Key' } });
      render(App, { bridge });
      await fireEvent.click(screen.getByRole('button', { name: 'Choose Before file…' }));
      await fireEvent.click(await screen.findByRole('button', { name: 'Choose After file…' }));
      await fireEvent.click(await screen.findByRole('button', { name: 'Continue to mapping' }));
      expect(await screen.findByRole('checkbox', { name: 'Use Key as key' })).toBeChecked();
      expect(screen.getByRole('checkbox', { name: 'Use F1 as key' })).not.toBeChecked();
    } finally {
      Object.assign(previews, orig);
    }
  });
});
