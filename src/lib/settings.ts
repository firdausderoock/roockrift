import type { Settings } from './types';

export const DEFAULT_SETTINGS: Settings = {
  version: 1,
  appearance: {
    theme: 'system', highContrast: false, accent: '#0F766E', density: 'compact',
    font: 'system-ui', fontSizePx: 13, inspector: 'right', splitPercent: 50,
    statusColors: { added: '#137239', removed: '#B91C1C', modified: '#A34A07', unresolved: '#7C3AED' },
  },
  shortcuts: {
    nextChange: 'F8', previousChange: 'Shift+F8', search: 'Mod+F', export: 'Mod+Shift+E', settings: 'Mod+,',
    about: 'Mod+Shift+A', palette: 'Mod+K',
  },
};

export const FONTS: Record<string, string> = {
  'system-ui': "system-ui, -apple-system, 'SF Pro Text', sans-serif",
  serif: "ui-serif, 'New York', Georgia, serif",
  mono: "ui-monospace, 'SF Mono', Menlo, monospace",
};

export function cloneDefaults(): Settings {
  return structuredClone(DEFAULT_SETTINGS);
}

/** WCAG relative luminance of a #RRGGBB color. */
export function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
}

/** WCAG contrast ratio between two #RRGGBB colors (1–21). */
export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi! + 0.05) / (lo! + 0.05);
}

/** Apply appearance live through CSS variables and data attributes only (no raw CSS). */
export function applyAppearance(s: Settings, root: HTMLElement = document.documentElement): void {
  const a = s.appearance;
  if (a.theme === 'system') delete root.dataset.theme;
  else root.dataset.theme = a.theme;
  root.dataset.contrast = a.highContrast ? 'high' : 'normal';
  root.dataset.density = a.density;
  if (/^#[0-9a-fA-F]{6}$/.test(a.accent)) {
    root.style.setProperty('--rift-accent', a.accent);
    // Keep button text readable on any accent the user picks.
    root.style.setProperty('--rift-on-accent', contrast(a.accent, '#FFFFFF') >= contrast(a.accent, '#000000') ? '#ffffff' : '#000000');
  }
  for (const [k, v] of Object.entries(a.statusColors ?? {})) {
    const def = (DEFAULT_SETTINGS.appearance.statusColors as Record<string, string>)[k];
    // Default colors defer to the theme so dark mode keeps its lighter variants.
    if (/^#[0-9a-fA-F]{6}$/.test(v) && v.toUpperCase() !== def) root.style.setProperty(`--rift-${k}`, v);
    else root.style.removeProperty(`--rift-${k}`);
  }
  root.style.setProperty('--rift-font', FONTS[a.font] ?? FONTS['system-ui']!);
  const size = Math.min(20, Math.max(11, Math.round(a.fontSizePx)));
  root.style.setProperty('--rift-font-size', `${size}px`);
  const split = Math.min(80, Math.max(20, a.splitPercent));
  root.style.setProperty('--rift-split', `${split}%`);
}
