import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import App from '../../src/App.svelte';
import brand from '../../shared/brand.json';
import defaults from '../../fixtures/settings-defaults.json';
import { findConflicts } from '../../src/lib/commands';
import { DEFAULT_SETTINGS, cloneDefaults } from '../../src/lib/settings';
import type { Preferences } from '../../src/lib/types';
import { fakeBridge } from './fake-bridge';

const root = document.documentElement;
afterEach(() => {
  delete root.dataset.theme;
  root.removeAttribute('style');
});

const tick = () => new Promise((r) => setTimeout(r, 0));
const themeSelect = () => screen.getByRole('combobox', { name: /^Theme/ }) as HTMLSelectElement;
const press = (el: Element | Window, key: string, init: KeyboardEventInit = {}) =>
  fireEvent.keyDown(el, { key, code: /^[a-z]$/i.test(key) ? `Key${key.toUpperCase()}` : key === ',' ? 'Comma' : key, ...init });

async function openSettings() {
  await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
  return screen.findByRole('dialog', { name: 'Settings' });
}

/** Every interactive control in `el` must have a non-empty accessible name. */
const ROLES = ['button', 'textbox', 'searchbox', 'combobox', 'checkbox', 'spinbutton', 'slider', 'tab', 'separator', 'grid'] as const;
function unnamed(el: HTMLElement): string[] {
  return ROLES.flatMap((role) => {
    const named = new Set(within(el).queryAllByRole(role, { name: /\S/ }));
    return within(el).queryAllByRole(role).filter((x) => !named.has(x)).map((x) => `${role}: ${x.outerHTML.slice(0, 80)}`);
  });
}

describe('defaults', () => {
  it('match the shell defaults and the light theme tokens', () => {
    expect(DEFAULT_SETTINGS).toEqual(defaults); // the same file is asserted in settings.rs
    const tokens = readFileSync(resolve(__dirname, '../../src/lib/styles/tokens.css'), 'utf8');
    for (const [k, v] of Object.entries(DEFAULT_SETTINGS.appearance.statusColors)) {
      expect(tokens.toLowerCase()).toContain(`--rift-${k}: ${v.toLowerCase()};`);
    }
    expect(findConflicts(DEFAULT_SETTINGS.shortcuts)).toEqual([]);
  });

  it('reject standard macOS keys, invalid keys and duplicates', () => {
    expect(findConflicts({ ...DEFAULT_SETTINGS.shortcuts, search: 'Cmd+C' })).toEqual(['Mod+C is reserved for Copy']);
    expect(findConflicts({ ...DEFAULT_SETTINGS.shortcuts, search: 'Mod+Q' })[0]).toMatch(/reserved for Quit/);
    expect(findConflicts({ ...DEFAULT_SETTINGS.shortcuts, search: 'Escape' })[0]).toMatch(/reserved/);
    expect(findConflicts({ ...DEFAULT_SETTINGS.shortcuts, search: 'F' })[0]).toMatch(/not a valid shortcut/);
    expect(findConflicts({ ...DEFAULT_SETTINGS.shortcuts, search: 'F8' })[0]).toMatch(/assigned to both/);
  });
});

describe('settings survive restart', () => {
  it('applies a theme live, saves it on Done and restores it on the next launch', async () => {
    const { bridge, store } = fakeBridge();
    render(App, { bridge });
    await openSettings();
    await fireEvent.change(themeSelect(), { target: { value: 'dark' } });
    expect(root.dataset.theme).toBe('dark');
    await fireEvent.change(screen.getByRole('spinbutton', { name: /Font size/ }), { target: { value: '15' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    // Closing Settings writes at once instead of waiting for the debounce.
    expect(store.saved?.settings.appearance).toMatchObject({ theme: 'dark', fontSizePx: 15 });

    cleanup();
    delete root.dataset.theme;
    root.removeAttribute('style');
    render(App, { bridge: fakeBridge().bridge, initialPrefs: store.saved });
    await tick();
    expect(root.dataset.theme).toBe('dark');
    expect(root.style.getPropertyValue('--rift-font-size')).toBe('15px');
    await openSettings();
    expect(themeSelect().value).toBe('dark');
  });

  it('saves a profile on request, edits it in place and offers it after relaunch', async () => {
    const { bridge, store } = fakeBridge();
    render(App, { bridge });
    await fireEvent.click(screen.getByRole('button', { name: 'Try example' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Back to match rules' }));
    expect(store.saved).toBeNull(); // nothing is written until the user asks
    await fireEvent.input(screen.getByRole('textbox', { name: 'Profile name' }), { target: { value: 'Stock' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save profile' }));
    expect(store.saved?.profiles.map((p) => p.name)).toEqual(['Stock']);
    expect(store.saved?.profiles[0]!.ignore).toEqual(['Note']);

    cleanup();
    const next = fakeBridge();
    render(App, { bridge: next.bridge, initialPrefs: store.saved });
    await fireEvent.click(screen.getByRole('button', { name: 'Try example' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Back to match rules' }));
    await fireEvent.change(screen.getByRole('combobox', { name: /^Profile/ }), { target: { value: 'Stock' } });
    const name = screen.getByRole('textbox', { name: 'Profile name' }) as HTMLInputElement;
    expect(name.value).toBe('Stock');
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Ignore Note' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save profile' })).toBeEnabled());
    await fireEvent.click(screen.getByRole('button', { name: 'Save profile' }));
    expect(next.store.saved?.profiles.map((p) => p.name)).toEqual(['Stock']);
    expect(next.store.saved?.profiles[0]!.ignore).toEqual([]);
  });

  it('shows why corrupted preferences were reset', async () => {
    const prefs: Preferences = { settings: cloneDefaults(), profiles: [], warnings: ['Preferences file is corrupted. Defaults restored.'] };
    render(App, { bridge: fakeBridge().bridge, initialPrefs: prefs });
    expect(screen.getByRole('alert')).toHaveTextContent('Preferences file is corrupted. Defaults restored.');
  });
});

describe('keyboard access', () => {
  it('opens Settings by shortcut, moves between tabs with arrows and keeps Tab inside the dialog', async () => {
    render(App, { bridge: fakeBridge().bridge });
    const opener = screen.getByRole('button', { name: 'Settings' });
    opener.focus();
    press(window, ',', { ctrlKey: true }); // Mod is Ctrl outside macOS (jsdom)
    const dialog = await screen.findByRole('dialog', { name: 'Settings' });
    const tab = (n: string) => within(dialog).getByRole('tab', { name: n });
    expect(document.activeElement).toBe(tab('Appearance'));

    await press(tab('Appearance'), 'ArrowRight');
    expect(tab('Shortcuts')).toHaveAttribute('aria-selected', 'true');
    expect(document.activeElement).toBe(tab('Shortcuts'));
    expect(within(dialog).getByRole('tabpanel', { name: 'Shortcuts' })).toBeInTheDocument();
    await press(tab('Shortcuts'), 'End');
    expect(document.activeElement).toBe(tab('Profiles'));
    await press(tab('Profiles'), 'ArrowRight');
    expect(document.activeElement).toBe(tab('Appearance'));
    await press(tab('Appearance'), 'ArrowLeft');
    expect(document.activeElement).toBe(tab('Profiles'));

    // Only the active tab is a Tab stop, so Shift+Tab from it wraps to Done.
    expect(tab('Appearance').tabIndex).toBe(-1);
    await press(dialog, 'Tab', { shiftKey: true });
    expect(document.activeElement).toBe(within(dialog).getByRole('button', { name: 'Done' }));
    await press(dialog, 'Tab');
    expect(document.activeElement).toBe(tab('Profiles'));

    await press(dialog, 'Escape');
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it('remaps a shortcut by keyboard, refuses conflicts and uses the new key', async () => {
    const { bridge, store } = fakeBridge();
    render(App, { bridge });
    const dialog = await openSettings();
    await fireEvent.click(within(dialog).getByRole('tab', { name: 'Shortcuts' }));
    const about = within(dialog).getByRole('button', { name: /Shortcut for About Roockrift/ });
    await press(about, 'Enter');
    expect(about).toHaveTextContent('Press keys…');
    await press(about, 'b', { ctrlKey: true });
    expect(about).toHaveTextContent('Ctrl+B'); // displayed as ⌘B on macOS

    const search = within(dialog).getByRole('button', { name: /Shortcut for Find in results/ });
    await press(search, 'Enter');
    await press(search, 'c', { ctrlKey: true });
    expect(within(dialog).getByRole('alert')).toHaveTextContent('Mod+C is reserved for Copy');
    await press(search, 'Enter');
    await press(search, 'b', { ctrlKey: true });
    expect(within(dialog).getByRole('alert')).toHaveTextContent('Mod+B is assigned to both');
    await press(search, 'Enter');
    await press(search, 'f', { ctrlKey: true });
    expect(within(dialog).queryByRole('alert')).toBeNull();

    await fireEvent.click(within(dialog).getByRole('button', { name: 'Done' }));
    expect(store.saved?.settings.shortcuts).toMatchObject({ about: 'Mod+B', search: 'Mod+F' });
    press(window, 'b', { ctrlKey: true });
    expect(await screen.findByRole('dialog', { name: `About ${brand.productName}` })).toBeInTheDocument();
  });

  it('gives every control in each screen and dialog an accessible name', async () => {
    render(App, { bridge: fakeBridge().bridge });
    const app = document.body;
    expect(unnamed(app)).toEqual([]);
    const dialog = await openSettings();
    for (const t of ['Appearance', 'Shortcuts', 'Profiles']) {
      await fireEvent.click(within(dialog).getByRole('tab', { name: t }));
      expect(unnamed(dialog), t).toEqual([]);
    }
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Done' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Try example' }));
    await screen.findByRole('grid');
    expect(unnamed(app)).toEqual([]);
    await fireEvent.click(screen.getByRole('button', { name: 'Back to match rules' }));
    expect(unnamed(app)).toEqual([]);
  });
});

describe('About in both themes and after reset', () => {
  for (const theme of ['light', 'dark'] as const) {
    it(`keeps the full identity in the ${theme} theme and after Reset appearance`, async () => {
      const prefs: Preferences = { settings: cloneDefaults(), profiles: [], warnings: [] };
      prefs.settings.appearance.theme = theme;
      render(App, { bridge: fakeBridge().bridge, initialPrefs: prefs });
      await tick();
      expect(root.dataset.theme).toBe(theme);
      const identity = `${brand.productName} by ${brand.author} · ${brand.shortName} — ${brand.expansion}`;
      await fireEvent.click(screen.getByRole('button', { name: `About ${brand.productName}` }));
      expect(await screen.findByRole('dialog', { name: `About ${brand.productName}` })).toHaveTextContent(identity);
      await press(screen.getByRole('dialog'), 'Escape');

      const dialog = await openSettings();
      await fireEvent.click(within(dialog).getByRole('button', { name: 'Reset appearance' }));
      expect(root.dataset.theme).toBeUndefined(); // back to Match system
      await fireEvent.click(within(dialog).getByRole('button', { name: 'Done' }));
      await fireEvent.click(screen.getByRole('button', { name: `About ${brand.productName}` }));
      const about = await screen.findByRole('dialog', { name: `About ${brand.productName}` });
      expect(about).toHaveTextContent(identity);
      expect(about).toHaveTextContent(brand.tagline);
      expect(await within(about).findByTestId('about-version')).toHaveTextContent('0.1.0');
    });
  }
});
