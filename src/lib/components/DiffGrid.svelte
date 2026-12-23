<script lang="ts">
  import { untrack } from 'svelte';
  import { get } from 'svelte/store';
  import { createVirtualizer } from '@tanstack/svelte-virtual';
  import type { JobInfo, PageRow, Status } from '../types';
  import type { Session } from '../session.svelte';

  let {
    session, info, density = 'compact', onselect, onopen,
  }: {
    session: Session; info: JobInfo; density?: 'compact' | 'comfortable';
    onselect: (index: number, field: string | null) => void; onopen: (index: number, field: string | null) => void;
  } = $props();

  const SYMBOL: Record<Status, string> = { added: '+', removed: '−', modified: '~', unchanged: '=', unresolved: '?' };
  const LABEL: Record<Status, string> = { added: 'Added', removed: 'Removed', modified: 'Modified', unchanged: 'Unchanged', unresolved: 'Unresolved' };

  let scroller = $state<HTMLDivElement | null>(null);
  const rowH = $derived(density === 'comfortable' ? 34 : 26);
  let widths = $state<Record<string, number>>({});
  const KEY_W = 110;
  const STATUS_W = 112;
  const FIELD_W = 200;
  const w = (id: string, d: number) => widths[id] ?? d;

  const virtualizer = createVirtualizer<HTMLDivElement, HTMLDivElement>({
    count: 0,
    getScrollElement: () => scroller,
    estimateSize: () => 26,
    overscan: 8,
  });

  // Depend only on count and row height; measure() updates the store, so reading
  // $virtualizer here would re-trigger this effect (effect_update_depth_exceeded).
  $effect(() => {
    const count = session.total;
    const h = rowH;
    untrack(() => {
      const v = get(virtualizer);
      v.setOptions({ count, estimateSize: () => h });
      v.measure();
    });
  });

  const columns = $derived([
    ...info.keyFields.map((k) => ({ id: `k:${k}`, field: null as string | null, label: k, width: w(`k:${k}`, KEY_W), key: true })),
    { id: 'status', field: null, label: 'Status', width: w('status', STATUS_W), key: true },
    ...info.fields.map(([b, a]) => ({ id: `f:${b}`, field: b, label: b === a ? b : `${b} → ${a}`, width: w(`f:${b}`, FIELD_W), key: false })),
  ]);
  const template = $derived(columns.map((c) => `${c.width}px`).join(' '));
  const stickyLeft = $derived(columns.reduce<number[]>((acc, c, i) => [...acc, i === 0 ? 0 : acc[i - 1]! + columns[i - 1]!.width], []));
  const fieldIds = $derived([null, ...info.fields.map((f) => f[0])]);
  const totalWidth = $derived(columns.reduce((s, c) => s + c.width, 0));

  function rowAt(i: number): PageRow | undefined {
    void session.version; // re-run when pages arrive
    return session.row(i);
  }

  function changeFor(r: PageRow, field: string) {
    return r.changes.find((c) => c.field === field);
  }

  export function scrollTo(index: number) {
    $virtualizer.scrollToIndex(index, { align: 'auto' });
  }

  function move(index: number, field: string | null) {
    const max = session.total - 1;
    if (max < 0) return;
    const i = Math.max(0, Math.min(max, index));
    onselect(i, field);
    scrollTo(i);
  }

  function onkeydown(e: KeyboardEvent) {
    const sel = session.selected ?? { index: -1, field: null };
    const fi = fieldIds.indexOf(sel.field);
    const page = Math.max(1, Math.floor((scroller?.clientHeight ?? 300) / rowH) - 1);
    const go = (i: number, f = sel.field) => { e.preventDefault(); move(i, f); };
    switch (e.key) {
      case 'ArrowDown': return go(sel.index + 1);
      case 'ArrowUp': return go(sel.index - 1);
      case 'ArrowRight': return go(Math.max(0, sel.index), fieldIds[Math.min(fieldIds.length - 1, fi + 1)] ?? null);
      case 'ArrowLeft': return go(Math.max(0, sel.index), fieldIds[Math.max(0, fi - 1)] ?? null);
      case 'PageDown': return go(sel.index + page);
      case 'PageUp': return go(sel.index - page);
      case 'Home': return go(0);
      case 'End': return go(session.total - 1);
      case 'Enter':
        if (sel.index >= 0) { e.preventDefault(); onopen(sel.index, sel.field); }
    }
  }

  // Column resizing by pointer drag on the header edge, or keyboard on the focused handle.
  function startResize(e: PointerEvent, id: string, start: number) {
    const x0 = e.clientX;
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture(e.pointerId);
    const onMove = (ev: PointerEvent) => { widths[id] = Math.max(60, Math.min(800, start + ev.clientX - x0)); };
    const onUp = () => { target.removeEventListener('pointermove', onMove); target.removeEventListener('pointerup', onUp); };
    target.addEventListener('pointermove', onMove);
    target.addEventListener('pointerup', onUp);
  }
  function resizeKey(e: KeyboardEvent, id: string, cur: number) {
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      e.stopPropagation();
      widths[id] = Math.max(60, Math.min(800, cur + (e.key === 'ArrowRight' ? 20 : -20)));
    }
  }
</script>

<div
  class="grid"
  role="grid"
  tabindex="0"
  aria-label="Comparison results"
  aria-rowcount={session.total + 1}
  aria-colcount={columns.length}
  aria-activedescendant={session.selected ? `row-${session.selected.index}` : undefined}
  bind:this={scroller}
  {onkeydown}
  style="--row-h:{rowH}px"
>
  <div class="head" role="row" aria-rowindex="1" style="grid-template-columns:{template}; width:{totalWidth}px">
    {#each columns as c, i (c.id)}
      <div class={['hcell', { sticky: c.key }]} role="columnheader" style={c.key ? `left:${stickyLeft[i]}px` : ''} title={c.label}>
        <span>{c.label}</span>
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <span class="resize" role="separator" aria-orientation="vertical" aria-label="Resize {c.label}" aria-valuenow={c.width} tabindex="-1"
          onpointerdown={(e) => startResize(e, c.id, c.width)} onkeydown={(e) => resizeKey(e, c.id, c.width)}></span>
      </div>
    {/each}
  </div>
  <div class="body" style="height:{$virtualizer.getTotalSize()}px; width:{totalWidth}px">
    {#each $virtualizer.getVirtualItems() as item (item.index)}
      {const r = $derived(rowAt(item.index))}
      {const sel = $derived(session.selected?.index === item.index)}
      <div
        id="row-{item.index}"
        class={['row', r?.status ?? 'loading', { selected: sel }]}
        role="row"
        aria-rowindex={item.index + 2}
        aria-selected={sel}
        style="transform:translateY({item.start}px); grid-template-columns:{template}"
      >
        {#if r}
          {#each info.keyFields as k, ki (k)}
            <!-- svelte-ignore a11y_interactive_supports_focus, a11y_click_events_have_key_events (grid owns focus via aria-activedescendant) -->
            <div class="cell key sticky" role="gridcell" style="left:{stickyLeft[ki]}px" title={r.key[ki] ?? ''}
              aria-selected={sel && session.selected?.field === null}
              onclick={() => onselect(item.index, null)} ondblclick={() => onopen(item.index, null)}>{r.key[ki] ?? ''}</div>
          {/each}
          <div class="cell status sticky" role="gridcell" style="left:{stickyLeft[info.keyFields.length]}px">
            <span class="sym" aria-hidden="true">{SYMBOL[r.status]}</span> {LABEL[r.status]}{#if r.changes.length} ({r.changes.length}){/if}
          </div>
          {#each info.fields as [b], fi (b)}
            {const ch = $derived(changeFor(r, b))}
            {const v = $derived(r.values[fi] ?? [null, null])}
            <!-- svelte-ignore a11y_interactive_supports_focus, a11y_click_events_have_key_events (grid owns focus via aria-activedescendant) -->
            <div
              class={['cell', { changed: !!ch, focus: sel && session.selected?.field === b }]}
              role="gridcell"
              aria-selected={sel && session.selected?.field === b}
              onclick={() => onselect(item.index, b)}
              ondblclick={() => onopen(item.index, b)}
              title={ch ? `${ch.before} → ${ch.after} (${ch.reason})` : (v[1] ?? v[0] ?? '')}
            >
              {#if ch}
                <span class="old">{ch.before || '∅'}</span><span class="arrow" aria-label="changed to">→</span><span class="new">{ch.after || '∅'}</span>
              {:else if r.status === 'removed'}
                <span class="old plain">{v[0] ?? ''}</span>
              {:else if r.status === 'unresolved'}
                <span class="muted">{fi === 0 ? `${r.reason}: before ${r.beforeRows?.join(', ') || 'none'} · after ${r.afterRows?.join(', ') || 'none'}` : ''}</span>
              {:else}
                <span class={{ muted: r.status === 'unchanged' }}>{v[1] ?? v[0] ?? ''}</span>
              {/if}
            </div>
          {/each}
        {:else}
          <div class="cell muted">Loading…</div>
        {/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .grid { position: relative; overflow: auto; height: 100%; background: var(--rift-surface); outline-offset: -2px; font-variant-numeric: tabular-nums; }
  .grid:focus-visible { box-shadow: inset 0 0 0 2px var(--rift-accent-text); }
  .head { position: sticky; top: 0; z-index: 3; display: grid; background: var(--rift-surface-2); border-bottom: 1px solid var(--rift-border); }
  .hcell { position: relative; padding: 4px 8px; font-weight: 600; font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; border-right: 1px solid var(--rift-border); background: var(--rift-surface-2); }
  .hcell.sticky { position: sticky; z-index: 4; }
  .resize { position: absolute; right: 0; top: 0; bottom: 0; width: 6px; cursor: col-resize; }
  .resize:hover { background: var(--rift-accent); }
  .body { position: relative; }
  .row { position: absolute; top: 0; left: 0; display: grid; height: var(--row-h); width: 100%; border-bottom: 1px solid var(--rift-border); }
  .cell { padding: 0 8px; line-height: var(--row-h); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; border-right: 1px solid var(--rift-border); background: var(--rift-surface); }
  .cell.sticky { position: sticky; z-index: 2; }
  .cell.key { font-weight: 600; }
  .row.added .cell { background: var(--rift-tint-added); }
  .row.removed .cell { background: var(--rift-tint-removed); }
  .row.unresolved .cell { background: var(--rift-tint-unresolved); }
  .row.modified .cell.changed { background: var(--rift-tint-modified); }
  .row.added .status { color: var(--rift-added); }
  .row.removed .status { color: var(--rift-removed); }
  .row.modified .status { color: var(--rift-modified); }
  .row.unresolved .status { color: var(--rift-unresolved); }
  .sym { display: inline-block; width: 1em; font-weight: 800; text-align: center; }
  .old { color: var(--rift-removed); text-decoration: line-through; }
  .old.plain { text-decoration: none; }
  .new { color: var(--rift-added); font-weight: 600; }
  .arrow { margin: 0 4px; color: var(--rift-fg-muted); }
  .row.selected .cell { box-shadow: inset 0 1px 0 var(--rift-accent), inset 0 -1px 0 var(--rift-accent); }
  .cell.focus { outline: 2px solid var(--rift-accent-text); outline-offset: -2px; }
</style>
