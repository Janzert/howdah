<script module lang="ts">
  import type { InstalledFrom } from './bindings/InstalledFrom';

  /** The engine being edited, as its form has it. */
  interface Edit {
    id: string;
    name: string;
    program: string;
    args: string;
    workingDir: string;
    /** Values for the options the engine's manifest describes, by name;
     * empty leaves the engine's default. */
    values: Record<string, string>;
    /** The other options, as `name = value` lines. */
    options: string;
    /** Kept as it was, so an installed engine stays tied to its manifest. */
    installed?: InstalledFrom;
    /** What the form would have saved when it opened, to tell whether
     * there's anything to save. */
    original: string;
  }

  /** Unsaved changes left behind by going elsewhere, shown again when the
   * engine list next opens in this window. */
  let left: Edit | null = null;
</script>

<script lang="ts">
  // The engine list (add, edit, install from a manifest, update, delete):
  // a dialog in a game window, the Engines panel in the lobby window
  // (`panel`).
  import { onDestroy } from 'svelte';
  import { api, errorMessage } from './api';
  import type { EngineCatalogView } from './bindings/EngineCatalogView';
  import type { EngineSpec } from './bindings/EngineSpec';
  import type { ManifestView } from './bindings/ManifestView';
  import {
    fieldOptions,
    formatOptions,
    optionError,
    parseOptions,
    settingOptions,
    splitOptions,
  } from './engineOptions';
  import OptionFields from './OptionFields.svelte';

  interface Props {
    /** Called after any change so the parent can reload the list. */
    onChanged: () => void;
    onClose?: () => void;
    /** Shown as the lobby's panel rather than a dialog. */
    panel?: boolean;
  }
  let { onChanged, onClose, panel = false }: Props = $props();

  let engines = $state<EngineSpec[]>([]);
  let editing = $state<Edit | null>(null);
  let catalog = $state<EngineCatalogView | null>(null);
  /** What's being done to a manifest (by id or url), and the last error. */
  let working = $state<string | null>(null);
  let catalogError = $state<string | null>(null);
  /** What the last update check found, for the manifest it checked. */
  let checked = $state<{ id: string; text: string } | null>(null);
  /** After an update: the new engine, and the earlier ones from the same
   * manifest, which stay installed until the user removes them. */
  let updated = $state<{ manifest: string; engine: EngineSpec; earlier: EngineSpec[] } | null>(null);
  /** The installed engine whose Delete was clicked, until it's confirmed
   * or cancelled. */
  let confirmDelete = $state<string | null>(null);
  let adding = $state(false);
  let manifestUrl = $state('');
  let status = $state<{ ok: boolean; text: string } | null>(null);
  let busy = $state(false);
  /** The options the edited engine's manifest describes, for fields. */
  let described = $derived(
    settingOptions(catalog?.manifests.find((m) => m.id === editing?.installed?.manifest)?.options ?? []),
  );
  let unsaved = $derived(editing != null && JSON.stringify(spec()) !== editing.original);
  let dialog = $state<HTMLDialogElement>();

  $effect(() => {
    dialog?.showModal();
    // The form's fields need the catalog, so an edit left behind waits for it.
    void reload().then(() => {
      if (left && !editing) editing = left;
      left = null;
    });
  });
  onDestroy(() => {
    if (editing && unsaved) left = $state.snapshot(editing);
  });

  async function reload() {
    engines = await api.listEngines();
    catalog = await api.engineCatalog();
  }

  /** Runs a catalog action, showing what's going on and any error. */
  async function act(key: string, f: () => Promise<unknown>) {
    working = key;
    catalogError = null;
    checked = null;
    try {
      await f();
      await reload();
      onChanged();
      return true;
    } catch (e) {
      catalogError = errorMessage(e);
      return false;
    } finally {
      working = null;
    }
  }

  /** Fetches manifest `id`'s newest release and says what it found. */
  async function checkForUpdate(id: string) {
    if (!(await act(id, () => api.refreshEngineManifest(id)))) return;
    const m = catalog?.manifests.find((m) => m.id === id);
    if (!m) return;
    const text =
      m.installedVersion == null
        ? `Newest release: ${m.version}`
        : m.installedVersion === m.version
          ? 'Up to date'
          : `${m.version} is available`;
    checked = { id, text };
  }

  /** A suggested engine: fetch its manifest, then install it. */
  async function getSuggested(url: string) {
    await act(url, async () => {
      const before = new Set(catalog?.manifests.map((m) => m.id));
      const after = await api.addEngineManifest({ url });
      const added = after.manifests.find((m) => !before.has(m.id) || m.source === url);
      if (added?.downloadable) await api.installEngine(added.id);
    });
  }

  async function addFromUrl(e: SubmitEvent) {
    e.preventDefault();
    if (await act('add', () => api.addEngineManifest({ url: manifestUrl.trim() }))) {
      manifestUrl = '';
      adding = false;
    }
  }

  async function addFromFile(e: Event) {
    const input = e.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    const text = await file.text();
    if (await act('add', () => api.addEngineManifest({ text }))) adding = false;
  }

  /** Installs manifest `m`'s release. An update is a new engine beside the
   * earlier ones, which the dialog then offers to remove. */
  async function install(m: ManifestView) {
    updated = null;
    let engine: EngineSpec | null = null;
    if (!(await act(m.id, async () => (engine = await api.installEngine(m.id))))) return;
    const installed: EngineSpec = engine!;
    const earlier = engines.filter((e) => e.installed?.manifest === m.id && e.id !== installed.id);
    if (earlier.length > 0) updated = { manifest: m.id, engine: installed, earlier };
  }

  async function removeEarlier() {
    const u = updated;
    if (!u) return;
    await act(u.manifest, async () => {
      for (const e of u.earlier) await api.deleteEngine(e.id);
    });
    updated = null;
  }

  /** What the manifest's install button says, if it has one. */
  function installLabel(m: ManifestView): string | null {
    if (!m.downloadable) return null;
    if (m.installedVersion == null) return 'Install';
    return m.installedVersion === m.version ? null : `Update to ${m.version}`;
  }

  function edit(e: EngineSpec | null) {
    status = null;
    if (!e) {
      open({ id: '', name: '', program: '', args: '', workingDir: '', values: {}, options: '' });
      return;
    }
    const manifest = catalog?.manifests.find((m) => m.id === e.installed?.manifest);
    const { values, other } = splitOptions(e.options, settingOptions(manifest?.options ?? []));
    open({
      id: e.id,
      name: e.name,
      program: e.program,
      args: e.args.join(' '),
      workingDir: e.workingDir ?? '',
      values,
      options: formatOptions(other),
      installed: e.installed,
    });
  }

  function open(form: Omit<Edit, 'original'>) {
    editing = { ...form, original: '' };
    editing.original = JSON.stringify(spec());
  }

  /** The first field whose value doesn't suit its option, as a message. */
  function fieldsError(): string | null {
    for (const o of described) {
      const error = optionError(o, editing!.values[o.name] ?? '');
      if (error) return `${o.name} ${error}`;
    }
    return null;
  }

  function spec(): EngineSpec {
    const e = editing!;
    return {
      id: e.id,
      name: e.name.trim(),
      program: e.program.trim(),
      args: e.args.split(/\s+/).filter((a) => a.length > 0),
      workingDir: e.workingDir.trim() || null,
      options: [...fieldOptions(described, e.values), ...parseOptions(e.options)],
      installed: e.installed,
    };
  }

  async function test() {
    const error = fieldsError();
    if (error) {
      status = { ok: false, text: error };
      return;
    }
    busy = true;
    status = null;
    try {
      const id = await api.testEngine(spec());
      const parts = [id.name ?? 'unnamed', id.version && `version ${id.version}`, id.author && `by ${id.author}`];
      status = { ok: true, text: `OK: ${parts.filter(Boolean).join(', ')} (AEI protocol ${id.protocolVersion})` };
    } catch (e) {
      status = { ok: false, text: errorMessage(e) };
    } finally {
      busy = false;
    }
  }

  async function save() {
    const error = fieldsError();
    if (error) {
      status = { ok: false, text: error };
      return;
    }
    try {
      await api.saveEngine(spec());
      editing = null;
      await reload();
      onChanged();
    } catch (e) {
      status = { ok: false, text: errorMessage(e) };
    }
  }

  /** Deletes `e`; an installed one asks first, since its files may go too
   * and a "latest release" manifest may not offer that version again. */
  function askRemove(e: EngineSpec) {
    if (e.installed) confirmDelete = e.id;
    else void remove(e);
  }

  async function remove(e: EngineSpec) {
    confirmDelete = null;
    if (updated) updated.earlier = updated.earlier.filter((x) => x.id !== e.id);
    await act(e.id, () => api.deleteEngine(e.id));
  }

  /** The engine's name, with its version if the name doesn't have it. */
  const describe = (e: EngineSpec) =>
    e.installed && !e.name.includes(e.installed.version) ? `${e.name} (${e.installed.version})` : e.name;
</script>

{#snippet body()}
  {#if editing}
    <div class="form">
      <label for="en-name">Name</label>
      <input id="en-name" bind:value={editing.name} placeholder="e.g. Sharp" />
      <label for="en-program">Program</label>
      <input id="en-program" bind:value={editing.program} placeholder="/path/to/engine" />
      <label for="en-args">Arguments</label>
      <input id="en-args" bind:value={editing.args} placeholder="e.g. aei" />
      <label for="en-dir">Working dir</label>
      <input id="en-dir" bind:value={editing.workingDir} placeholder="optional" />
      <OptionFields {described} bind:values={editing.values} idPrefix="en-opt" />
      <label for="en-options">{described.length ? 'Other options' : 'Options'}</label>
      <textarea id="en-options" rows="3" bind:value={editing.options} placeholder="e.g. threads = 2"></textarea>
    </div>
    <p class="hint">
      The program is run directly, not through a shell. Arguments are split on spaces.
      {#if described.length}
        The options above come from the engine's manifest; a blank one keeps the engine's default. Other options
      {:else}
        Options
      {/if}
      are one per line, as <code>name = value</code>, sent with <code>setoption</code> for games and analysis. Sharp and OpFor
      get what analysis needs without any.
    </p>
    <div class="save-bar">
      {#if status}<p class:ok={status.ok} class="status" role="status">{status.text}</p>{/if}
      <div class="buttons">
        <button onclick={test} disabled={busy}>{busy ? 'Testing…' : 'Test'}</button>
        <span class="unsaved" role="status">{unsaved ? 'Unsaved changes' : ''}</span>
        <button onclick={() => (editing = null)}>{unsaved ? 'Cancel' : 'Back'}</button>
        <button class="primary" onclick={save} disabled={!unsaved}>Save</button>
      </div>
    </div>
  {:else}
    {#if engines.length === 0}
      <p class="hint">No engines yet. Add any program that speaks AEI.</p>
    {/if}
    <ul>
      {#each engines as e (e.id)}
        <li>
          <div class="info">
            <strong
              >{e.name}{#if e.installed && !e.name.includes(e.installed.version)}<span class="version">
                  · {e.installed.version}</span
                >{/if}</strong
            >
            <code>{[e.program, ...e.args].join(' ')}</code>
          </div>
          {#if confirmDelete === e.id}
            <span class="desc" role="status"
              >{catalog?.withFiles.includes(e.id)
                ? 'Delete it and its downloaded files?'
                : 'Remove it from the list? Its files stay.'}</span
            >
            <button {@attach (b) => b.focus()} onclick={() => (confirmDelete = null)}>Cancel</button>
            <button class="danger" onclick={() => remove(e)}
              >{catalog?.withFiles.includes(e.id) ? 'Delete' : 'Remove'}</button
            >
          {:else}
            <button onclick={() => edit(e)}>Edit</button>
            <button
              onclick={() => askRemove(e)}
              title={catalog?.withFiles.includes(e.id)
                ? 'Delete this engine and its downloaded files'
                : 'Remove this engine from the list'}>Delete</button
            >
          {/if}
        </li>
      {/each}
    </ul>
    <h3>Engine downloads</h3>
    {#if catalog}
      <ul>
        {#each catalog.manifests as m (m.id)}
          {@const label = installLabel(m)}
          <li>
            <div class="info">
              <strong>
                {m.name}
                <span class="version">
                  {m.version}{#if m.installedVersion}&nbsp;· installed {m.installedVersion}{/if}
                </span>
              </strong>
              {#if m.description}<span class="desc">{m.description}</span>{/if}
              <span class="desc">
                {[m.author, m.license].filter(Boolean).join(' · ')}{#if m.homepage}
                  · <a href={m.homepage} target="_blank" rel="noreferrer">home page</a>{/if}
                {#if !m.downloadable}· no download for this computer ({catalog.platform}){/if}
              </span>
              <code title="Where this manifest came from">{m.source ?? 'from a file'}</code>
            </div>
            {#if working === m.id}
              <span class="desc">Working…</span>
            {:else}
              {#if checked?.id === m.id}<span class="desc" role="status">{checked.text}</span>{/if}
              {#if label}
                <button
                  disabled={working != null}
                  title={m.installedVersion == null
                    ? 'Download this release for this computer and add it to your engines'
                    : 'Download this release and add it to your engines beside the installed one'}
                  onclick={() => install(m)}>{label}</button
                >
              {/if}
              {#if m.updatable}
                <button
                  disabled={working != null}
                  title="Fetch the newest release's manifest (nothing is installed)"
                  onclick={() => checkForUpdate(m.id)}>Check for update</button
                >
              {/if}
              <button
                disabled={working != null}
                title="Forget this manifest; an engine installed from it stays"
                onclick={() => act(m.id, () => api.removeEngineManifest(m.id))}>Remove</button
              >
            {/if}
          </li>
          {#if updated?.manifest === m.id && updated.earlier.length > 0}
            <li class="notice">
              <span class="desc" role="status">
                Added {describe(updated.engine)}. {updated.earlier.map(describe).join(', ')}
                {updated.earlier.length === 1 ? 'is' : 'are'} still installed.
              </span>
              <button
                disabled={working != null}
                title="Delete the earlier versions and their downloaded files"
                onclick={removeEarlier}>Remove {updated.earlier.length === 1 ? 'it' : 'them'}</button
              >
              <button onclick={() => (updated = null)}>Keep</button>
            </li>
          {/if}
        {/each}
        {#each catalog.suggested as s (s.url)}
          <li>
            <div class="info">
              <strong>{s.name}</strong>
              <code>{s.url}</code>
            </div>
            {#if working === s.url}
              <span class="desc">Downloading…</span>
            {:else}
              <button disabled={working != null} onclick={() => getSuggested(s.url)}>Download</button>
            {/if}
          </li>
        {/each}
      </ul>
      {#if adding}
        <form class="add" onsubmit={addFromUrl}>
          <input bind:value={manifestUrl} placeholder="https://…/engine.json" aria-label="Manifest address" />
          <button type="submit" disabled={working != null || !manifestUrl.trim()}>Add</button>
          <label class="file">
            <input type="file" accept=".json,application/json" onchange={addFromFile} />
            <span>From a file…</span>
          </label>
          <button type="button" onclick={() => (adding = false)}>Cancel</button>
        </form>
        <p class="hint">
          An engine manifest (<code>engine.json</code>) says where to download an engine for each computer. Engines
          publish one with each release.
        </p>
      {/if}
      {#if catalogError}<p class="status" role="alert">{catalogError}</p>{/if}
    {/if}
    <div class="buttons">
      <button onclick={() => edit(null)}>Add engine…</button>
      <button onclick={() => (adding = true)} disabled={adding}>Add from manifest…</button>
      {#if !panel}
        <span class="spacer"></span>
        <button class="primary" onclick={onClose}>Done</button>
      {/if}
    </div>
  {/if}
{/snippet}

{#if panel}
  <div class="screen">
    <header><h1>Engines</h1></header>
    <div class="card">{@render body()}</div>
  </div>
{:else}
  <dialog bind:this={dialog} onclose={onClose}>
    <h2>Engines</h2>
    {@render body()}
  </dialog>
{/if}

<style>
  dialog {
    width: min(620px, 92vw);
  }
  h2 {
    margin: 0 0 12px;
    font-size: 16px;
  }
  header {
    display: flex;
    align-items: center;
    margin-bottom: 14px;
    min-height: 30px;
  }
  h1 {
    margin: 0;
    font-size: 20px;
  }
  .card {
    max-width: 720px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 0;
    border-bottom: 1px solid var(--border);
  }
  .danger {
    color: var(--warn);
  }
  .notice .desc {
    flex: 1;
  }
  .info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  code {
    font-size: 11px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .form {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 8px 12px;
    align-items: center;
  }
  input,
  textarea {
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--bg);
    color: var(--text);
  }
  .hint {
    font-size: 12px;
    color: var(--muted);
  }
  .hint code {
    font-size: 11px;
  }
  textarea {
    resize: vertical;
    font-family: ui-monospace, 'DejaVu Sans Mono', monospace;
    font-size: 12px;
  }
  label[for='en-options'] {
    align-self: start;
    padding-top: 4px;
  }
  .status {
    font-size: 13px;
    color: var(--warn);
    word-break: break-word;
  }
  .status.ok {
    color: var(--accent);
  }
  .buttons {
    display: flex;
    gap: 6px;
    margin-top: 12px;
  }
  .spacer {
    flex: 1;
  }
  /* In view however long the form is, so it's plain that it needs saving. */
  .save-bar {
    position: sticky;
    /* Down over the padding of what scrolls: the dialog's, or below, the
       lobby's `.content`. */
    bottom: -18px;
    padding: 10px 0;
    border-top: 1px solid var(--border);
    background: var(--panel);
  }
  .card .save-bar {
    bottom: -32px;
  }
  .save-bar .status {
    margin: 0 0 8px;
  }
  .save-bar .buttons {
    align-items: center;
    margin-top: 0;
  }
  .unsaved {
    flex: 1;
    text-align: right;
    margin-right: 6px;
    font-size: 13px;
    color: var(--warn);
  }
  h3 {
    margin: 16px 0 4px;
    font-size: 13px;
    color: var(--muted);
  }
  .version,
  .desc {
    font-weight: normal;
    font-size: 12px;
    color: var(--muted);
  }
  .add {
    display: flex;
    gap: 6px;
    margin-top: 8px;
  }
  .add input:not([type='file']) {
    flex: 1;
    min-width: 0;
  }
  .file input {
    display: none;
  }
  .file span {
    display: inline-block;
    padding: 4px 8px;
    border: 1px solid var(--border);
    border-radius: 5px;
    cursor: pointer;
  }
</style>
