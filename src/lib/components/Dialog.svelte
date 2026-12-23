<script lang="ts">
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';

  let { label, onclose, children, wide = false }: { label: string; onclose: () => void; children: Snippet; wide?: boolean } = $props();
  let panel: HTMLDivElement;

  onMount(() => {
    // Remember the opener and restore focus when the dialog closes.
    const opener = document.activeElement as HTMLElement | null;
    (panel.querySelector<HTMLElement>('[autofocus], button, input, select, textarea') ?? panel).focus();
    return () => opener?.focus?.();
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onclose();
    } else if (e.key === 'Tab') {
      const items = [...panel.querySelectorAll<HTMLElement>('button, input, select, textarea, [tabindex]')].filter((x) => !x.hasAttribute('disabled') && x.tabIndex >= 0);
      if (items.length === 0) return;
      const first = items[0]!;
      const last = items[items.length - 1]!;
      if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
    }
  }
</script>

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class={['panel', { wide }]} role="dialog" aria-modal="true" aria-label={label} tabindex="-1" bind:this={panel} {onkeydown}>
    {@render children()}
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: grid; place-items: center; z-index: 10; }
  .panel { background: var(--rift-surface); border: 1px solid var(--rift-border); border-radius: 10px; padding: var(--rift-space-6); max-height: 88vh; overflow: auto; box-shadow: 0 20px 50px rgb(0 0 0 / 0.3); }
  .panel.wide { width: min(760px, 92vw); }
</style>
