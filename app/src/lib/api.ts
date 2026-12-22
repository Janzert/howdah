// Typed wrappers for the Tauri commands in src-tauri/src/commands.rs.
// Mutating commands resolve with nothing; the new state arrives as a
// `game://changed` event (see events.ts).
import { invoke } from './ipc';
import type { AnalysisLinkStatus } from './bindings/AnalysisLinkStatus';
import type { AnalysisLinkView } from './bindings/AnalysisLinkView';
import type { ChatArchiveDay } from './bindings/ChatArchiveDay';
import type { ChatArchiveEarlier } from './bindings/ChatArchiveEarlier';
import type { ChatArchiveMonth } from './bindings/ChatArchiveMonth';
import type { ChatMessageView } from './bindings/ChatMessageView';
import type { ChatRoomView } from './bindings/ChatRoomView';
import type { AnalysisMode } from './bindings/AnalysisMode';
import type { ApiError } from './bindings/ApiError';
import type { ArchivedTestView } from './bindings/ArchivedTestView';
import type { BotInfoView } from './bindings/BotInfoView';
import type { Color } from './bindings/Color';
import type { EngineCatalogView } from './bindings/EngineCatalogView';
import type { EngineIdentity } from './bindings/EngineIdentity';
import type { EngineOption } from './bindings/EngineOption';
import type { EngineOutput } from './bindings/EngineOutput';
import type { EngineSpec } from './bindings/EngineSpec';
import type { GameroomGames } from './bindings/GameroomGames';
import type { GameroomStatus } from './bindings/GameroomStatus';
import type { MatchSpec } from './bindings/MatchSpec';
import type { MoveReplay } from './bindings/MoveReplay';
import type { NewTestSpec } from './bindings/NewTestSpec';
import type { NodeId } from './bindings/NodeId';
import type { GameCommentView } from './bindings/GameCommentView';
import type { PastGameView } from './bindings/PastGameView';
import type { PlayerGamesView } from './bindings/PlayerGamesView';
import type { PlayerMatchView } from './bindings/PlayerMatchView';
import type { PlayerProfileView } from './bindings/PlayerProfileView';
import type { PlayerRecordView } from './bindings/PlayerRecordView';
import type { RatingPointView } from './bindings/RatingPointView';
import type { PositionCheck } from './bindings/PositionCheck';
import type { PositionSpec } from './bindings/PositionSpec';
import type { BaseStatus } from './bindings/BaseStatus';
import type { ExplorerView } from './bindings/ExplorerView';
import type { LibraryFilter } from './bindings/LibraryFilter';
import type { LibraryEngineView } from './bindings/LibraryEngineView';
import type { LibraryExportSpec } from './bindings/LibraryExportSpec';
import type { LibraryExportView } from './bindings/LibraryExportView';
import type { LibraryImportView } from './bindings/LibraryImportView';
import type { LibraryRemoveView } from './bindings/LibraryRemoveView';
import type { LibrarySourceView } from './bindings/LibrarySourceView';
import type { LibraryPageView } from './bindings/LibraryPageView';
import type { SetupStatsView } from './bindings/SetupStatsView';
import type { PuzzleGroupView } from './bindings/PuzzleGroupView';
import type { PostalGameView } from './bindings/PostalGameView';
import type { PositionView } from './bindings/PositionView';
import type { ServerBotsView } from './bindings/ServerBotsView';
import type { SessionId } from './bindings/SessionId';
import type { RetroAction } from './bindings/RetroAction';
import type { SessionView } from './bindings/SessionView';
import type { Square } from './bindings/Square';
import type { StartedBotView } from './bindings/StartedBotView';
import type { StepTarget } from './bindings/StepTarget';
import type { SpsaStepView } from './bindings/SpsaStepView';
import type { SystemClock } from './bindings/SystemClock';
import type { TestDetailView } from './bindings/TestDetailView';
import type { TestView } from './bindings/TestView';
import type { TourneyStatusView } from './bindings/TourneyStatusView';
import type { UpdateView } from './bindings/UpdateView';
import type { WatchView } from './bindings/WatchView';

/** The session this window shows, from `?session=<id>` in its URL: a
 * game window's. The main window (the lobby) has none. Every session
 * command passes it. */
export let session: SessionId | null = new URLSearchParams(location.search).has('session')
  ? Number(new URLSearchParams(location.search).get('session'))
  : null;

/** Whether this is a game window, not the lobby. */
export const isGameWindow = session != null;

/** Whether this board is docked in the lobby (an iframe there) rather
 * than a window of its own (`lib/frames.ts`). */
export const isDocked = isGameWindow && new URLSearchParams(location.search).has('docked');

/** Moves this window to another session, before anything uses it (the
 * browser preview, when a reloaded game window's session is gone). */
export function useSession(id: SessionId) {
  session = id;
  history.replaceState(null, '', `?session=${id}`);
}

/** The commands, with session commands on the session `sid()` gives. */
function makeApi(sid: () => SessionId | null) {
  return {
    /** Opens a session with an empty game, for another window. */
    openSession: () => invoke<SessionId>('open_session'),
    closeSession: (id: SessionId) => invoke<void>('close_session', { session: id }),
    listSessions: () => invoke<SessionId[]>('list_sessions'),
    /** The sessions docked as panels in the lobby (the rest have windows). */
    dockedSessions: () => invoke<SessionId[]>('docked_sessions'),
    /** Docks a session in the lobby (a window closing on it leaves it
     * open), or undocks it before it gets a window. */
    setSessionDocked: (id: SessionId, docked: boolean) => invoke<void>('set_session_docked', { session: id, docked }),
    /** Asks the lobby to show docked board `id` (as `sessions://show`). */
    showBoard: (id: SessionId) => invoke<void>('show_board', { session: id }),
    getState: () => invoke<SessionView>('get_state', { session: sid() }),
    newGame: () => invoke<void>('new_game', { session: sid() }),
    loadGame: (record: string) => invoke<void>('load_game', { session: sid(), record }),
    /** A new game from a set position (refused if it can't start one). */
    newGameFrom: (position: PositionSpec) => invoke<void>('new_game_from', { session: sid(), position }),
    /** The shown position, for the position editor. */
    editorPosition: () => invoke<PositionSpec>('editor_position', { session: sid() }),
    /** Reads a position in the short (`g [...]`) or long (board diagram) format. */
    parsePosition: (text: string) => invoke<PositionSpec>('parse_position', { text }),
    /** What keeps a position from starting a game, and the position written out. */
    checkPosition: (position: PositionSpec) => invoke<PositionCheck>('check_position', { position }),
    /** Applies typed edits: `Ra1` places, `Ra1n` moves, `Ra1x` removes, `g`/`s` side to move. */
    editPosition: (position: PositionSpec, text: string) => invoke<PositionSpec>('edit_position', { position, text }),
    /** Both default setups, gold to move. */
    defaultPosition: () => invoke<PositionSpec>('default_position'),
    /** A page of the game list: games matching `filter`, newest first. */
    libraryGames: (filter: LibraryFilter, offset = 0, limit = 50) =>
      invoke<LibraryPageView>('library_games', { filter, offset, limit }),
    /** The setup explorer: the `limit` most played setups among the games
     * `filter` lets through, gold's or silver's, or silver's replies to
     * gold setup `gold`. Gold's and silver's can be grouped rabbits first
     * (`group`), among those matching `within`, a group given before: the
     * rows' `setup` is then a pattern with `?` for the squares left open. */
    librarySetups: (
      filter: LibraryFilter,
      level: 'gold' | 'silver' | 'replies',
      gold: string | null,
      limit = 100,
      group: 'setup' | 'rabbits' | 'majors' = 'setup',
      within: string | null = null,
    ) => invoke<SetupStatsView>('library_setups', { filter, level, gold, group, within, limit }),
    /** Opens a game from the game database (a game known only by its
     * header is fetched from arimaa.com). */
    openLibraryGame: (game: number, ply: number | null = null) =>
      invoke<void>('open_library_game', { session: sid(), game, ply }),
    /** The game database's move tree at the board's shown position: the
     * games reaching it (among those `filter` lets through) and the
     * `limit` most played moves next. */
    /** The setup explorer's move tree: after gold setup `gold`, silver's
     * reply `reply` (keys as `librarySetups` gives them) and `moves`,
     * counting each game's mirror image as the game. */
    libraryLine: (filter: LibraryFilter, gold: string, reply: string, moves: string[], limit = 50) =>
      invoke<ExplorerView>('library_line', { filter, gold, reply, moves, limit }),
    exploreLibrary: (filter: LibraryFilter, limit = 50) =>
      invoke<ExplorerView>('explore_library', { session: sid(), filter, limit }),
    /** The base game database (arimaa.com's archive): what's installed,
     * and the newest one there is (asks for its manifest). */
    /** `check` asks for the manifest even if it was checked today. */
    baseStatus: (check = false) => invoke<BaseStatus>('base_status', { check }),
    /** Downloads the newest base game database and merges it in, sending
     * `library://base` events; resolves to what was added. */
    installBase: () => invoke<string>('install_base'),
    /** Installs new games from the base game database by itself when
     * that's only small deltas onto an installed base; resolves to what
     * was added, or null when it left it alone. */
    autoUpdateBase: () => invoke<string | null>('auto_update_base'),
    /** Deletes a game from the game database. */
    deleteLibraryGame: (game: number) => invoke<void>('delete_library_game', { game }),
    /** Writes a selection of the game database to a new file at `path`. */
    libraryExport: (spec: LibraryExportSpec, path: string) =>
      invoke<LibraryExportView>('library_export', { spec, path }),
    /** Imports a game database file (exported or shared) or a record file. */
    /** `earlier`: what to do with lines a game here already has from the
     * file's source (an earlier analysis by the same engine); without it
     * the import stops and lists them (`undecided`) if there are any. */
    libraryImport: (path: string, earlier?: 'replace' | 'keep') =>
      invoke<LibraryImportView>('library_import', { path, earlier: earlier ?? null }),
    /** The analysis file a chat link leads to (its address), or null:
     * asks for the file's first bytes, for links that could be one. */
    analysisLink: (url: string) => invoke<string | null>('analysis_link', { url }),
    /** Fetches the analysis file at `file` (from `analysisLink`) into the
     * game database; says the game to open and the source to show. */
    importAnalysisLink: (file: string) => invoke<AnalysisLinkView>('import_analysis_link', { file }),
    /** The unfinished analysis file (from a chat link) the board's shown
     * lines came from, if any. */
    analysisLinkStatus: () => invoke<AnalysisLinkStatus | null>('analysis_link_status', { session: sid() }),
    /** Fetches that file again if it's due (`asked`: the user asked). */
    refreshAnalysisLink: (asked: boolean) =>
      invoke<AnalysisLinkStatus | null>('refresh_analysis_link', { session: sid(), asked }),
    /** Where the game database's contents came from. */
    librarySources: () => invoke<LibrarySourceView[]>('library_sources'),
    /** Takes out what came from a source. */
    libraryRemoveSource: (source: number) => invoke<LibraryRemoveView>('library_remove_source', { source }),
    /** The engines with evals in the game database. */
    libraryEvalEngines: () => invoke<LibraryEngineView[]>('library_eval_engines'),
    /** arimaa.com's puzzle list (fetched once and kept; `refresh` fetches it again). */
    puzzleList: (refresh = false) => invoke<PuzzleGroupView[]>('puzzle_list', { refresh }),
    /** Opens an arimaa.com puzzle (`p4`) to solve. */
    openPuzzle: (puzzle: string) => invoke<void>('open_puzzle', { session: sid(), puzzle }),
    /** Fetches the puzzle's hint (once). */
    puzzleHint: () => invoke<void>('puzzle_hint', { session: sid() }),
    /** Adds the rest of the puzzle's solution to the move list. */
    puzzleAnswer: () => invoke<void>('puzzle_answer', { session: sid() }),
    /** Back to the position the solver's next move is expected from. */
    puzzleRetry: () => invoke<void>('puzzle_retry', { session: sid() }),
    /** The game as a record: in full, or only its main line as a plain record.
     * Each move the shown engine analysed gets its eval as `[%eval]` with
     * `evals`, and gold's chance of winning as `[%win]` with `chances`. */
    exportGame: (mainLineOnly = false, evals = false, chances = false) =>
      invoke<string>('export_game', { session: sid(), mainLineOnly, evals, chances }),
    gotoPly: (ply: number) => invoke<void>('goto_ply', { session: sid(), ply }),
    /** Shows the live position of a match (the end of the line in free play). */
    gotoLive: () => invoke<void>('goto_live', { session: sid() }),
    /** Shows any move of the game tree, switching to its line if needed. */
    gotoNode: (node: NodeId) => invoke<void>('goto_node', { session: sid(), node }),
    /** Shows the previous (-1) or next (1) alternative to the shown move. */
    gotoSibling: (offset: number) => invoke<void>('goto_sibling', { session: sid(), offset }),
    /** Shows the next or previous move with alternatives on the shown line. */
    gotoBranch: (forward: boolean) => invoke<void>('goto_branch', { session: sid(), forward }),
    /** Sets the comment after a move (the game comment for the root); empty removes it. */
    setComment: (node: NodeId, text: string) => invoke<void>('set_comment', { session: sid(), node, text }),
    /** Adds or removes a glyph, numbered as in PGN (1 = `!`). */
    toggleGlyph: (node: NodeId, glyph: number) => invoke<void>('toggle_glyph', { session: sid(), node, glyph }),
    /** Folds a variation to its first move, or unfolds it. */
    toggleCollapsed: (node: NodeId) => invoke<void>('toggle_collapsed', { session: sid(), node }),
    promote: (node: NodeId) => invoke<void>('promote', { session: sid(), node }),
    demote: (node: NodeId) => invoke<void>('demote', { session: sid(), node }),
    makeMainLine: (node: NodeId) => invoke<void>('make_main_line', { session: sid(), node }),
    /** Deletes the move and everything after it. */
    deleteFrom: (node: NodeId) => invoke<void>('delete_from', { session: sid(), node }),
    /** The shown move's starting pieces and animation, or null after a setup. */
    moveReplay: () => invoke<MoveReplay | null>('move_replay', { session: sid() }),
    legalTargets: (from: Square) => invoke<StepTarget[]>('legal_targets', { session: sid(), from }),
    tryStep: (from: Square, to: Square) => invoke<void>('try_step', { session: sid(), from, to }),
    /** Squares a drop would walk the piece through, or null if it can't get there. */
    planRoute: (from: Square, to: Square, path: Square[]) =>
      invoke<Square[] | null>('plan_route', { session: sid(), from, to, path }),
    tryRoute: (from: Square, to: Square, path: Square[]) =>
      invoke<void>('try_route', { session: sid(), from, to, path }),
    passTurn: () => invoke<void>('pass_turn', { session: sid() }),
    undoStep: () => invoke<void>('undo_step', { session: sid() }),
    cancelTurn: () => invoke<void>('cancel_turn', { session: sid() }),
    /** Ends the turn; `plan` keeps a turn on your move in a match as a plan
     * instead of playing it. With no turn, plays the shown plan's move. */
    commitTurn: (plan = false) => invoke<void>('commit_turn', { session: sid(), plan }),
    /** Takes back played moves, back to the last human move. */
    takeBack: () => invoke<void>('take_back', { session: sid() }),
    /** In a game on arimaa.com, asks the opponent to take back your last move. */
    requestTakeback: () => invoke<void>('request_takeback', { session: sid() }),
    /** Accepts or declines the opponent's takeback request. */
    answerTakeback: (accept: boolean) => invoke<void>('answer_takeback', { session: sid(), accept }),
    setContinueTurns: (on: boolean) => invoke<void>('set_continue_turns', { session: sid(), on }),
    /** The source shown without a running engine: the one chosen last, else
     * the lines of the engine used last (`engine`, an id). */
    setAnalysisSource: (source: string | null, engine: string | null) =>
      invoke<void>('set_analysis_source', { session: sid(), source, engine }),
    setupSwap: (a: Square, b: Square) => invoke<void>('setup_swap', { session: sid(), a, b }),
    /** Rearranges the setup being entered as `key` (16 letters seen from
     * gold's side, `lib/setupPresets.ts`). */
    setupSet: (key: string) => invoke<void>('setup_set', { session: sid(), key }),
    commitSetup: () => invoke<void>('commit_setup', { session: sid() }),
    startMatch: (spec: MatchSpec) => invoke<void>('start_match', { session: sid(), spec }),
    endMatch: () => invoke<void>('end_match', { session: sid() }),
    engineMoveNow: () => invoke<void>('engine_move_now', { session: sid() }),
    /** Replaces the options for this game of the engine playing `side`. */
    setEngineOptions: (side: Color, options: EngineOption[]) =>
      invoke<void>('set_engine_options', { session: sid(), side, options }),
    /** Replaces the analysis engine's options for this window; its search
     * starts again with them. */
    setAnalysisOptions: (options: EngineOption[]) => invoke<void>('set_analysis_options', { session: sid(), options }),
    /** Presses a button option of the engine playing `side`, or of the
     * analysis engine with null. */
    pressEngineButton: (side: Color | null, name: string) =>
      invoke<void>('press_engine_button', { session: sid(), side, name }),
    /** Runs an engine for analysis (opening it), or stops the one running,
     * leaving analysis open. Updates arrive as `analysis://update` events. */
    setAnalysis: (engineId: string | null) => invoke<void>('set_analysis', { session: sid(), engineId }),
    /** The shown source's analysis of the game as an analysis file
     * (`docs/ANALYSIS.md`), saved to `path`, or its text without one. */
    exportAnalysis: (path: string | null) => invoke<string>('export_analysis', { session: sid(), path }),
    /** Sets what a running engine searches (switching one that runs) and
     * a run over the game's time in seconds (null: until stopped), which
     * applies from the next run. `chosen`: the user picked it, rather
     * than the board starting with the remembered setting. */
    setAnalysisMode: (mode: AnalysisMode, budget: number | null, chosen = true) =>
      invoke<void>('set_analysis_mode', { session: sid(), mode, budget, chosen }),
    /** Opens analysis without running an engine, or closes it. */
    setAnalysisOpen: (open: boolean) => invoke<void>('set_analysis_open', { session: sid(), open }),
    /** Runs analysis over the main line, `budget` seconds in all (null:
     * until stopped): a quick pass, then more search where the evals or
     * marks are unsettled. */
    startSweep: (budget: number | null) => invoke<void>('start_sweep', { session: sid(), budget }),
    /** Has the run over the main line refine a node's move next. */
    focusSweep: (node: NodeId) => invoke<void>('focus_sweep', { session: sid(), node }),
    /** Ends the run over the main line. */
    stopSweep: () => invoke<void>('stop_sweep', { session: sid() }),
    /** Starts going through a side's mistakes; `engineId` judges the moves
     * tried, unless an engine is analysing already. */
    startRetro: (side: Color, engineId: string | null) =>
      invoke<void>('start_retro', { session: sid(), side, engineId }),
    retroAction: (action: RetroAction) => invoke<void>('retro_action', { session: sid(), action }),
    /** Adds analysis's marks to the game, with the engine's lines. */
    annotateGame: () => invoke<void>('annotate_game', { session: sid() }),
    /** Adds moves (in notation) as a line from a node and shows its end. */
    addLine: (from: NodeId, moves: string[]) => invoke<void>('add_line', { session: sid(), from, moves }),
    /** The position after playing moves from a node, without changing anything. */
    previewLine: (from: NodeId, moves: string[]) =>
      invoke<PositionView>('preview_line', { session: sid(), from, moves }),
    listEngines: () => invoke<EngineSpec[]>('list_engines'),
    saveEngine: (spec: EngineSpec) => invoke<EngineSpec>('save_engine', { spec }),
    deleteEngine: (id: string) => invoke<void>('delete_engine', { id }),
    testEngine: (spec: EngineSpec) => invoke<EngineIdentity>('test_engine', { spec }),
    /** The engine manifests added and suggested, with what's installed. */
    engineCatalog: () => invoke<EngineCatalogView>('engine_catalog'),
    /** Adds an engine manifest from its address (fetched) or a file's text. */
    addEngineManifest: (source: { url: string } | { text: string }) =>
      invoke<EngineCatalogView>('add_engine_manifest', {
        url: 'url' in source ? source.url : null,
        text: 'text' in source ? source.text : null,
      }),
    removeEngineManifest: (id: string) => invoke<EngineCatalogView>('remove_engine_manifest', { id }),
    /** Fetches a manifest's newest release; nothing is installed. */
    refreshEngineManifest: (id: string) => invoke<EngineCatalogView>('refresh_engine_manifest', { id }),
    /** Downloads and installs a manifest's release for this computer. */
    installEngine: (id: string) => invoke<EngineSpec>('install_engine', { id }),
    /** Who is logged in to the arimaa.com gameroom. */
    gameroomStatus: () => invoke<GameroomStatus>('gameroom_status'),
    /** Logs in to arimaa.com. An empty password uses the saved one; `remember`
     * saves the login (the password obfuscated), and without it a saved login
     * is forgotten. */
    gameroomLogin: (username: string, password: string, remember: boolean) =>
      invoke<GameroomStatus>('gameroom_login', { username, password, remember }),
    gameroomLogout: () => invoke<void>('gameroom_logout'),
    /** The games being played on arimaa.com now, and the last few finished. */
    gameroomGames: () => invoke<GameroomGames>('gameroom_games'),
    /** The lists as last fetched (by the lobby's poll or a refresh), without
     * asking the server; null while logged out. */
    gameroomLastGames: () => invoke<GameroomGames | null>('gameroom_last_games'),
    /** Opens an http(s) URL in the system's browser. */
    appVersion: () => invoke<string>('app_version'),
    /** Whether the system uses a 12- or a 24-hour clock, as far as it says. */
    systemClock: () => invoke<SystemClock>('system_clock'),
    /** False in a build without the update check (a package that brings
     * its own updates). */
    updateChecks: () => invoke<boolean>('update_checks'),
    checkForUpdate: () => invoke<UpdateView | null>('check_for_update'),
    openUrl: (url: string) => invoke<void>('open_url', { url }),
    /** Puts text on the system clipboard (through the backend: WebKitGTK's
     * `navigator.clipboard` refuses writes at times). */
    copyText: (text: string) => invoke<void>('copy_text', { text }),
    /** The gameroom's chat room as it stands; changes come as
     * `chatroom://changed`. */
    chatroomState: () => invoke<ChatRoomView>('chatroom_state'),
    /** Enters the chat room (public: the room and its archive show who
     * comes and goes). `autoLeave` leaves it for games that call for it. */
    enterChatroom: (autoLeave: boolean) => invoke<ChatRoomView>('enter_chatroom', { autoLeave }),
    leaveChatroom: () => invoke<void>('leave_chatroom'),
    /** How each day of a month (1–12) stands in the local chat archive. */
    chatArchiveMonth: (year: number, month: number) => invoke<ChatArchiveMonth>('chat_archive_month', { year, month }),
    /** A day (`YYYY-MM-DD`) of the chat archive; with `fetch`, what the
     * local archive lacks of it is asked of arimaa.com first. */
    chatArchiveDay: (date: string, fetch: boolean) => invoke<ChatArchiveDay>('chat_archive_day', { date, fetch }),
    /** The chat room's log before `until`, less its last `skip` events. */
    chatArchiveEarlier: (until: number, skip: number) =>
      invoke<ChatArchiveEarlier>('chat_archive_earlier', { until, skip }),
    /** `text` as the chat room would show it (a preview). */
    formatChatMessage: (text: string) => invoke<ChatMessageView>('format_chat_message', { text }),
    /** Says `text` in the chat room in `color` (`rrggbb`). */
    sayInChatroom: (text: string, color: string) => invoke<void>('say_in_chatroom', { text, color }),
    /** Whether the chat room's panel is in view (it's asked more often). */
    setChatroomActive: (active: boolean) => invoke<void>('set_chatroom_active', { active }),
    /** Whether to leave the chat room for rated games against people that
     * aren't postal, and for event games. */
    setChatroomAutoLeave: (on: boolean) => invoke<void>('set_chatroom_auto_leave', { on }),
    /** The setup every board's setups start from (a key,
     * `lib/setupPresets.ts`); null for arimaa.com's default. */
    setDefaultSetup: (key: string | null) => invoke<void>('set_default_setup', { key }),
    /** The session following arimaa.com game `gid` (its gameroom id), if
     * one does: that game's window. */
    gameroomGameSession: (gid: string) => invoke<SessionId | null>('gameroom_game_session', { gid }),
    /** The postal games being played on arimaa.com (the live list leaves
     * them out); one page fetch, so only when asked. */
    gameroomPostalGames: () => invoke<PostalGameView[]>('gameroom_postal_games'),
    /** Invites `who` to an arimaa.com game with the user as `side`; the
     * answer comes as `gameroom://invitation`. */
    inviteGameroomPlayer: (who: string, side: Color, timeControl: string, rated: boolean, message: string) =>
      invoke<void>('invite_gameroom_player', { who, side, timeControl, rated, message }),
    /** Accepts an invitation (`InvitationView.otherId` and `created`) and
     * plays the game it makes in this session. */
    acceptGameroomInvitation: (otherId: string, created: string) =>
      invoke<void>('accept_gameroom_invitation', { session: sid(), otherId, created }),
    /** Declines an invitation; the inviter sees `reason`. */
    declineGameroomInvitation: (otherId: string, created: string, reason: string) =>
      invoke<void>('decline_gameroom_invitation', { otherId, created, reason }),
    /** Cancels the user's own invitation. */
    cancelGameroomInvitation: (otherId: string, created: string) =>
      invoke<void>('cancel_gameroom_invitation', { otherId, created }),
    /** The arimaa.com players whose username or real name contains `text`. */
    searchGameroomPlayers: (text: string) => invoke<PlayerMatchView[]>('search_gameroom_players', { text }),
    /** The arimaa.com player who goes by `username` (any case): from the
     * game database when it knows them, else from their page. */
    findGameroomPlayer: (username: string) => invoke<PlayerMatchView>('gameroom_find_player', { username }),
    /** A player's finished games, newest first, 50 from `offset`. */
    gameroomPlayerGames: (playerId: string, offset: number) =>
      invoke<PlayerGamesView>('gameroom_player_games', { playerId, offset }),
    /** What an arimaa.com player's page says about them. */
    gameroomPlayerProfile: (playerId: string) => invoke<PlayerProfileView>('gameroom_player_profile', { playerId }),
    /** A player's rating before each rated game, oldest first. */
    gameroomRatingHistory: (username: string) => invoke<RatingPointView[]>('gameroom_rating_history', { username }),
    /** A player's record by opponent; `rated` and `bots` narrow it when given. */
    gameroomPlayerRecord: (playerId: string, rated: boolean | null, bots: boolean | null) =>
      invoke<PlayerRecordView>('gameroom_player_record', { playerId, rated, bots }),
    /** A player's games against another, newest first. */
    gameroomGamesAgainst: (playerId: string, opponentId: string, rated: boolean | null, bots: boolean | null) =>
      invoke<PastGameView[]>('gameroom_games_against', { playerId, opponentId, rated, bots }),
    /** The last 100 games finished on arimaa.com, newest first. */
    gameroomRecentGames: () => invoke<PastGameView[]>('gameroom_recent_games'),
    /** The comments on a finished arimaa.com game (its permanent id),
     * oldest first. Needs no login. */
    gameroomGameComments: (gid: string) => invoke<GameCommentView[]>('gameroom_game_comments', { gid }),
    /** Opens an arimaa.com game in this session. A live game (its gameroom
     * id) is followed as a viewer, with changes arriving as `game://changed`
     * and `gameroom://watch` events; a finished game (its permanent id) is
     * loaded whole. With `finished` the id is known to be a finished game's
     * permanent id, so the game database is looked in first, and a game
     * fetched is kept there. */
    openGameroomGame: (gid: string, finished = false) =>
      invoke<void>('open_gameroom_game', { session: sid(), gid, finished }),
    /** Plays live arimaa.com game `gid` (its gameroom id) as `side`: this
     * session becomes the game, and the user's moves are sent to the
     * server. `unrated` sits in the gameroom's unrated mode, which makes
     * a rated game against a bot unrated. */
    playGameroomGame: (gid: string, side: Color, unrated = false) =>
      invoke<void>('play_gameroom_game', { session: sid(), gid, side, unrated }),
    /** The bots arimaa.com runs, with the user's record against each, and
     * the official bot ladder (two page fetches, so only when asked). */
    gameroomServerBots: () => invoke<ServerBotsView>('gameroom_server_bots'),
    /** What a server bot's page (`ServerBotView.page`) says about it: its
     * time control, and whether it runs. */
    gameroomBotInfo: (page: string) => invoke<BotInfoView>('gameroom_bot_info', { page }),
    /** Starts a server bot playing `botSide`, and waits (up to ~40 s) for
     * the game it opens; the user joins it with `playGameroomGame`. */
    startGameroomBot: (page: string, name: string, botSide: Color) =>
      invoke<StartedBotView>('start_gameroom_bot', { page, name, botSide }),
    /** Creates an arimaa.com game with the user as `side` and plays it as
     * `playGameroomGame` does. `timeControl` is in the gameroom's format
     * (`2m/5m/100/0/30m`). The user's first move waits for an opponent
     * (`WatchView.waiting`). */
    createGameroomGame: (side: Color, timeControl: string, rated: boolean) =>
      invoke<void>('create_gameroom_game', { session: sid(), side, timeControl, rated }),
    /** Cancels a game the user created that nobody has joined; a session
     * playing it starts a new game. */
    cancelGameroomGame: (gid: string) => invoke<void>('cancel_gameroom_game', { gid }),
    /** Resigns the arimaa.com game this session plays; the result arrives
     * with the server's next update. */
    resignGameroomGame: () => invoke<void>('resign_gameroom_game', { session: sid() }),
    /** Sends a line to the chat of the arimaa.com game this session plays;
     * it comes back in `WatchView.chat` with the server's next update. */
    sendGameroomChat: (text: string) => invoke<void>('send_gameroom_chat', { session: sid(), text }),
    /** Stops following the game; it stays on the board. */
    stopWatching: () => invoke<void>('stop_watching', { session: sid() }),
    /** The game this session follows, if any. */
    watchStatus: () => invoke<WatchView | null>('watch_status', { session: sid() }),
    /** The engine test daemon (howdah-tourney): whether one answers, and
     * whether the app can start one. The first call starts passing on its
     * events as `tourney://changed`. */
    tourneyStatus: () => invoke<TourneyStatusView>('tourney_status'),
    /** Starts a test daemon with `slots` game slots; it outlives the app. */
    tourneyStartDaemon: (slots: number) => invoke<void>('tourney_start_daemon', { slots }),
    /** Shuts the daemon down: after its running games, or `now`. */
    tourneyShutdown: (now: boolean) => invoke<void>('tourney_shutdown', { now }),
    /** Calls off a shutdown that's waiting for the running games. */
    tourneyCancelShutdown: () => invoke<void>('tourney_cancel_shutdown'),
    tourneySetSlots: (slots: number) => invoke<void>('tourney_set_slots', { slots }),
    /** Takes a test that isn't active out of the daemon: zipped into its
     * `archive/` (resolves to the zip's path) if `archive`, else deleted. */
    tourneyRemove: (id: string, archive: boolean) => invoke<string | null>('tourney_remove', { id, archive }),
    /** The daemon's archived tests, newest first. */
    tourneyArchived: () => invoke<ArchivedTestView[]>('tourney_archived'),
    /** Puts an archived test (by its zip's file name) back in the queue. */
    tourneyRestore: (file: string) => invoke<TestView>('tourney_restore', { file }),
    tourneyDeleteArchived: (file: string) => invoke<void>('tourney_delete_archived', { file }),
    /** The daemon's tests, oldest first. */
    tourneyTests: () => invoke<TestView[]>('tourney_tests'),
    /** A test with its finished games, newest first. */
    tourneyTest: (id: string) => invoke<TestDetailView>('tourney_test', { id }),
    /** An SPSA run's steps after the first `skip`. */
    tourneySpsaHistory: (id: string, skip: number) => invoke<SpsaStepView[]>('tourney_spsa_history', { id, skip }),
    /** Adds a test of two engines from the engine list, or a pool. */
    tourneySubmit: (spec: NewTestSpec) => invoke<TestView>('tourney_submit', { spec }),
    /** Adds an engine from the engine list (by id) to a pool. */
    tourneyAddEngine: (id: string, engine: string) => invoke<TestView>('tourney_add_engine', { id, engine }),
    /** Retires a pool's engine (by its name there), or brings it back. */
    tourneySetEngineRetired: (id: string, name: string, retired: boolean) =>
      invoke<TestView>('tourney_set_engine_retired', { id, name, retired }),
    tourneyControl: (id: string, action: 'pause' | 'resume' | 'stop') =>
      invoke<TestView>('tourney_control', { id, action }),
    tourneySetPriority: (id: string, priority: number) => invoke<TestView>('tourney_set_priority', { id, priority }),
    /** Changes how many of a test's games may run at once. */
    tourneySetConcurrency: (id: string, concurrency: number) =>
      invoke<TestView>('tourney_set_concurrency', { id, concurrency }),
    /** Changes a test's pair limit (null: until the SPRT decides). */
    tourneySetMaxPairs: (id: string, maxPairs: number | null) =>
      invoke<TestView>('tourney_set_max_pairs', { id, maxPairs }),
    /** Changes the chance of deciding within the pair limit below which a
     * test ends undecided (null: it plays on to the limit). */
    tourneySetUndecidedBelow: (id: string, undecidedBelow: number | null) =>
      invoke<TestView>('tourney_set_undecided_below', { id, undecidedBelow }),
    /** Opens a test's game in this session: a running one is followed, a
     * finished one loaded. */
    openTourneyGame: (test: string, pair: number, game: number) =>
      invoke<void>('open_tourney_game', { session: sid(), test, pair, game }),
    /** The engine output kept for this session's game, oldest first (for
     * an engine panel opening after it was sent). */
    engineOutput: () => invoke<EngineOutput[]>('engine_output', { session: sid() }),
    /** Opens test `test`'s newest running game that no other session
     * shows, for a window following the test; false when there's none. */
    followTourneyTest: (test: string) => invoke<boolean>('follow_tourney_test', { session: sid(), test }),
    /** Matches native widgets (GTK's `<select>` popups and tooltips) to the
     * page's colors. */
    setNativeAppearance: (dark: boolean) => invoke<void>('set_native_appearance', { dark }),
  };
}

export type Api = ReturnType<typeof makeApi>;

/** The commands, on this window's session. */
export const api: Api = makeApi(() => session);

/** The commands, on session `id` (the lobby preparing a game window). */
export const apiFor = (id: SessionId): Api => makeApi(() => id);

export function isApiError(e: unknown): e is ApiError {
  return typeof e === 'object' && e !== null && 'kind' in e && 'message' in e;
}

export function errorMessage(e: unknown): string {
  if (isApiError(e)) return e.line != null ? `Line ${e.line}: ${e.message}` : e.message;
  return String(e);
}
