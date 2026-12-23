import brand from '../../shared/brand.json';

/** Shared RIFT identity. Single source for UI strings. */
export const BRAND = Object.freeze({ ...brand });
export const ABOUT_LINE = `${brand.productName} by ${brand.author} · ${brand.shortName} — ${brand.expansion}`;
