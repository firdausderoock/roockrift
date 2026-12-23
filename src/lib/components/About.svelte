<script lang="ts">
  import { BRAND } from '../brand';
  import Dialog from './Dialog.svelte';

  let { version, onclose }: { version: string; onclose: () => void } = $props();
</script>

<Dialog label="About {BRAND.productName}" {onclose}>
  <div class="about">
    <div class="mark" aria-hidden="true">{BRAND.shortName}</div>
    <h2>{BRAND.productName}</h2>
    <p class="identity"><span>{BRAND.shortName}</span> — {BRAND.expansion}</p>
    <p class="tag">{BRAND.tagline}</p>
    <dl>
      <dt>Version</dt><dd data-testid="about-version">{version}</dd>
      <dt>Author</dt><dd>{BRAND.author}</dd>
      <dt>Engine</dt><dd class="mono">{BRAND.engine}</dd>
    </dl>
    <p class="muted small">{BRAND.productName} by {BRAND.author} · {BRAND.shortName} — {BRAND.expansion}</p>
    <p class="muted small">All comparisons run locally on this Mac. No network access.</p>
    <button class="primary" onclick={onclose}>Close</button>
  </div>
</Dialog>

<style>
  .about { text-align: center; display: grid; gap: var(--rift-space-2); justify-items: center; min-width: 320px; }
  .mark { font: 800 28px/1 var(--rift-font); letter-spacing: 0.12em; color: var(--rift-accent-text); border: 2px solid var(--rift-accent-text); border-radius: 10px; padding: 10px 14px; }
  h2 { margin: var(--rift-space-2) 0 0; font-size: 20px; }
  .identity { margin: 0; font-weight: 600; }
  .identity span { letter-spacing: 0.08em; }
  .tag { margin: 0; color: var(--rift-fg-muted); }
  dl { display: grid; grid-template-columns: auto auto; gap: 2px var(--rift-space-3); margin: var(--rift-space-2) 0; }
  dt { color: var(--rift-fg-muted); text-align: right; }
  dd { margin: 0; text-align: left; }
  .small { font-size: 0.9em; margin: 0; }
</style>
