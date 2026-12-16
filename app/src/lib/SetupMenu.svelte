<script lang="ts">
  // The Setups menu beside Confirm setup: put a named setup
  // (`lib/setupNames.ts`; Omar, arimaa.com's default, first), a saved
  // preset, the setup last confirmed with this color or its mirror image
  // on the board, then keep swapping pieces before confirming; and save
  // the arrangement on the board as a preset. The default setup
  // (Settings) is marked and, as a preset, can't be deleted.
  import type { SessionView } from './bindings/SessionView';
  import { settings } from './settings.svelte';
  import {
    ARIMAA_COM_SETUPS,
    BUILT_IN_SETUP,
    deletePreset,
    lastSetup,
    mirrorKey,
    presets,
    renamePreset,
    savePreset,
    setupKey,
    type SetupPreset,
  } from './setupPresets';
  import { isNamedSetup, mainSetups, nameText, setupName } from './setupNames';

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
  const reserved = $derived(isNamedSetup(name));
  /** The named setups, Omar as arimaa.com sets it up for this color. */
  const named = $derived(
    mainSetups().map((n) => {
      const omar = n.name === BUILT_IN_SETUP;
      const key = omar ? builtIn : n.key;
      return { ...n, key, isDefault: omar ? settings.defaultSetup === null : settings.defaultSetup === key };
    }),
  );
  const onBoard = $derived(current ? setupName(current) : null);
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
    if (renaming && newName.trim() && !isNamedSetup(newName)) renamePreset(renaming, newName);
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
      {#if onBoard}
        <div class="on-board" title={onBoard.note}>On the board: {nameText(onBoard)}</div>
      {/if}
      <div class="heading">Named</div>
      {#each named as n (n.name)}
        {@const d = describe(n.name, n.key, n.isDefault, n.note)}
        <div class="preset">
          <button
            role="menuitem"
            class="name"
            class:same={n.key === current}
            onclick={() => pick(n.key)}
            aria-label={d.aria}
            title={d.title}
          >
            {n.name}
          </button>
          {#if n.isDefault}<span class="tag">default</span>{/if}
        </div>
      {/each}
      {#if list.length > 0}
        <hr />
        <div class="heading">Saved</div>
      {/if}
      {#each list as p (p.name)}
        {@const d = describe(p.name, p.key, isDefault(p))}
        <div class="preset">
          {#if renaming === p.name}
            <form onsubmit={rename}>
              <!-- svelte-ignore a11y_autofocus -->
              <input bind:value={newName} aria-label="New name for {p.name}" autofocus />
              <button
                type="submit"
                disabled={!newName.trim() || isNamedSetup(newName)}
                title={isNamedSetup(newName) ? 'A named setup has that name' : ''}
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
          title={reserved ? 'A named setup has that name' : taken ? `Replace ${taken.name}` : ''}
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
  .on-board {
    font-size: 12px;
    color: var(--muted);
    padding: 2px 10px 4px;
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
