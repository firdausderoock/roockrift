<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { BRAND } from './lib/brand';
  import { toError, type Bridge } from './lib/bridge';
  import { COMMANDS, displayShortcut, eventToShortcut, normalizeShortcut } from './lib/commands';
  import { DEFAULT_SETTINGS, applyAppearance, cloneDefaults } from './lib/settings';
  import { DEFAULT_STATUSES, Session } from './lib/session.svelte';
  import type { DuplicateMode, Filter, JobEvent, JobInfo, MappingCheck, PairInfo, Preferences, Profile, RiftError, Settings, SheetSpec, Side, SourceHandle, SourceSpec, Status } from './lib/types';
  import { BOQ_PRESET_NAME, changeCount, chooseProfile, needsRerun, pairLabel, rerunSpecs, sumSummaries } from './lib/workbook';
  import About from './lib/components/About.svelte';
  import CellDetail from './lib/components/CellDetail.svelte';
  import DetectedPanel from './lib/components/DetectedPanel.svelte';
  import DiffGrid from './lib/components/DiffGrid.svelte';
  import Dialog from './lib/components/Dialog.svelte';
  import MatchRules from './lib/components/MatchRules.svelte';
  import SettingsView from './lib/components/Settings.svelte';
  import SheetMeta from './lib/components/SheetMeta.svelte';
  import SheetTabs from './lib/components/SheetTabs.svelte';
  import SourcePicker, { type SideState } from './lib/components/SourcePicker.svelte';

  let { bridge, initialPrefs = null }: { bridge: Bridge; initialPrefs?: Preferences | null } = $props();

  type Screen = 'open' | 'map' | 'review';
  type JobState =
    | { state: 'idle' }
    | { state: 'running'; id: string | null; phase: string; rows: number; canceling: boolean }
    | { state: 'done'; id: string; info: JobInfo }
    | { state: 'failed'; error: RiftError }
    | { state: 'canceled' };

  // svelte-ignore state_referenced_locally
  let settings = $state<Settings>(initialPrefs?.settings ?? cloneDefaults());
  // svelte-ignore state_referenced_locally
  let profiles = $state<Profile[]>(initialPrefs?.profiles ?? []);
  // svelte-ignore state_referenced_locally
  let prefWarnings = $state<string[]>(initialPrefs?.warnings ?? []);
  let version = $state('');
  let screen = $state<Screen>('open');
  let sides = $state<{ before: SideState | null; after: SideState | null }>({ before: null, after: null });
  let profile = $state<Profile>(blankProfile());
  let check = $state<MappingCheck | null>(null);
  let job = $state<JobState>({ state: 'idle' });
  let showAbout = $state(false);
  let showSettings = $state(false);
  let showPalette = $state(false);
  let paletteQuery = $state('');
  let inspectorOpen = $state(true);
  let toast = $state<string | null>(null);
  let searchText = $state('');
  let showUnchanged = $state(false);
  let exportScope = $state<'full' | 'visible'>('full');
  let searchInput = $state<HTMLInputElement | null>(null);
  let grid = $state<{ scrollTo(i: number): void } | null>(null);
  let screenHeading = $state<HTMLElement | null>(null);
  /** Workbook review: visible sheet pair, profile shown per pair, pair being adjusted or re-run. */
  let activePair = $state(0);
  let profileNames = $state<string[]>([]);
  let adjusting = $state<number | null>(null);
  let rerunning = $state<number | null>(null);
  // svelte-ignore state_referenced_locally
  const session = new Session(bridge);
  let compareGen = 0;
  const previewGen = { before: 0, after: 0 };
  let checkGen = 0;

  function blankProfile(): Profile {
    return { version: 1, name: 'Untitled', key: [], columnMap: {}, ignore: [], comparison: { trim: false, caseSensitive: true, numeric: {}, formulaMode: 'expression' } };
  }

  $effect(() => applyAppearance(settings));

  onMount(() => {
    void bridge.appVersion().then((v) => (version = v), () => (version = 'unknown'));
    const offs: Array<Promise<() => void>> = [bridge.onMenu((id) => run(id)), bridge.onDrop((paths) => void onDrop(paths))];
    return () => offs.forEach((p) => void p.then((f) => f()).catch(() => {}));
  });

  function notify(msg: string) {
    toast = msg;
    setTimeout(() => { if (toast === msg) toast = null; }, 3500);
  }

  async function go(next: Screen) {
    screen = next;
    await tick();
    screenHeading?.focus();
  }

  // ---------- Sources ----------
  async function setSide(side: Side, handle: SourceHandle, spec?: Partial<SourceSpec>) {
    const s: SourceSpec = { id: handle.id, sheet: handle.sheets[0] ?? null, headerRow: 1, delimiter: null, ...spec };
    sides[side] = { handle, spec: s, preview: null, error: null };
    detectedFor = '';
    await refreshPreview(side);
  }

  async function refreshPreview(side: Side) {
    const st = sides[side];
    if (!st) return;
    const gen = ++previewGen[side];
    try {
      const p = await bridge.preview($state.snapshot(st.spec) as SourceSpec);
      if (gen !== previewGen[side] || sides[side]?.handle.id !== st.handle.id) return; // stale
      sides[side] = { ...sides[side]!, preview: p, error: null };
    } catch (e) {
      if (gen !== previewGen[side]) return;
      const err = toError(e);
      sides[side] = { ...sides[side]!, preview: null, error: describe(err) };
    }
  }

  function describe(e: RiftError): string {
    const loc = e.row ? ` Row ${e.row}${e.column ? `, column ${e.column}` : ''}.` : '';
    const hint = e.kind === 'limit' ? ' Try a smaller file or a single sheet.' : e.kind === 'parse' ? ' Check the delimiter and header row, or re-save as UTF-8.' : '';
    return `${e.message}${loc}${hint}`;
  }

  async function choose(side: Side) {
    try {
      const h = await bridge.chooseSource(side);
      if (!h) return;
      await setSide(side, h);
      if (sides.before && sides.after) await detect();
    } catch (e) {
      notify(describe(toError(e)));
    }
  }

  async function onDrop(paths: string[]) {
    if (screen !== 'open' || paths.length === 0) return;
    const targets: Side[] = paths.length >= 2 ? ['before', 'after'] : [sides.before ? (sides.after ? 'after' : 'after') : 'before'];
    for (let i = 0; i < Math.min(2, paths.length); i++) {
      try {
        await setSide(targets[i]!, await bridge.registerPath(paths[i]!));
      } catch (e) {
        notify(describe(toError(e)));
      }
    }
    if (sides.before && sides.after) await detect();
  }

  function swap() {
    sides = { before: sides.after, after: sides.before };
    check = null;
  }

  async function setOptions(side: Side, patch: Partial<SourceSpec>) {
    const st = sides[side];
    if (!st) return;
    sides[side] = { ...st, spec: { ...st.spec, ...patch } };
    await refreshPreview(side);
  }

  async function tryExample() {
    try {
      const ex = await bridge.exampleSources();
      await Promise.all([setSide('before', ex.before), setSide('after', ex.after)]);
      profile = ex.profile;
      await validate();
      await compare();
    } catch (e) {
      notify(describe(toError(e)));
    }
  }

  // ---------- Mapping ----------
  async function toMapping() {
    if (!sides.before?.preview || !sides.after?.preview) return;
    if (profile.key.length === 0 && Object.keys(profile.columnMap).length === 0) {
      const c = await bridge.validateMapping(specOf('before'), specOf('after'), blankProfile());
      const map = c.suggestedMap;
      // suggestedMap comes from a Rust BTreeMap (sorted keys), so take header order from the Before preview.
      const first = sides.before.preview.columns.find((col) => Object.hasOwn(map, col.name))?.name;
      profile = { ...blankProfile(), columnMap: map, key: first ? [first] : [] };
    }
    await validate();
    await go('map');
  }

  const specOf = (side: Side) => $state.snapshot(sides[side]!.spec) as SourceSpec;

  async function validate() {
    if (!sides.before || !sides.after) return;
    const gen = ++checkGen;
    try {
      const c = await bridge.validateMapping(specOf('before'), specOf('after'), $state.snapshot(profile) as Profile);
      if (gen === checkGen) check = c;
    } catch (e) {
      if (gen === checkGen) check = { errors: [describe(toError(e))], warnings: [], provisional: false, suggestedMap: {} };
    }
  }

  function changeProfile(p: Profile) {
    profile = p;
    void validate();
  }

  function pickProfile(name: string) {
    const p = profiles.find((x) => x.name === name);
    if (p) changeProfile(structuredClone($state.snapshot(p)) as Profile);
  }

  async function saveProfile(name: string) {
    const p = { ...(structuredClone($state.snapshot(profile)) as Profile), name };
    profile = p;
    profiles = [...profiles.filter((x) => x.name !== name), p];
    await persist();
    notify(`Saved profile “${name}”`);
  }

  // ---------- Jobs ----------
  async function compare() {
    if (!sides.before || !sides.after) return;
    const [b, a, p] = [specOf('before'), specOf('after'), $state.snapshot(profile) as Profile];
    await runJob((onEvent) => bridge.startCompare(b, a, p, onEvent));
  }

  /** Two workbooks: detect every sheet's table and compare all pairs with no setup. CSV keeps the mapping step. */
  let detectedFor = '';
  async function detect() {
    if (!sides.before?.handle.sheets.length || !sides.after?.handle.sheets.length) return;
    const [b, a] = [sides.before.handle.id, sides.after.handle.id];
    // Two overlapping picks both see a full pair; run once per pair of files.
    if (detectedFor === `${b}|${a}`) return;
    detectedFor = `${b}|${a}`;
    adjusting = null;
    await runJob((onEvent) => bridge.startWorkbook(b, a, onEvent));
  }

  async function runJob(start: (onEvent: (e: JobEvent) => void) => Promise<string>) {
    await closeCurrent();
    const gen = ++compareGen;
    job = { state: 'running', id: null, phase: 'starting', rows: 0, canceling: false };
    try {
      const id = await start((ev) => {
        if (gen !== compareGen) return; // late event from an old job
        if (job.state === 'running' && job.id === null) job.id = ev.jobId;
        if (job.state === 'running' && job.id !== ev.jobId) return;
        if (ev.kind === 'progress' && job.state === 'running') {
          job.phase = ev.phase;
          job.rows = ev.rows;
        } else if (ev.kind === 'done') {
          job = { state: 'done', id: ev.jobId, info: ev.info };
          showUnchanged = false;
          searchText = '';
          activePair = 0;
          profileNames = [];
          void session.reset(ev.jobId, { statuses: [...DEFAULT_STATUSES], search: '' }, 0);
          void go('review');
          if (ev.info.workbook) void applyProfiles(ev.jobId, ev.info.workbook.pairs);
        } else if (ev.kind === 'failed') {
          job = { state: 'failed', error: ev.error };
        } else if (ev.kind === 'canceled') {
          job = { state: 'canceled' };
        }
      });
      if (gen !== compareGen) {
        // Canceled or replaced before the ID arrived: stop and release the orphaned job.
        await bridge.cancelJob(id).catch(() => {});
        await bridge.closeJob(id).catch(() => {});
      } else if (job.state === 'running' && job.id === null) job.id = id;
    } catch (e) {
      if (gen === compareGen) job = { state: 'failed', error: toError(e) };
    }
  }

  async function cancel() {
    if (job.state !== 'running') return;
    job.canceling = true; // visible acknowledgement before the worker stops
    const id = job.id;
    compareGen++;
    job = { state: 'canceled' };
    if (id) {
      await bridge.cancelJob(id).catch(() => {});
      await bridge.closeJob(id).catch(() => {});
    }
  }

  async function closeCurrent() {
    const id = job.state === 'done' ? job.id : job.state === 'running' ? job.id : null;
    if (job.state === 'running' && id) await bridge.cancelJob(id).catch(() => {});
    if (id) await bridge.closeJob(id).catch(() => {});
    await session.reset(null);
  }

  // ---------- Review ----------
  const info = $derived(job.state === 'done' ? job.info : null);
  const wb = $derived(info?.workbook ?? null);
  /** What the grid, chips and status bar show: the active sheet pair, or the whole table job. */
  const view = $derived<JobInfo | null>(wb?.pairs[activePair] ?? info);
  const activeInfo = $derived(wb?.pairs[activePair] ?? null);
  const adjustInfo = $derived(adjusting === null ? null : wb?.pairs[adjusting] ?? null);
  const statuses = $derived<Status[]>(session.filter.statuses);
  const filterNow = () => structuredClone($state.snapshot(session.filter)) as Filter;
  function applyFilter(next: Partial<Filter>) {
    if (job.state !== 'done') return;
    void session.reset(job.id, { ...filterNow(), ...next }, activePair);
  }

  // ---------- Workbook pairs ----------
  const pairName = (p: PairInfo) => pairLabel(p.sources[0]?.sheet ?? null, p.sources[1]?.sheet ?? null);

  async function selectPair(i: number, focusTab = false) {
    if (job.state !== 'done' || !wb || i < 0 || i >= wb.pairs.length) return;
    activePair = i;
    await session.reset(job.id, filterNow(), i);
    if (focusTab) {
      await tick();
      document.getElementById(`sheet-tab-${i}`)?.focus();
    }
  }

  /** Re-run one pair in place and fold its new counts into the workbook total. */
  async function rerun(i: number, p: Profile, specs?: [SheetSpec, SheetSpec]): Promise<boolean> {
    if (job.state !== 'done' || !job.info.workbook) return false;
    const id = job.id;
    const pair = job.info.workbook.pairs[i]!;
    const [b, a] = specs ?? rerunSpecs(pair, p);
    rerunning = i;
    try {
      const next = await bridge.rerunPair(id, i, b, a, structuredClone($state.snapshot(p)) as Profile);
      if (job.state !== 'done' || job.id !== id || !job.info.workbook) return false;
      const pairs = job.info.workbook.pairs.map((x, j) => (j === i ? next : x));
      job.info = { ...job.info, summary: sumSummaries(pairs.map((x) => x.summary)), workbook: { ...job.info.workbook, pairs } };
      if (i === activePair) await session.reset(id, filterNow(), i);
      return true;
    } catch (e) {
      notify(`Could not re-run ${pairName(pair)}: ${describe(toError(e))}`);
      return false;
    } finally {
      rerunning = null;
    }
  }

  /** Pick a saved profile or the BoQ preset per pair when its headers fit, re-running only when it changes settings. */
  async function applyProfiles(id: string, pairs: PairInfo[]) {
    const saved = $state.snapshot(profiles) as Profile[];
    profileNames = pairs.map((p) => p.profile.name);
    for (const [i, p] of pairs.entries()) {
      const chosen = chooseProfile(p, saved);
      if (!chosen || job.state !== 'done' || job.id !== id) continue;
      if (!needsRerun(p, chosen) || (await rerun(i, chosen))) profileNames[i] = chosen.name;
    }
  }

  function setMode(i: number, mode: DuplicateMode) {
    const p = wb?.pairs[i];
    if (!p) return;
    void rerun(i, { ...p.profile, comparison: { ...p.profile.comparison, duplicateMode: mode } });
  }

  /** Adjust opens the existing sheet/header then key/mapping screens, primed with this pair's detected settings. */
  async function adjust(i: number) {
    const p = wb?.pairs[i];
    if (!p || !sides.before || !sides.after) return;
    adjusting = i;
    const [b, a] = rerunSpecs(p, p.profile);
    await Promise.all([setOptions('before', b), setOptions('after', a)]);
    profile = structuredClone($state.snapshot(p.profile)) as Profile;
    check = null;
    await go('open');
  }

  async function applyAdjust() {
    const i = adjusting;
    if (i === null) return;
    const b = specOf('before');
    const a = specOf('after');
    if (await rerun(i, profile, [{ sheet: b.sheet, headerRow: b.headerRow }, { sheet: a.sheet, headerRow: a.headerRow }])) {
      adjusting = null;
      profileNames[i] = profile.name;
      await selectPair(i);
      await go('review');
    }
  }

  async function endAdjust() {
    adjusting = null;
    await go('review');
  }

  async function savePairProfile(i: number, name: string) {
    const p = wb?.pairs[i];
    if (!p) return;
    if (name === BOQ_PRESET_NAME) { notify(`“${BOQ_PRESET_NAME}” is built in and read-only. Choose another name.`); return; }
    const saved = { ...(structuredClone($state.snapshot(p.profile)) as Profile), name };
    profiles = [...profiles.filter((x) => x.name !== name), saved];
    profileNames[i] = name;
    await persist();
    notify(`Saved profile “${name}”`);
  }
  function toggleStatus(s: Status) {
    const cur = session.filter.statuses;
    applyFilter({ statuses: cur.includes(s) ? cur.filter((x) => x !== s) : [...cur, s] });
  }
  function toggleUnchanged() {
    showUnchanged = !showUnchanged;
    const cur = session.filter.statuses.filter((x) => x !== 'unchanged');
    applyFilter({ statuses: showUnchanged ? [...cur, 'unchanged'] : cur });
  }
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  function onSearch(v: string) {
    searchText = v;
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => applyFilter({ search: v }), 150);
  }

  /** Next/previous change; in a workbook it continues into the next sheet pair with changes. */
  async function step(dir: 1 | -1) {
    if (await stepIn(dir)) return;
    const pairs = wb?.pairs ?? [];
    for (let j = activePair + dir; j >= 0 && j < pairs.length; j += dir) {
      if (changeCount(pairs[j]!.summary) === 0) continue;
      await selectPair(j);
      if (await stepIn(dir)) return;
    }
    notify(dir === 1 ? 'No more changes below' : 'No more changes above');
  }

  async function stepIn(dir: 1 | -1): Promise<boolean> {
    if (session.total === 0) return false;
    let i = (session.selected?.index ?? (dir === 1 ? -1 : session.total)) + dir;
    for (; i >= 0 && i < session.total; i += dir) {
      await session.load(i);
      const r = session.row(i);
      if (r && r.status !== 'unchanged') {
        const field = r.changes[0]?.field ?? null;
        session.selected = { index: i, field };
        grid?.scrollTo(i);
        return true;
      }
    }
    return false;
  }

  async function exportReport(format: 'json' | 'markdown') {
    if (job.state !== 'done') return;
    const filter = exportScope === 'visible' ? (structuredClone($state.snapshot(session.filter)) as Filter) : null;
    try {
      const saved = await bridge.exportReport(job.id, format, filter);
      if (saved) notify(`Saved ${saved}`);
    } catch (e) {
      notify(`Export failed: ${describe(toError(e))}`);
    }
  }

  function chips(i: JobInfo): Array<[Status, string, number]> {
    return [['added', '+', i.summary.added], ['removed', '−', i.summary.removed], ['modified', '~', i.summary.modified], ['unresolved', '?', i.summary.unresolvedGroups]];
  }

  const identical = $derived(!!view && view.summary.added + view.summary.removed + view.summary.modified + view.summary.unresolvedGroups + view.summary.schemaChanges === 0);
  const headerOnly = $derived(!!view && identical && view.summary.unchanged === 0);

  // ---------- Settings ----------
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  function changeSettings(s: Settings) {
    settings = s;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => { saveTimer = undefined; void persist(); }, 300);
  }
  /** Write a pending debounced change now, so closing Settings and quitting cannot lose it. */
  function flushSettings() {
    if (saveTimer === undefined) return;
    clearTimeout(saveTimer);
    saveTimer = undefined;
    void persist();
  }
  async function persist() {
    try {
      await bridge.savePreferences($state.snapshot(settings) as Settings, $state.snapshot(profiles) as Profile[]);
    } catch (e) {
      notify(`Could not save settings: ${describe(toError(e))}`);
    }
  }
  async function importProfile() {
    try {
      const p = await bridge.importProfile();
      if (!p) return;
      profiles = [...profiles.filter((x) => x.name !== p.name), p];
      await persist();
      notify(`Imported profile “${p.name}”`);
    } catch (e) {
      notify(describe(toError(e)));
    }
  }
  async function exportProfile(p: Profile) {
    try {
      const saved = await bridge.exportProfile($state.snapshot(p) as Profile);
      if (saved) notify(`Saved ${saved}`);
    } catch (e) {
      notify(describe(toError(e)));
    }
  }

  // ---------- Commands ----------
  function run(id: string) {
    switch (id) {
      case 'about': showAbout = true; break;
      case 'settings': showSettings = true; break;
      case 'palette': paletteQuery = ''; showPalette = true; break;
      case 'search': if (screen === 'review') searchInput?.focus(); break;
      case 'export': if (screen === 'review') void exportReport('json'); break;
      case 'exportMarkdown': if (screen === 'review') void exportReport('markdown'); break;
      case 'nextChange': if (screen === 'review') void step(1); break;
      case 'previousChange': if (screen === 'review') void step(-1); break;
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (showAbout || showSettings || showPalette) return; // dialogs own the keyboard
    if (e.key === 'Escape' && job.state === 'running') { void cancel(); return; }
    // Sheet tabs: Ctrl+Tab / Ctrl+Shift+Tab, or ⌘⌥→ / ⌘⌥←. Fixed keys, like browser tabs.
    if (screen === 'review' && wb && wb.pairs.length > 1) {
      const d = e.ctrlKey && !e.metaKey && e.key === 'Tab' ? (e.shiftKey ? -1 : 1)
        : e.metaKey && e.altKey && e.key === 'ArrowRight' ? 1 : e.metaKey && e.altKey && e.key === 'ArrowLeft' ? -1 : 0;
      if (d) {
        e.preventDefault();
        const n = wb.pairs.length;
        void selectPair((activePair + d + n) % n, true);
        return;
      }
    }
    const sc = normalizeShortcut(eventToShortcut(e));
    if (!sc) return;
    const hit = Object.entries(settings.shortcuts).find(([, v]) => normalizeShortcut(v) === sc);
    if (hit) {
      e.preventDefault();
      run(hit[0]);
    }
  }

  const paletteItems = $derived(COMMANDS.filter((c) => c.label.toLowerCase().includes(paletteQuery.toLowerCase())));

  // Inspector split dragging.
  function startSplit(e: PointerEvent) {
    const host = (e.currentTarget as HTMLElement).parentElement!;
    const rect = host.getBoundingClientRect();
    const t = e.currentTarget as HTMLElement;
    t.setPointerCapture(e.pointerId);
    const bottom = settings.appearance.inspector === 'bottom';
    const move = (ev: PointerEvent) => {
      const pct = bottom ? ((ev.clientY - rect.top) / rect.height) * 100 : ((ev.clientX - rect.left) / rect.width) * 100;
      settings.appearance.splitPercent = Math.round(Math.min(80, Math.max(20, pct)));
    };
    const up = () => { t.removeEventListener('pointermove', move); t.removeEventListener('pointerup', up); changeSettings($state.snapshot(settings) as Settings); };
    t.addEventListener('pointermove', move);
    t.addEventListener('pointerup', up);
  }
  function splitKey(e: KeyboardEvent) {
    const d = e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -5 : e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 5 : 0;
    if (!d) return;
    e.preventDefault();
    changeSettings({ ...settings, appearance: { ...settings.appearance, splitPercent: Math.min(80, Math.max(20, settings.appearance.splitPercent + d)) } });
  }
  const selectedRow = $derived.by(() => {
    void session.version;
    return session.selected ? session.row(session.selected.index) : undefined;
  });
</script>

<svelte:window {onkeydown} />

<div class="app">
  {#if adjustInfo && screen !== 'review'}
    <p class="banner adjust" role="status">
      Adjusting {pairName(adjustInfo)}. Change the sheet or header row, then the key and mapping; the other sheets keep their results.
      <button onclick={endAdjust}>Back to results</button>
    </p>
  {/if}
  {#if screen === 'open'}
    <div class="topbar">
      <span class="brand" aria-hidden="true">{BRAND.shortName}</span>
      <span class="spacer"></span>
      <button onclick={() => (showSettings = true)} aria-label="Settings">Settings</button>
      <button onclick={() => (showAbout = true)} aria-label="About {BRAND.productName}">About</button>
    </div>
    <div bind:this={screenHeading} tabindex="-1" class="focus-anchor" aria-hidden="true"></div>
    <SourcePicker before={sides.before} after={sides.after} busy={job.state === 'running'}
      onchoose={choose} onexample={tryExample} onswap={swap} onoptions={setOptions} oncontinue={toMapping} />
  {:else if screen === 'map' && sides.before?.preview && sides.after?.preview}
    <div bind:this={screenHeading} tabindex="-1" class="focus-anchor" aria-hidden="true"></div>
    <MatchRules before={sides.before.preview} after={sides.after.preview} {profile} {check} {profiles} busy={job.state === 'running' || rerunning !== null}
      onchange={changeProfile} onback={() => go('open')} oncompare={adjusting !== null ? applyAdjust : compare} onsaveprofile={saveProfile} onpickprofile={pickProfile} />
  {:else if screen === 'review' && info && view && job.state === 'done'}
    <section class="review" aria-label="Review">
      <div class="toolbar">
        <button onclick={() => go(wb ? 'open' : 'map')} aria-label={wb ? 'Back to files' : 'Back to match rules'}>←</button>
        <h1 bind:this={screenHeading} tabindex="-1" class="files" title="{info.sources[0]?.name} → {info.sources[1]?.name}">
          {info.sources[0]?.name}{info.sources[0]?.sheet ? ` · ${info.sources[0].sheet}` : ''} → {info.sources[1]?.name}{info.sources[1]?.sheet ? ` · ${info.sources[1].sheet}` : ''}
        </h1>
        <input class="search" type="search" placeholder="Search keys and values" aria-label="Search results" bind:this={searchInput}
          value={searchText} oninput={(e) => onSearch(e.currentTarget.value)} />
        <div class="chips" role="group" aria-label="Status filters (full-run counts)">
          {#each chips(view) as [s, sym, n] (s)}
            <button class="chip {s}" aria-pressed={statuses.includes(s)} onclick={() => toggleStatus(s)}><span aria-hidden="true">{sym}</span> {s} {n}</button>
          {/each}
          <button class="chip" aria-pressed={showUnchanged} onclick={toggleUnchanged}><span aria-hidden="true">=</span> unchanged {view.summary.unchanged}</button>
        </div>
        <button onclick={() => step(-1)} aria-label="Previous change ({displayShortcut(settings.shortcuts['previousChange'] ?? '')})">↑ Prev</button>
        <button onclick={() => step(1)} aria-label="Next change ({displayShortcut(settings.shortcuts['nextChange'] ?? '')})">↓ Next</button>
        <select aria-label="Export scope" bind:value={exportScope}>
          <option value="full">Full report</option>
          <option value="visible">Visible rows only</option>
        </select>
        <button onclick={() => exportReport('json')}>Export JSON</button>
        <button onclick={() => exportReport('markdown')}>Export Markdown</button>
      </div>
      {#if wb}
        <DetectedPanel {wb} {profileNames} active={activePair} busy={rerunning}
          onselect={(i) => void selectPair(i)} onadjust={(i) => void adjust(i)} onmode={setMode} onsave={(i, n) => void savePairProfile(i, n)} />
        {#if wb.pairs.length}
          <SheetTabs pairs={wb.pairs} active={activePair} total={changeCount(info.summary)} onselect={(i, f) => void selectPair(i, f)} />
        {/if}
      {/if}
      <div class="sheet" id="sheet-panel" role={wb?.pairs.length ? 'tabpanel' : undefined} aria-labelledby={wb?.pairs.length ? `sheet-tab-${activePair}` : undefined}>
      {#if activeInfo}
        <SheetMeta headerFields={activeInfo.headerFields} totals={activeInfo.totals} />
      {/if}
      {#if view.summary.schemaChanges || view.warnings.length}
        <details class="notes">
          <summary>{view.summary.schemaChanges} schema change{view.summary.schemaChanges === 1 ? '' : 's'} · {view.warnings.length} warning{view.warnings.length === 1 ? '' : 's'}</summary>
          <ul>
            {#each view.schemaChanges as c, i (i)}<li>Column <strong>{c.column}</strong> {c.kind === 'added' ? 'only in After' : 'only in Before'} (position {c.position})</li>{/each}
            {#each view.warnings as w, i (i)}<li>⚠ {w.message}{w.row ? ` (row ${w.row}${w.column ? `, column ${w.column}` : ''})` : ''}</li>{/each}
          </ul>
        </details>
      {/if}
      {#if headerOnly}
        <p class="banner" role="status">Both tables have headers but no data rows.</p>
      {:else if identical}
        <p class="banner ok" role="status">✓ Identical — no differences under these rules ({view.summary.unchanged} matching rows).</p>
      {/if}
      <div class={['split', { bottom: settings.appearance.inspector === 'bottom', closed: !inspectorOpen }]}>
        <div class="gridwrap">
          {#if session.error}
            <div class="empty" role="alert">Could not load rows: {session.error.message} <button onclick={() => applyFilter({})}>Retry</button></div>
          {:else if session.total === 0 && !headerOnly && !identical && session.version > 0}
            <div class="empty" role="status">No rows match this filter. <button onclick={() => { searchText = ''; showUnchanged = false; applyFilter({ statuses: [...DEFAULT_STATUSES], search: '' }); }}>Clear filters</button></div>
          {:else}
            <DiffGrid bind:this={grid} {session} info={view} density={settings.appearance.density}
              onselect={(i, f) => (session.selected = { index: i, field: f })}
              onopen={(i, f) => { session.selected = { index: i, field: f }; inspectorOpen = true; }} />
          {/if}
        </div>
        {#if inspectorOpen}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (focusable window splitter per ARIA) -->
          <div class="splitter" role="separator" aria-label="Resize inspector" aria-valuenow={settings.appearance.splitPercent} aria-valuemin={20} aria-valuemax={80} tabindex="0"
            onpointerdown={startSplit} onkeydown={splitKey}></div>
          <CellDetail {bridge} jobId={job.id} pair={activePair} row={selectedRow} field={session.selected?.field ?? null} onclose={() => (inspectorOpen = false)} />
        {/if}
      </div>
      </div>
      <div class="statusbar" role="status">
        {session.total} of {view.summary.added + view.summary.removed + view.summary.modified + view.summary.unchanged + view.summary.unresolvedGroups} rows shown ·
        {view.summary.changedCells} changed {view.summary.changedCells === 1 ? 'cell' : 'cells'} · key: {view.keyFields.join(' + ')}
        {#if !inspectorOpen}<button onclick={() => (inspectorOpen = true)}>Show inspector</button>{/if}
      </div>
    </section>
  {/if}

  {#if job.state === 'running'}
    <div class="progress" role="status" aria-live="polite">
      <span class="spinner" aria-hidden="true"></span>
      <span>{job.canceling ? 'Canceling…' : `Comparing — ${job.phase} (${job.rows.toLocaleString()} rows)`}</span>
      <button onclick={cancel} disabled={job.canceling}>Cancel</button>
    </div>
  {:else if job.state === 'failed' && screen !== 'review'}
    <div class="progress failed" role="alert">
      <span>✕ {describe(job.error)}</span>
      <button onclick={() => { job = { state: 'idle' }; void go(screen === 'map' ? 'map' : 'open'); }}>Dismiss</button>
    </div>
  {:else if job.state === 'canceled' && screen !== 'review'}
    <div class="progress" role="status"><span>Comparison canceled. No partial results are shown.</span><button onclick={() => (job = { state: 'idle' })}>OK</button></div>
  {/if}

  {#if prefWarnings.length}
    <div class="progress" role="alert"><span>⚠ {prefWarnings.join(' ')}</span><button onclick={() => (prefWarnings = [])}>OK</button></div>
  {/if}
  {#if toast}<div class="toast" role="status" aria-live="polite">{toast}</div>{/if}
</div>

{#if showAbout}<About {version} onclose={() => (showAbout = false)} />{/if}
{#if showSettings}
  <SettingsView {settings} {profiles} onchange={changeSettings} onprofiles={(p) => { profiles = p; void persist(); }}
    onimport={importProfile} onexport={exportProfile} onclose={() => { showSettings = false; flushSettings(); }} />
{/if}
{#if showPalette}
  <Dialog label="Command palette" onclose={() => (showPalette = false)}>
    <div class="palette">
      <input aria-label="Command" placeholder="Type a command" bind:value={paletteQuery}
        onkeydown={(e) => { if (e.key === 'Enter' && paletteItems[0]) { showPalette = false; run(paletteItems[0].id); } }} />
      <ul>
        {#each paletteItems as c (c.id)}
          <li><button onclick={() => { showPalette = false; run(c.id); }}>{c.label}<span class="muted">{displayShortcut(settings.shortcuts[c.id] ?? DEFAULT_SETTINGS.shortcuts[c.id] ?? '')}</span></button></li>
        {/each}
      </ul>
    </div>
  </Dialog>
{/if}

<style>
  .app { height: 100%; display: flex; flex-direction: column; position: relative; }
  .topbar { display: flex; align-items: center; gap: var(--rift-space-2); padding: var(--rift-space-2) var(--rift-space-4); }
  .brand { font-weight: 800; letter-spacing: 0.14em; color: var(--rift-accent-text); }
  .spacer { flex: 1; }
  .focus-anchor { outline: none; height: 0; }
  .review { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .toolbar { display: flex; gap: var(--rift-space-2); align-items: center; padding: var(--rift-space-2) var(--rift-space-3); border-bottom: 1px solid var(--rift-border); background: var(--rift-surface); flex-wrap: wrap; }
  .files { font-size: 13px; font-weight: 600; margin: 0; max-width: 320px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; outline: none; }
  .search { width: 200px; }
  .chips { display: flex; gap: 2px; }
  .chip { text-transform: capitalize; font-size: 12px; padding: 2px 8px; }
  .chip[aria-pressed='true'] { border-color: currentColor; font-weight: 600; }
  .chip.added[aria-pressed='true'] { color: var(--rift-added); }
  .chip.removed[aria-pressed='true'] { color: var(--rift-removed); }
  .chip.modified[aria-pressed='true'] { color: var(--rift-modified); }
  .chip.unresolved[aria-pressed='true'] { color: var(--rift-unresolved); }
  .notes { padding: 4px var(--rift-space-3); border-bottom: 1px solid var(--rift-border); font-size: 12px; }
  .notes ul { margin: 4px 0; }
  .banner { margin: 0; padding: 6px var(--rift-space-3); background: var(--rift-surface-2); border-bottom: 1px solid var(--rift-border); }
  .banner.ok { color: var(--rift-added); font-weight: 600; }
  .banner.adjust { display: flex; gap: var(--rift-space-3); align-items: center; font-size: 12px; }
  .sheet { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .split { flex: 1; min-height: 0; display: grid; grid-template-columns: var(--rift-split) 6px 1fr; }
  .split.bottom { grid-template-columns: 1fr; grid-template-rows: var(--rift-split) 6px 1fr; }
  .split.closed { grid-template-columns: 1fr; grid-template-rows: 1fr; }
  .gridwrap { min-width: 0; min-height: 0; overflow: hidden; }
  .splitter { background: var(--rift-border); cursor: col-resize; }
  .split.bottom .splitter { cursor: row-resize; }
  .splitter:hover, .splitter:focus-visible { background: var(--rift-accent); }
  .empty { padding: var(--rift-space-6); text-align: center; }
  .statusbar { display: flex; gap: var(--rift-space-2); align-items: center; padding: 2px var(--rift-space-3); font-size: 12px; color: var(--rift-fg-muted); border-top: 1px solid var(--rift-border); background: var(--rift-surface); }
  .progress { position: fixed; left: 50%; bottom: 24px; transform: translateX(-50%); display: flex; gap: var(--rift-space-3); align-items: center; background: var(--rift-surface); border: 1px solid var(--rift-border); border-radius: 10px; padding: 8px 12px; box-shadow: 0 8px 24px rgb(0 0 0 / 0.2); z-index: 5; max-width: 90vw; }
  .progress.failed { border-color: var(--rift-removed); }
  .spinner { width: 14px; height: 14px; border: 2px solid var(--rift-border); border-top-color: var(--rift-accent); border-radius: 50%; animation: spin 0.8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation: none; } }
  .toast { position: fixed; right: 16px; top: 16px; background: var(--rift-fg); color: var(--rift-bg); padding: 6px 12px; border-radius: 6px; z-index: 20; }
  .palette { min-width: 380px; display: grid; gap: var(--rift-space-2); }
  .palette ul { list-style: none; padding: 0; margin: 0; }
  .palette li button { width: 100%; display: flex; justify-content: space-between; border: none; background: none; padding: 6px 8px; text-align: left; }
  .palette li button:hover, .palette li button:focus-visible { background: var(--rift-surface-2); }
</style>
