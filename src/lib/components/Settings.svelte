<script lang="ts">
  import { COMMANDS, displayShortcut, eventToShortcut, findConflicts, normalizeShortcut } from '../commands';
  import { DEFAULT_SETTINGS, FONTS } from '../settings';
  import type { Profile, Settings } from '../types';
  import Dialog from './Dialog.svelte';

  let {
    settings, profiles, onchange, onprofiles, onimport, onexport, onclose,
  }: {
    settings: Settings; profiles: Profile[];
    onchange: (s: Settings) => void; onprofiles: (p: Profile[]) => void;
    onimport: () => void; onexport: (p: Profile) => void; onclose: () => void;
  } = $props();

  type Tab = 'appearance' | 'shortcuts' | 'profiles';
  const TABS: Array<[Tab, string]> = [['appearance', 'Appearance'], ['shortcuts', 'Shortcuts'], ['profiles', 'Profiles']];
  const STATUS_KEYS = ['added', 'removed', 'modified', 'unresolved'] as const;
  let tab = $state<'appearance' | 'shortcuts' | 'profiles'>('appearance');
  // svelte-ignore state_referenced_locally
  let draftShortcuts = $state<Record<string, string>>({ ...settings.shortcuts });
  let recording = $state<string | null>(null);
  const conflicts = $derived(findConflicts(draftShortcuts));

  function edit(fn: (s: Settings) => void) {
    const s = structuredClone($state.snapshot(settings)) as Settings;
    fn(s);
    onchange(s);
  }
  const resetAppearance = () => edit((s) => { s.appearance = structuredClone(DEFAULT_SETTINGS.appearance); });
  const resetShortcuts = () => { draftShortcuts = { ...DEFAULT_SETTINGS.shortcuts }; edit((s) => { s.shortcuts = { ...DEFAULT_SETTINGS.shortcuts }; }); };

  // ARIA tabs: arrows, Home and End move between tabs; only the active tab is in the Tab order.
  function tabKey(e: KeyboardEvent) {
    const i = TABS.findIndex(([id]) => id === tab);
    const n = TABS.length;
    const next = ({ ArrowRight: (i + 1) % n, ArrowLeft: (i + n - 1) % n, Home: 0, End: n - 1 } as Record<string, number>)[e.key];
    if (next === undefined) return;
    e.preventDefault();
    tab = TABS[next]![0];
    document.getElementById(`settings-tab-${tab}`)?.focus();
  }

  function record(e: KeyboardEvent, id: string) {
    if (e.key === 'Tab') return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') { recording = null; return; }
    if (['Meta', 'Shift', 'Alt', 'Control'].includes(e.key)) return;
    const sc = eventToShortcut(e);
    draftShortcuts = { ...draftShortcuts, [id]: normalizeShortcut(sc) ?? sc };
    recording = null;
    if (findConflicts(draftShortcuts).length === 0) edit((s) => { s.shortcuts = { ...draftShortcuts }; });
  }
</script>

<Dialog label="Settings" {onclose} wide>
  <div class="settings">
    <header>
      <h2>Settings</h2>
      <div role="tablist" aria-label="Settings sections" tabindex="-1" onkeydown={tabKey}>
        {#each TABS as [id, label] (id)}
          <button role="tab" id="settings-tab-{id}" aria-controls="settings-panel-{id}" aria-selected={tab === id} tabindex={tab === id ? 0 : -1}
            class={{ active: tab === id }} onclick={() => (tab = id)}>{label}</button>
        {/each}
      </div>
    </header>

    {#if tab === 'appearance'}
      {const a = $derived(settings.appearance)}
      <div class="form" role="tabpanel" id="settings-panel-appearance" aria-labelledby="settings-tab-appearance">
        <label>Theme
          <select value={a.theme} onchange={(e) => edit((s) => { s.appearance.theme = e.currentTarget.value as Settings['appearance']['theme']; })}>
            <option value="system">Match system</option><option value="light">Light</option><option value="dark">Dark</option>
          </select>
        </label>
        <label class="check"><input type="checkbox" checked={a.highContrast} onchange={(e) => edit((s) => { s.appearance.highContrast = e.currentTarget.checked; })} /> High contrast</label>
        <label>Accent <input type="color" value={a.accent.toLowerCase()} onchange={(e) => edit((s) => { s.appearance.accent = e.currentTarget.value.toUpperCase(); })} /></label>
        <fieldset>
          <legend>Status colors</legend>
          {#each STATUS_KEYS as k (k)}
            <label>{k} <input type="color" value={a.statusColors[k].toLowerCase()} onchange={(e) => edit((s) => { s.appearance.statusColors[k] = e.currentTarget.value.toUpperCase(); })} /></label>
          {/each}
        </fieldset>
        <label>Font
          <select value={a.font} onchange={(e) => edit((s) => { s.appearance.font = e.currentTarget.value; })}>
            {#each Object.keys(FONTS) as f (f)}<option value={f}>{f}</option>{/each}
          </select>
        </label>
        <label>Font size <input type="number" min="11" max="20" value={a.fontSizePx} onchange={(e) => edit((s) => { s.appearance.fontSizePx = Math.min(20, Math.max(11, Number(e.currentTarget.value) || 13)); })} /> px</label>
        <label>Row density
          <select value={a.density} onchange={(e) => edit((s) => { s.appearance.density = e.currentTarget.value as 'compact' | 'comfortable'; })}>
            <option value="compact">Compact</option><option value="comfortable">Comfortable</option>
          </select>
        </label>
        <label>Inspector
          <select value={a.inspector} onchange={(e) => edit((s) => { s.appearance.inspector = e.currentTarget.value as 'right' | 'bottom'; })}>
            <option value="right">Right</option><option value="bottom">Bottom</option>
          </select>
        </label>
        <label>Grid / inspector split <input type="range" min="20" max="80" value={a.splitPercent} onchange={(e) => edit((s) => { s.appearance.splitPercent = Number(e.currentTarget.value); })} /> {a.splitPercent}%</label>
        <div><button onclick={resetAppearance}>Reset appearance</button></div>
      </div>
    {:else if tab === 'shortcuts'}
      <div class="form" role="tabpanel" id="settings-panel-shortcuts" aria-labelledby="settings-tab-shortcuts">
        <p class="muted small">Focus a shortcut and press the new key combination. Mod is ⌘ on macOS. Escape cancels.</p>
        <table>
          <tbody>
            {#each COMMANDS as c (c.id)}
              <tr>
                <th scope="row">{c.label}</th>
                <td>
                  <button class="sc" aria-label="Shortcut for {c.label}: {draftShortcuts[c.id] ?? 'none'}. Press Enter to change."
                    onclick={() => (recording = c.id)} onkeydown={(e) => recording === c.id ? record(e, c.id) : e.key === 'Enter' && (e.preventDefault(), (recording = c.id))}>
                    {recording === c.id ? 'Press keys…' : displayShortcut(draftShortcuts[c.id] ?? '')}
                  </button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#each conflicts as m, i (i)}<p class="error small" role="alert">✕ {m}. Not saved until resolved.</p>{/each}
        <div><button onclick={resetShortcuts}>Reset shortcuts</button></div>
      </div>
    {:else}
      <div class="form" role="tabpanel" id="settings-panel-profiles" aria-labelledby="settings-tab-profiles">
        {#if profiles.length === 0}<p class="muted">No saved profiles. Save one from the Match rules screen.</p>{/if}
        <ul class="profiles">
          {#each profiles as p (p.name)}
            <li>
              <strong>{p.name}</strong> <span class="muted small">key: {p.key.join(', ')}</span>
              <span class="spacer"></span>
              <button onclick={() => onexport(p)}>Export…</button>
              <button onclick={() => onprofiles(profiles.filter((x) => x.name !== p.name))} aria-label="Delete profile {p.name}">Delete</button>
            </li>
          {/each}
        </ul>
        <div><button onclick={onimport}>Import profile…</button></div>
      </div>
    {/if}
    <footer><button class="primary" onclick={onclose}>Done</button></footer>
  </div>
</Dialog>

<style>
  .settings { display: grid; gap: var(--rift-space-3); }
  header { display: flex; justify-content: space-between; align-items: center; gap: var(--rift-space-3); }
  h2 { margin: 0; font-size: 17px; }
  [role='tablist'] { display: flex; gap: 2px; }
  [role='tab'].active { background: var(--rift-accent); color: var(--rift-on-accent); border-color: var(--rift-accent); }
  .form { display: grid; gap: var(--rift-space-2); justify-items: start; min-height: 320px; align-content: start; }
  .form label { display: flex; gap: var(--rift-space-2); align-items: center; }
  fieldset { display: flex; gap: var(--rift-space-3); border: 1px solid var(--rift-border); border-radius: var(--rift-radius); flex-wrap: wrap; }
  fieldset label { text-transform: capitalize; }
  table th { text-align: left; font-weight: normal; padding-right: var(--rift-space-4); }
  .sc { min-width: 120px; font-family: var(--rift-mono); }
  .small { font-size: 12px; margin: 0; }
  .profiles { list-style: none; padding: 0; margin: 0; width: 100%; }
  .profiles li { display: flex; gap: var(--rift-space-2); align-items: center; padding: 4px 0; border-bottom: 1px solid var(--rift-border); }
  .spacer { flex: 1; }
  footer { display: flex; justify-content: flex-end; }
</style>
