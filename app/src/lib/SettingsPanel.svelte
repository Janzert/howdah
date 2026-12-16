<script lang="ts">
  // The lobby window's Settings panel: display and sound preferences, and
  // where new boards open. Changes apply at once and are saved as they're
  // made (and reach every window).
  import {
    MAX_CHAT_FONT,
    MAX_STEP_MS,
    MIN_CHAT_FONT,
    settings,
    type Appearance,
    type Coordinates,
    type HoverInput,
    type TimeFormat,
  } from './settings.svelte';
  import { play } from '@howdah/board/sound';
  import { boardThemes, findBoardTheme, findPieceSet, findTheme, pieceSets } from '@howdah/board/theme';
  import MiniBoard from '@howdah/board/board/MiniBoard.svelte';
  import type { ChatPresence } from './chatroom';
  import type { PositionView } from '@howdah/board/types';
  import { update } from './update.svelte';
  import { clock } from './clock.svelte';
  import { ARIMAA_COM_SETUPS, BUILT_IN_SETUP, presets, type SetupPreset } from './setupPresets';
  import { setupPieces } from './library';
  import { mainSetups } from './setupNames';

  const appearanceChoices: { value: Appearance; label: string }[] = [
    { value: 'system', label: 'System' },
    { value: 'light', label: 'Light' },
    { value: 'dark', label: 'Dark' },
  ];

  const timeFormatChoices: { value: TimeFormat; label: string }[] = $derived([
    { value: 'system', label: `System (${clock.systemHour24 ? '24' : '12'}-hour)` },
    { value: '12', label: '12-hour' },
    { value: '24', label: '24-hour' },
  ]);

  const presenceChoices: { value: ChatPresence; label: string }[] = [
    { value: 'summary', label: 'Summed up' },
    { value: 'all', label: 'Every line' },
    { value: 'hidden', label: 'Hidden' },
  ];

  const coordinateChoices: { value: Coordinates; label: string }[] = [
    { value: 'none', label: 'None' },
    { value: 'traps', label: 'Traps' },
    { value: 'all', label: 'Files and ranks' },
  ];

  const hoverChoices: { value: HoverInput; label: string; hint: string }[] = [
    { value: 'off', label: 'Off', hint: 'Drag pieces to move them.' },
    {
      value: 'arrows',
      label: 'Arrows',
      hint: 'Hovering a piece shows its legal steps; click an arrow to take one.',
    },
    {
      value: 'step',
      label: 'Step mode',
      hint: 'Shows the step toward the edge of the square the pointer is near; click to take it.',
    },
  ];
  // The saved setups, read again when a board saves one.
  let setupChoices = $state<SetupPreset[]>(presets());
  $effect(() => {
    const reload = (e: StorageEvent) => {
      if (e.key === null || e.key === 'setup.presets') setupChoices = presets();
    };
    window.addEventListener('storage', reload);
    return () => window.removeEventListener('storage', reload);
  });
  const namedChoices = mainSetups();
  const defaultSaved = $derived([...setupChoices, ...namedChoices].some((p) => p.key === settings.defaultSetup));

  const hoverHint = $derived(hoverChoices.find((c) => c.value === settings.hoverInput)?.hint);

  const boardAttribution = $derived(findBoardTheme(settings.board).attribution);
  const piecesAttribution = $derived(findPieceSet(settings.pieces).attribution);
  const theme = $derived(findTheme(settings.board, settings.pieces));

  // Both sides in the default setup they start from.
  const sample: PositionView = $derived({
    sideToMove: 'gold',
    short: '',
    pieces: (['gold', 'silver'] as const).flatMap((color, side) =>
      setupPieces(settings.defaultSetup ?? ARIMAA_COM_SETUPS[color], color).map((p, i) => ({
        id: side * 16 + i,
        piece: { color, kind: p.kind },
        square: (p.rank - 1) * 8 + p.file,
        frozen: false,
      })),
    ),
  });
</script>

<div class="screen">
  <header><h1 id="settings-title">Settings</h1></header>
  <div class="card">
    <section>
      <h3>Display</h3>
      <fieldset class="row">
        <legend>Appearance</legend>
        <div class="choices">
          {#each appearanceChoices as c (c.value)}
            <label>
              <input type="radio" name="appearance" value={c.value} bind:group={settings.appearance} />
              {c.label}
            </label>
          {/each}
        </div>
      </fieldset>
      <fieldset class="row">
        <legend>Time format</legend>
        <div class="choices">
          {#each timeFormatChoices as c (c.value)}
            <label>
              <input type="radio" name="time-format" value={c.value} bind:group={settings.timeFormat} />
              {c.label}
            </label>
          {/each}
        </div>
      </fieldset>
      <p class="hint">For times of day, such as the chat room's and its archive's.</p>
    </section>

    <section>
      <h3>Board</h3>
      <div class="looks">
        <div class="pickers">
          <label class="row">
            <span>Board</span>
            <select bind:value={settings.board}>
              {#each boardThemes as t (t.id)}
                <option value={t.id}>{t.name}</option>
              {/each}
            </select>
          </label>
          <p class="attribution">{boardAttribution ?? ''}</p>
          <label class="row">
            <span>Pieces</span>
            <select bind:value={settings.pieces}>
              {#each pieceSets as t (t.id)}
                <option value={t.id}>{t.name}</option>
              {/each}
            </select>
          </label>
          <p class="attribution">{piecesAttribution ?? ''}</p>
          <label class="row">
            <span>Default setup</span>
            <select
              value={settings.defaultSetup ?? ''}
              onchange={(e) => (settings.defaultSetup = e.currentTarget.value || null)}
            >
              <optgroup label="Named">
                {#each namedChoices as n (n.name)}
                  <option value={n.name === BUILT_IN_SETUP ? '' : n.key} title={n.note}>{n.name}</option>
                {/each}
              </optgroup>
              {#if setupChoices.length > 0}
                <optgroup label="Saved">
                  {#each setupChoices as p (p.name)}
                    <option value={p.key}>{p.name}</option>
                  {/each}
                </optgroup>
              {/if}
              {#if settings.defaultSetup && !defaultSaved}
                <option value={settings.defaultSetup}>Earlier choice (no longer saved)</option>
              {/if}
            </select>
          </label>
          <p class="attribution">
            Where setups start: {BUILT_IN_SETUP} is arimaa.com's default. Save more from the Setups button during a setup.
          </p>
        </div>
        <div class="preview" aria-label="Preview of the board and pieces in the default setups" role="img">
          <MiniBoard position={sample} {theme} flipped={false} />
        </div>
      </div>
      <fieldset class="row">
        <legend>Coordinates</legend>
        <div class="choices">
          {#each coordinateChoices as c (c.value)}
            <label>
              <input type="radio" name="coordinates" value={c.value} bind:group={settings.coordinates} />
              {c.label}
            </label>
          {/each}
        </div>
      </fieldset>
      <fieldset class="row">
        <legend>Move arrows</legend>
        <div class="choices">
          <label><input type="checkbox" bind:checked={settings.lastMoveArrows} /> Last move</label>
          <label><input type="checkbox" bind:checked={settings.engineLineArrows} /> Engine's best move</label>
        </div>
      </fieldset>
      <label class="check">
        <input type="checkbox" bind:checked={settings.humanAtBottom} />
        Put the human player at the bottom
      </label>
      <p class="hint">When a game against an engine starts. Flip still turns the board any time.</p>
      <label class="row slider">
        <span>Animation</span>
        <input type="range" min="0" max={MAX_STEP_MS} step="20" bind:value={settings.stepMs} />
        <span class="value">{settings.stepMs === 0 ? 'instant' : `${settings.stepMs} ms`}</span>
      </label>
      <p class="hint">Time for a piece to slide one step. Moves speed up when several are waiting.</p>
    </section>

    <section>
      <h3>Input</h3>
      <fieldset class="row">
        <legend>Hover</legend>
        <div class="choices">
          {#each hoverChoices as c (c.value)}
            <label>
              <input type="radio" name="hover-input" value={c.value} bind:group={settings.hoverInput} />
              {c.label}
            </label>
          {/each}
        </div>
      </fieldset>
      <p class="hint">{hoverHint} Dragging always works.</p>
      <label class="check gap">
        <input type="checkbox" bind:checked={settings.continueTurns} />
        Keep stepping after a full turn
      </label>
      <p class="hint">
        A step after the fourth finishes the turn and starts the other side's. In a game, your move stays a plan until
        you play it; Shift+Enter ends a shorter turn as a plan.
      </p>
    </section>

    <section>
      <h3>Sound</h3>
      <div class="row">
        <label for="volume">Volume</label>
        <button
          class="mute"
          aria-pressed={!settings.sound}
          aria-label={settings.sound ? 'Mute' : 'Unmute'}
          title={settings.sound ? 'Mute (m)' : 'Unmute (m)'}
          onclick={() => (settings.sound = !settings.sound)}
        >
          <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
            <path d="M4 9h4l5-4v14l-5-4H4z" fill="currentColor" />
            {#if settings.sound}
              <path
                d="M16 8.5a5 5 0 0 1 0 7M18.5 6a8.5 8.5 0 0 1 0 12"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
              />
            {:else}
              <path d="M16 9l6 6M22 9l-6 6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
            {/if}
          </svg>
        </button>
        <input
          id="volume"
          type="range"
          min="0"
          max="100"
          step="5"
          class:muted={!settings.sound}
          bind:value={settings.volume}
          oninput={() => (settings.sound = true)}
          onchange={() => play('lastStep')}
        />
        <span class="value">{settings.volume}%</span>
      </div>
      <p class="hint">Moving the slider unmutes.</p>
      <label class="check gap">
        <input type="checkbox" bind:checked={settings.spectatorTicks} />
        Low-time ticks when watching
      </label>
      <p class="hint">
        Tick for both clocks in a game with no human player here: one watched on arimaa.com, or engine against engine.
      </p>
      <label class="check gap">
        <input type="checkbox" bind:checked={settings.chatRoomSound} />
        Chat room messages
      </label>
      <p class="hint">A sound for others' messages in the arimaa.com chat room (also its panel's sound button).</p>
    </section>

    <section>
      <h3>Boards</h3>
      <fieldset class="row">
        <legend>New boards</legend>
        <div class="choices">
          <label>
            <input type="radio" name="boards-in" value={false} bind:group={settings.boardsInWindows} />
            Docked in the lobby
          </label>
          <label>
            <input type="radio" name="boards-in" value={true} bind:group={settings.boardsInWindows} />
            In their own windows
          </label>
        </div>
      </fieldset>
      <p class="hint">A board can move between the two at any time: Pop out, or Dock in its window.</p>
    </section>

    <section>
      <h3>arimaa.com chat</h3>
      <label class="row">
        <span>Text size</span>
        <input type="range" min={MIN_CHAT_FONT} max={MAX_CHAT_FONT} step="1" bind:value={settings.chatFontSize} />
        <span class="value">{settings.chatFontSize} px</span>
      </label>
      <p class="hint">In the chat room, its archive and a game's chat.</p>
      <p class="sample">Silver's elephant is frozen on d5.</p>
      <label class="check gap">
        <input type="checkbox" bind:checked={settings.leaveChatForGames} />
        Leave the chat room for rated and event games
      </label>
      <p class="hint">
        When you play a rated game against a person that isn't postal, or any event game, you leave the chat room as it
        starts. You can enter again during the game.
      </p>
      <fieldset class="row gap">
        <legend>In and out</legend>
        <div class="choices">
          {#each presenceChoices as c (c.value)}
            <label>
              <input type="radio" name="chat-presence" value={c.value} bind:group={settings.chatPresence} />
              {c.label}
            </label>
          {/each}
        </div>
      </fieldset>
      <p class="hint">
        In the chat room and its archive. Summed up leaves out anyone timing out or leaving and back within five
        minutes, and puts the rest between two messages on one line, which opens to show them.
      </p>
    </section>
    <section>
      <h3>Updates</h3>
      {#if update.builtIn}
        <label class="check">
          <input type="checkbox" bind:checked={settings.checkForUpdates} />
          Check for new versions of Howdah
        </label>
        <p class="hint">
          Asks GitHub for the newest release when Howdah starts and once a day, and says on Home when there's a new one.
        </p>
      {/if}
      <label class="check" class:gap={update.builtIn}>
        <input type="checkbox" bind:checked={settings.autoUpdateGames} />
        Add new games from arimaa.com's archive
      </label>
      <p class="hint">
        Once the archive is in, looks for new games once a day and adds them by itself. A new copy of the whole archive
        still waits for Update in Games.
      </p>
    </section>
  </div>
</div>

<style>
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
    max-width: 560px;
    padding-top: 4px;
    padding-bottom: 4px;
  }
  h3 {
    margin: 0 0 6px;
    font-size: 12px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }
  section {
    padding: 12px 0;
  }
  section + section {
    border-top: 1px solid var(--border);
  }
  .looks {
    display: flex;
    align-items: flex-start;
    gap: 16px;
    margin-bottom: 8px;
  }
  .pickers {
    flex: 1;
    min-width: 0;
  }
  .preview {
    width: 144px;
    height: 144px;
    flex: none;
  }
  .preview :global(svg) {
    display: block;
    width: 100%;
    height: 100%;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 0 0 8px;
    font-size: 14px;
  }
  .row > span,
  .row > label,
  legend {
    width: 96px;
    flex: none;
  }
  fieldset {
    border: none;
    padding: 0;
  }
  legend {
    float: left;
    padding: 0;
  }
  .choices {
    display: flex;
    gap: 12px;
    flex-wrap: wrap;
  }
  .choices label,
  .check {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 14px;
  }
  .gap {
    margin-top: 10px;
  }

  .slider {
    margin-top: 10px;
  }
  input[type='range'] {
    flex: 1;
    min-width: 0;
  }
  input[type='range'].muted {
    opacity: 0.45;
  }
  .row > .mute {
    flex: none;
    display: grid;
    place-items: center;
    width: 30px;
    height: 26px;
    padding: 0;
    margin-left: -6px;
  }
  .mute[aria-pressed='true'] {
    color: var(--warn);
  }
  .row > .value {
    width: 64px;
    flex: none;
    font-size: 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  /* Kept even when empty, so the controls below stay put. */
  .attribution {
    margin: -2px 0 10px 108px;
    font-size: 11px;
    line-height: 14px;
    min-height: 14px;
    color: var(--muted);
  }
  .sample {
    margin: 6px 0 0 108px;
    font-size: var(--chat-font);
    line-height: 1.45;
  }
  .hint {
    margin: -2px 0 0 108px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
