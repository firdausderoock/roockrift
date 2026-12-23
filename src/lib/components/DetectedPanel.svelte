<script lang="ts">
  import type { Detection, DuplicateMode, PairInfo, WorkbookInfo } from '../types';
  import { MODE_LABEL, colLetters, pairLabel } from '../workbook';
  import SheetMeta from './SheetMeta.svelte';

  let { wb, profileNames, active, busy, onselect, onadjust, onmode, onsave }: {
    wb: WorkbookInfo; profileNames: string[]; active: number; busy: number | null;
    onselect: (i: number) => void; onadjust: (i: number) => void;
    onmode: (i: number, mode: DuplicateMode) => void; onsave: (i: number, name: string) => void;
  } = $props();

  let name = $state('');
  const label = (p: PairInfo) => pairLabel(p.sources[0]?.sheet ?? p.sources[0]?.name ?? null, p.sources[1]?.sheet ?? p.sources[1]?.name ?? null);
  /** One value when both sides agree, otherwise "before → after". */
  const both = (p: PairInfo, f: (d: Detection) => string | number) => {
    const [b, a] = [String(f(p.beforeDetection)), String(f(p.afterDetection))];
    return b === a ? b : `${b} → ${a}`;
  };
  const reasons = (p: PairInfo) => [...new Set([...p.beforeDetection.reasons, ...p.afterDetection.reasons])].join('; ');
  const counts = $derived([
    `${wb.pairs.length} sheet pair${wb.pairs.length === 1 ? '' : 's'}`,
    wb.skipped.length && `${wb.skipped.length} skipped`,
    wb.removed.length && `${wb.removed.length} only in Before`,
    wb.added.length && `${wb.added.length} only in After`,
  ].filter(Boolean).join(' · '));
  const activeLabel = $derived(wb.pairs[active] ? label(wb.pairs[active]) : '');
</script>

<details class="detected" open>
  <summary><span class="title">Detected</span> <span class="muted">{counts}</span></summary>
  <div class="body">
    {#if wb.pairs.length}
      <table>
        <caption class="visually-hidden">Detected table per sheet pair</caption>
        <thead>
          <tr><th scope="col">Sheets</th><th scope="col">Header row</th><th scope="col">Start column</th><th scope="col">Key</th>
            <th scope="col">Duplicates</th><th scope="col">Confidence</th><th scope="col">Profile</th><th scope="col"><span class="visually-hidden">Actions</span></th></tr>
        </thead>
        <tbody>
          {#each wb.pairs as p, i (i)}
            <tr class={{ active: i === active }}>
              <th scope="row"><button class="link" onclick={() => onselect(i)} aria-current={i === active ? 'true' : undefined}>{label(p)}</button>
                <span class="muted small">paired by {p.pairedBy}</span></th>
              <td>{both(p, (d) => d.headerRow)}</td>
              <td>{both(p, (d) => colLetters(d.startColumn))}</td>
              <td>{p.keyFields.join(' + ')}</td>
              <td>
                <select aria-label="Duplicates for {label(p)}" value={p.beforeDetection.mode} disabled={busy !== null}
                  onchange={(e) => onmode(i, e.currentTarget.value as DuplicateMode)}>
                  {#each Object.entries(MODE_LABEL) as [m, text] (m)}<option value={m}>{text}</option>{/each}
                </select>
              </td>
              <td title={reasons(p)}>{Math.min(p.beforeDetection.confidence, p.afterDetection.confidence)}/100</td>
              <td>{profileNames[i] ?? p.profile.name}</td>
              <td><button onclick={() => onadjust(i)} disabled={busy !== null} aria-label="Adjust {label(p)}">{busy === i ? 'Re-running…' : 'Adjust'}</button></td>
            </tr>
          {/each}
        </tbody>
      </table>
    {:else}
      <p role="status">No comparable tables found in either file.</p>
    {/if}
    {#if wb.skipped.length}
      <h3>Skipped</h3>
      <ul>
        {#each wb.skipped as s, i (i)}
          <li>
            <strong>{s.before ?? s.after}</strong>{s.before && s.after && s.before !== s.after ? ` ↔ ${s.after}` : ''}: {s.reason}{s.headerFields.length ? ', compared as header fields' : ''}
            {#if s.headerFields.length}<SheetMeta headerFields={s.headerFields} totals={[]} />{/if}
          </li>
        {/each}
      </ul>
    {/if}
    {#if wb.removed.length}<p><strong>Only in Before:</strong> {wb.removed.join(', ')}</p>{/if}
    {#if wb.added.length}<p><strong>Only in After:</strong> {wb.added.join(', ')}</p>{/if}
    {#if wb.pairs.length}
      <form class="save" onsubmit={(e) => { e.preventDefault(); if (name.trim()) { onsave(active, name.trim()); name = ''; } }}>
        <label>Save {activeLabel} as profile <input bind:value={name} placeholder="Profile name" /></label>
        <button type="submit" disabled={!name.trim()}>Save as profile</button>
      </form>
    {/if}
  </div>
</details>

<style>
  .detected { border-bottom: 1px solid var(--rift-border); background: var(--rift-surface); font-size: 12px; }
  summary { padding: 4px var(--rift-space-3); cursor: pointer; }
  summary:focus-visible { outline: 2px solid var(--rift-accent); outline-offset: -2px; }
  .title { font-weight: 700; font-size: 13px; }
  .body { padding: 0 var(--rift-space-3) var(--rift-space-2); max-height: 38vh; overflow: auto; }
  table { border-collapse: collapse; width: 100%; }
  th, td { text-align: left; padding: 2px 8px 2px 0; border-bottom: 1px solid var(--rift-border); white-space: nowrap; }
  thead th { color: var(--rift-fg-muted); font-weight: 600; }
  tbody th { font-weight: 500; }
  tr.active th .link { font-weight: 700; }
  .link { border: none; background: none; padding: 0; color: var(--rift-accent-text); text-decoration: underline; text-underline-offset: 2px; }
  .small { font-size: 11px; margin-left: 4px; }
  td button { padding: 0 8px; }
  h3 { font-size: 12px; margin: var(--rift-space-2) 0 2px; }
  ul { margin: 0; padding-left: 18px; }
  p { margin: 4px 0; }
  .save { display: flex; gap: var(--rift-space-2); align-items: center; margin-top: var(--rift-space-2); }
  .save label { display: flex; gap: var(--rift-space-2); align-items: center; }
</style>
