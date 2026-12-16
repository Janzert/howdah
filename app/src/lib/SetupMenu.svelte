<script lang="ts">
  // The Setups menu beside Confirm setup: put the built-in Omar setup
  // (arimaa.com's default), a saved preset, the setup last confirmed with
  // this color or its mirror image on the board, then keep swapping
  // pieces before confirming; and save the arrangement on the board as a
  // preset. The default setup (Settings) is marked and can't be deleted.
  import type { SessionView } from './bindings/SessionView';
  import { settings } from './settings.svelte';
  import {
    ARIMAA_COM_SETUPS,
    BUILT_IN_SETUP,
    deletePreset,
    isBuiltInName,
    lastSetup,
    mirrorKey,
    presets,
    renamePreset,
    savePreset,
    setupKey,
    type SetupPreset,
  } from './setupPresets';

  interface Props {
    view: SessionView;
    /** Puts the setup `key` on the board. */
    onPick: (key: string) => void;
  }
  let { view, onPick }: Props = $props();

  const color = $derived(view.position.sideToMove);
  const builtIn = $derived(ARIMAA_COM_SETUPS[color]);
  const current = $derived(setupKey(view.position.pieces, color));

  let open = $state(false);
  let list = $state<SetupPreset[]>([]);
  let last = $state<string | null>(null);
  let name = $state('');
  let confirmDelete = $state<string | null>(null);
  let renaming = $state<string | null>(null);
  let newName = $state('');
  let root = $state<HTMLElement>();

  const taken = $derived(list.find((p) => p.name.toLowerCase() === name.trim().toLowerCase()));
  const reserved = $derived(isBuiltInName(name));
  /** Whether a preset is the default setup (Settings), which can't be deleted. */
  const isDefault = (p: SetupPreset) => p.key === settings.defaultSetup;

  /** A setup's accessible name and tooltip, saying if it's on the board or the default. */
  function describe(label: string, key: string, isDefaultSetup: boolean, extra = '') {
    const notes = [isDefaultSetup ? 'the default' : '', key === current ? 'on the board now' : ''].filter(Boolean);
    return {
      aria: notes.length ? `${label} (${notes.join(', ')})` : label,
      title: [
        key === current ? 'On the board now' : `Set up ${label}`,
        extra,
        isDefaultSetup ? 'Boards start from it' : '',
      ]
        .filter(Boolean)
        .join('. '),
    };
  }

  const omar = $derived(describe(BUILT_IN_SETUP, builtIn, settings.defaultSetup === null, "arimaa.com's default"));

  function reload() {
    list = presets();
    last = lastSetup(color);
    confirmDelete = null;
    renaming = null;
  }

  function toggle() {
    open = !open;
    if (open) {
      reload();
      name = '';
    }
  }

  function pick(key: string) {
    open = false;
    onPick(key);
  }

  function save(e: SubmitEvent) {
    e.preventDefault();
    if (!current || !name.trim() || reserved) return;
    savePreset(name, current);
    name = '';
    reload();
  }

  function remove(p: SetupPreset) {
    if (confirmDelete !== p.name) {
      confirmDelete = p.name;
      return;
    }
    deletePreset(p.name);
    reload();
  }

  function startRename(p: SetupPreset) {
    renaming = p.name;
    newName = p.name;
  }

  function rename(e: SubmitEvent) {
    e.preventDefault();
    if (renaming && newName.trim() && !isBuiltInName(newName)) renamePreset(renaming, newName);
    reload();
  }

  function outside(e: PointerEvent) {
    if (open && root && !root.contains(e.target as Node)) open = false;
  }

  function key(e: KeyboardEvent) {
    if (open && e.key === 'Escape') {
      e.stopPropagation();
      open = false;
    }
  }
</script>

<svelte:window onpointerdown={outside} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="setups" bind:this={root} onkeydown={key}>
  <button
    onclick={toggle}
    aria-label="Setups"
    aria-haspopup="menu"
    aria-expanded={open}
    title="Saved setups, your last setup, and saving this one"
  >
    Setups ▾
  </button>
  {#if open}
    <div class="menu" role="menu" aria-label="Setups">
      <div class="heading">Saved</div>
      <div class="preset">
        <button
          role="menuitem"
          class="name"
          class:same={builtIn === current}
          onclick={() => pick(builtIn)}
          aria-label={omar.aria}
          title={omar.title}
        >
          {BUILT_IN_SETUP}
        </button>
        {#if settings.defaultSetup === null}<span class="tag">default</span>{/if}
      </div>
      {#each list as p (p.name)}
        {@const d = describe(p.name, p.key, isDefault(p))}
        <div class="preset">
          {#if renaming === p.name}
            <form onsubmit={rename}>
              <!-- svelte-ignore a11y_autofocus -->
              <input bind:value={newName} aria-label="New name for {p.name}" autofocus />
              <button
                type="submit"
                disabled={!newName.trim() || isBuiltInName(newName)}
                title={isBuiltInName(newName) ? `${BUILT_IN_SETUP} is the built-in setup's name` : ''}
              >
                Rename
              </button>
            </form>
          {:else}
            <button
              role="menuitem"
              class="name"
              class:same={p.key === current}
              onclick={() => pick(p.key)}
              aria-label={d.aria}
              title={d.title}
            >
              {p.name}
            </button>
            {#if isDefault(p)}<span class="tag">default</span>{/if}
            <button class="small" onclick={() => startRename(p)} title="Rename {p.name}">Rename</button>
            <button
              class="small"
              class:danger={confirmDelete === p.name}
              disabled={isDefault(p)}
              aria-label={confirmDelete === p.name ? `Delete ${p.name}? Click again to confirm` : `Delete ${p.name}`}
              onclick={() => remove(p)}
              title={isDefault(p)
                ? 'The default setup; choose another in Settings to delete it'
                : confirmDelete === p.name
                  ? `Click again to delete ${p.name}`
                  : `Delete ${p.name}`}
            >
              {confirmDelete === p.name ? 'Delete?' : 'Delete'}
            </button>
          {/if}
        </div>
      {/each}
      <hr />
      {#if last}
        <button role="menuitem" disabled={last === current} onclick={() => pick(last!)}>
          Last {color} setup
        </button>
      {/if}
      <button role="menuitem" disabled={!current} onclick={() => current && pick(mirrorKey(current))}> Mirror </button>
      <hr />
      <form class="save" onsubmit={save}>
        <input bind:value={name} placeholder="Name this setup" aria-label="Preset name" maxlength="60" />
        <button
          type="submit"
          disabled={!current || !name.trim() || reserved}
          title={reserved ? `${BUILT_IN_SETUP} is the built-in setup's name` : taken ? `Replace ${taken.name}` : ''}
        >
          {taken ? 'Replace' : 'Save'}
        </button>
      </form>
    </div>
  {/if}
</div>

<style>
  .setups {
    position: relative;
  }
  button {
    padding: 2px 10px;
    font-size: 13px;
  }
  .menu {
    position: absolute;
    bottom: calc(100% + 4px);
    right: 0;
    z-index: 20;
    min-width: 230px;
    max-height: 60vh;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.25);
  }
  .menu > button,
  .name {
    text-align: left;
    border: none;
    background: none;
  }
  .menu > button:hover:not(:disabled),
  .name:hover {
    background: var(--hover);
  }
  .heading {
    font-size: 11px;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding: 2px 10px;
  }
  .preset {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .preset form,
  .save {
    display: flex;
    gap: 4px;
    flex: 1;
  }
  .name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name.same {
    font-weight: 600;
  }
  .tag {
    font-size: 11px;
    color: var(--muted);
    padding: 0 4px;
  }
  .small {
    padding: 1px 6px;
    font-size: 11px;
  }
  .danger {
    color: var(--warn);
  }
  input {
    flex: 1;
    min-width: 0;
    font-size: 13px;
  }
  hr {
    width: 100%;
    border: none;
    border-top: 1px solid var(--border);
    margin: 4px 0;
  }
</style>
