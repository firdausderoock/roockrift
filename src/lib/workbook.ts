// Workbook helpers: built-in BoQ preset, profile auto-selection and display formatting.
import type { Cell, DuplicateMode, PairInfo, Profile, SheetLocator, SheetSpec, Summary } from './types';

export const BOQ_PRESET_NAME = 'HPE configurator / BoQ';
/** Key header synonyms, compared case- and whitespace-insensitively. */
export const BOQ_KEYS = ['Product Number', 'Product #'];

const fold = (s: string) => s.split(/\s+/).join('').toLowerCase();

/** Unique Before/After header that names a BoQ part number, or null. */
export function boqKey(headers: string[]): string | null {
  const keys = new Set(BOQ_KEYS.map(fold));
  const hits = headers.filter((h) => keys.has(fold(h)));
  return hits.length === 1 && headers.filter((h) => h === hits[0]).length === 1 ? hits[0]! : null;
}

/**
 * Built-in read-only preset. rift-core's occurrence mode already collapses whitespace in keys and
 * ends tables at Total/Subtotal/Disclaimer rows; the preset pins the part-number key and that mode.
 * An empty columnMap lets the engine map columns by alias (Product Number ↔ Product #, Qty ↔ Quantity).
 */
export function boqPreset(key: string): Profile {
  return {
    version: 1, name: BOQ_PRESET_NAME, key: [key], columnMap: {}, ignore: [],
    comparison: { trim: false, caseSensitive: true, numeric: {}, formulaMode: 'expression', duplicateMode: 'occurrence' },
  };
}

/** A saved profile fits a pair when every key and mapped column exists on its side. */
export function profileFits(p: Profile, before: string[], after: string[]): boolean {
  const b = new Set(before);
  const a = new Set(after);
  return p.key.length > 0 && p.key.every((k) => b.has(k)) && Object.entries(p.columnMap).every(([x, y]) => b.has(x) && a.has(y));
}

/** Saved profiles win over the built-in preset; null keeps the detected settings. */
export function chooseProfile(pair: PairInfo, saved: Profile[]): Profile | null {
  const sheet = pair.sources[0]?.sheet ?? null;
  const own = saved.find((p) => p.name !== BOQ_PRESET_NAME && (locatorFor(p, sheet) || profileFits(p, pair.beforeHeaders, pair.afterHeaders)));
  if (own) return structuredClone(own);
  const bk = boqKey(pair.beforeHeaders);
  return bk && boqKey(pair.afterHeaders) ? boqPreset(bk) : null;
}

/** Same normalization as rift-core sheet pairing: case, whitespace and a numeric `N_` prefix. */
const sheetKey = (s: string | null | undefined) => (s == null ? null : fold(s.trim().replace(/^\d+_/, '')));

/** The profile's saved header row for this Before sheet (null sheet: CSV), if any. */
export function locatorFor(p: Profile, sheet: string | null): SheetLocator | undefined {
  return p.sheets?.find((l) => sheetKey(l.sheet) === sheetKey(sheet));
}

/** Re-run specs: the profile's saved header rows win over the detected ones. */
export function rerunSpecs(pair: PairInfo, p: Profile): [SheetSpec, SheetSpec] {
  const l = locatorFor(p, pair.sources[0]?.sheet ?? null);
  return [
    { sheet: pair.sources[0]?.sheet ?? null, headerRow: l?.headerRow ?? pair.beforeDetection.headerRow },
    { sheet: pair.sources[1]?.sheet ?? null, headerRow: l ? (l.afterHeaderRow ?? l.headerRow) : pair.afterDetection.headerRow },
  ];
}

const modeOf = (p: Profile): DuplicateMode => p.comparison.duplicateMode ?? 'occurrence';

/** Saved profiles always re-run; the preset only when its key or mode differs from what was detected. */
export function needsRerun(pair: PairInfo, chosen: Profile): boolean {
  if (chosen.name !== BOQ_PRESET_NAME) return true;
  return pair.profile.key.join('\u0000') !== chosen.key.join('\u0000') || modeOf(pair.profile) !== modeOf(chosen);
}

export const MODE_LABEL: Record<DuplicateMode, string> = { occurrence: 'Match occurrences', aggregate: 'Sum by part' };

export function sumSummaries(list: Summary[]): Summary {
  const t: Summary = { added: 0, removed: 0, modified: 0, unchanged: 0, unresolvedGroups: 0, unresolvedSourceRows: 0, schemaChanges: 0, changedCells: 0 };
  for (const s of list) for (const k of Object.keys(t) as Array<keyof Summary>) t[k] += s[k];
  return t;
}

/** Rows that differ: what a sheet tab counts. */
export const changeCount = (s: Summary): number => s.added + s.removed + s.modified + s.unresolvedGroups;

export function cellText(c: Cell | null): string {
  if (!c) return '—';
  if (c.type === 'empty') return '';
  if (c.type === 'formula') return `=${c.value}`;
  return String(c.value);
}

/** Signed decimal delta for display; the engine sends After minus Before without a plus sign. */
export const signed = (d: string): string => (d.startsWith('-') || /^0(\.0*)?$/.test(d) ? d : `+${d}`);

/** 1-based column number to spreadsheet letters. */
export function colLetters(n: number): string {
  let s = '';
  for (let x = n; x > 0; x = Math.floor((x - 1) / 26)) s = String.fromCharCode(65 + ((x - 1) % 26)) + s;
  return s;
}

export function pairLabel(before: string | null, after: string | null): string {
  return `${before ?? '—'} ↔ ${after ?? '—'}`;
}
