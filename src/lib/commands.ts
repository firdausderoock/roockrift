// One command registry for native menus, keyboard shortcuts and the palette.

export interface CommandDef { id: string; label: string }

export const COMMANDS: CommandDef[] = [
  { id: 'search', label: 'Find in results' },
  { id: 'export', label: 'Export report…' },
  { id: 'settings', label: 'Settings…' },
  { id: 'nextChange', label: 'Next change' },
  { id: 'previousChange', label: 'Previous change' },
  { id: 'about', label: 'About Roockrift' },
  { id: 'palette', label: 'Command palette' },
];

export const isMac = (): boolean => typeof navigator !== 'undefined' && /Mac/.test(navigator.platform || navigator.userAgent);

const MODS = ['Mod', 'Ctrl', 'Alt', 'Shift'] as const;

/** Canonical form: modifiers in fixed order, key last. Returns null when invalid. */
export function normalizeShortcut(s: string): string | null {
  const parts = s.split('+').map((p) => p.trim()).filter(Boolean);
  if (parts.length === 0) return null;
  const key = parts.pop()!;
  const mods = new Set<string>();
  for (const p of parts) {
    const m = MODS.find((x) => x.toLowerCase() === p.toLowerCase() || (x === 'Mod' && /^(cmd|command|meta)$/i.test(p)));
    if (!m || mods.has(m)) return null;
    mods.add(m);
  }
  if (!/^(F([1-9]|1[0-2])|[A-Za-z0-9]|[,./;\[\]\-=`']|Enter|Escape|ArrowUp|ArrowDown|ArrowLeft|ArrowRight)$/.test(key)) return null;
  // Plain printable keys would steal typing; require a modifier unless it is a function key.
  if (mods.size === 0 && !/^F\d/.test(key) && key !== 'Escape') return null;
  return [...MODS.filter((m) => mods.has(m)), key.length === 1 ? key.toUpperCase() : key].join('+');
}

/** Map an event to canonical form, mapping Mod to Command on macOS and Ctrl elsewhere. */
export function eventToShortcut(e: KeyboardEvent, mac = isMac()): string {
  const parts: string[] = [];
  if (mac ? e.metaKey : e.ctrlKey) parts.push('Mod');
  if (mac && e.ctrlKey) parts.push('Ctrl');
  if (e.altKey) parts.push('Alt');
  if (e.shiftKey) parts.push('Shift');
  let key = e.key;
  if (e.code === 'Comma') key = ',';
  else if (/^Key[A-Z]$/.test(e.code)) key = e.code.slice(3);
  else if (/^Digit\d$/.test(e.code)) key = e.code.slice(5);
  parts.push(key.length === 1 ? key.toUpperCase() : key);
  return parts.join('+');
}

/** Standard macOS editing, window and dialog keys a command must never take over. Mirrors settings.rs. */
export const RESERVED: Record<string, string> = {
  'Mod+C': 'Copy', 'Mod+V': 'Paste', 'Mod+X': 'Cut', 'Mod+A': 'Select All', 'Mod+Z': 'Undo', 'Mod+Shift+Z': 'Redo',
  'Mod+Q': 'Quit', 'Mod+W': 'Close Window', 'Mod+H': 'Hide', 'Mod+Alt+H': 'Hide Others', 'Mod+M': 'Minimize',
  'Mod+Ctrl+F': 'Full Screen', Escape: 'closing dialogs and canceling',
};

/** Invalid, reserved and duplicate bindings, keyed by shortcut. */
export function findConflicts(map: Record<string, string>): string[] {
  const seen = new Map<string, string>();
  const out: string[] = [];
  for (const [id, sc] of Object.entries(map)) {
    const n = normalizeShortcut(sc);
    if (!n) { out.push(`${id}: "${sc}" is not a valid shortcut`); continue; }
    if (RESERVED[n]) { out.push(`${n} is reserved for ${RESERVED[n]}`); continue; }
    const prev = seen.get(n);
    if (prev) out.push(`${n} is assigned to both ${prev} and ${id}`);
    else seen.set(n, id);
  }
  return out;
}

export function displayShortcut(sc: string, mac = isMac()): string {
  return mac ? sc.replace('Mod', '⌘').replace('Shift', '⇧').replace('Alt', '⌥').replace('Ctrl', '⌃').replaceAll('+', '') : sc.replace('Mod', 'Ctrl');
}

/** True when the event target is a text field, so plain keys must not be intercepted. */
export function isEditing(t: EventTarget | null): boolean {
  const el = t as HTMLElement | null;
  return !!el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable);
}
