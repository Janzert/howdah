// The live games shown small beside the chat room's log: any number of
// arimaa.com games, each followed on a session of its own with no board
// (one viewer seat, as watching it on a board takes). A game that already
// has a board is shown from that board's session instead, taking no seat.
// The lobby leaves the previews' own sessions out of its open boards, and
// Watch on a shown game turns its session into a board (`release`). Moves
// are animated as on a board (`model`), except while the lobby is hidden,
// when they jump to each new position instead.
import { BoardModel } from '@howdah/board/board/boardModel.svelte';
import { api, apiFor, errorMessage } from '../api';
import type { SessionId } from '../bindings/SessionId';
import type { SessionUpdate } from '../bindings/SessionUpdate';
import type { SessionView } from '../bindings/SessionView';
import type { WatchView } from '../bindings/WatchView';
import { onEvery } from '../events';
import { gameroom } from './store.svelte';

/** Where the previews' own sessions are noted, so a lobby that reloads
 * (the browser preview) closes the ones it left behind. Once a single id,
 * now a JSON list; both are read. */
const SESSION_KEY = 'chat.previewSession';

/** One game shown small. */
export class GamePreview {
  /** The game shown, by its gameroom id. */
  readonly gid: string;
  /** The session it's shown from, once there is one. */
  session = $state<SessionId | null>(null);
  /** Whether that session is the preview's own (closed with it), rather
   * than a board's. */
  owned = $state(false);
  view = $state<SessionView | null>(null);
  /** When `view` arrived (`performance.now()`), for its clocks. */
  at = $state(0);
  watch = $state<WatchView | null>(null);
  /** The pieces as shown, played from one update to the next. */
  model = new BoardModel();
  opening = $state(false);
  error = $state<string | null>(null);

  /** Whether `view` came from the current session (not one kept from the
   * board it was shown from before). */
  #fresh = false;
  /** Bumped by every open and close, so a slow open that's been
   * overtaken closes what it opened. */
  #generation = 0;
  #closed = false;
  readonly #owner: LivePreviews;

  constructor(gid: string, owner: LivePreviews) {
    this.gid = gid;
    this.#owner = owner;
  }

  /** The preview's own session, for the lobby to leave out of its boards. */
  get ownSession(): SessionId | null {
    return this.owned ? this.session : null;
  }

  /** Follows the game: from a board's session showing it, or else on one
   * of its own. `keep` leaves the position shown until the new session's
   * arrives. */
  async open(keep: boolean) {
    const generation = ++this.#generation;
    this.session = null;
    this.owned = false;
    this.watch = null;
    this.#fresh = false;
    if (!keep) this.view = null;
    this.opening = true;
    this.error = null;
    try {
      const existing = await api.gameroomGameSession(this.gid).catch(() => null);
      if (generation !== this.#generation) return;
      if (existing != null) {
        await this.#show(existing, false, keep);
        return;
      }
      const id = await api.openSession();
      if (generation !== this.#generation) {
        void api.closeSession(id).catch(() => {});
        return;
      }
      this.session = id;
      this.owned = true;
      this.#owner.noteSessions();
      await apiFor(id).openGameroomGame(this.gid);
      if (generation !== this.#generation) return;
      await this.#show(id, true, keep);
    } catch (e) {
      if (generation !== this.#generation) return;
      this.error = errorMessage(e);
      if (this.owned && this.session != null) void api.closeSession(this.session).catch(() => {});
      this.session = null;
      this.owned = false;
      this.#owner.noteSessions();
    } finally {
      if (generation === this.#generation) this.opening = false;
    }
  }

  async #show(id: SessionId, owned: boolean, kept: boolean) {
    this.session = id;
    this.owned = owned;
    const a = apiFor(id);
    const [view, watch] = await Promise.all([a.getState(), a.watchStatus()]);
    if (this.session !== id) return;
    // An event may have brought a newer view meanwhile; a kept one is the
    // old session's.
    if (!this.view || (kept && !this.#fresh)) {
      this.view = view;
      this.at = performance.now();
      this.model.jump(view.position.pieces);
    }
    this.watch ??= watch;
  }

  update(u: SessionUpdate) {
    const first = this.view == null || !this.#fresh;
    this.#fresh = true;
    this.view = u.view;
    this.at = performance.now();
    const pieces = u.view.position.pieces;
    if (first || document.hidden) this.model.jump(pieces);
    else {
      for (const m of u.earlier) this.model.apply(m.pieces, m.animation);
      this.model.apply(pieces, u.animation, {}, u.animationBudgetMs);
    }
  }

  /** The sessions open now are `open`: if the board it was shown from
   * closed, a game still being played goes on here on a session of its
   * own, the position kept meanwhile, and a finished one stays on its
   * final position until it's hidden; otherwise the preview goes. */
  sessionsChanged(open: SessionId[]) {
    if (this.session == null || open.includes(this.session)) return;
    if (!this.owned && this.view?.result) {
      this.session = null;
      this.#owner.noteSessions();
      return;
    }
    const live = gameroom.games?.live.some((g) => g.gid === this.gid) ?? true;
    if (!this.owned && live) void this.open(true);
    else void this.#owner.close(this.gid);
  }

  /** Stops following the game, closing its own session (its seat). */
  async close() {
    if (this.#closed) return;
    this.#closed = true;
    this.#generation++;
    const own = this.ownSession;
    this.session = null;
    this.owned = false;
    if (own != null) await api.closeSession(own).catch(() => {});
  }

  /** Hands its own session `id` over to become a board: it's still shown
   * here, but no longer closed with the preview. */
  release(id: SessionId): boolean {
    if (this.session !== id || !this.owned) return false;
    this.owned = false;
    return true;
  }
}

class LivePreviews {
  /** The games shown, in the order they were opened (the chat room sorts
   * them by the live list). */
  items = $state<GamePreview[]>([]);

  #started = false;

  /** The preview of game `gid`, if it's shown. */
  get(gid: string): GamePreview | undefined {
    return this.items.find((p) => p.gid === gid);
  }

  /** Whether session `id` is a preview's own (not a board). */
  owns(id: SessionId): boolean {
    return this.items.some((p) => p.ownSession === id);
  }

  /** Follows the sessions' events; once. Sessions left by an earlier
   * lobby are closed. */
  start() {
    if (this.#started) return;
    this.#started = true;
    try {
      const raw = localStorage.getItem(SESSION_KEY);
      const parsed: unknown = raw ? JSON.parse(raw) : [];
      const left = Array.isArray(parsed) ? parsed : [parsed];
      for (const id of left) if (typeof id === 'number' && id) void api.closeSession(id).catch(() => {});
    } catch {
      /* nothing to close */
    }
    this.noteSessions();
    const find = (id: SessionId | null) => (id == null ? undefined : this.items.find((p) => p.session === id));
    void onEvery('game://changed', (u, id) => find(id)?.update(u));
    // An animation the hidden page left half played is skipped.
    document.addEventListener('visibilitychange', () => {
      if (document.hidden) return;
      for (const p of this.items) if (p.view && p.model.animating) p.model.jump(p.view.position.pieces);
    });
    void onEvery('gameroom://watch', (w, id) => {
      const p = find(id);
      if (p) p.watch = w;
    });
    void onEvery('sessions://changed', (s) => {
      for (const p of [...this.items]) p.sessionsChanged(s.sessions);
    });
  }

  /** Shows game `gid`, or hides it if it's shown. */
  async toggle(gid: string) {
    if (this.get(gid)) return this.close(gid);
    const p = new GamePreview(gid, this);
    this.items.push(p);
    await p.open(false);
  }

  /** Hides game `gid`, closing its own session (its seat). */
  async close(gid: string) {
    const p = this.get(gid);
    if (!p) return;
    this.items = this.items.filter((q) => q !== p);
    await p.close();
    this.noteSessions();
  }

  /** Hides every game. */
  async closeAll() {
    const all = this.items;
    this.items = [];
    await Promise.all(all.map((p) => p.close()));
    this.noteSessions();
  }

  /** Hands a preview's own session `id` over to become a board. */
  release(id: SessionId) {
    if (this.items.some((p) => p.release(id))) this.noteSessions();
  }

  /** Notes the previews' own sessions, for a reloaded lobby to close. */
  noteSessions() {
    const ids = this.items.map((p) => p.ownSession).filter((id) => id != null);
    try {
      if (ids.length === 0) localStorage.removeItem(SESSION_KEY);
      else localStorage.setItem(SESSION_KEY, JSON.stringify(ids));
    } catch {
      /* only the leftover check misses it */
    }
  }
}

export const livePreviews = new LivePreviews();
