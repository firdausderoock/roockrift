<script lang="ts">
  import type { PairInfo } from '../types';
  import { changeCount } from '../workbook';

  let { pairs, active, total, onselect }: {
    pairs: PairInfo[]; active: number; total: number;
    onselect: (i: number, focus: boolean) => void;
  } = $props();

  const name = (p: PairInfo) => {
    const [b, a] = [p.sources[0]?.sheet ?? p.sources[0]?.name ?? '—', p.sources[1]?.sheet ?? p.sources[1]?.name ?? '—'];
    return b === a ? b : `${b} ↔ ${a}`;
  };
  const plural = (n: number) => `${n} change${n === 1 ? '' : 's'}`;
  const counts = $derived(pairs.map((p) => changeCount(p.summary)));

  // ARIA tabs with automatic activation: arrows, Home and End move and select.
  function onkeydown(e: KeyboardEvent) {
    const n = pairs.length;
    const next = e.key === 'ArrowRight' ? (active + 1) % n : e.key === 'ArrowLeft' ? (active - 1 + n) % n : e.key === 'Home' ? 0 : e.key === 'End' ? n - 1 : -1;
    if (next < 0 || e.metaKey || e.ctrlKey || e.altKey) return;
    e.preventDefault();
    onselect(next, true);
  }
</script>

<div class="strip">
  <div class="tabs" role="tablist" aria-label="Sheets" tabindex="-1" {onkeydown}>
    {#each pairs as p, i (i)}
      <button role="tab" id="sheet-tab-{i}" aria-selected={i === active} aria-controls="sheet-panel" tabindex={i === active ? 0 : -1}
        class={{ clean: counts[i] === 0 }} onclick={() => onselect(i, false)}>
        <span class="label">{name(p)}</span>
        <span class="count"><span aria-hidden="true">{counts[i]}</span><span class="visually-hidden">, {plural(counts[i] ?? 0)}</span></span>
      </button>
    {/each}
  </div>
  <span class="total">Workbook: {plural(total)}</span>
</div>

<style>
  .strip { display: flex; align-items: flex-end; gap: var(--rift-space-3); padding: 0 var(--rift-space-3); border-bottom: 1px solid var(--rift-border); background: var(--rift-surface); }
  .tabs { display: flex; gap: 2px; overflow-x: auto; min-width: 0; flex: 1; outline: none; }
  [role='tab'] { display: flex; gap: 6px; align-items: center; border: 1px solid transparent; border-bottom: none; border-radius: 6px 6px 0 0; background: none; padding: 4px 10px; white-space: nowrap; color: var(--rift-fg-muted); }
  [role='tab'][aria-selected='true'] { background: var(--rift-bg); border-color: var(--rift-border); color: var(--rift-fg); font-weight: 600; margin-bottom: -1px; }
  [role='tab']:focus-visible { outline: 2px solid var(--rift-accent); outline-offset: -2px; }
  .label { max-width: 220px; overflow: hidden; text-overflow: ellipsis; }
  .count { font-size: 11px; min-width: 1.6em; text-align: center; padding: 0 5px; border-radius: 9px; background: var(--rift-surface-2); color: var(--rift-modified); font-weight: 600; }
  .clean .count { color: var(--rift-fg-muted); font-weight: 400; }
  .total { font-size: 12px; color: var(--rift-fg-muted); padding: 4px 0; white-space: nowrap; }
</style>
