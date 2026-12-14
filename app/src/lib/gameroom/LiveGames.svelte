<script lang="ts">
  // The games being played on arimaa.com, a line each above the chat
  // room's log, from the lobby's lists (no requests of their own). Board
  // shows it small beside the log (`livePreviews`), Watch on a board.
  import type { LiveGameView } from '../bindings/LiveGameView';
  import Icon from '../Icon.svelte';
  import { gameMeta, liveMoveLabel, pliesThrough } from './format';
  import MetaLine from '../MetaLine.svelte';
  import { livePreviews } from './livePreview.svelte';
  import Matchup from './Matchup.svelte';
  import { gameroom } from './store.svelte';

  const live = $derived(gameroom.games?.live ?? []);

  /** The move being played, from the game shown beside the chat or a
   * board following it when there is one (newer than the list, whose
   * move numbers arimaa.com can leave behind), or else the later of the
   * list's and the one last seen that way, so closing it doesn't go back. */
  function moveLabel(g: LiveGameView): string | null {
    const preview = livePreviews.get(g.gid)?.view;
    const views = [...(preview ? [preview] : []), ...gameroom.boardViews(g.gid)].filter((v) => !v.result);
    const plies = views.map((v) => (v.liveMove ? (pliesThrough(v.liveMove) ?? v.moves.length) : v.moves.length));
    const followed = plies.length ? Math.max(...plies) : undefined;
    return liveMoveLabel(g, followed, gameroom.seenPlies(g.gid, followed));
  }
</script>

{#if gameroom.games}
  <section class="live" aria-label="Live games on arimaa.com">
    {#if live.length === 0}
      <p class="none">No games being played on arimaa.com.</p>
    {:else}
      <ul>
        {#each live as g (g.gid)}
          {@const shown = livePreviews.get(g.gid) != null}
          {@const label = moveLabel(g)}
          <li class:shown>
            <span class="matchup">
              <Matchup
                gold={g.gold}
                silver={g.silver}
                goldRating={g.goldRating}
                silverRating={g.silverRating}
                goldId={g.goldId}
                silverId={g.silverId}
              />
            </span>
            <span class="meta"><MetaLine parts={label ? [label, ...gameMeta(g)] : gameMeta(g)} /></span>
            <button
              class="bare toggle"
              aria-pressed={shown}
              onclick={() => livePreviews.toggle(g.gid)}
              title={shown ? 'Hide the board' : 'Show the game on a small board beside the chat'}
              aria-label={shown ? `Hide game ${g.gid}'s board` : `Show game ${g.gid} beside the chat`}
              ><Icon name="board" size={16} /></button
            >
            <button onclick={() => gameroom.open(g.gid)} disabled={gameroom.busy} title="Watch game {g.gid} on a board"
              >Watch</button
            >
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/if}

<style>
  .live {
    font-size: 13px;
  }
  .none {
    margin: 0;
    color: var(--muted);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 2px 4px 2px 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  li.shown {
    background: var(--hover);
  }
  .matchup {
    display: flex;
    align-items: baseline;
    gap: 4px;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
  }
  .meta {
    flex: 1;
    min-width: 0;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .toggle {
    display: flex;
    padding: 4px;
    border-radius: 6px;
    color: var(--muted);
  }
  .toggle[aria-pressed='true'] {
    color: var(--accent);
  }
  button:not(.bare) {
    padding: 2px 10px;
    font-size: 12px;
  }
</style>
