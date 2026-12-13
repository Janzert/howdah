<script lang="ts">
  // One player as a chip: the overview's who's online and the chat room's
  // who's in. The name opens their page, with their rating after it (unless
  // `rating` is off: the chat room leaves it out to save space), and
  // Invite (+) beside it when they take invitations. Bots are shaded, and
  // the user's own name is bold, as in the chat room's log, in a dashed
  // border.
  import Icon from '../Icon.svelte';
  import type { OnlinePlayerView } from '../bindings/OnlinePlayerView';
  import { showPlayerPage } from './player.svelte';
  import { gameroom } from './store.svelte';

  let {
    name,
    player = null,
    rating = true,
  }: {
    name: string;
    /** Their entry in the online list, when they're in it: without one
     * the chip is only the name (no page, rating or Invite). */
    player?: OnlinePlayerView | null;
    /** Whether to show their rating after the name. */
    rating?: boolean;
  } = $props();

  const me = $derived(name.toLowerCase() === gameroom.user?.toLowerCase());
  const bot = $derived(player?.bot ?? name.toLowerCase().startsWith('bot_'));
  const invitable = $derived(player != null && gameroom.invitable.has(player.username));
</script>

<li class="chip" class:me class:invitable class:bot>
  {#if player}
    <button
      class="chip-name"
      onclick={() => showPlayerPage(player)}
      title="{player.username}'s page{player.bot ? ' (bot)' : ''}"
    >
      {name}{#if rating && player.rating}<span class="rating">{player.rating}</span>{/if}
    </button>
  {:else}
    <span class="chip-name">{name}</span>
  {/if}
  {#if player && invitable}
    <button
      class="chip-invite"
      onclick={() => (gameroom.newGame = { opponent: player.username })}
      title="Invite {name} to a game"
      aria-label="Invite {name}"><Icon name="plus" size={12} /></button
    >
  {/if}
</li>

<style>
  .chip {
    display: inline-flex;
    align-items: stretch;
    font-size: 12px;
    /* A little stronger than other borders, so a chip without Invite isn't
     * so faint beside one with it. */
    border: 1px solid color-mix(in srgb, var(--border), var(--text) 20%);
    border-radius: 12px;
    overflow: hidden;
  }
  .chip button {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    border: none;
    border-radius: 0;
    background: none;
  }
  .chip-name {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
  }
  .chip-invite {
    padding: 2px 6px;
    border-left: 1px solid var(--accent) !important;
    color: var(--accent);
  }
  .chip.me {
    border-style: dashed;
  }
  .chip.me .chip-name {
    font-weight: 600;
  }
  .chip.invitable {
    color: var(--text);
    border-color: var(--accent);
  }
  /* Bots are told apart by shade rather than a tag: their names already
   * start with bot_. */
  .chip.bot {
    background: var(--hover);
  }
  .chip.bot .chip-name {
    color: var(--muted);
  }
  .chip .rating {
    margin-left: 2px;
  }
</style>
