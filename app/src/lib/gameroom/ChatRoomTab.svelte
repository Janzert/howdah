<script lang="ts">
  // The gameroom's chat room: Enter (public: the room and its archive show
  // who comes and goes), the log in the room's formatting, who's there, a
  // message box with the user's color, a preview of the message as the
  // room will show it, faces and pieces to put in it, and Leave. Above
  // the log, the games being played (`LiveGames`), and beside it those
  // chosen shown small (`LiveGameBoard`), in the list's order, in a column
  // that scrolls on its own, its width set by dragging the divider.
  import { tick, untrack } from 'svelte';
  import { api } from '../api';
  import type { ChatEventView } from '../bindings/ChatEventView';
  import type { ChatMessageView } from '../bindings/ChatMessageView';
  import PieceGlyph from '@howdah/board/board/PieceGlyph.svelte';
  import {
    CHAT_PALETTE,
    chatTime,
    type ChatItem,
    FACES,
    flapIds,
    foldPresence,
    itemKey,
    messageColor,
    parseHex,
    PIECE_SYMBOLS,
    SPOILER_COLOR,
  } from '../chatroom';
  import { SQ } from '@howdah/board/geometry';
  import { clock } from '../clock.svelte';
  import { settings } from '../settings.svelte';
  import { findTheme } from '@howdah/board/theme';
  import Icon from '../Icon.svelte';
  import ChatLine from './ChatLine.svelte';
  import PresenceLine from './PresenceLine.svelte';
  import LiveGameBoard from './LiveGameBoard.svelte';
  import LiveGames from './LiveGames.svelte';
  import PlayerChip from './PlayerChip.svelte';
  import { livePreviews } from './livePreview.svelte';
  import { chatroom } from './chatroom.svelte';
  import { darkMode } from './darkMode.svelte';
  import { gameroom, pref, savePref } from './store.svelte';

  const view = $derived(chatroom.view);
  /** The room's people in the gameroom's online list, for their chips'
   * page and Invite. */
  const onlineByName = $derived(new Map(gameroom.online.map((p) => [p.username.toLowerCase(), p])));
  // Comings and goings as the setting has them; a return can cancel a
  // timeout from before the room's own log.
  const flaps = $derived(flapIds([...chatroom.older, ...(view?.events ?? [])]));
  const olderItems = $derived(foldPresence(chatroom.older, settings.chatPresence, flaps));
  const liveItems = $derived(foldPresence(view?.events ?? [], settings.chatPresence, flaps));
  const roomState = $derived(view?.state ?? 'out');

  // Kept in the store, so a message half written outlasts a panel change.
  let text = $state(chatroom.draft);
  $effect(() => {
    chatroom.draft = text;
  });
  let log: HTMLElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();
  // The message box takes focus whenever the room's panel opens, and on
  // entering the room.
  $effect(() => {
    input?.focus({ preventScroll: true });
  });
  let picking = $state(false);
  /** The user's own color as typed in the color popup. */
  let customText = $state('');
  let customInput: HTMLInputElement | undefined = $state();
  /** Whether Enter was pressed on what's typed (a color still being
   * typed isn't faulted until then). */
  let customDone = $state(false);
  const customParsed = $derived(parseHex(customText));
  const customProblem = $derived(
    !customText.trim()
      ? null
      : customParsed === SPOILER_COLOR
        ? "White is the room's spoiler tag; use Spoiler below"
        : customParsed || (!customDone && /^#?[0-9a-f]{0,5}$/i.test(customText.trim()))
          ? null
          : 'A color in hex, like #f70077',
  );
  /** Whether the faces and pieces are open. */
  let symbolsOpen = $state(false);
  let entry: HTMLElement | undefined = $state();
  const MAX_LENGTH = 2000;
  /** How near the top of the log, in px, earlier events start loading. */
  const LOAD_WITHIN = 300;
  const theme = $derived(findTheme(settings.board, settings.pieces));

  /** The games shown small, in the live list's order whatever order they
   * were opened in; one no longer listed goes last. */
  const shownGames = $derived.by(() => {
    const live = gameroom.games?.live ?? [];
    const place = (gid: string) => {
      const i = live.findIndex((g) => g.gid === gid);
      return i < 0 ? live.length : i;
    };
    return livePreviews.items
      .map((p, opened) => ({ p, at: place(p.gid), opened }))
      .sort((a, b) => a.at - b.at || a.opened - b.opened)
      .map((e) => e.p);
  });

  // The boards' column is as wide as the divider was dragged (kept),
  // within what leaves the log room; wide enough, it holds two boards
  // or more across.
  const WIDTH_KEY = 'chat.boardsWidth';
  const DEFAULT_WIDTH = 255;
  const MIN_WIDTH = 180;
  const MIN_LOG = 300;
  const DIVIDER = 10;
  let boardsWidth = $state(Number(pref(WIDTH_KEY)) || DEFAULT_WIDTH);
  let middleWidth = $state(0);
  // Until the panel is measured, the kept width stands.
  const maxWidth = $derived(Math.max(MIN_WIDTH, middleWidth > 0 ? middleWidth - MIN_LOG - DIVIDER : boardsWidth));
  const shownWidth = $derived(Math.round(Math.min(maxWidth, Math.max(MIN_WIDTH, boardsWidth))));

  function setWidth(w: number) {
    boardsWidth = Math.min(maxWidth, Math.max(MIN_WIDTH, w));
    savePref(WIDTH_KEY, String(Math.round(boardsWidth)));
  }

  let drag: { x: number; width: number } | null = null;
  function dragStart(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag = { x: e.clientX, width: shownWidth };
  }
  function dragMove(e: PointerEvent) {
    // The column is on the right: dragging left widens it.
    if (drag) boardsWidth = Math.min(maxWidth, Math.max(MIN_WIDTH, drag.width + drag.x - e.clientX));
  }
  function dragEnd() {
    if (!drag) return;
    drag = null;
    setWidth(boardsWidth);
  }
  function dividerKey(e: KeyboardEvent) {
    const step = e.shiftKey ? 60 : 20;
    const to =
      e.key === 'ArrowLeft'
        ? shownWidth + step
        : e.key === 'ArrowRight'
          ? shownWidth - step
          : e.key === 'Home'
            ? MIN_WIDTH
            : e.key === 'End'
              ? maxWidth
              : null;
    if (to == null) return;
    e.preventDefault();
    setWidth(to);
  }

  // Asked more often while in view; what's shown counts as read.
  $effect(() => {
    const update = () => {
      api.setChatroomActive(!document.hidden).catch(() => {});
      if (!document.hidden) untrack(() => chatroom.markSeen());
    };
    update();
    document.addEventListener('visibilitychange', update);
    return () => {
      document.removeEventListener('visibilitychange', update);
      api.setChatroomActive(false).catch(() => {});
    };
  });

  // Keep to the bottom of the log as lines arrive, unless scrolled up.
  let stick = chatroom.scrollTop == null;
  const atEnd = (el: HTMLElement) => el.scrollHeight - el.scrollTop - el.clientHeight < 40;
  $effect.pre(() => {
    void view?.events.at(-1)?.id;
    if (log) stick = atEnd(log);
  });
  $effect(() => {
    void view?.events.at(-1)?.id;
    if (log && stick) {
      log.scrollTop = log.scrollHeight;
      untrack(() => chatroom.readToEnd());
    }
    measure();
    if (!document.hidden) chatroom.markSeen();
  });

  // Back at the place the panel was left.
  $effect(() => {
    const top = untrack(() => chatroom.scrollTop);
    if (log && top != null) log.scrollTop = lastTop = top;
    measure();
  });

  // The log keeps the line at its bottom edge in place, since the lines
  // being answered are there, through anything that changes its size or
  // its lines' (the preview taking room from it, the window, a narrower
  // log wrapping its lines, yesterday's lines getting their date at
  // midnight, a spoiler shown); at the end, it stays at the end. A
  // distance from the end wouldn't do, as the lines below the view wrap
  // too. `anchor` (null at the end) is taken as the log scrolls and as
  // lines go in, from a layout already put right; `fromEnd` is for when
  // its line has gone.
  let anchor: { line: Element; offset: number } | null = null;
  let fromEnd = 0;
  /** The log's sizes as of `anchor`; others mean its layout has moved
   * and the view hasn't been put back yet. */
  let known = '';
  const sizes = (el: HTMLElement) => `${el.scrollHeight} ${el.clientWidth} ${el.clientHeight}`;
  const viewBottom = (el: HTMLElement) => el.getBoundingClientRect().top + el.clientTop + el.clientHeight;
  const measure = () => {
    const el = log;
    if (!el || !lines) return;
    known = sizes(el);
    fromEnd = Math.max(0, el.scrollHeight - el.scrollTop - el.clientHeight);
    anchor = null;
    if (fromEnd <= 1) return;
    // The last line starting above the bottom edge.
    const bottom = viewBottom(el);
    const all = lines.querySelectorAll('.line');
    let [lo, hi, found] = [0, all.length - 1, -1];
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (all[mid].getBoundingClientRect().top < bottom) [found, lo] = [mid, mid + 1];
      else hi = mid - 1;
    }
    if (found >= 0) anchor = { line: all[found], offset: all[found].getBoundingClientRect().bottom - bottom };
  };
  const restore = () => {
    const el = log;
    if (!el) return;
    if (anchor?.line.isConnected)
      el.scrollTop += anchor.line.getBoundingClientRect().bottom - viewBottom(el) - anchor.offset;
    else el.scrollTop = el.scrollHeight - el.clientHeight - fromEnd;
    lastTop = el.scrollTop;
    known = sizes(el);
  };
  let lines: HTMLElement | undefined = $state();
  $effect(() => {
    const el = log;
    if (!el || !lines) return;
    const observer = new ResizeObserver(restore);
    observer.observe(el);
    observer.observe(lines);
    return () => observer.disconnect();
  });

  // Earlier events going in above leave what's in view where it is
  // (WebKit has no scroll anchoring).
  let fromBottom = 0;
  let added = chatroom.added;
  $effect.pre(() => {
    void chatroom.added;
    if (log) fromBottom = log.scrollHeight - log.scrollTop;
  });
  $effect(() => {
    if (chatroom.added === added) return;
    added = chatroom.added;
    if (log) log.scrollTop = log.scrollHeight - fromBottom;
    measure();
  });

  /** Scrolling up near the top loads what's earlier; only the user's
   * scrolling does, not the log moving to its end on entering. */
  let lastTop = 0;
  function scrolled() {
    if (!log) return;
    // A scroll from the layout moving (lines rewrapped, the end clamped)
    // can come before the observer: the view goes back first, rather than
    // the anchor being taken from where the move left it.
    if (sizes(log) !== known) restore();
    const up = log.scrollTop < lastTop;
    lastTop = log.scrollTop;
    measure();
    if (atEnd(log)) chatroom.readToEnd();
    else chatroom.scrollTop = log.scrollTop;
    if (up && log.scrollTop < LOAD_WITHIN) void chatroom.loadEarlier();
  }
  // Rewritten at midnight: yesterday's lines get their date.
  const roomTime = $derived.by(() => {
    const [options, today] = [clock.options, clock.today];
    return (unix: number) => chatTime(unix, options, today);
  });
  const quietDate = (unix: number) =>
    new Date(unix * 1000).toLocaleDateString(undefined, { month: 'long', day: 'numeric', year: 'numeric' });

  function toEnd() {
    if (log) log.scrollTop = log.scrollHeight;
  }

  /** Whether the message being written goes out as a spoiler. */
  let spoiler = $state(chatroom.draftSpoiler);
  $effect(() => {
    chatroom.draftSpoiler = spoiler;
  });

  async function send(e: SubmitEvent) {
    e.preventDefault();
    const said = text;
    const hide = spoiler;
    if (!said.trim()) return;
    text = '';
    spoiler = false;
    symbolsOpen = false;
    toEnd();
    // Kept if it didn't go and nothing new was typed meanwhile.
    if (!(await chatroom.say(said, hide)) && !text) {
      text = said;
      spoiler = hide;
    }
    input?.focus();
  }

  // The message being written, formatted by the backend as the room
  // will show it; a reply to older text is dropped.
  let draft = $state<ChatMessageView | null>(null);
  let asked = 0;
  $effect(() => {
    const said = text;
    const n = ++asked;
    if (!said.trim()) {
      draft = null;
      return;
    }
    api
      .formatChatMessage(said)
      .then((m) => {
        if (n === asked) draft = m;
      })
      .catch(() => {});
  });
  const preview = $derived<ChatEventView | null>(
    draft && text.trim()
      ? {
          id: -1,
          time: 0,
          user: view?.user ?? '',
          kind: 'message',
          color: spoiler ? SPOILER_COLOR : chatroom.color,
          emote: draft.emote,
          parts: draft.parts,
        }
      : null,
  );

  /** Takes the color dialog's choice as the user's own color, unless
   * it's the spoiler's white. */
  function pickCustom(el: HTMLInputElement) {
    const hex = parseHex(el.value);
    if (!hex) return;
    customText = `#${hex}`;
    customDone = true;
    if (hex === SPOILER_COLOR) return;
    chatroom.setCustom(hex);
    spoiler = false;
  }

  /** Puts `symbol` in the message where the cursor is (over what's
   * selected), the cursor after it. */
  async function insert(symbol: string) {
    const el = input;
    if (!el) return;
    const start = el.selectionStart ?? text.length;
    const end = el.selectionEnd ?? start;
    const next = text.slice(0, start) + symbol + text.slice(end);
    if (next.length > MAX_LENGTH) return;
    text = next;
    await tick();
    el.focus();
    el.setSelectionRange(start + symbol.length, start + symbol.length);
  }

  // A click outside the faces and pieces closes them.
  $effect(() => {
    if (!symbolsOpen) return;
    const close = (ev: PointerEvent) => {
      if (entry && !entry.contains(ev.target as Node)) symbolsOpen = false;
    };
    window.addEventListener('pointerdown', close);
    return () => window.removeEventListener('pointerdown', close);
  });

  const swatch = (hex: string) => messageColor(hex, darkMode.dark).color ?? 'var(--text)';
</script>

{#snippet chatItem(item: ChatItem)}
  {#if item.type === 'event'}<ChatLine event={item.event} time={roomTime} />{:else}<PresenceLine
      {item}
      time={roomTime}
    />{/if}
{/snippet}

<div class="room">
  {#if roomState === 'out' || roomState === 'entering'}
    <section class="card" aria-labelledby="chat-out-title">
      <div class="card-head">
        <h2 id="chat-out-title">Chat room</h2>
        <span class="spacer"></span>
        {#if chatroom.count > 0}<span class="muted">{chatroom.count} in the room</span>{/if}
        <button onclick={() => gameroom.show('archive')} title="Earlier days of the room, kept here">Archive</button>
      </div>
      {#if view?.note}<p class="note" role="status">{view.note}</p>{/if}
      <p>The gameroom's chat, for everyone logged in to arimaa.com.</p>
      <p class="muted">
        Entering is public: the room shows who comes and goes, and it and every message stay in its archive.
        {#if settings.leaveChatForGames}
          You'll leave it when you play a rated game against a person (not postal) or an event game (Settings).
        {/if}
      </p>
      <div class="actions">
        <button class="primary" onclick={() => chatroom.enter()} disabled={chatroom.busy || roomState === 'entering'}>
          {roomState === 'entering' ? 'Entering…' : 'Enter the chat room'}
        </button>
      </div>
      {#if chatroom.error}<p class="error" role="alert">{chatroom.error}</p>{/if}
    </section>
  {:else}
    <LiveGames />
    <div class="bar">
      <ul class="users" aria-label="In the chat room">
        {#each view?.users ?? [] as u (u)}
          <PlayerChip name={u} player={onlineByName.get(u.toLowerCase()) ?? null} rating={false} />
        {/each}
      </ul>
      <span class="spacer"></span>
      <button
        class="icon"
        aria-pressed={!settings.chatRoomSound}
        aria-label={settings.chatRoomSound ? 'Mute the chat room' : 'Unmute the chat room'}
        title={settings.chatRoomSound
          ? "Mute the chat room (no sound for others' messages)"
          : "Unmute the chat room (a sound for others' messages)"}
        onclick={() => (settings.chatRoomSound = !settings.chatRoomSound)}
        ><Icon name={settings.chatRoomSound ? 'sound' : 'soundOff'} size={16} /></button
      >
      <button onclick={() => gameroom.show('archive')} title="Earlier days of the room, kept here">Archive</button>
      <button
        onclick={() => chatroom.leave()}
        disabled={chatroom.busy}
        title="Leave the chat room (the room shows you going out)">Leave the room</button
      >
    </div>
    {#if view?.note}<p class="note" role="status">{view.note}</p>{/if}
    <div class="middle" bind:clientWidth={middleWidth}>
      <div class="log-box">
        <div class="log" bind:this={log} onscroll={scrolled}>
          <div bind:this={lines}>
            <div class="earlier">
              {#if chatroom.atStart}
                <span>The start of the room's log.</span>
              {:else}
                {#if chatroom.quietTo != null}<span>Nothing said back to {quietDate(chatroom.quietTo)}.</span>{/if}
                <button onclick={() => chatroom.loadEarlier()} disabled={chatroom.earlierBusy}>
                  {chatroom.earlierBusy ? 'Loading…' : 'Load earlier'}
                </button>
              {/if}
              {#if chatroom.earlierError}<span class="error" role="alert">{chatroom.earlierError}</span>{/if}
            </div>
            {#each olderItems as item (itemKey(item))}
              {@render chatItem(item)}
            {/each}
            <!-- Apart, so only new lines are announced. -->
            <div role="log" aria-label="Chat room" aria-live="polite">
              {#each liveItems as item (itemKey(item))}
                {@render chatItem(item)}
              {:else}
                <p class="empty">Nothing said lately.</p>
              {/each}
            </div>
          </div>
        </div>
        {#if chatroom.newBelow > 0}
          <button class="new-below primary" onclick={toEnd}>
            ↓ {chatroom.newBelow} new message{chatroom.newBelow === 1 ? '' : 's'}
          </button>
        {/if}
      </div>
      {#if shownGames.length > 0}
        <!-- A focusable separator, resized with the arrow keys. -->
        <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
        <div
          class="divider"
          role="separator"
          tabindex="0"
          aria-orientation="vertical"
          aria-label="Width of the games beside the chat"
          aria-valuenow={shownWidth}
          aria-valuemin={MIN_WIDTH}
          aria-valuemax={maxWidth}
          title="Drag to resize the games beside the chat (double-click for the default)"
          onpointerdown={dragStart}
          onpointermove={dragMove}
          onpointerup={dragEnd}
          onpointercancel={dragEnd}
          onlostpointercapture={dragEnd}
          ondblclick={() => setWidth(DEFAULT_WIDTH)}
          onkeydown={dividerKey}
        ></div>
        <div class="live-boards" style:width="{shownWidth}px" aria-label="Games shown beside the chat">
          {#each shownGames as preview (preview.gid)}
            <LiveGameBoard {preview} />
          {/each}
        </div>
      {/if}
    </div>
    {#if preview}
      <div class="preview" aria-label="Preview of your message">
        <ChatLine event={preview} time={roomTime} preview />
      </div>
    {/if}
    <form class="say" onsubmit={send}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="color"
        onkeydown={(k) => {
          if (k.key === 'Escape' && picking) {
            k.preventDefault();
            picking = false;
            input?.focus();
          }
        }}
      >
        <button
          type="button"
          class="swatch"
          class:spoiler-swatch={spoiler}
          style:background={spoiler ? undefined : swatch(chatroom.color)}
          onclick={() => {
            picking = !picking;
            customText = `#${chatroom.custom}`;
          }}
          aria-expanded={picking}
          title={spoiler ? 'The next message is a spoiler' : 'Your color'}
          aria-label={spoiler ? 'Color: spoiler, for the next message' : 'Your color'}
        ></button>
        {#if picking}
          <div class="palette" role="listbox" aria-label="Colors">
            <!-- The palette's last slot is the user's own color. -->
            {#each CHAT_PALETTE.slice(0, -1) as hex (hex)}
              <button
                type="button"
                role="option"
                aria-selected={hex === chatroom.color}
                aria-label="#{hex}"
                class="swatch"
                class:on={!spoiler && hex === chatroom.color}
                style:background={swatch(hex)}
                onclick={() => {
                  chatroom.setColor(hex);
                  spoiler = false;
                  picking = false;
                  input?.focus();
                }}
              ></button>
            {/each}
            <button
              type="button"
              role="option"
              aria-selected={chatroom.color === chatroom.custom}
              aria-label="Your own color, #{chatroom.custom}"
              title="Your own color: set it below"
              class="swatch custom-swatch"
              class:on={!spoiler && chatroom.color === chatroom.custom}
              style:background={swatch(chatroom.custom)}
              onclick={() => {
                chatroom.setColor(chatroom.custom);
                spoiler = false;
                customInput?.focus();
                customInput?.select();
              }}
            ></button>
            <div class="custom-option">
              <input
                title="Any color, in hex as on the room's page (#rrggbb)"
                bind:this={customInput}
                bind:value={customText}
                class:bad={customProblem}
                aria-label="Your own color in hex"
                aria-invalid={!!customProblem}
                spellcheck="false"
                autocomplete="off"
                maxlength="7"
                placeholder="#rrggbb"
                oninput={() => {
                  customDone = false;
                  if (customParsed && customParsed !== SPOILER_COLOR) {
                    chatroom.setCustom(customParsed);
                    spoiler = false;
                  }
                }}
                onkeydown={(k) => {
                  if (k.key === 'Enter') {
                    k.preventDefault();
                    customDone = true;
                    if (customProblem) return;
                    picking = false;
                    input?.focus();
                  }
                }}
              />
              <!-- The system's color dialog (GTK's, macOS's, or the
                   browser's), each with a way to type hex. -->
              <label class="choose" title="Choose your own color in the system's color dialog"
                >Choose…<input
                  type="color"
                  value="#{chatroom.custom}"
                  aria-label="Choose your own color"
                  oninput={(ev) => pickCustom(ev.currentTarget)}
                  onchange={(ev) => pickCustom(ev.currentTarget)}
                /></label
              >
            </div>
            {#if customProblem}<p class="custom-problem" role="alert">{customProblem}</p>{/if}
            <button
              type="button"
              role="option"
              aria-selected={spoiler}
              class="spoiler-option"
              class:on={spoiler}
              title="The next message in white, the room's spoiler tag: hidden until clicked here, and until selected on the room's page. Then back to your color."
              onclick={() => {
                spoiler = !spoiler;
                picking = false;
                input?.focus();
              }}><span class="swatch spoiler-swatch" aria-hidden="true"></span> Spoiler (next message)</button
            >
          </div>
        {/if}
      </div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="entry"
        bind:this={entry}
        onkeydown={(k) => {
          if (k.key === 'Escape' && symbolsOpen) {
            k.preventDefault();
            symbolsOpen = false;
            input?.focus();
          }
        }}
      >
        <input
          bind:this={input}
          bind:value={text}
          class:spoiler-input={spoiler}
          placeholder={spoiler ? 'A spoiler, hidden until clicked' : 'Say something to the room (/me for an action)'}
          aria-label="Message"
          autocomplete="off"
          maxlength={MAX_LENGTH}
        />
        <button
          type="button"
          class="symbols-toggle"
          class:on={symbolsOpen}
          onclick={() => (symbolsOpen = !symbolsOpen)}
          aria-expanded={symbolsOpen}
          aria-label="Faces and pieces"
          title="Faces and pieces">🙂</button
        >
        {#if symbolsOpen}
          <div class="symbols" role="group" aria-label="Faces and pieces">
            <div class="faces">
              {#each FACES as f (f.symbol)}
                <button
                  type="button"
                  title={f.symbol}
                  aria-label="{f.name} {f.symbol}"
                  onmousedown={(ev) => ev.preventDefault()}
                  onclick={() => insert(f.symbol)}>{f.emoji}</button
                >
              {/each}
            </div>
            <div class="pieces">
              {#each PIECE_SYMBOLS as p (p.symbol)}
                <button
                  type="button"
                  title="{p.color} {p.piece} {p.symbol}"
                  aria-label="{p.color} {p.piece} {p.symbol}"
                  onmousedown={(ev) => ev.preventDefault()}
                  onclick={() => insert(p.symbol)}
                  ><svg viewBox="0 0 {SQ} {SQ}" aria-hidden="true"
                    ><PieceGlyph
                      piece={{ color: p.color, kind: p.piece }}
                      {theme}
                      flipped={p.color === 'silver'}
                    /></svg
                  ></button
                >
              {/each}
            </div>
          </div>
        {/if}
      </div>
      <button type="submit" class="primary" disabled={!text.trim()}>Send</button>
    </form>
    {#if chatroom.error}<p class="error" role="alert">{chatroom.error}</p>{/if}
  {/if}
</div>

<style>
  .room {
    display: flex;
    flex-direction: column;
    gap: 10px;
    height: calc(100vh - 120px);
    min-height: 300px;
  }
  .room > .card {
    align-self: stretch;
  }
  .muted {
    color: var(--muted);
    font-size: 13px;
  }
  .note {
    margin: 0;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 13px;
  }
  .error {
    margin: 0;
    color: var(--warn);
    font-size: 13px;
  }
  .actions {
    margin-top: 10px;
  }
  .bar {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }
  .users {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  /* The log, with the live game shown small beside it. */
  .middle {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  /* Dragged to set the boards' width. */
  .divider {
    flex: none;
    width: 10px;
    margin: 0 1px;
    border-radius: 3px;
    cursor: col-resize;
    touch-action: none;
  }
  .divider::after {
    content: '';
    display: block;
    width: 2px;
    height: 100%;
    margin: 0 auto;
    border-radius: 1px;
  }
  .divider:hover::after,
  .divider:active::after,
  .divider:focus-visible::after {
    background: var(--border);
  }
  .divider:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  /* The boards beside the log scroll apart from the page and the log. */
  .live-boards {
    flex: none;
    display: grid;
    /* As many across as fit, but no empty columns: a lone board takes the width. */
    grid-template-columns: repeat(auto-fit, minmax(min(190px, 100%), 1fr));
    align-content: start;
    gap: 14px;
    min-height: 0;
    overflow-x: hidden;
    overflow-y: auto;
    overscroll-behavior: contain;
    /* Room for the scrollbar beside the boards, not over them. */
    scrollbar-gutter: stable;
  }
  .log-box {
    position: relative;
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .new-below {
    position: absolute;
    bottom: 10px;
    left: 50%;
    transform: translateX(-50%);
    padding: 3px 12px;
    border-radius: 14px;
    font-size: 12px;
    white-space: nowrap;
    box-shadow: 0 2px 8px rgb(0 0 0 / 0.3);
  }
  .log {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--panel);
    font-size: var(--chat-font);
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .earlier {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding-bottom: 6px;
    color: var(--muted);
    font-size: 12px;
  }
  .say {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .entry {
    position: relative;
    flex: 1;
    display: flex;
  }
  .say input {
    flex: 1;
    padding-right: 34px;
    font-size: var(--chat-font);
  }
  .symbols-toggle {
    position: absolute;
    top: 50%;
    right: 3px;
    transform: translateY(-50%);
    width: 28px;
    height: 26px;
    padding: 0;
    border: none;
    border-radius: 6px;
    background: none;
    font-size: 17px;
    line-height: 1;
    filter: grayscale(0.7);
    opacity: 0.8;
  }
  .symbols-toggle:hover,
  .symbols-toggle.on {
    filter: none;
    opacity: 1;
    background: var(--hover);
  }
  .symbols {
    position: absolute;
    bottom: calc(100% + 6px);
    right: 0;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--panel);
    box-shadow: 0 4px 14px rgb(0 0 0 / 0.2);
  }
  .faces {
    display: grid;
    grid-template-columns: repeat(7, 32px);
    gap: 4px;
  }
  .pieces {
    display: grid;
    grid-template-columns: repeat(6, 32px);
    gap: 4px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }
  .symbols button {
    width: 32px;
    height: 32px;
    padding: 2px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    font-size: 20px;
    line-height: 1;
  }
  .symbols button:hover,
  .symbols button:focus-visible {
    border-color: var(--border);
    background: var(--hover);
  }
  .symbols svg {
    width: 100%;
    height: 100%;
  }
  .preview {
    padding: 4px 10px;
    border: 1px dashed var(--border);
    border-radius: 8px;
    background: var(--panel);
    font-size: var(--chat-font);
    line-height: 1.45;
    overflow-wrap: anywhere;
    max-height: 7.5em;
    overflow-y: auto;
  }
  .say input.spoiler-input {
    border-style: dashed;
  }
  .swatch.spoiler-swatch {
    display: inline-block;
    flex: none;
    background: var(--muted);
    border: 1px dashed var(--text);
    vertical-align: middle;
  }
  .spoiler-option {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 6px;
    font-size: 12px;
    white-space: nowrap;
  }
  .custom-swatch {
    box-shadow: inset 0 0 0 2px var(--panel);
    border-style: dashed;
    border-color: var(--text);
  }
  .custom-option {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
  }
  .custom-option input {
    flex: 1;
    min-width: 0;
    padding: 2px 6px;
    font-family: ui-monospace, monospace;
    font-size: 12px;
  }
  .choose {
    position: relative;
    flex: none;
    padding: 2px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    cursor: pointer;
    white-space: nowrap;
  }
  .choose:hover {
    background: var(--hover);
  }
  .choose:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  /* The color input opens the dialog; the label is what shows. */
  .choose input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    opacity: 0;
    padding: 0;
    border: none;
    cursor: pointer;
  }
  .custom-option input.bad {
    border-color: var(--warn);
  }
  .custom-problem {
    grid-column: 1 / -1;
    margin: 0;
    color: var(--warn);
    font-size: 11px;
  }
  .spoiler-option.on {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .color {
    position: relative;
  }
  .swatch {
    width: 22px;
    height: 22px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 50%;
  }
  .swatch.on {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .palette {
    position: absolute;
    bottom: 30px;
    left: 0;
    z-index: 2;
    display: grid;
    grid-template-columns: repeat(6, 22px);
    gap: 6px;
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--panel);
    box-shadow: 0 4px 14px rgb(0 0 0 / 0.2);
  }
</style>
