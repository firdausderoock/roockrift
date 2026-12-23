<script lang="ts">
  import { BRAND } from '../brand';
  import type { Preview, Side, SourceHandle, SourceSpec } from '../types';

  export interface SideState { handle: SourceHandle; spec: SourceSpec; preview: Preview | null; error: string | null }

  let {
    before, after, busy = false, onchoose, onexample, onswap, onoptions, oncontinue,
  }: {
    before: SideState | null; after: SideState | null; busy?: boolean;
    onchoose: (side: Side) => void; onexample: () => void; onswap: () => void;
    onoptions: (side: Side, patch: Partial<SourceSpec>) => void; oncontinue: () => void;
  } = $props();

  const pairs = $derived<Array<[Side, SideState | null]>>([['before', before], ['after', after]]);
  const ready = $derived(!!before?.preview && !!after?.preview);
</script>

<section class="picker" aria-labelledby="picker-tagline">
  <header>
    <h1 id="picker-tagline">{BRAND.tagline}</h1>
    <p class="muted">Choose a Before and an After table. CSV and Excel (.xlsx) work in any combination.</p>
  </header>

  <div class="zones">
    {#each pairs as [side, st] (side)}
      <div class={['zone', { filled: !!st }]} data-testid="zone-{side}" aria-label="{side === 'before' ? 'Before' : 'After'} file">
        <h2>{side === 'before' ? 'Before' : 'After'}</h2>
        {#if st}
          <p class="file"><strong>{st.handle.name}</strong> <span class="badge">{st.handle.format.toUpperCase()}</span></p>
          <div class="opts">
            {#if st.handle.format === 'xlsx'}
              <label>Sheet
                <select value={st.spec.sheet ?? ''} onchange={(e) => onoptions(side, { sheet: e.currentTarget.value })}>
                  {#each st.handle.sheets as s (s)}<option value={s}>{s}</option>{/each}
                </select>
              </label>
            {:else}
              <label>Delimiter
                <select value={st.spec.delimiter ?? st.preview?.delimiter ?? ','} onchange={(e) => onoptions(side, { delimiter: e.currentTarget.value })}>
                  <option value=",">Comma ,</option>
                  <option value=";">Semicolon ;</option>
                  <option value="tab">Tab</option>
                </select>
              </label>
            {/if}
            <label>Header row
              <input type="number" min="1" max="1000" value={st.spec.headerRow}
                onchange={(e) => onoptions(side, { headerRow: Math.max(1, Number(e.currentTarget.value) || 1) })} />
            </label>
          </div>
          {#if st.error}
            <p class="error" role="alert">{st.error}</p>
          {:else if st.preview}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (scrollable region must be keyboard reachable) -->
            <div class="preview" role="region" aria-label="{side} header preview" tabindex="0">
              <table>
                <thead><tr>{#each st.preview.columns as c (c.index)}<th title="Column {c.letter}" class={{ dup: c.duplicate }}>{c.name || `#${c.index}`}</th>{/each}</tr></thead>
                <tbody>
                  {#each st.preview.rows.slice(0, 5) as r, i (i)}
                    <tr>{#each st.preview.columns as c (c.index)}<td>{r[c.index - 1] ?? ''}</td>{/each}</tr>
                  {/each}
                </tbody>
              </table>
            </div>
            <p class="muted small">{st.preview.columns.length} columns · showing up to 5 of {st.preview.rows.length} sample rows</p>
            {#each st.preview.warnings.slice(0, 3) as w, i (i)}<p class="warn small">⚠ {w.message}</p>{/each}
          {/if}
          <button onclick={() => onchoose(side)} disabled={busy}>Replace…</button>
        {:else}
          <p class="muted">Drop a file here or</p>
          <button onclick={() => onchoose(side)} disabled={busy}>Choose {side === 'before' ? 'Before' : 'After'} file…</button>
        {/if}
      </div>
    {/each}
  </div>

  <div class="actions">
    <button onclick={onexample} disabled={busy}>Try example</button>
    <button onclick={onswap} disabled={busy || (!before && !after)} aria-label="Swap Before and After">⇄ Swap</button>
    <span class="spacer"></span>
    <button class="primary" onclick={oncontinue} disabled={!ready || busy}>Continue to mapping</button>
  </div>
</section>

<style>
  .picker { padding: var(--rift-space-6); display: grid; gap: var(--rift-space-4); max-width: 1200px; margin: 0 auto; }
  h1 { font-size: 28px; margin: 0; letter-spacing: -0.01em; }
  header p { margin: var(--rift-space-1) 0 0; }
  .zones { display: grid; grid-template-columns: 1fr 1fr; gap: var(--rift-space-4); }
  .zone { min-height: 260px; border: 2px dashed var(--rift-border); border-radius: 10px; padding: var(--rift-space-4); display: flex; flex-direction: column; gap: var(--rift-space-2); align-items: flex-start; min-width: 0; background: var(--rift-surface); }
  .zone.filled { border-style: solid; }
  h2 { margin: 0; font-size: 13px; text-transform: uppercase; letter-spacing: 0.08em; color: var(--rift-fg-muted); }
  .file { margin: 0; word-break: break-all; }
  .badge { font-size: 11px; padding: 1px 6px; border-radius: 4px; background: var(--rift-surface-2); color: var(--rift-fg-muted); }
  .opts { display: flex; gap: var(--rift-space-3); flex-wrap: wrap; }
  .opts label { display: grid; gap: 2px; font-size: 12px; color: var(--rift-fg-muted); }
  .opts input { width: 80px; }
  .preview { max-width: 100%; overflow: auto; border: 1px solid var(--rift-border); border-radius: var(--rift-radius); }
  table { border-collapse: collapse; font-size: 12px; }
  th, td { padding: 2px 8px; border-bottom: 1px solid var(--rift-border); white-space: nowrap; max-width: 220px; overflow: hidden; text-overflow: ellipsis; text-align: left; }
  th { background: var(--rift-surface-2); position: sticky; top: 0; }
  th.dup { color: var(--rift-unresolved); }
  .small { font-size: 12px; margin: 0; }
  .warn { color: var(--rift-modified); }
  .actions { display: flex; gap: var(--rift-space-2); align-items: center; }
  .spacer { flex: 1; }
</style>
