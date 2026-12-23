import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { applyAppearance, cloneDefaults, contrast } from '../../src/lib/settings';

// Contrast is checked on the real token files, resolved the way the browser cascades them.
const css = (f: string) => readFileSync(resolve(__dirname, '../../src/lib/styles', f), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
const tokens = css('tokens.css');
const themes = css('themes.css');

function block(src: string, selector: string): Record<string, string> {
  const at = src.indexOf(`${selector} {`);
  if (at < 0) throw new Error(`missing block ${selector}`);
  const body = src.slice(src.indexOf('{', at) + 1, src.indexOf('}', at));
  return Object.fromEntries([...body.matchAll(/(--rift-[\w-]+)\s*:\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!.trim()]));
}

function hex(v: string, vars: Record<string, string>): string {
  const ref = /^var\((--rift-[\w-]+)\)$/.exec(v);
  if (ref) return hex(vars[ref[1]!]!, vars);
  const mix = /^color-mix\(in srgb, (.+) (\d+)%, white\)$/.exec(v);
  if (mix) {
    const base = hex(mix[1]!, vars);
    const p = Number(mix[2]) / 100;
    return '#' + [1, 3, 5].map((i) => Math.round(parseInt(base.slice(i, i + 2), 16) * p + 255 * (1 - p)).toString(16).padStart(2, '0')).join('');
  }
  if (!/^#[0-9a-f]{6}$/i.test(v)) throw new Error(`cannot resolve ${v}`);
  return v;
}

const light = { ...block(tokens, ':root'), ...block(themes, ":root, :root[data-theme='light']") };
const dark = { ...light, ...block(themes, ":root[data-theme='dark']") };
const high = (t: Record<string, string>) => ({ ...t, ...block(themes, ":root[data-contrast='high']") });
const THEMES = { light, dark, 'light high contrast': high(light), 'dark high contrast': high(dark) };
const STATUS = ['added', 'removed', 'modified', 'unresolved'];

describe('theme contrast', () => {
  it('keeps the system-dark media block identical to the explicit dark theme', () => {
    const media = themes.slice(themes.indexOf('@media (prefers-color-scheme: dark)'));
    expect(block(media, ":root:not([data-theme='light'])")).toEqual(block(themes, ":root[data-theme='dark']"));
  });

  for (const [name, vars] of Object.entries(THEMES)) {
    it(`${name}: text ≥ 4.5:1 and focus ring ≥ 3:1 on every surface`, () => {
      const c = (fg: string, bg: string) => contrast(hex(vars[fg]!, vars), hex(vars[bg]!, vars));
      const fails: string[] = [];
      const need = (fg: string, bg: string, min: number) => { const r = c(fg, bg); if (r < min) fails.push(`${fg} on ${bg}: ${r.toFixed(2)}`); };
      for (const bg of ['--rift-bg', '--rift-surface', '--rift-surface-2']) {
        need('--rift-fg', bg, 4.5);
        need('--rift-fg-muted', bg, 4.5);
        need('--rift-accent-text', bg, 4.5);
        for (const s of STATUS) need(`--rift-${s}`, bg, 4.5);
      }
      for (const s of STATUS) need(`--rift-${s}`, `--rift-tint-${s}`, 4.5);
      // Changed cells show old (removed color) and new (added color) values on the modified tint.
      need('--rift-removed', '--rift-tint-modified', 4.5);
      need('--rift-added', '--rift-tint-modified', 4.5);
      need('--rift-fg', '--rift-tint-modified', 4.5);
      need('--rift-on-accent', '--rift-accent', 4.5);
      need('--rift-accent-text', '--rift-bg', 3);
      if (name.includes('high')) for (const bg of ['--rift-bg', '--rift-surface']) need('--rift-border', bg, 3);
      expect(fails).toEqual([]);
    });
  }
});

describe('applyAppearance', () => {
  it('switches light and dark through data-theme and follows the system by default', () => {
    const root = document.createElement('html');
    const s = cloneDefaults();
    applyAppearance(s, root);
    expect(root.dataset.theme).toBeUndefined();
    s.appearance.theme = 'dark';
    applyAppearance(s, root);
    expect(root.dataset.theme).toBe('dark');
    s.appearance.theme = 'light';
    s.appearance.highContrast = true;
    applyAppearance(s, root);
    expect(root.dataset.theme).toBe('light');
    expect(root.dataset.contrast).toBe('high');
  });

  it('picks readable button text for light and dark accents', () => {
    const root = document.createElement('html');
    const s = cloneDefaults();
    applyAppearance(s, root);
    expect(root.style.getPropertyValue('--rift-on-accent')).toBe('#ffffff');
    s.appearance.accent = '#FDE047';
    applyAppearance(s, root);
    expect(root.style.getPropertyValue('--rift-on-accent')).toBe('#000000');
    s.appearance.accent = 'url(x)';
    applyAppearance(s, root);
    expect(root.style.getPropertyValue('--rift-accent')).toBe('#FDE047'); // invalid values never reach CSS
  });
});
