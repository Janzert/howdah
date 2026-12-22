<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { analysisEngine, barEval, budgetSeconds, earlierEval, engineForSource, pvMoves } from './lib/analysis';
  import AnalysisPanel from './lib/AnalysisPanel.svelte';
  import { api, errorMessage, isDocked, session } from './lib/api';
  import { ANALYSIS_FILTERS, analysisFileName, chooseSavePath, download, nativeFiles } from './lib/files';
  import type { AnalysisLine } from './lib/bindings/AnalysisLine';
  import type { AnalysisMode } from './lib/bindings/AnalysisMode';
  import type { AnalysisView } from './lib/bindings/AnalysisView';
  import { setAppearance, setChatFontSize } from './lib/appearance';
  import { requestAttention, setTitle } from './lib/attention';
  import type { Color } from './lib/bindings/Color';
  import type { EngineSpec } from './lib/bindings/EngineSpec';
  import type { MatchSpec } from './lib/bindings/MatchSpec';
  import type { SessionView } from './lib/bindings/SessionView';
  import type { Square } from './lib/bindings/Square';
  import type { TestView } from './lib/bindings/TestView';
  import Board from '@howdah/board/board/Board.svelte';
  import { type AnimHooks, BoardModel } from '@howdah/board/board/boardModel.svelte';
  import { nextTick, turnTimeLeft } from '@howdah/board/clock';
  import { ticksFor } from './lib/clockTicks';
  import { barProps } from './lib/playerBar';
  import { gameInfoParts, gameLink } from './lib/gameInfo';
  import MetaLine from './lib/MetaLine.svelte';
  import EnginePanel from './lib/EnginePanel.svelte';
  import EnginesDialog from './lib/EnginesDialog.svelte';
  import EvalBar from './lib/EvalBar.svelte';
  import GameEndDialog from './lib/GameEndDialog.svelte';
  import HelpDialog from './lib/HelpDialog.svelte';
  import { registerApp } from './lib/devHooks';
  import { on } from './lib/events';
  import MoveList from './lib/MoveList.svelte';
  import CommentBox from './lib/CommentBox.svelte';
  import ExplorerPanel from './lib/ExplorerPanel.svelte';
  import NewGameDialog from './lib/NewGameDialog.svelte';
  import PositionEditor from './lib/editor/PositionEditor.svelte';
  import PuzzlePanel from './lib/PuzzlePanel.svelte';
  import RetroPanel from './lib/RetroPanel.svelte';
  import type { PuzzleGroupView } from './lib/bindings/PuzzleGroupView';
  import { markSolved, nextPuzzle } from './lib/puzzles';
  import type { PositionSpec } from './lib/bindings/PositionSpec';
  import ChatPanel from './lib/ChatPanel.svelte';
  import GameComments from './lib/GameComments.svelte';
  import CloseWindowDialog from './lib/CloseWindowDialog.svelte';
  import PlayerBar from '@howdah/board/PlayerBar.svelte';
  import GameLimits from './lib/GameLimits.svelte';
  import RecordDialog from './lib/RecordDialog.svelte';
  import { justEnded } from './lib/result';
  import { settings, type HoverInput } from './lib/settings.svelte';
  import { shortcutFor, type ShortcutId } from './lib/shortcuts';
  import {
    play,
    setBoardSounds,
    setMuted,
    setThemeSounds,
    setVolume,
    type SoundName,
    unlockOnInteraction,
  } from '@howdah/board/sound';
  import { findTheme } from '@howdah/board/theme';
  import TurnBar from './lib/TurnBar.svelte';
  import TurnActions from './lib/TurnActions.svelte';
  import { rememberSetup, setupKey } from './lib/setupPresets';
  import EvalGraph from './lib/EvalGraph.svelte';
  import type { GameroomGames } from './lib/bindings/GameroomGames';
  import type { WatchView } from './lib/bindings/WatchView';
  import WatchPanel from './lib/WatchPanel.svelte';
  import { myTurn, newOpponentChat, watchSounds } from './lib/gameroom';
  import { countNext, pickNext } from './lib/nextGame';
  import { OpenGames } from './lib/openGames.svelte';
  import { boardTitle, testGameLabel, waitsOnUser } from './lib/windowList';
  import { type GameNumber, nextGameAfter } from './lib/tests';
  import { askLobby, lobbyKey } from './lib/frames';
  import Icon, { type IconName } from './lib/Icon.svelte';
  import type { NodeId } from './lib/bindings/NodeId';
  import { type BoardLoading, followBoardLoading, readBoardLoading } from './lib/boardLoading';
  import {
    closeThisBoard,
    dockWindow,
    guardClose,
    openBoard,
    popOut,
    rememberSize,
    showBoard,
    showLobby,
    takeHandOff,
    type BoardSound,
  } from './lib/windows';

  function pref(key: string): string | null {
    try {
      return localStorage.getItem(key);
    } catch {
      return null;
    }
  }
  function savePref(key: string, value: string) {
    try {
      localStorage.setItem(key, value);
    } catch {
      /* preference just won't persist */
    }
  }

  const model = new BoardModel();
  let view = $state<SessionView | null>(null);
  const theme = $derived(findTheme(settings.board, settings.pieces));
  let flipped = $state(pref('flipped') === '1');
  let message = $state<string | null>(null);
  /** An engine's move that arrived while the user was looking elsewhere
   * (`3s ed7s …`), until they go back to the live game. */
  let missedMove = $state<string | null>(null);
  let record = $state<string | null>(null);
  let showNewGame = $state(false);
  let showEngines = $state(false);
  let showHelp = $state(false);
  /** The question asked before closing the window, while it's open. */
  let closing = $state<{ reason: string; confirm: string; answer: (close: boolean) => void } | null>(null);
  /** The arimaa.com game this session follows, if any. */
  let watch = $state<WatchView | null>(null);
  /** The lobby's lists, from its poll. */
  let lobbyLists = $state<GameroomGames | null>(null);
  /** The other game windows, for Next game. */
  const games = new OpenGames();
  /** What waits in the lobby: invitations to the user and their postal
   * games waiting on their move without a window. */
  const lobbyWaiting = $derived.by(() => {
    const g = lobbyLists;
    if (!g) return 0;
    const open = games.openGids();
    const invitations = g.invitations.filter((i) => i.incoming).length;
    return invitations + g.mine.filter((m) => m.postal && myTurn(m, g.user) && !open.has(m.gid)).length;
  });
  /** How many other games wait on the user's move (Next game). */
  const nextCount = $derived(countNext(session!, games.waiting(), lobbyLists, games.openGids()));
  /** A match without a human side (a test's game, a watched arimaa.com
   * game, engine against engine): no Next game button, except a test's
   * game's, which goes to the test's next game. */
  const spectating = $derived(
    view?.players != null && view.players.gold.kind !== 'human' && view.players.silver.kind !== 'human',
  );
  // The game-end dialog waits for the final move's animation.
  let gameEndPending = $state(false);
  let showGameEnd = $state(false);
  // The your-turn sound waits for the opponent's move to be shown.
  let yourTurnPending = $state(false);
  // The game-end sound waits for the final move too, with the dialog.
  let gameEndSound: SoundName | null = null;
  const handOff = takeHandOff();
  /** Set while the board waits for its game (one opened before it loaded),
   * or with the error if loading failed. */
  let loading = $state<BoardLoading | null>(session != null ? readBoardLoading(session) : null);
  $effect(() => (session != null ? followBoardLoading(session, (l) => (loading = l)) : undefined));
  /** The last match started from the new-game dialog, for a rematch. */
  let lastSpec = $state<MatchSpec | null>(handOff?.spec ?? null);
  /** The position editor's starting position while it's open: the window
   * shows the editor instead of its game until a game starts from it. */
  let editing = $state<PositionSpec | null>(handOff?.editor ?? null);
  /** Following an engine test (opened from its Follow): when a game ends,
   * the window moves on to the test's newest game without a window. */
  let following = $state(handOff?.follow ?? false);
  /** This board's own sound setting (the app's sound setting still rules). */
  let boardSound = $state<BoardSound>(handOff?.sound ?? 'all');
  /** While following, why the next game hasn't opened yet. */
  let followWait = $state<string | null>(null);
  /** The edited position the new-game dialog starts from. */
  let playFrom = $state<PositionSpec | null>(null);
  let engines = $state<EngineSpec[]>([]);
  /** The latest analysis update. */
  let analysis = $state<AnalysisView | null>(null);
  let messageTimer: ReturnType<typeof setTimeout> | undefined;

  // Clock ticking: views carry elapsed time at send; count on from arrival.
  let receivedAt = $state(performance.now());
  let now = $state(performance.now());
  $effect(() => {
    const clock = view?.clock;
    if (!clock?.running) return;
    // Fractions of a second show tenths, so they need a quicker tick.
    const fractional = clock.gold?.fractional || clock.silver?.fractional;
    const timer = setInterval(() => (now = performance.now()), fractional ? 50 : 200);
    return () => clearInterval(timer);
  });

  /** Which puzzle the board was last turned for. */
  let shownPuzzle = '';
  /** The side whose mistakes the board was last turned for. */
  let retroSide: Color | null = null;

  // Bumped when a new match starts, to clear the engine output panel.
  let matchKey = $state(0);
  let matchSig = '';

  function setView(v: SessionView) {
    const test = v.testGame ? `|${v.testGame.test} ${v.testGame.pair}.${v.testGame.game}` : '';
    const sig = v.players ? `${v.players.gold.name}|${v.players.silver.name}${test}` : '';
    if (sig !== matchSig || (v.players && v.moves.length === 0 && (view?.moves.length ?? 0) > 0)) {
      matchKey++;
      if (settings.humanAtBottom) {
        const side = loneHuman(v);
        if (side) flipped = side === 'silver';
      }
    }
    matchSig = sig;
    // A puzzle, as it opens (also in a new window's first view), puts the
    // solver at the bottom.
    const puzzleSig = v.puzzle ? `${v.puzzle.id}|${v.puzzle.title}|${v.puzzle.question}` : '';
    if (puzzleSig && puzzleSig !== shownPuzzle) {
      flipped = v.puzzle!.solver === 'silver';
      // The list, for Next puzzle (the backend keeps it once fetched).
      if (v.puzzle!.id && puzzleGroups.length === 0) {
        api
          .puzzleList()
          .then((g) => (puzzleGroups = g))
          .catch(() => {});
      }
    }
    shownPuzzle = puzzleSig;
    // The side learning from its mistakes at the bottom, as they start.
    if (v.retro && v.retro.side !== retroSide) flipped = v.retro.side === 'silver';
    retroSide = v.retro?.side ?? null;
    view = v;
    receivedAt = performance.now();
    now = receivedAt;
  }

  /** The only human side in a match, if there's exactly one. */
  function loneHuman(v: SessionView): Color | null {
    if (!v.players) return null;
    const gold = v.players.gold.kind === 'human';
    const silver = v.players.silver.kind === 'human';
    return gold === silver ? null : gold ? 'gold' : 'silver';
  }

  async function reloadEngines() {
    engines = await api.listEngines();
  }

  async function startGame(spec: MatchSpec): Promise<string | null> {
    try {
      const free =
        spec.gold.kind === 'human' && spec.silver.kind === 'human' && !spec.goldTimeControl && !spec.silverTimeControl;
      await (free ? (spec.start ? api.newGameFrom(spec.start) : api.newGame()) : api.startMatch(spec));
      lastSpec = free ? null : spec;
      if (!free) play('gameStart');
      editing = null;
      return null;
    } catch (e) {
      return errorMessage(e);
    }
  }

  /** The same game again: the last match while one is on, else free play. */
  function rematch(): Promise<string | null> {
    if (view?.players && lastSpec) return startGame(lastSpec);
    const human = { kind: 'human' } as const;
    return startGame({ gold: human, silver: human, goldTimeControl: null, silverTimeControl: null, takebacks: false });
  }

  const swappedSpec = $derived.by((): MatchSpec | null => {
    if (!view?.players || !lastSpec) return null;
    const s = lastSpec;
    const swapped = {
      gold: s.silver,
      silver: s.gold,
      goldTimeControl: s.silverTimeControl,
      silverTimeControl: s.goldTimeControl,
      takebacks: s.takebacks,
      start: s.start,
    };
    return JSON.stringify(swapped) === JSON.stringify(s) ? null : swapped;
  });

  $effect(() => {
    if (!view?.result) {
      // A new game (or going back) drops an announcement not yet made.
      gameEndPending = false;
      showGameEnd = false;
      gameEndSound = null;
    } else if (gameEndPending && !model.animating) {
      gameEndPending = false;
      showGameEnd = true;
      if (gameEndSound) play(gameEndSound);
      gameEndSound = null;
    }
  });

  $effect(() => {
    if (yourTurnPending && !model.animating) {
      yourTurnPending = false;
      play('yourTurn');
    }
  });

  // Low-time ticks while a human's clock runs (or, by the setting, either
  // clock in a game without a human here), at the times in TICK_TIMES_MS
  // once half the turn is gone.
  $effect(() => {
    const clock = view?.clock;
    const side = clock?.running;
    const players = view?.players;
    if (!clock || !side || view?.result || !players || !ticksFor(players, side, settings.spectatorTicks)) return;
    const arrived = receivedAt;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const schedule = (lastTick?: number) => {
      const left = turnTimeLeft(clock, performance.now() - arrived);
      const tick = nextTick(left, clock.turnAllowanceMs, lastTick);
      if (tick == null) return;
      timer = setTimeout(() => {
        play('tick');
        schedule(tick);
      }, left - tick);
    };
    schedule();
    return () => clearTimeout(timer);
  });

  $effect(() => savePref('flipped', flipped ? '1' : '0'));
  $effect(() => setAppearance(settings.appearance));
  $effect(() => setChatFontSize(settings.chatFontSize));
  $effect(() => setMuted(!settings.sound || boardSound === 'muted'));
  $effect(() => setBoardSounds(boardSound === 'all'));
  $effect(() => setVolume(settings.volume));
  $effect(() => setThemeSounds(theme.sounds ?? {}, theme.soundVariation));
  $effect(() => model.setBaseSpeed(settings.stepMs));
  $effect(() => {
    api.setContinueTurns(settings.continueTurns).catch(() => {});
  });
  $effect(() => {
    api.setDefaultSetup(settings.defaultSetup).catch(() => {});
  });
  $effect(() => {
    const engine = analysisEngine(engines, settings.analysisEngine)?.id ?? null;
    api.setAnalysisSource(settings.analysisSource, engine).catch(() => {});
  });
  // The board starts in the mode and with the time last chosen; after
  // that the panel changes them (another window's choice doesn't move an
  // engine running here).
  $effect(() => {
    const [mode, minutes] = untrack(() => [settings.analysisMode, settings.analysisMinutes] as const);
    api.setAnalysisMode(mode, budgetSeconds(minutes), false).catch(() => {});
  });
  // A running engine's source becomes the one shown by default, once as it
  // starts (a source picked while it runs stops it, and stays picked).
  let syncedRun = '';
  $effect(() => {
    const engine = view?.analysisEngine;
    const source = engine != null ? view!.shownSource : null;
    if (source == null) {
      syncedRun = '';
      return;
    }
    if (`${engine}|${source}` === syncedRun) return;
    syncedRun = `${engine}|${source}`;
    if (source !== untrack(() => settings.analysisSource)) settings.analysisSource = source;
  });

  function flash(text: string) {
    message = text;
    clearTimeout(messageTimer);
    messageTimer = setTimeout(() => (message = null), 3500);
  }

  /** Runs a command, showing any error. Returns whether it succeeded. */
  async function run(p: Promise<unknown>): Promise<boolean> {
    try {
      await p;
      return true;
    } catch (e) {
      flash(errorMessage(e));
      return false;
    }
  }

  if (import.meta.env.DEV) registerApp({ state: () => view, message: () => message, analysis: () => analysis, model });

  onMount(() => {
    unlockOnInteraction();
    const unlisten = on('game://changed', (u) => {
      const prev = view;
      // A puzzle, or a move tried at a mistake, says how it went in its
      // panel, not the game-end dialog.
      const ended = justEnded(prev, u.view) && !u.view.puzzle && !u.view.retro;
      puzzleChanged(prev, u.view);
      retroChanged(prev, u.view);
      const setupCommitted =
        view != null && view.phase === 'setup' && u.view.ply > view.ply && u.animation.length === 0;
      setView(u.view);
      // Moves that came in together queue up one after another, as moves
      // the board falls behind on do.
      const hooks = animHooks(u.view.turn != null);
      for (const m of u.earlier) model.apply(m.pieces, m.animation, hooks);
      if (u.animationFrom) model.replay(u.animationFrom, u.view.position.pieces, u.animation, hooks);
      else model.apply(u.view.position.pieces, u.animation, hooks, u.animationBudgetMs, u.animationTogether);
      if (ended) {
        // Whose result it is: the lone human's, or a test's engine under test.
        const side = loneHuman(u.view) ?? u.view.testGame?.tested;
        const sound =
          u.view.result?.reason === 'timeout' ? 'timeout' : side && u.view.result?.winner !== side ? 'loss' : 'win';
        // A hidden window doesn't animate until it's shown, so it plays now.
        if (document.hidden) play(sound);
        else gameEndSound = sound;
        gameEndPending = true;
      }
      const awaitsUser =
        prev != null && u.view.moves.length > prev.moves.length && !u.view.result && awaitsHumanAgainstEngine(u.view);
      if (awaitsUser) requestAttention();
      // The your-turn sound is for a user who doesn't see the move come
      // in: here, with the window in the background (away from the live
      // position, below). An opponent's setup counts as a move.
      if (awaitsUser && !document.hasFocus()) {
        // After the move's animation, unless the window is hidden, where
        // animations wait until it's shown again.
        if (document.hidden) play('yourTurn');
        else yourTurnPending = true;
      } else if (setupCommitted) play('setupDone');
      const takeback = u.view.takeback;
      if (takeback && !prev?.takeback && watch?.side != null && takeback.by !== watch.side) play('notification');
      if (!awayFromLive(u.view)) {
        // Back at the live position after missing a move: show it being
        // played, unless this update already animated it.
        if (missedMove && u.animation.length === 0) replayShownMove();
        missedMove = null;
      } else if (prev && u.view.liveMove && u.view.liveMove !== prev.liveMove && movedByOpponent(u.view)) {
        missedMove = u.view.liveMove;
        // Only a player is asked to come back ("Your move"), not a spectator.
        if (loneHuman(u.view)) {
          play('yourTurn');
          requestAttention();
        } else play('lastStep');
      }
    });
    const unlistenAnalysis = on('analysis://update', (u) => (analysis = u));
    const unlistenWatch = on('gameroom://watch', (w) => {
      const chat = newOpponentChat(watch, w);
      for (const sound of watchSounds(watch, w)) play(sound);
      watch = w.state === 'stopped' ? null : w;
      if (chat.length > 0) requestAttention('New chat');
    });
    const unlistenLobby = on('gameroom://lobby', lobbyGames);
    const unlistenStatus = on('gameroom://status', (s) => {
      if (!s.username) lobbyLists = null;
    });
    const unlistenTourney = on('tourney://changed', (u) => {
      const shown = view?.testGame;
      if (shown && (u.test?.id === shown.test || u.game?.test === shown.test)) {
        const seen = [...(testNext ? [testNext] : []), ...(u.game ? [u.game] : []), ...(u.test?.running ?? [])];
        testNext = nextGameAfter(shown, seen);
      }
      if (following && followWait && u.test && u.test.id === view?.testGame?.test) {
        if (u.test.running.length > 0) void followNext();
        else followWait = waitText(u.test);
      }
    });
    void guardClose(
      () => closeWarning?.reason ?? null,
      (reason) =>
        new Promise((answer) => {
          closing = { reason, confirm: closeWarning?.confirm ?? 'Close', answer };
        }),
    );
    api.watchStatus().then((w) => (watch = w));
    api.gameroomLastGames().then((g) => g && lobbyGames(g));
    api.getState().then((v) => {
      setView(v);
      model.snap(v.position.pieces);
    });
    reloadEngines();
    // The lobby's Engines dialog may have changed them.
    window.addEventListener('focus', reloadEngines);
    const stopFollowing = games.follow();
    void rememberSize();
    return () => {
      stopFollowing();
      window.removeEventListener('focus', reloadEngines);
      unlisten.then((f) => f());
      unlistenAnalysis.then((f) => f());
      unlistenWatch.then((f) => f());
      unlistenLobby.then((f) => f());
      unlistenStatus.then((f) => f());
      unlistenTourney.then((f) => f());
    };
  });

  /** Following a test: opens its newest running game without a window
   * here (the backend picks, so windows following one test take
   * different games), or waits for one to start. */
  async function followNext() {
    const id = view?.testGame?.test;
    if (!id || followBusy) return;
    followBusy = true;
    try {
      // Starts the daemon's events coming, for the wait.
      await api.tourneyStatus();
      if (await api.followTourneyTest(id)) followWait = null;
      else followWait = waitText((await api.tourneyTest(id)).test);
    } catch (e) {
      followWait = errorMessage(e);
    }
    followBusy = false;
  }
  let followBusy = false;

  /** The shown test game's successor: the test's next game started
   * after it, running or finished (Next game). */
  let testNext = $state<GameNumber | null>(null);
  const testGameKey = $derived(
    view?.testGame ? `${view.testGame.test} ${view.testGame.pair}.${view.testGame.game}` : '',
  );
  $effect(() => {
    const key = testGameKey;
    const shown = untrack(() => view?.testGame);
    testNext = null;
    if (!shown) return;
    void (async () => {
      try {
        // Starts the daemon's events coming, to keep it up to date.
        await api.tourneyStatus();
        const d = await api.tourneyTest(shown.test);
        if (key === testGameKey) testNext = nextGameAfter(shown, [...d.games, ...d.test.running]);
      } catch {
        /* no daemon: nothing to go to */
      }
    })();
  });

  /** Shows the test's next game in this board. */
  function nextTestGame() {
    const t = view?.testGame;
    if (!t) return;
    if (!testNext) flash('No later game in this test yet');
    else void run(api.openTourneyGame(t.test, testNext.pair, testNext.game));
  }

  const waitText = (t: TestView) =>
    t.status === 'finished' ? 'The test has finished.' : "Waiting for the test's next game…";

  /** Keeps the lobby's lists, for the Lobby button and Next game. The
   * lobby announces what's new; this window's game has its own alerts. */
  function lobbyGames(g: GameroomGames) {
    lobbyLists = g;
  }

  /** Shows the next game waiting on the user's move: another board (a
   * panel in the lobby or a window), else a postal game from the lobby's
   * lists, on a new board. */
  async function nextGame() {
    if (view?.testGame) return nextTestGame();
    const next = pickNext(session!, games.waiting(), lobbyLists, games.openGids());
    if (!next) {
      flash('No other game waits on your move');
      return;
    }
    if (next.kind === 'window') {
      await showBoard(next.session);
      return;
    }
    const { gid, side } = next;
    await openBoard((a) => a.playGameroomGame(gid, side), undefined, 'Taking your seat on arimaa.com…').catch((e) =>
      flash(errorMessage(e)),
    );
  }

  // The title names the game, and says when it waits on the user.
  $effect(() => {
    if (editing) {
      void setTitle('Position editor – Howdah');
      return;
    }
    if (!view) return;
    const players = boardTitle(view);
    const test = testGameLabel(view);
    const name = test ? `${players} · ${test}` : players;
    void setTitle(`${waitsOnUser(view, watch) ? 'Your move · ' : ''}${name} – Howdah`);
  });

  /** A new open game on arimaa.com with the time control and rating of
   * the online game the user just played, as `side`. It leaves that
   * game's table (and its chat). */
  async function newOnlineGame(side: Color, timeControl: string, rated: boolean) {
    const error = await openGameroomGame(() => api.createGameroomGame(side, timeControl, rated));
    if (error) flash(error);
  }

  /** In a match, showing something other than the live position. */
  function awayFromLive(v: SessionView): boolean {
    return v.players != null && v.livePly !== v.ply;
  }

  /** Whether the latest move in the match came from an engine or a remote
   * player rather than the user. */
  function movedByOpponent(v: SessionView): boolean {
    const kind = v.players?.[liveMover(v)].kind;
    return kind != null && kind !== 'human';
  }

  /** The side that played the latest move (`3s …` is silver's). */
  function liveMover(v: SessionView): Color {
    return v.liveMove?.split(' ')[0].endsWith('g') ? 'gold' : 'silver';
  }

  /** Whether a human is to move at the live end, playing a non-human. */
  function awaitsHumanAgainstEngine(v: SessionView): boolean {
    if (!v.players || !v.playsLive) return false;
    const toMove = v.position.sideToMove;
    const other = toMove === 'gold' ? 'silver' : 'gold';
    return v.players[toMove].kind === 'human' && v.players[other].kind !== 'human';
  }

  const interactive = $derived(view != null && view.phase !== 'over' && view.canInput);
  const hasEngine = $derived(
    view?.players != null && (view.players.gold.kind === 'engine' || view.players.silver.kind === 'engine'),
  );

  /** An engine runs for analysis. */
  const analysing = $derived(view?.analysisEngine != null);
  /** Analysis is open: its panel, the eval bar and the graph, with an
   * engine running or not. */
  const analysisOpen = $derived(view?.analysisOpen ?? false);
  /** The installed engine Start runs for the shown source, if any. */
  const startEngine = $derived(
    view ? engineForSource(engines, view.analysisSources, view.shownSource, settings.analysisEngine) : null,
  );
  /** Looking for a better move than a mistake: nothing may give it away. */
  const solving = $derived(view?.retro?.solving ?? false);
  /** The mistake to improve on, drawn at its position between tries. */
  const mistakeMove = $derived(
    solving && view?.retro?.atPosition && !view.turn?.steps.length ? (view.retro.played?.steps ?? null) : null,
  );
  /** What analysis found for the shown node: this search's line once it
   * arrives, until then the one kept from an earlier visit (or stored). */
  const shown = $derived.by((): { line: AnalysisLine | null; stored: boolean } => {
    if (!view || !analysisOpen || solving) return { line: null, stored: false };
    if (analysing && analysis?.node === view.cursor && analysis.line) {
      return { line: analysis.line, stored: analysis.stored };
    }
    return { line: view.storedAnalysis, stored: view.storedAnalysis != null };
  });
  /** The PV's first turn, drawn on the board while no steps are taken. */
  const pvMove = $derived(
    view?.turn?.steps.length || !settings.engineLineArrows ? null : (shown.line?.pv[0]?.steps ?? null),
  );
  const lastMoveShown = $derived(
    view?.turn?.steps.length || !settings.lastMoveArrows ? null : (view?.lastMove ?? null),
  );
  /** A match is still being played: its live node has no result. */
  const matchOn = $derived.by(() => {
    if (!view?.players || view.live == null) return false;
    const live = view.live;
    const result = live === view.cursor ? view.result : view.tree.find((n) => n.id === live)?.result;
    return result == null;
  });
  /** A match with an engine is still being played. */
  const matchRunning = $derived(hasEngine && matchOn);
  /** Why closing the window should ask first: it would leave the user's
   * game on arimaa.com, or stop a match (watching a game doesn't count). */
  const closeWarning = $derived.by((): { reason: string; confirm: string } | null => {
    if (!view?.players || !matchOn) return null;
    const remote = [view.players.gold, view.players.silver].filter((p) => p.kind === 'remote').length;
    if (remote === 1) {
      return {
        reason: `You're playing a game on arimaa.com. Closing the ${isDocked ? 'board' : 'window'} leaves it; the game goes on there with your clock running.`,
        confirm: 'Leave game and close',
      };
    }
    if (remote === 0) {
      return {
        reason: `A match is being played. Closing the ${isDocked ? 'board' : 'window'} stops it.`,
        confirm: 'Stop match and close',
      };
    }
    return null;
  });

  /** arimaa.com's puzzle list, for Next puzzle (the backend keeps it). */
  let puzzleGroups = $state<PuzzleGroupView[]>([]);
  const nextPuzzleId = $derived(view?.puzzle?.id ? nextPuzzle(puzzleGroups, view.puzzle.id) : null);

  /** Sounds and bookkeeping as a puzzle's solving goes. */
  function puzzleChanged(prev: SessionView | null, v: SessionView) {
    const p = v.puzzle;
    if (!p) return;
    // A new puzzle is set up in setView.
    const same = prev?.puzzle != null && prev.puzzle.id === p.id && prev.puzzle.title === p.title;
    if (!same) return;
    if (p.status !== prev.puzzle!.status) {
      if (p.status === 'solved') {
        play('win');
        if (p.id) markSolved(p.id);
      } else if (p.status === 'wrong') {
        play('illegal');
      }
    }
  }

  function retroChanged(prev: SessionView | null, v: SessionView) {
    const status = v.retro?.status;
    if (!prev?.retro || status === prev.retro.status) return;
    if (status === 'right') play('win');
    else if (status === 'wrong') play('illegal');
  }

  /** Starts on the mistakes of the side at the bottom of the board. The
   * shown lines' engine judges the moves tried, or else the one used last. */
  function learn() {
    const judge = startEngine ?? engines.find((e) => e.id === settings.analysisEngine) ?? engines[0];
    run(api.startRetro(flipped ? 'silver' : 'gold', judge?.id ?? null));
  }

  function openPuzzle(id: string) {
    run(api.openPuzzle(id));
  }

  /** Opens the position editor on the shown position, in a new window
   * (as 4steps does), so this game stays as it is. */
  const nextBoardSound: Record<BoardSound, BoardSound> = { all: 'quiet', quiet: 'muted', muted: 'all' };
  const boardSoundLabel: Record<BoardSound, string> = { all: 'Sound', quiet: 'Quiet', muted: 'Muted' };
  const boardSoundText: Record<BoardSound, string> = {
    all: 'Every sound',
    quiet: 'No step, move or capture sounds',
    muted: 'No sounds',
  };
  const boardSoundIcon: Record<BoardSound, IconName> = { all: 'sound', quiet: 'soundLow', muted: 'soundOff' };

  async function editPosition() {
    try {
      const position = await api.editorPosition();
      await openBoard(undefined, { spec: null, editor: position });
    } catch (e) {
      flash(errorMessage(e));
    }
  }

  /** The editor's Analyse: free play from the position, with analysis on
   * when there's an engine (as the lobby's Analysis board). */
  async function analyseFrom(position: PositionSpec): Promise<string | null> {
    try {
      await api.newGameFrom(position);
    } catch (e) {
      return errorMessage(e);
    }
    editing = null;
    lastSpec = null;
    if (!analysisOpen) openAnalysis();
    return null;
  }

  function closeEditor() {
    editing = null;
    if (view) model.snap(view.position.pieces);
  }

  /** A turn or a setup is being entered: its buttons show by the board. */
  const turnActive = $derived(
    view != null &&
      view.canInput &&
      (view.phase === 'setup'
        ? view.movesAfterCursor === 0
        : view.turn != null && (view.turn.steps.length > 0 || view.turn.pushPending != null)),
  );
  let showMore = $state(false);

  /** A click on the graph shows that move, and a run over the game refines it next. */
  function gotoFromGraph(id: NodeId) {
    run(api.gotoNode(id));
    if (view?.sweep) void run(api.focusSweep(id));
  }

  /** Closes analysis (stopping its engine), or opens it. */
  function toggleAnalysis() {
    if (analysisOpen) {
      analysis = null;
      run(api.setAnalysisOpen(false));
      return;
    }
    openAnalysis();
  }

  /** Opens analysis on the shown source, running its engine when it's
   * installed; with nothing stored and no engine there's nothing to open. */
  function openAnalysis() {
    if (view && !view.analysisAllowed) {
      flash('No analysis during your arimaa.com game (after leaving one mid-game, load another game first)');
      return;
    }
    if (startEngine) {
      useAnalysisEngine(startEngine.id);
    } else if (view?.analysisSources.length) {
      run(api.setAnalysisOpen(true));
    } else {
      flash('Add an engine first (Engines, in the lobby)');
    }
  }

  function useAnalysisEngine(id: string) {
    settings.analysisEngine = id;
    run(api.setAnalysis(id));
  }

  /** Switches analysis to a run over the game of `minutes` (0: until
   * stopped) or to the shown position, remembering the choice. */
  function useAnalysisMode(mode: AnalysisMode, minutes: number) {
    settings.analysisMode = mode;
    settings.analysisMinutes = minutes;
    run(api.setAnalysisMode(mode, budgetSeconds(minutes)));
  }

  /** Shows `source`'s lines, stopping an engine that writes as another. */
  function useAnalysisSource(source: string) {
    if (analysing && view?.shownSource !== source) run(api.setAnalysis(null));
    settings.analysisSource = source;
  }

  function addPv(line: AnalysisLine, index: number) {
    run(api.addLine(line.node, pvMoves(line, index)));
  }

  function onDrop(from: Square, to: Square, path: Square[]): Promise<boolean> {
    if (!view) return Promise.resolve(false);
    return run(view.phase === 'setup' ? api.setupSwap(from, to) : api.tryRoute(from, to, path)).then((ok) => {
      if (!ok) play('illegal');
      return ok;
    });
  }

  function commit() {
    if (!view) return;
    if (view.phase === 'setup') {
      const color = view.position.sideToMove;
      const key = setupKey(view.position.pieces, color);
      run(api.commitSetup()).then((ok) => ok && key && rememberSetup(color, key));
    } else if (view.turn) run(api.commitTurn()).then((ok) => ok && play('lastStep'));
    else if (view.planMove) run(api.commitTurn());
  }

  /** Sounds for an animation. Steps of a turn being entered are all soft;
   * the louder one comes when the move is played. */
  const animHooks = (entering: boolean): AnimHooks => ({
    onSlide: (last) => play(last && !entering ? 'lastStep' : 'step'),
    onCapture: (own) => play(own ? 'ownLoss' : 'capture'),
    onRestore: () => play('restore'),
  });

  function goto(ply: number, fromPlayback = false) {
    if (!view) return;
    if (!fromPlayback) playing = false;
    // Not on to the mistake, which is what's to be improved on.
    if (solving && view.retro?.atPosition && ply === view.ply + 1) return;
    // Forward from the latest move replays it, since there's nothing after it.
    if (ply === view.ply + 1 && view.ply === view.moves.length) replayShownMove();
    else if (ply >= 0 && ply <= view.moves.length && ply !== view.ply) run(api.gotoPly(ply));
  }

  /** End: the live position in a match, otherwise the end of the line. */
  function gotoEnd() {
    if (!view) return;
    playing = false;
    if (view.players && view.livePly !== view.ply) run(api.gotoLive());
    else goto(view.moves.length);
  }

  /** Playing the shown line through to its end, a move at a time. */
  let playing = $state(false);

  /** How long each played-back move stays before the next: one step's
   * animation time (a short beat when animation is off). */
  const playbackPause = () => Math.max(150, settings.stepMs);

  /** Steps forward through the shown line, each move animated, until its
   * end; again (or any other move through the game) stops it. Stops too if
   * the board is moved elsewhere or a turn is being entered. */
  async function playToEnd() {
    if (playing) {
      playing = false;
      return;
    }
    if (!view || view.ply >= view.moves.length || (solving && view.retro?.atPosition)) return;
    playing = true;
    try {
      while (playing && view && view.ply < view.moves.length && !view.turn?.steps.length) {
        const target: number = view.ply + 1;
        goto(target, true);
        // The move arrives with its animation; wait for both.
        const deadline = performance.now() + 3000;
        while (playing && view?.ply !== target && performance.now() < deadline) await sleep(30);
        if (view?.ply !== target) break;
        while (playing && model.animating) await sleep(30);
        if (!playing || view.ply >= view.moves.length) break;
        const at: unknown = view.cursor;
        await sleep(playbackPause());
        // Moved elsewhere meanwhile (a click in the move list, another line).
        if (view?.cursor !== at) break;
      }
    } finally {
      playing = false;
    }
  }

  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

  async function replayShownMove() {
    if (!view || view.turn?.steps.length || model.animating) return;
    const replay = await api.moveReplay();
    if (replay && view && !model.animating) {
      model.replay(replay.before, view.position.pieces, replay.animation, animHooks(false));
    }
  }

  async function openGameroomGame(start: () => Promise<void>): Promise<string | null> {
    try {
      await start();
      lastSpec = null;
      return null;
    } catch (e) {
      return errorMessage(e);
    }
  }

  /** The shown source has lines in this game, so they can be exported. */
  const canExportAnalysis = $derived(
    analysisOpen && view?.shownSource != null && view.analysisSources.some((s) => s.source === view!.shownSource),
  );

  /** Saves the shown source's analysis of the game as an analysis file. */
  async function exportAnalysis() {
    const source = view?.shownSource;
    if (!source) return;
    const name = analysisFileName(source);
    if (!nativeFiles) {
      try {
        download(name, await api.exportAnalysis(null));
      } catch (e) {
        flash(errorMessage(e));
      }
      return;
    }
    const path = await chooseSavePath(name, ANALYSIS_FILTERS);
    if (path && (await run(api.exportAnalysis(path)))) flash(`Saved ${source}'s analysis`);
  }

  async function copyGameLink(gameId: string) {
    showMore = false;
    if (await run(api.copyText(gameLink(gameId)))) flash(`Copied the link to game ${gameId}`);
  }

  async function openRecord() {
    record = await api.exportGame();
  }

  async function loadRecord(text: string): Promise<string | null> {
    try {
      await api.loadGame(text);
      return null;
    } catch (e) {
      return errorMessage(e);
    }
  }

  const HOVER_ORDER: HoverInput[] = ['off', 'arrows', 'step'];
  const HOVER_NAMES: Record<HoverInput, string> = { off: 'off', arrows: 'arrows', step: 'step mode' };

  const shortcutActions: Record<ShortcutId, (v: SessionView) => void> = {
    back: (v) => goto(v.ply - 1),
    forward: (v) => goto(v.ply + 1),
    start: () => goto(0),
    end: () => gotoEnd(),
    playToEnd: () => void playToEnd(),
    prevVariation: () => run(api.gotoSibling(-1)),
    nextVariation: () => run(api.gotoSibling(1)),
    prevBranch: () => run(api.gotoBranch(false)),
    nextBranch: () => run(api.gotoBranch(true)),
    commit: (v) => {
      if (v.canInput) commit();
    },
    planTurn: (v) => {
      if (v.turn && v.canInput) run(api.commitTurn(true));
    },
    pass: (v) => {
      if (v.canPass) run(api.passTurn());
    },
    undoStep: (v) => {
      if (v.canUndo) run(api.undoStep());
    },
    resetTurn: (v) => {
      if (v.turn && v.canInput) run(api.cancelTurn());
    },
    moveNow: (v) => {
      if (v.thinking) run(api.engineMoveNow());
      else if (shown.line?.pv.length && !v.turn?.steps.length) addPv(shown.line, 0);
    },
    analysis: () => toggleAnalysis(),
    flip: () => (flipped = !flipped),
    cycleHover: () => {
      const next = HOVER_ORDER[(HOVER_ORDER.indexOf(settings.hoverInput) + 1) % HOVER_ORDER.length];
      settings.hoverInput = next;
      flash(`Hover input: ${HOVER_NAMES[next]}`);
    },
    mute: () => {
      settings.sound = !settings.sound;
      flash(settings.sound ? 'Sound on' : 'Sound off');
    },
    help: () => (showHelp = true),
    nextGame: () => void nextGame(),
    editPosition: () => void editPosition(),
  };

  function onkeydown(e: KeyboardEvent) {
    // A docked board passes the lobby's keys on (Alt+↑/↓, Alt+1–9).
    const lobby = isDocked ? lobbyKey(e) : null;
    if (lobby) {
      askLobby({ kind: 'key', key: lobby });
      e.preventDefault();
      return;
    }
    if (!view || editing || record != null || showNewGame || showEngines || showGameEnd || showHelp || closing) return;
    const target = e.target as HTMLElement;
    if (target.closest('input, textarea, select')) return;
    const shortcut = shortcutFor(e);
    if (!shortcut) return;
    // Enter and Space on a focused button press the button instead.
    if ((e.key === 'Enter' || e.key === ' ') && target.closest('button')) return;
    shortcutActions[shortcut.id](view);
    e.preventDefault();
  }
</script>

<svelte:window {onkeydown} onclick={() => (showMore = false)} />

{#if editing}
  <PositionEditor
    initial={editing}
    {theme}
    bind:flipped
    onAnalyse={analyseFrom}
    onPlay={(position) => {
      playFrom = position;
      showNewGame = true;
    }}
    onClose={closeEditor}
  />
{:else}
  <main>
    <section class="board-area">
      {#if view}
        <PlayerBar
          {...barProps(view, flipped ? 'gold' : 'silver')}
          {receivedAt}
          {now}
          {theme}
          away={watch?.away[flipped ? 0 : 1] ?? false}
        />
      {/if}
      <div class="board-wrap" class:with-bar={analysisOpen}>
        {#if analysisOpen}
          <div class="eval-box">
            <EvalBar
              evaluation={barEval(view?.result ?? null, shown.line?.eval ?? null)}
              earlier={view ? earlierEval(view.tree, view.cursor) : null}
              {flipped}
            />
          </div>
        {/if}
        {#if missedMove && view?.players}
          {@const mover = liveMover(view)}
          <button class="live-alert" onclick={gotoEnd} aria-live="polite">
            <span class="dot {mover}"></span>
            <span>{view.players[mover].name} played <code>{missedMove}</code></span>
            <strong>Back to live game</strong> <kbd>End</kbd>
          </button>
        {/if}
        {#if watch?.state === 'reconnecting' || watch?.state === 'failed'}
          <div class="connection-alert {watch.state}" role="alert">
            <strong>{watch.state === 'failed' ? 'No longer following this game' : 'Reconnecting…'}</strong>
            {#if watch.detail}<span>{watch.detail}</span>{/if}
          </div>
        {/if}
        <div class="board-box">
          <Board
            {model}
            {theme}
            {flipped}
            {interactive}
            pushPending={view?.turn?.pushPending ?? null}
            lastMove={lastMoveShown}
            {pvMove}
            {mistakeMove}
            coordinates={settings.coordinates}
            hoverInput={settings.hoverInput}
            positionKey={view
              ? `${view.ply}|${view.position.short}|${view.canInput}|${view.turn?.steps.length ?? 0}`
              : ''}
            onStep={(from, to) => run(api.tryStep(from, to))}
            {onDrop}
            legalTargets={(from) => api.legalTargets(from)}
            planRoute={(from, to, path) =>
              view?.phase === 'setup' ? Promise.resolve(null) : api.planRoute(from, to, path)}
          />
        </div>
      </div>
      {#if view}
        <div class="bottom-bar">
          <div class="bar-box">
            <PlayerBar
              {...barProps(view, flipped ? 'silver' : 'gold')}
              {receivedAt}
              {now}
              {theme}
              away={watch?.away[flipped ? 1 : 0] ?? false}
            />
          </div>
          {#if turnActive}
            <TurnActions
              {view}
              onCommit={commit}
              onUndo={() => run(api.undoStep())}
              onCancel={() => run(api.cancelTurn())}
              onSetup={(key) => run(api.setupSet(key))}
            />
          {/if}
        </div>
        {#if analysisOpen}
          <EvalGraph tree={view.tree} cursor={view.cursor} onGoto={gotoFromGraph} />
        {/if}
      {/if}
      <!-- The game's chat, below the board as in the arimaa.com web client. -->
      {#if view && watch && (watch.side != null || watch.chat.length > 0)}
        <ChatPanel {watch} {view} />
      {/if}
      <!-- A finished arimaa.com game's comments, where its chat would be. -->
      {#if view?.gameInfo.gameId && !view.puzzle && (!watch || watch.finishedId)}
        {#key view.gameInfo.gameId}
          <GameComments gid={view.gameInfo.gameId} {view} opened={handOff?.gameroom} />
        {/key}
      {/if}
      {#if message}<div class="message" role="status">{message}</div>{/if}
      {#if loading}
        <div class="loading" role={loading.error ? 'alert' : 'status'} aria-live="polite">
          <div class="loading-box">
            {#if loading.error}
              <strong>Couldn't open the game</strong>
              <span>{loading.error}</span>
              <button class="primary" onclick={() => closeThisBoard()}>Close</button>
            {:else}
              <span class="spinner" aria-hidden="true"></span>
              <span>{loading.text}</span>
            {/if}
          </div>
        </div>
      {/if}
    </section>

    <aside class="panel">
      {#if view}
        <TurnBar
          {view}
          onCommit={commit}
          onTakeBack={() => run(api.takeBack())}
          onGotoLive={gotoEnd}
          onMoveNow={() => run(api.engineMoveNow())}
          onEndMatch={() => run(api.endMatch())}
        />
        <GameLimits clock={view.shownClock} {receivedAt} {now} />
        {#if view.puzzle}
          <PuzzlePanel {view} {run} next={nextPuzzleId} onNext={openPuzzle} />
        {/if}
        {#if view.retro}<RetroPanel retro={view.retro} {run} />{/if}
        {#if !view.puzzle && !watch && gameInfoParts(view.gameInfo).length}
          <div class="game-info" title="From the game's record"><MetaLine parts={gameInfoParts(view.gameInfo)} /></div>
        {/if}
        <MoveList {view} {receivedAt} {now} onGoto={goto} onGotoNode={(id) => run(api.gotoNode(id))} {run} />
        <CommentBox {view} {run} />
        {#if !view.puzzle && !solving}<ExplorerPanel {view} {run} />{/if}
        {#if watch}
          <WatchPanel {watch} {view} {run} {receivedAt} {now} onNewGame={newOnlineGame} />
        {/if}
        {#if (hasEngine || view.testGame) && view.players && !solving}
          <EnginePanel players={view.players} resetKey={matchKey} {engines} daemon={view.testGame != null} {flipped} />
        {/if}
        {#if analysisOpen && !solving}
          <AnalysisPanel
            {view}
            {analysis}
            line={shown.line}
            stored={shown.stored}
            {engines}
            {theme}
            {flipped}
            sharesCpu={matchRunning}
            {startEngine}
            onEngine={useAnalysisEngine}
            onSource={useAnalysisSource}
            minutes={settings.analysisMinutes}
            onMode={useAnalysisMode}
            onAdd={addPv}
            preview={(line, i) => api.previewLine(line.node, pvMoves(line, i))}
            onLearn={learn}
            bottom={flipped ? 'silver' : 'gold'}
            {run}
          />
        {/if}
        <div class="nav">
          <button aria-label="Start" onclick={() => goto(0)} title="Start (Home or 0)">
            <Icon name="first" size={16} /></button
          >
          <button aria-label="Back" onclick={() => goto(view!.ply - 1)} title="Back (← or k)">
            <Icon name="prev" size={16} /></button
          >
          <button
            aria-label="Forward"
            onclick={() => goto(view!.ply + 1)}
            title="Forward (→ or j); at the latest move, replays it"
          >
            <Icon name="next" size={16} /></button
          >
          <button
            aria-label={playing ? 'Stop fast-forward' : 'Fast-forward to the end'}
            aria-pressed={playing}
            onclick={playToEnd}
            disabled={!playing && view.ply >= view.moves.length}
            title={playing ? 'Stop (p)' : 'Fast-forward: step through the moves to the end of the line (p)'}
          >
            <Icon name={playing ? 'pause' : 'fastForward'} size={16} /></button
          >
          <button aria-label="End" onclick={gotoEnd} title="End (End or $)"> <Icon name="last" size={16} /></button>
        </div>
      {/if}
      <div class="tools" role="toolbar" aria-label="Game tools">
        <button
          onclick={toggleAnalysis}
          aria-pressed={analysisOpen}
          disabled={!analysisOpen && view != null && !view.analysisAllowed}
          title={view && !view.analysisAllowed
            ? 'No analysis during your arimaa.com game (after leaving one mid-game, load another game first)'
            : analysisOpen
              ? 'Close analysis, stopping its engine (l)'
              : 'Open analysis: the evals stored for this game, and an engine to find more (l)'}
        >
          Analysis
        </button>
        <button
          class="icon"
          aria-label="Flip the board"
          onclick={() => (flipped = !flipped)}
          title="Flip the board (f)"
        >
          <Icon name="flip" size={16} />
        </button>
        <button
          class="icon"
          aria-label={boardSoundLabel[boardSound]}
          onclick={() => (boardSound = nextBoardSound[boardSound])}
          title="{boardSoundText[boardSound]} on this board; click for {boardSoundText[
            nextBoardSound[boardSound]
          ].toLowerCase()}{settings.sound ? '' : ' (sound is off in Settings)'}"
        >
          <Icon name={boardSoundIcon[boardSound]} size={16} />
        </button>
        <div class="more">
          <button
            class="icon"
            aria-label="More"
            aria-haspopup="menu"
            aria-expanded={showMore}
            title="More: the record, the position editor, {isDocked ? 'Pop out' : 'the lobby, Dock'}{lobbyWaiting > 0
              ? ` (${lobbyWaiting} waiting on you in the lobby)`
              : ''}"
            onclick={(e) => {
              e.stopPropagation();
              showMore = !showMore;
            }}
          >
            <Icon name="more" size={16} />{#if lobbyWaiting > 0 && !isDocked}<span class="badge">{lobbyWaiting}</span
              >{/if}
          </button>
          {#if showMore}
            <div class="menu" role="menu">
              {#if view?.canPass}
                <button
                  role="menuitem"
                  onclick={() => run(api.passTurn())}
                  title="Leave the pieces and give the other side the move, to see what it could do"
                  >Pass <kbd>P</kbd></button
                >
              {/if}
              {#if view?.canUndo && !view.turn}
                <button role="menuitem" onclick={() => run(api.undoStep())} title="Take the shown move back into steps"
                  >Reopen the move <kbd>⌫</kbd></button
                >
              {/if}
              {#if view?.canPass || (view?.canUndo && !view.turn)}<hr />{/if}
              <button role="menuitem" onclick={openRecord}>Record…</button>
              {#if view?.gameInfo.gameId}
                <button
                  role="menuitem"
                  onclick={() => copyGameLink(view!.gameInfo.gameId!)}
                  title="Copy the link to this game on arimaa.com, which opens in a browser and on a board from the chat room"
                  >Copy game link</button
                >
              {/if}
              {#if canExportAnalysis}
                <button
                  role="menuitem"
                  onclick={exportAnalysis}
                  title="Save the shown source's analysis of this game, with the game, as a file another Howdah can import (Games, Import)"
                  >Export analysis…</button
                >
              {/if}
              <button
                role="menuitem"
                onclick={editPosition}
                title="Set up a position from the shown one, in a new window">Position editor <kbd>E</kbd></button
              >
              <hr />
              {#if isDocked}
                <button role="menuitem" onclick={() => popOut({ spec: lastSpec, follow: following, sound: boardSound })}
                  >Pop out to a window</button
                >
              {:else}
                <button role="menuitem" onclick={() => showLobby()}
                  >Lobby{#if lobbyWaiting > 0}<span class="badge">{lobbyWaiting}</span>{/if}</button
                >
                <button
                  role="menuitem"
                  title="Move this board into the lobby window, as a panel there, and close this window"
                  onclick={() =>
                    dockWindow({ spec: lastSpec, follow: following, sound: boardSound }).catch((e) =>
                      flash(errorMessage(e)),
                    )}>Dock in the lobby</button
                >
              {/if}
            </div>
          {/if}
        </div>
        {#if view?.testGame ? testNext : !spectating && nextCount > 0}
          <button
            class="next primary"
            onclick={view?.testGame ? nextTestGame : nextGame}
            title={view?.testGame && testNext
              ? `Game ${testNext.pair}.${testNext.game}, the next one this test started (n)`
              : 'The next game waiting on your move (n)'}
          >
            Next game{#if !view?.testGame}<span class="badge">{nextCount}</span>{/if}
          </button>
        {/if}
      </div>
    </aside>
  </main>
{/if}

{#if closing}
  <CloseWindowDialog
    title={isDocked ? 'Close this board?' : undefined}
    reason={closing.reason}
    confirm={closing.confirm}
    onAnswer={(close) => {
      closing?.answer(close);
      closing = null;
    }}
  />
{/if}
{#if record != null}
  <RecordDialog
    initial={record}
    hasEvals={view?.recordEvals ?? false}
    hasChances={view?.recordChances ?? false}
    onExport={(mainLineOnly, evals, chances) => api.exportGame(mainLineOnly, evals, chances)}
    onLoad={loadRecord}
    onClose={() => (record = null)}
  />
{/if}
{#if showNewGame}
  <NewGameDialog
    {engines}
    start={playFrom}
    onStart={startGame}
    onClose={() => {
      showNewGame = false;
      playFrom = null;
    }}
    onManageEngines={() => {
      showNewGame = false;
      showEngines = true;
    }}
  />
{/if}
{#if showEngines}
  <EnginesDialog onChanged={reloadEngines} onClose={() => (showEngines = false)} />
{/if}
{#if showGameEnd && view?.result}
  <!-- An arimaa.com game's players often stay at the table to chat, so
       nothing here leaves it; a new game is in the game's panel. -->
  <GameEndDialog
    {view}
    onRematch={watch || view.testGame ? undefined : rematch}
    onSwapSides={swappedSpec && !watch ? () => startGame(swappedSpec!) : undefined}
    note={watch?.chatOpen ? 'The chat stays open below the board.' : undefined}
    onAnalyse={!analysisOpen && (engines.length || view.analysisSources.length) ? openAnalysis : undefined}
    follow={following && view.testGame ? { waiting: followWait, onNext: followNext } : undefined}
    onClose={() => {
      showGameEnd = false;
      following = false;
    }}
  />
{/if}
{#if showHelp}
  <HelpDialog onClose={() => (showHelp = false)} />
{/if}

<style>
  main {
    display: grid;
    grid-template-columns: 1fr minmax(260px, 320px);
    height: 100vh;
    overflow: hidden;
  }
  .board-area {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px 16px;
    min-width: 0;
    min-height: 0;
  }
  .board-wrap {
    position: relative;
    flex: 1;
    container-type: size;
    display: flex;
    justify-content: center;
    align-items: center;
    gap: 8px;
    min-height: 0;
  }
  .board-box {
    width: min(100cqw, 100cqh);
    height: min(100cqw, 100cqh);
  }
  /* The eval bar takes its width and gap from the board. */
  .with-bar .board-box {
    width: min(100cqw - 22px, 100cqh);
    height: min(100cqw - 22px, 100cqh);
  }
  .eval-box {
    height: min(100cqw - 22px, 100cqh);
  }
  [aria-pressed='true'] {
    background: var(--accent);
    color: var(--accent-text);
  }
  .panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    background: var(--panel);
    border-left: 1px solid var(--border);
    min-height: 0;
  }
  .game-info {
    font-size: 12px;
    color: var(--muted);
  }
  .panel :global(.moves) {
    flex: 1;
    min-height: 0;
  }
  .nav {
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: 4px;
  }
  .nav button {
    display: flex;
    justify-content: center;
    padding: 4px 0;
  }
  .badge {
    margin-left: 4px;
    font-size: 11px;
    padding: 0 5px;
    border-radius: 8px;
    background: var(--accent);
    color: var(--accent-text);
  }
  .tools {
    display: flex;
    gap: 4px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }
  .tools button {
    padding: 4px 8px;
    white-space: nowrap;
  }
  .tools .icon {
    display: flex;
    align-items: center;
    padding: 4px 7px;
  }
  .tools .next {
    margin-left: auto;
  }
  .tools .primary .badge {
    background: var(--accent-text);
    color: var(--accent);
  }
  .more {
    position: relative;
  }
  .more .menu {
    position: absolute;
    bottom: calc(100% + 4px);
    right: 0;
    z-index: 50;
    display: flex;
    flex-direction: column;
    min-width: 190px;
    padding: 4px;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 4px 16px rgb(0 0 0 / 0.3);
    font-size: 13px;
  }
  .more .menu button {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 5px 10px;
    text-align: left;
    border: 0;
    border-radius: 4px;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .more .menu button:hover {
    background: var(--hover);
  }
  .more .menu hr {
    width: 100%;
    margin: 4px 0;
    border: 0;
    border-top: 1px solid var(--border);
  }
  .more .menu kbd {
    font-size: 10px;
    opacity: 0.7;
  }
  .bottom-bar {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .bar-box {
    flex: 1;
    min-width: 0;
  }
  .live-alert {
    position: absolute;
    top: 10px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: calc(100% - 32px);
    padding: 6px 12px;
    border: none;
    border-radius: 6px;
    background: var(--accent);
    color: var(--accent-text);
    font-size: 13px;
    white-space: nowrap;
    box-shadow: 0 2px 10px rgba(0, 0, 0, 0.45);
    animation: live-alert-in 0.9s ease-out;
    cursor: pointer;
  }
  .live-alert code {
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .live-alert > span:not(.dot) {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .live-alert .dot {
    flex: none;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1px solid rgba(0, 0, 0, 0.4);
  }
  .live-alert .dot.gold {
    background: #e3b23c;
  }
  .live-alert .dot.silver {
    background: #c9ced6;
  }
  /* Along the bottom, clear of the live alert; moves can still be made
     through it, and go out when the connection is back. */
  .connection-alert {
    position: absolute;
    bottom: 10px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 2;
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 2px 8px;
    box-sizing: border-box;
    width: max-content;
    max-width: calc(100% - 32px);
    padding: 6px 12px;
    border-radius: 6px;
    background: #d29922;
    color: #1b1300;
    font-size: 13px;
    text-align: center;
    box-shadow: 0 2px 10px rgba(0, 0, 0, 0.45);
    pointer-events: none;
  }
  .connection-alert.failed {
    background: var(--warn);
    color: #fff;
  }
  @keyframes live-alert-in {
    0% {
      transform: translate(-50%, -12px);
      opacity: 0;
    }
    30% {
      transform: translate(-50%, 0);
      opacity: 1;
    }
    45%,
    75% {
      box-shadow: 0 0 0 6px rgba(255, 255, 255, 0.35);
    }
    100% {
      box-shadow: 0 2px 10px rgba(0, 0, 0, 0.45);
    }
  }
  .loading {
    position: absolute;
    inset: 0;
    z-index: 3;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(0, 0, 0, 0.25);
    background: color-mix(in srgb, var(--bg) 55%, transparent);
  }
  /* A game that loads at once shouldn't flash the spinner. */
  .loading[role='status'] {
    animation: loading-in 0.15s 0.2s backwards;
  }
  @keyframes loading-in {
    from {
      opacity: 0;
    }
  }
  .loading-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    max-width: min(420px, 80%);
    padding: 18px 22px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--panel);
    box-shadow: 0 4px 18px rgba(0, 0, 0, 0.3);
    font-size: 14px;
    text-align: center;
  }
  .loading-box strong {
    color: var(--warn);
  }
  .spinner {
    width: 26px;
    height: 26px;
    border: 3px solid var(--border);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .message {
    position: absolute;
    bottom: 24px;
    left: 50%;
    transform: translateX(-50%);
    max-width: 80%;
    padding: 6px 12px;
    border-radius: 6px;
    background: rgba(30, 28, 25, 0.88);
    color: #fff;
    font-size: 13px;
    pointer-events: none;
  }
</style>
