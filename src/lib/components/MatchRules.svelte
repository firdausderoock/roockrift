<script lang="ts">
  import type { MappingCheck, Preview, Profile } from '../types';

  let {
    before, after, profile, check, profiles, busy = false,
    onchange, onback, oncompare, onsaveprofile, onpickprofile,
  }: {
    before: Preview; after: Preview; profile: Profile; check: MappingCheck | null; profiles: Profile[]; busy?: boolean;
    onchange: (p: Profile) => void; onback: () => void; oncompare: () => void;
    onsaveprofile: (name: string) => void; onpickprofile: (name: string) => void;
  } = $props();

  // Column specs: header name when unique, otherwise #position.
  const spec = (cols: Preview['columns'], i: number) => {
    const c = cols[i]!;
    return c.duplicate || !c.name ? `#${c.index}` : c.name;
  };
  const beforeSpecs = $derived(before.columns.map((_, i) => spec(before.columns, i)));
  const afterSpecs = $derived(after.columns.map((_, i) => spec(after.columns, i)));
  const mapped = $derived(new Set(Object.values(profile.columnMap)));
  const unmappedAfter = $derived(afterSpecs.filter((s) => !mapped.has(s)));
  // Prefilled with a saved profile's name so edits can be saved back over it.
  // svelte-ignore state_referenced_locally
  let profileName = $state(profiles.some((p) => p.name === profile.name) ? profile.name : '');

  function update(fn: (p: Profile) => void) {
    const p = structuredClone($state.snapshot(profile)) as Profile;
    fn(p);
    onchange(p);
  }
  const setMap = (b: string, a: string) => update((p) => {
    if (a) p.columnMap[b] = a;
    else { delete p.columnMap[b]; p.key = p.key.filter((k) => k !== b); }
  });
  const toggleKey = (b: string) => update((p) => {
    p.key = p.key.includes(b) ? p.key.filter((k) => k !== b) : [...p.key, b];
    p.ignore = p.ignore.filter((x) => x !== b);
  });
  const moveKey = (i: number, d: -1 | 1) => update((p) => {
    const j = i + d;
    if (j < 0 || j >= p.key.length) return;
    [p.key[i], p.key[j]] = [p.key[j]!, p.key[i]!];
  });
  const toggleIgnore = (b: string) => update((p) => {
    p.ignore = p.ignore.includes(b) ? p.ignore.filter((x) => x !== b) : [...p.ignore, b];
    p.key = p.key.filter((k) => k !== b);
  });
  const setNumeric = (b: string, on: boolean) => update((p) => {
    if (on) p.comparison.numeric[b] = { decimalSeparator: '.', absoluteTolerance: '0' };
    else delete p.comparison.numeric[b];
  });
  const setRule = (b: string, field: 'decimalSeparator' | 'absoluteTolerance', v: string) => update((p) => {
    const r = p.comparison.numeric[b];
    if (r) r[field] = v;
  });
  const canCompare = $derived(!!check && check.errors.length === 0 && !busy);
</script>

<section class="rules" aria-labelledby="rules-title">
  <header class="bar">
    <button onclick={onback}>← Files</button>
    <h1 id="rules-title">Match rules</h1>
    <span class="muted">{before.name} → {after.name}</span>
    <span class="spacer"></span>
    {#if profiles.length}
      <label class="inline">Profile
        <select value={profiles.some((p) => p.name === profile.name) ? profile.name : ''}
          onchange={(e) => { const v = e.currentTarget.value; if (v) { profileName = v; onpickprofile(v); } }}>
          <option value="">Choose…</option>
          {#each profiles as p (p.name)}<option value={p.name}>{p.name}</option>{/each}
        </select>
      </label>
    {/if}
    <button class="primary" onclick={oncompare} disabled={!canCompare}>Compare</button>
  </header>

  <div class="body">
    <div class="keys" aria-label="Key columns">
      <h2>Key <span class="muted">(ordered)</span></h2>
      {#if profile.key.length === 0}<p class="muted">Mark one or more columns as key below.</p>{/if}
      <ol>
        {#each profile.key as k, i (k)}
          <li>
            <span class="mono">{k}</span>
            <button aria-label="Move {k} up" onclick={() => moveKey(i, -1)} disabled={i === 0}>↑</button>
            <button aria-label="Move {k} down" onclick={() => moveKey(i, 1)} disabled={i === profile.key.length - 1}>↓</button>
            <button aria-label="Remove {k} from key" onclick={() => toggleKey(k)}>✕</button>
          </li>
        {/each}
      </ol>
      <h2>Options</h2>
      <label class="check"><input type="checkbox" checked={profile.comparison.trim} onchange={(e) => update((p) => { p.comparison.trim = e.currentTarget.checked; })} /> Trim spaces</label>
      <label class="check"><input type="checkbox" checked={profile.comparison.caseSensitive} onchange={(e) => update((p) => { p.comparison.caseSensitive = e.currentTarget.checked; })} /> Case-sensitive</label>
      <label class="check"><input type="checkbox" checked={profile.comparison.formulaMode === 'expression'} onchange={(e) => update((p) => { p.comparison.formulaMode = e.currentTarget.checked ? 'expression' : 'value'; })} /> Compare formulas as expressions</label>

      <h2>Profile</h2>
      <div class="save">
        <input aria-label="Profile name" placeholder="Profile name" bind:value={profileName} />
        <button onclick={() => profileName.trim() && onsaveprofile(profileName.trim())} disabled={!profileName.trim() || !canCompare}>Save profile</button>
      </div>

      {#if check}
        <div role="status" aria-live="polite">
          {#each check.errors as e, i (i)}<p class="error small">✕ {e}</p>{/each}
          {#each check.warnings as w, i (i)}<p class="warn small">⚠ {w.message}</p>{/each}
          {#if check.errors.length === 0 && check.warnings.length === 0}<p class="ok small">✓ Mapping is valid. No key collisions in the sample.</p>{/if}
          {#if check.provisional && check.warnings.length}<p class="muted small">Collision checks above use sample rows; Compare checks every row.</p>{/if}
        </div>
      {/if}
    </div>

    <div class="map">
      <table>
        <caption class="visually-hidden">Column mapping from Before to After</caption>
        <thead><tr><th>Before column</th><th>After column</th><th>Key</th><th>Ignore</th><th>Numeric</th><th>Tolerance</th></tr></thead>
        <tbody>
          {#each beforeSpecs as b (b)}
            {const target = $derived(profile.columnMap[b] ?? '')}
            {const rule = $derived(profile.comparison.numeric[b])}
            <tr class={{ ignored: profile.ignore.includes(b) }}>
              <th scope="row" class="mono">{b}</th>
              <td>
                <select aria-label="After column for {b}" value={target} onchange={(e) => setMap(b, e.currentTarget.value)}>
                  <option value="">— not mapped —</option>
                  {#each afterSpecs as a (a)}<option value={a} disabled={mapped.has(a) && a !== target}>{a}</option>{/each}
                </select>
              </td>
              <td><input type="checkbox" aria-label="Use {b} as key" checked={profile.key.includes(b)} disabled={!target} onchange={() => toggleKey(b)} /></td>
              <td><input type="checkbox" aria-label="Ignore {b}" checked={profile.ignore.includes(b)} onchange={() => toggleIgnore(b)} /></td>
              <td><input type="checkbox" aria-label="Compare {b} as number" checked={!!rule} disabled={!target} onchange={(e) => setNumeric(b, e.currentTarget.checked)} /></td>
              <td>
                {#if rule}
                  <input class="tol" aria-label="Tolerance for {b}" value={rule.absoluteTolerance} onchange={(e) => setRule(b, 'absoluteTolerance', e.currentTarget.value)} />
                  <select aria-label="Decimal separator for {b}" value={rule.decimalSeparator} onchange={(e) => setRule(b, 'decimalSeparator', e.currentTarget.value)}>
                    <option value=".">.</option><option value=",">,</option>
                  </select>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if unmappedAfter.length}
        <p class="muted small">After-only columns (reported as schema additions unless ignored): {unmappedAfter.join(', ')}</p>
      {/if}
    </div>
  </div>
</section>

<style>
  .rules { display: flex; flex-direction: column; height: 100%; }
  .bar { display: flex; gap: var(--rift-space-3); align-items: center; padding: var(--rift-space-2) var(--rift-space-4); border-bottom: 1px solid var(--rift-border); background: var(--rift-surface); }
  h1 { font-size: 15px; margin: 0; }
  .spacer { flex: 1; }
  .inline { display: flex; gap: var(--rift-space-1); align-items: center; }
  .body { display: grid; grid-template-columns: 300px 1fr; gap: var(--rift-space-4); padding: var(--rift-space-4); overflow: auto; flex: 1; }
  h2 { font-size: 12px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--rift-fg-muted); margin: var(--rift-space-3) 0 var(--rift-space-1); }
  ol { padding-left: 20px; margin: 0; }
  li { display: flex; gap: var(--rift-space-1); align-items: center; margin: 2px 0; }
  li .mono { flex: 1; }
  li button { padding: 0 6px; }
  .check { display: flex; gap: var(--rift-space-2); align-items: center; margin: 2px 0; }
  .save { display: flex; gap: var(--rift-space-1); }
  .save input { flex: 1; min-width: 0; }
  .small { font-size: 12px; margin: 2px 0; }
  .warn { color: var(--rift-modified); }
  .ok { color: var(--rift-added); }
  table { border-collapse: collapse; width: 100%; background: var(--rift-surface); }
  th, td { text-align: left; padding: 4px 8px; border-bottom: 1px solid var(--rift-border); }
  thead th { font-size: 12px; color: var(--rift-fg-muted); font-weight: 600; }
  tr.ignored th, tr.ignored select { opacity: 0.55; }
  .tol { width: 70px; }
</style>
