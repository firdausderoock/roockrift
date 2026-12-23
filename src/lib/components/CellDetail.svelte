<script lang="ts">
  import type { Bridge } from '../bridge';
  import type { Detail, PageRow } from '../types';

  let { bridge, jobId, pair = 0, row, field, onclose }: { bridge: Bridge; jobId: string; pair?: number; row: PageRow | undefined; field: string | null; onclose: () => void } = $props();

  const CHUNK = 64 * 1024;
  let detail = $state<Detail | null>(null);
  let error = $state<string | null>(null);
  let copied = $state<string | null>(null);

  $effect(() => {
    const r = row;
    const f = field;
    const p = pair;
    detail = null;
    error = null;
    if (!r || f === null) return;
    let live = true;
    bridge.readDetail(jobId, r.rowId, f, 0, CHUNK, p).then(
      (d) => { if (live) detail = d; },
      (e) => { if (live) error = e.message; },
    );
    return () => { live = false; };
  });

  async function more() {
    if (!detail || !row || field === null) return;
    const next = await bridge.readDetail(jobId, row.rowId, field, detail.offset + CHUNK, CHUNK, pair);
    detail = { ...next, before: detail.before + next.before, after: detail.after + next.after, offset: next.offset };
  }

  async function copy(label: string, side: 'before' | 'after') {
    try {
      await navigator.clipboard.writeText(await fullValue(side));
      copied = label;
      setTimeout(() => (copied = null), 1500);
    } catch {
      copied = 'Copy failed';
    }
  }

  /** Copy must never put a truncated value on the clipboard: fetch the remaining chunks. */
  async function fullValue(side: 'before' | 'after'): Promise<string> {
    const d = detail!;
    let text = d[side];
    for (let off = d.offset + CHUNK; off < d.totalChars; off += CHUNK) {
      text += (await bridge.readDetail(jobId, row!.rowId, field!, off, CHUNK, pair))[side];
    }
    return text;
  }
  // totalChars counts Unicode scalars, so compare offsets rather than UTF-16 string lengths.
  const truncated = $derived(!!detail && detail.offset + CHUNK < detail.totalChars);
</script>

<aside class="detail" aria-label="Cell inspector">
  <header>
    <h2>Inspector</h2>
    <button aria-label="Close inspector" onclick={onclose}>✕</button>
  </header>
  {#if !row}
    <p class="muted">Select a cell to see full values and source positions.</p>
  {:else}
    <p class="key"><span class="muted">Key</span> <strong>{row.key.join(' / ')}</strong> · <span class="status {row.status}">{row.status}</span></p>
    <p class="muted small">Before row {row.beforeRow ?? '—'} · After row {row.afterRow ?? '—'}</p>
    {#if row.status === 'unresolved'}
      <p>{row.reason}: this key could not be paired. Before rows: {row.beforeRows?.join(', ') || 'none'}. After rows: {row.afterRows?.join(', ') || 'none'}.</p>
    {/if}
    {#if field === null}
      {#if row.changes.length}
        <h3>Changed fields</h3>
        <ul>{#each row.changes as c (c.field)}<li><strong>{c.field}</strong>: {c.reason} ({c.beforeCell} → {c.afterCell})</li>{/each}</ul>
      {:else}
        <p class="muted small">Select a field cell to inspect values.</p>
      {/if}
    {:else if error}
      <p class="error" role="alert">{error}</p>
    {:else if detail}
      <h3>{detail.beforeName === detail.afterName ? detail.field : `${detail.beforeName} → ${detail.afterName}`}</h3>
      <p class="reason"><span class="muted">Result</span> {detail.reason}</p>
      <div class="val">
        <div class="lbl"><span>Before</span> <span class="mono">{detail.beforeCell ?? '—'}</span> <button aria-label="Copy before value" onclick={() => copy('Before', 'before')}>Copy</button></div>
        <pre class="old">{detail.before || '∅ (empty)'}</pre>
      </div>
      <div class="val">
        <div class="lbl"><span>After</span> <span class="mono">{detail.afterCell ?? '—'}</span> <button aria-label="Copy after value" onclick={() => copy('After', 'after')}>Copy</button></div>
        <pre class="new">{detail.after || '∅ (empty)'}</pre>
      </div>
      {#if truncated}<button onclick={more}>Load more ({detail.totalChars} characters total)</button>{/if}
      <p class="sr" role="status" aria-live="polite">{copied ? `${copied} copied` : ''}</p>
    {:else}
      <p class="muted">Loading…</p>
    {/if}
  {/if}
</aside>

<style>
  .detail { height: 100%; overflow: auto; padding: var(--rift-space-3) var(--rift-space-4); background: var(--rift-surface); border-left: 1px solid var(--rift-border); }
  header { display: flex; justify-content: space-between; align-items: center; }
  h2 { font-size: 13px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--rift-fg-muted); margin: 0; }
  h3 { font-size: 14px; margin: var(--rift-space-3) 0 var(--rift-space-1); }
  .key { margin: var(--rift-space-2) 0 0; }
  .small { font-size: 12px; margin: 2px 0; }
  .status { text-transform: capitalize; font-weight: 600; }
  .status.added { color: var(--rift-added); }
  .status.removed { color: var(--rift-removed); }
  .status.modified { color: var(--rift-modified); }
  .status.unresolved { color: var(--rift-unresolved); }
  .val { margin: var(--rift-space-2) 0; }
  .lbl { display: flex; gap: var(--rift-space-2); align-items: center; font-size: 12px; color: var(--rift-fg-muted); }
  .lbl button { margin-left: auto; padding: 0 8px; }
  pre { margin: 4px 0 0; padding: var(--rift-space-2); background: var(--rift-surface-2); border-radius: var(--rift-radius); white-space: pre-wrap; word-break: break-word; font: 12px/1.4 var(--rift-mono); max-height: 40vh; overflow: auto; }
  pre.old { border-left: 3px solid var(--rift-removed); }
  pre.new { border-left: 3px solid var(--rift-added); }
  .sr { font-size: 12px; color: var(--rift-fg-muted); min-height: 1em; }
</style>
