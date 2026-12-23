<script lang="ts">
  import type { FieldDiff } from '../types';
  import { cellText, signed } from '../workbook';

  let { headerFields, totals }: { headerFields: FieldDiff[]; totals: FieldDiff[] } = $props();
</script>

{#if headerFields.length}
  <table class="fields">
    <caption>Header fields</caption>
    <thead><tr><th scope="col">Field</th><th scope="col">Before</th><th scope="col">After</th><th scope="col"><span class="visually-hidden">Status</span></th></tr></thead>
    <tbody>
      {#each headerFields as f, i (i)}
        <tr class={{ changed: f.changed }}>
          <th scope="row">{f.field}</th>
          <td>{cellText(f.before)}</td>
          <td>{cellText(f.after)}</td>
          <td class="st">{f.changed ? 'changed' : ''}</td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}
{#if totals.length}
  <ul class="totals" aria-label="Totals">
    <li class="title" aria-hidden="true">Totals</li>
    {#each totals as t, i (i)}
      <li class={{ changed: t.changed }}>
        <strong>{t.field}</strong>
        <span>{cellText(t.before)} → {cellText(t.after)}</span>
        {#if t.delta !== null}<span class="delta">({signed(t.delta)})</span>{:else if t.changed}<span class="delta">(changed)</span>{/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .fields { border-collapse: collapse; font-size: 12px; margin: 4px var(--rift-space-3); align-self: flex-start; }
  caption { text-align: left; font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--rift-fg-muted); padding-bottom: 2px; }
  th, td { text-align: left; padding: 1px 10px 1px 0; white-space: nowrap; max-width: 260px; overflow: hidden; text-overflow: ellipsis; }
  thead th { color: var(--rift-fg-muted); font-weight: 600; }
  tbody th { font-weight: 500; }
  tr.changed td { color: var(--rift-modified); font-weight: 600; }
  .st { font-size: 11px; }
  .totals { display: flex; flex-wrap: wrap; gap: var(--rift-space-1) var(--rift-space-4); list-style: none; margin: 0; padding: 4px var(--rift-space-3); font-size: 12px; border-top: 1px solid var(--rift-border); border-bottom: 1px solid var(--rift-border); background: var(--rift-surface-2); }
  .title { font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--rift-fg-muted); align-self: center; }
  .totals li { display: flex; gap: 6px; align-items: baseline; }
  .totals li.changed .delta { color: var(--rift-modified); font-weight: 600; }
  .delta { color: var(--rift-fg-muted); }
</style>
