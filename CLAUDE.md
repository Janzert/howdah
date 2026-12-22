# Howdah: notes for Claude

Cross-platform Arimaa client. It's a Tauri 2 spike, but it's structured the
way the real project will be. Long term it covers gameroom play, AEI bots,
analysis, tournaments, postal games and bot tooling.

Design notes live in `docs/`. `docs/UI-SURVEY.md` collects UI and feature
ideas from other Arimaa and chess clients, `docs/ENGINES.md` records how
Sharp, OpFor and other AEI engines behave, `docs/GAMEROOM.md` how
Howdah plays and watches games on arimaa.com, `docs/DATABASE.md` plans
the game database, and `docs/TOURNAMENTS.md`
plans the engine test and tournament runner.

## Architecture

- `crates/howdah-arimaa`: pure Rust, no UI or Tauri deps (`thiserror` only).
  It will also back a headless CLI and PyO3 bindings, so keep the API clean.
  - `types`: Color, PieceKind (Ord = strength), Piece, Square (0 = a1,
    63 = h8), Dir, TRAPS.
  - `position`: `Position` with a zobrist hash. Pieces are stored as
    cumulative strength bitboards: `at_least[color][k]` is every piece of
    strength k or greater (index 0 = occupancy, index 6 = empty sentinel), so
    `stronger_than`/`weaker_than` are single lookups and one piece type is
    `at_least[k] & !at_least[k+1]`. `apply_step` and `undo_step` are raw
    mechanics: they move a piece and resolve traps (only traps next to the
    vacated square, as in pyrimaa), with no legality checks.
  - `turn`: `TurnBuilder` is the only place step legality lives: freezing,
    push/pull, rabbit direction, 4 steps, no unfinished push, no net-null turn.
    An ambiguous enemy step is a pull, and push-finish/pull-finish steps can't
    start a pull. Pusher eligibility (stronger, unfrozen) is the same at push
    start and finish, since the pushed piece's step can't affect friendly pieces.
    `shortest_routes`/`reachable` find one piece's walks by its own steps
    (a friendly piece: simple steps, the first may finish a push, and it
    must survive; an enemy piece: a pull's finish then a push's start, as
    in a flip), and `Route::best_along`
    picks the one entering the most squares of a dragged path, then the
    one losing the fewest friends on traps.
  - `Move::Pass` is analysis only: records and the tree hold it, games and
    notation from engines or servers refuse it, and engines get the position
    after the last pass (`GameTree::engine_line`), as AEI has none.
  - `setup`, `outcome` (goal, elimination, immobilization; `WinReason` also
    covers timeout/resignation/illegal move/score/forfeit, with arimaa.com
    letters; `limit_score_winner` is arimaa.com's score rule for game and
    turn limits, looking back past equal piece counts, which
    `Game::score_winner`/`GameTree::score_winner` apply), `timecontrol` (`M/R/P/L/G/T` format and reserve arithmetic,
    ported from pyrimaa `util.py` but with times in milliseconds, so a
    number may have a decimal fraction (`0.5s`; `is_whole_seconds` tells
    whether pyrimaa and arimaa.com could take it, and `format_seconds`
    writes an AEI time), plus the one-minute setup rule from
    `matchRules.html`: with under a minute per move the setup gets a
    minute, overtime comes out of the reserve, and unused setup time is
    never added; `setup_allowance`, `reserve_after_setup`; pyrimaa
    doesn't charge setup overtime to the reserve. `reserve_after` takes
    a `Rounding` by how the time used was measured: `Gameroom` (whole
    seconds charged, as arimaa.com does; `past_clock` for an arimaa.com
    game, by its `Site`) rounds the addition up to a second, as the archive's
    game logs show, and `Exact` (games played here: matches, engine
    games) to the millisecond. A reserve over the limit is left as it
    is. A percent left out is 100, as the match rules say, but
    arimaa.com's server adds nothing for two fields (`2/2`): its games
    are read with `parse_arimaa_com` (the frontend's `arimaaCom`
    argument; `GameInfoView.arimaaCom` by the `Site`), and
    `Lobby::new_game` and `invite` send `explicit_percent`'s text. The
    percent is always written back. The minute is for
    humans: `with_setup_minimum` changes it (engine-only games use zero,
    the plain move time, with the same reserve rule). It isn't in the
    time control's text; records name it in a `SetupMinimum` tag
    (`SETUP_MINIMUM_TAG`, a time such as `0`), and no tag means the
    minute), `notation` (syntax only), and
    `game::Game`: moves plus cached positions per ply. It rejects third
    repetitions (`earlier_occurrences` gives the plies where the position
    stood, which the refusal names by move, or as the start), and a player whose only moves would all be third
    repetitions is immobilized (`outcome_with_history`, from
    `Game::outcome_after`/`GameTree::outcome_after`: a depth-first search
    for one turn ending outside the positions seen twice, memoized on
    `TurnBuilder::search_key`, run only when something has been seen
    twice). It plays moves from notation (`play_notation`, used for
    engine and server moves). `end_game` records external results; `parse`
    validates capture tokens, and `to_record` round-trips. A game from a
    set position (`Game::from_position`) starts at a later absolute ply
    (`start_ply`: 2 for `2g`, 3 for `2s`); plies in its API still count
    from its first position, and `move_label`/`is_setup_at` add the start.
  - `start`: set positions (the position editor). `StartPosition` (a
    position plus the move number of its first turn) reads the short
    format with an optional side or label (`12s [...]`) and the long
    format's board diagram, writes both, and takes 4steps's typed edits
    (`apply_edits`: `Ra1`, `Ra1n`, `Ra1x`, `g`/`s`).
    `check_start_position` lists `PositionProblem`s: too many of a piece,
    a piece alone on a trap, a rabbit on its goal row, a side without
    rabbits, and a side to move with no legal step.
  - `viewer`: arimaa.com's viewer variables, the files its old Flash
    client loaded and its puzzle pages still serve (format in
    `docs/UI-SURVEY.md`, section 6). `ViewerGame::parse` turns one into
    a `GameRecord` (puzzle positions written as partial "setups" become
    a `Position` tag; `2w pass` means silver to move), with `start` (the
    `startmove`, else the end) and the solver's side. It reads only what
    the format plainly means; mistakes in particular files are mended by
    errata where they're fetched (`howdah_gameroom::puzzles::ERRATA`).
  - `tree::GameTree`: moves with variations (design in
    `docs/VARIATIONS.md`). An arena of `Node`s with stable `NodeId`s; the
    first child continues the main line. Adding a move that's already a
    child reuses it, repetition counts only the path to the node
    (`set_repetition_immobilization(false)` leaves the repetition loss
    out; the session does that for a server's game, whose results are the
    server's, and shows a side left with only repetitions there as
    `SessionView.stuck`, from `only_repetitions`), and
    `from_game`/`to_game`/`main_game` convert to and from `Game`.
    `GameTree::from_position` roots a tree at a set position: node plies
    count from the root, `start_ply` makes them absolute (`label_of`,
    `label_after`, `setup_due`), and repetition counts from the root. Nodes
    carry an `Annotation` (comment, variation intro and PGN-numbered
    `Glyph`s). The session keeps its game as one. Comments can hold PGN
    commands (`[%emt 0:00:12]`): `comment_text` leaves them out, and
    `set_comment_text`/`set_command` change one part and keep the rest.
    `set_elapsed` writes `%emt` in whole seconds, `set_elapsed_ms` to the
    millisecond (games played here: the tourney runner and
    `Match::record_move_time`; a whole second has no fraction).
  - `record::GameRecord`: tags plus a `GameTree`, read from and written to
    the PGN-style record format (`parse`, `parse_all`, `to_record`). The
    reader is lenient (arimaa.com `Name: value` tags, `White`/`Black`
    names, `w`/`b` labels, `takeback` lines kept as variations; a
    `Position` tag roots the tree at that position, numbered from the
    first move's label, and the writer writes it from the tree);
    `Game::parse` goes through it and keeps the main line.
- `crates/howdah-aei`: async AEI controller (tokio; no UI deps).
  - `Engine`: spawns the process (no shell), runs the handshake, and sends
    typed commands. Messages are parsed with deadlines (`recv_until`), and
    `info pv` is split into turns. `SearchLog` reads bot_Sharp's search
    logs: the summary at the end (`log Depth 12.0233+ Eval 71 Time …`)
    and, with its `verbose` option, `ID`/`FS` progress lines with a PV.
    `Profile` (picked from `id name`: Sharp, OpFor, Generic) holds engine
    quirks: the options analysis needs and how to read scores (`Score`,
    from the mover's side). Our fork of Sharp
    (github.com/Janzert/arimaasharp) allows `verbose` outside dev
    builds.
  - `play_match`: engine vs engine with clocks, following pyrimaa's
    `game.py` (option names, timeouts, `stop` before the deadline, and
    losses by illegal move, crash, timeout, resignation or turn limit).
  - `src/bin/aei-test-engine.rs` is a random-move engine with misbehaviour
    modes, used by the tests. `--until-stop` makes it search until `stop`
    like an analysing engine, logging anything else sent mid-search as an
    error; the app's controller tests use it. `--name` sets its `id name`,
    so with `--mode lost-stop` it stands in for Sharp losing a `stop`
    sent right after `go`. `examples/match.rs` plays one game from the
    command line.
- `crates/howdah-gameroom`: client for the arimaa.com gameroom over ASIP
  (reqwest; depends only on `howdah-arimaa`). For a game on the server,
  the server is the authority on moves, clocks and results. Where paths
  differ, use the one that likely costs the server least, as the browser
  client does.
  - `wire`: `Record` decodes either reply format (`key=value` for ASIP
    1.0, JSON for 2.0); `encode_request` encodes requests.
  - `client`: `Lobby` (`login` the browser's way through `login.cgi`, or
    `login_asip`; `games` (live, recently finished, the user's and open
    games) from ASIP 2.0 `state`, read by `LobbyGames::from_state`;
    `reserve_seat`;
    `find_game_id`, a finished game's permanent id over ASIP 1.0;
    `watch`, which gets a viewer seat the browser client's way and follows
    it on `client3gs.cgi`, since ASIP viewer seats get moves only in ~10 s
    steps; `open`, the same by id for a live or a finished game; for playing,
    `new_game`, `cancel_open_game`, `my_games` and `play`, a player's
    seat the browser's way) and
    `GameServer` (`sit`, `game_state`, the `update`
    long poll, which adds each reply's new moves and chat to what came
    before and refetches the full state if the lengths don't match;
    `actions()` gives an `Actions` handle for `move`, `takeback`, `chat`
    and the like while another task polls). `Http`
    sends a Referer, spaces requests a second apart (except long polls),
    and logs exchanges through a `NetLog` with `password`, `sid`, `auth`
    and `tid` redacted.
  - `clock_sync`: `ClockSync` estimates the server's clock from replies
    stamped `timeonserver` (whole seconds): each request's send and
    arrival times bound the offset, the bounds are intersected newest
    first (dropping samples that contradict newer ones), and the
    estimate sits above the lower bound by the expected rounding
    (`1/(k+1)` s for `k` samples) plus half the quickest round trip. It
    works on the monotonic clock. Each `GameServer` (and its `Actions`)
    feeds one from every stamped reply (`Http::post_timed` times from
    when the request goes out, after the spacing wait), and the states
    it returns carry `ServerClock::estimate`d instants.
  - `state`: `GameState` from a reply: players, the moves played without
    numbers (`split_moves`, which applies the server's `takeback` lines), result (`parse_result`), and `ServerClock` worked out
    as the browser client does (`running` is false until the server
    starts the turn's clock, which it doesn't before the game starts;
    `turn_started_at`/`game_started_at` place the turn's and game's
    start on the local clock when estimated).
    `parse_chat` splits the `chat` field into `ChatLine`s
    (`<side> <label>: <text>`, raw text, the label sometimes missing).
  - `finished`: `RecentGame` (the lobby's `recentgames`) and
    `FinishedGame`, read from a finished game's viewer page
    (`opengamewin.cgi`, the `arimaa.vars` lines), with `record()` making a
    `GameRecord` (players, ratings, time control, `Rated`, date, `GameId`, result,
    and each move's time as `%emt`) and `state()` a final `GameState`.
  - `invitations`: `Invitation` (the lobby's `invitedmegames` and
    `iinvitedgames`, in `LobbyGames`) and the waiting page's answers
    (`parse_wait`). ASIP has no invitation actions, so `Lobby::invite`,
    `wait_invite` (the inviter's ~110 s long poll), `accept_invite`,
    `decline_invite` and `cancel_invite` use the browser lobby's pages;
    `invite` takes the ids from the redirect, or from the lobby's list
    when the server answers with an "Invitation Sent" page instead.
    `Lobby` is `Clone` so a long wait can run on a copy of the session.
  - `players`: the player search (`searchPlayers.cgi`, `PlayerMatch`),
    a player's past games (`pastgames.cgi?id=`, `PastGames`, 50 a page), the recent
    games (`recentgames.cgi`, the same rows, the last 100 with no paging,
    and it can take 30 s to arrive: `Lobby::recent_games` waits longer,
    and the app calls it on a copy of the lobby),
    and the postal games being played (`postalgames.cgi`, `PostalGame`,
    `Lobby::postal_games`; the lobby's live list leaves them out), read
    leniently from their HTML. The page writes times in the
    session's zone (the login's `timezone`, `Lobby::set_timezone`; the
    app sets the computer's), labelled "YLT", which is dropped. `Lobby::search_players` and
    `Lobby::player_games` fetch them. `profile`: a player's page
    (`playerpage.cgi?id=`, `PlayerProfile`: rating, RU, country, last
    seen, record, streak, their time zone from the page's clock), their
    rating history (`playerRatingHist.cgi?u=<username>`, JSON, the rating
    before each rated game, `RatingPoint`) and record by opponent
    (`pastrecord.cgi?id=`, `PlayerRecord`, with `RecordFilter` for
    rated/unrated and bots/humans), and the games against one opponent
    (`&oid=`, read as past games); `Lobby::player_profile`,
    `rating_history`, `player_record` and `games_against`, none needing
    a session. `OnlinePlayer` is who's logged in
    (`state`'s `online`, in `LobbyGames.online`, without those idle over
    `ONLINE_IDLE` as in the browser lobby), with `invite_me` (the
    gameroom's invite icon), `idle` (their last lobby request) and
    `busy`. `announcements`: `Announcement` (`state`'s `announce`, in
    `LobbyGames.announcements`, with the reply's `time`): `modified`
    (the last edit, not the posting) and the HTML message read into
    `Block`s of styled `Span`s (`parse_message`: paragraphs, list items,
    bold, italic, http(s) links resolved from the gameroom; comments,
    scripts and other markup dropped), so no server HTML reaches the
    app. `Error::Expired` is a lobby session
    that's gone (an ASIP error or the "Session Expired" page).
  - `chat`: the gameroom's chat room (`/arimaa/chat/srv.cgi`, plain
    text): `ChatClient` (`fetch`, which enters the room the first time,
    `users`, `say`, `leave`; its own `Http` in the app so its spacing
    never delays a game's requests), with `user` and the `auth` from
    `state`'s `me` (`LobbyGames.chat_auth`; `chat_count` is
    `chatCount`), `ChatEvent`s from the log, and `format_message`, the
    room's formatting as `MessagePart`s (links, faces, piece symbols,
    `/me` emotes); `position_link` reads the game in a `planGame.cgi`
    link (a viewer's `movelist`) or the position in a `boardimg.php` one
    (`ranks`; its side to move is a guess from `orient`); `game_link` and
    `puzzle_link` the ids in links to a finished game or a puzzle. `archive` asks `archsrv.cgi` (no login) for the 24
    hours from a moment; `ChatEvent::to_line` writes an event back as a
    log line.
  - `comments`: a finished game's comments (`comments.cgi?gid=<id>&view=comm`,
    the frame that lists them; no login): `GameComment` (writer, when,
    text), `parse_comments`, `Lobby::game_comments`. `PastGame.comments`
    is the count the past games pages give. A game's chat isn't among
    them.
  - `puzzles`: the puzzle pages (`/arimaa/puzzles/`, no login, the
    same Referer gate as the gameroom): `parse_puzzle_list` (`list.cgi`,
    groups by heading), `parse_puzzle_page` (`show.cgi?p=`: question,
    hint from its `answer()` script, author), and `Puzzles` to fetch
    them and an answer file (`show.cgi?w=`), with `ERRATA` (per-puzzle
    find-and-replace fixes for files with mistakes) applied.
  - `bots`: the server's bots (4steps's bot launcher). `parse_bot_list`
    reads the bot ladder's page of them all (`botLadderAll.cgi?u=<player
    id>`, no session; `ServerBot`, by the table's header names; the record
    only when the page names a player), `parse_bot_ladder` the official
    bot ladder (`botLadder.cgi?u=<player id>`, `BotLadder`: the bots above
    the player and below), `parse_bot_page`
    a bot's control page (`BotInfo`: time control, rated, status, and
    whether players may start it, from its player section only).
    `Lobby::server_bots`, `bot_ladder`, `bot_info` and `start_bot` (posting the page's
    player form, `side` being the bot's; only to pages under
    `/arimaa/bots/`, `Lobby::bot_page`). The bot then opens a game in
    the open games. `Lobby::play_unrated` sits as `play` does with the
    browser lobby's unrated-mode cookie (`unrated<player id>=1`,
    `LobbyGames::user_id` from `state`'s `me`), which makes a rated bot
    game unrated.
  - `examples/probe.rs` runs it against the live server by hand (see the
    parent repo's notes on probing first; `probe play` takes seats and
    plays from commands on stdin). Never in tests or CI.
- `crates/howdah-tourney`: engine tests (plan in `docs/TOURNAMENTS.md`;
  no UI deps). A `TestSpec` (`test.toml`: two engines, time control,
  `setup_minimum` (none by default: setups get the move time; records
  and `LiveGame` carry it as the `SetupMinimum` tag), `max_pairs`,
  `sprt`) and a `TestDir` holding it, engine snapshots
  (`engines/`, with source and SHA-256), `results.jsonl` (`GameEntry`
  per game, appended and synced as it ends; the state of a test is the
  spec plus this log) and `games/`. `run` plays the games not yet
  logged, in colour-swapped pairs (engine 1 gold in game 1), across
  `concurrency` slots that each keep a process per engine, and reports
  `RunEvent`s; `StopHandle` starts no more games. `summarize` counts
  complete pairs: Elo, LOS, and the SPRT (variance with one pseudo-pair
  per outcome, decided at the first crossing in log order), and
  `decide_chance` (`TestInfo.decide_chance`) the chance an undecided SPRT
  still reaches a bound within the pair limit, and `project`
  (`TestInfo.projection`, kept per test until the counts change) a
  simulation of the rest of the test with its own endings, for the
  chance of each and the games left (design and calibration in
  `docs/TOURNAMENTS.md`); below the SPRT's
  `undecided_below` the runner ends the test (`RunEnd::Undecided`,
  checked after every game; changeable per test like the pair limit,
  `Daemon::set_undecided_below`). The
  `howdah-tourney` binary is its command line (`new`, `run`, `show`
  here; the rest through the daemon); engines run in their own process
  group so Ctrl-C reaches only it.
  - SPSA tuning (`spsa.rs`, design in `docs/TOURNAMENTS.md`): a spec
    with `[spsa]` (iterations, pairs per iteration, OpenBench's gain
    constants, `[[spsa.params]]` of AEI options) and one engine, which
    plays both sides (`TestSpec::engine`, `side_names`: `<name>+` at
    θ + cΔ, `<name>-` at θ − cΔ). `SpsaRun` lives in the `TestRun`'s
    state: `next_game` draws an iteration's point as its first game goes
    out (`spsa-points.jsonl`), `play_game` sends each game's values
    (`game_options`) before it, and `finish` steps θ once an iteration's
    games are all logged (`spsa-history.jsonl`, θ by name). Its pair
    limit is `pair_limit()`; `TestInfo.spsa` is `SpsaInfo` (θ, and each
    parameter's `c` for the next iteration); `Daemon::spsa_history`
    (`GET /tests/{id}/spsa-history?skip=N`) reads the steps after the
    first `N`.
  - Start positions (`positions.rs`, design in `docs/TOURNAMENTS.md`):
    `[positions]` (`file`, `sides`: `both` or `to_move`) names a file of
    positions, one a line as the moves from the start; `TestDir::create`
    checks it and copies it in as `positions.txt`. `Positions::for_game`
    picks a game's start (with `to_move`, game 1 a gold-to-move position
    and game 2 a silver-to-move one, so `GameEntry::gold_of` still holds),
    and `play_match_from` (howdah-aei) sends its moves as `makemove`s
    before play goes on. `GameEntry.position` and `start_ply` log it,
    and the record's `StartMove`/`StartPosition` tags
    (`START_MOVE_TAG`, `START_POSITION_TAG`) and a comment on the start's
    last move name it; the start's moves have no times in the record or
    `LiveGame.used_ms`.
  - Pools (`pool.rs`, design in `docs/TOURNAMENTS.md`): a spec with
    `[pool]` (`min_pairs`, `outlier_z`, `anchor`, `seed`) and two or more
    engines (`EngineSpec.retired`: no new pairs), playing until stopped
    or `max_pairs`. `PoolRun` lives in the `TestRun`'s state: `prepare`
    picks a pair's matchup (`choose`: coverage, then the variance a pair
    would remove, with games in play counted, times `relevance`) as its first game goes out,
    and `GameEntry.engines` logs it (sides stay by index; `sides`,
    `pair_names`, `pair_engines` resolve them, and a slot's `Slotted.index`
    says which engine it holds, swapped when the pair differs). Adding
    (`TestRun::add_engine`, snapshotting with `TestDir::snapshot_engine`)
    and retiring rewrite `test.toml` (`TestDir::write_spec`); an engine
    failing again and again is retired (`RunEvent::EngineRetired`) while
    two others can play. `pool_info` (`TestInfo.pool`, `PoolInfo`) fits
    Bradley–Terry ratings with a prior, intervals against the anchor,
    and each matchup's `z` and outlier flag. `Daemon::add_engine`,
    `set_engine_retired`; `TestInfo.running_engines` names a pool's
    running pairs.
  - `Daemon` (`daemon.rs`): a queue of tests in a data directory
    (`default_data_dir`: `$HOWDAH_TOURNEY_DIR`, else `tourney/` in the
    app's local data dir), each with a `state.json` (`TestStatus`,
    priority, pair limit, games at once if changed, end), sharing `slots`.
    Slots run `play_slot` with the daemon as its `Picker` (highest
    priority first; a test's `concurrency` caps it, and
    `set_concurrency` changes it while it runs); `run` uses the same slots with a one-test
    picker. `TestRun` (`runner.rs`) is one test in play. Clients see
    `TestInfo`s and `DaemonEvent`s (a broadcast). `remove` takes a test
    that isn't active out (`retire` makes slots drop its engines first),
    zipping it into `archive/` or deleting it; `shutdown` starts no more
    games (`now` abandons the running ones) and `cancel_shutdown` calls off
    one that isn't `now`, until `closed` returns; `archived` reads the
    zips (`ArchivedTest`), `restore` unzips one back into the queue and
    `delete_archived` deletes one.
  - `server` (feature `server`): the HTTP API on 127.0.0.1, with a
    bearer token from `daemon.json` (`DaemonInfo`, mode 600), and
    server-sent events; routes in its doc comment. Engines' search output
    in running games (`EngineLine`, kept per side in the live state) has
    its own broadcast and a stream per game (`GameOutput`). `client` (feature
    `client`): `Client` and its `EventStream`.
- `crates/howdah-db`: the game database (plan in `docs/DATABASE.md`;
  `rusqlite` with the bundled SQLite; depends only on `howdah-arimaa`).
  `Database::open` creates or migrates a file (`schema.rs`: an
  `application_id`, `user_version` as the schema version, numbered
  migrations in `migrations/`, SQL or Rust, each in a transaction; a
  newer file this build can still read, by `meta`'s `min_reader`, opens
  read-only). `GameData` is a game as stored: header columns (players,
  ratings, event, site, time control, rated, postal, date, times, the
  result as letters, so old arimaa.com draws and `p`/`n`/`a` endings
  keep their place), other tags, and a `GameTree` (`None` for a game
  known only by its header). `from_record`/`to_record` convert, with
  `GameId` as the source key's id and the server `Site` names as its
  source (`source_for_site`: a host name other than arimaa.com's,
  normalised; anything else is arimaa.com); a game with a source key gets
  `gid_for` it as its `gid`, the same in every database. `save` upserts
  by row id, `gid` or source key; `load` replays it. `SaveMode::Source`
  (imports, fetches) updates headers and the source's kinds (times,
  chat, move list) and leaves the user's variations and annotations
  alone when the main line is the stored one; `save_record` saves a
  record over a game keeping the headers a record lacks (player ids,
  times), and merges into the game that has its `GameId` if another
  does. Storage: the main
  line is one blob (`codec.rs`: a setup in 8 bytes of nibbles over the
  home squares, so setups come back in square order; a turn as a step
  count and a byte per step, square times 4 plus direction, with pieces
  and captures from the position), variations are `nodes` rows (a node
  reference is a main-line ply, or `-id` of a row), and comments, intros,
  glyphs, the main line's `%emt` times (one blob, put back first among
  a comment's commands), the chat and an unreplayable move list are
  `annotations` (by node, kind and author; `''` is the user). `archive`
  imports the `allgames*.zip` files (`Database::import_archive`,
  skipping files unchanged since; rows replayed on up to 8 threads, a
  failing move ending the moves with `replay_error`; times from the log's
  clock lines, else from when moves arrived). The `howdah-db` binary:
  `import DB PATH...`, `stats DB`, `show DB ID|arimaa:ID`, `list`,
  `verify`, `publish OUTDIR PATH... [--new-base] [--cap PCT]` (the base
  database: a fresh import, `strip_for_base` (no indexes or
  fingerprints), vacuumed; `base::publish` packs it with zstd level 22
  and a 128 MB window as the base when asked or when there's none,
  records when each game was first published in `seen.txt` (blocks of
  arimaa.com ids under `@<time>`, appended, kept with the manifest), rebuilds
  the deltas (the games first published since 1, 2, 4, … publishes
  back and since the base, up to a share of the base's size), and
  writes `base.json`, a `base::Manifest`; `base::plan` picks what a
  database needs from the time it reached) and `merge DB OTHER` (`Database::merge_from`: games
  matched by `gid` then source key, added with their tags, variations
  and annotations, or filled in when only their header was there, else
  kept as they are, taking the other's headers only where theirs are
  empty (`FILLED_HEADERS`: a game fetched before the archive had it gets
  its event, site and times from the base later); players by site key, else name; position data where
  there's none from the same author; the other file's uuid becomes an
  `origins` row; new games' ids are offset past the highest, so it's
  bulk SQL through an attached database, 8.5 s for the whole archive).
  Sharing (`share.rs`, `merge.rs`; DATABASE.md "Step 7"):
  `Database::export` (`ExportOptions`: a `Selection` of games,
  variations, comments, times, chat, `PositionScope` evals by engine,
  and the author naming the exporter's origin) writes a new database
  carrying each row's origin and only the `origins` rows used;
  `import_file` merges a copy (`VACUUM INTO`, so the file is left as it
  is) with origins mapped by uuid, trees of games both have joined by
  move path (`join_game`; only games that differ are looked at), an
  annotation both changed kept beside under its origin's name
  (`conflict_author`; same origin: newer wins, the import's on a tie),
  and evals replaced when deeper; `import_records` saves records into a
  scratch database and merges it, matching games by fingerprint too
  (records only), records with an `Annotator` each in a scratch database
  whose uuid comes from the name (`annotator_uuid`), so one engine's
  analyses are one source. The archive's packs (a base and its deltas,
  each a database with its own uuid) go in with `merge_archive`, which
  keeps their own data under one origin, `ARCHIVE_NAME` (`base`) with
  `archive_uuid`, the same in every database, so the archive is one
  source; `collapse_archive` joins the one-per-pack origins of
  databases from before that (at the next update, and when the app's
  `Library` opens). Variations keep their origin
  (`nodes.origin`, none for this database's own; `save` carries it and
  the user's annotations' origins across renumbering, `node_map`).
  Lines a game has from the import's sources that the import's don't
  reach are earlier lines (`Earlier`): `import_file_with` and
  `import_records_with` take `EarlierLines` (`Keep`, `Replace`: removes
  those wholly from the sources, `Ask`: changes nothing if any, setting
  `MergeReport::undecided`); `remove_origin` removes a source's lines
  the same way.
  `origins`, `remove_origin` and `Filter::from_db` are the sources.
  `howdah-db export|import-db|import-records|origins|remove-origin`.
  `setups.rs`: the setup explorer. A `Setup` key is 16 letters, a1 …
  h2 seen from gold's side (silver's ranks 8/7 read as 1/2), mirror
  images one key with the elephant on files e–h, a reply mirrored with
  gold's; `Database::setup_stats` (`SetupLevel`: gold, silver, replies
  to a gold setup) reads the setups from the move blobs and groups in
  Rust, with no derived table. `Filter`'s `gold_setup`/`silver_setup`
  use the SQL function `howdah_setup`, registered on each connection
  (never in the schema); `search::conditions` is the WHERE both share.
  Grouped rabbits first (`setup_groups`, a `SetupGrouping`: `GroupBy`
  `Rabbits`, `Majors` (rabbits, E, M, H) or `Setup`, `within` a group of
  the level above), the setups are turned by their rabbits
  (`Setup::oriented`: rabbits on earlier squares, else the elephant on
  e–h), so a rabbit structure and its mirror image are one group, and a
  row's key is a `SetupPattern` (letters, `.`, `?` for any piece, sets
  such as `[CD]`); the filter's setups take patterns too
  (`howdah_setup_like`, matching either way round).
  `howdah-db setups DB [--by rabbits|majors] [--within PATTERN] [--limit N]
  [gold|silver|KEY] [PLAYER]`.
  `explore.rs`: the move tree and position search. `Filter::position`
  (a `PositionQuery`: `Exact`, pieces and side to move, or `Pieces`, a
  pattern, whose `choices` (`pieces_or`, an `Allowed` per square) are
  squares holding any one of a few pieces of either color, nothing, or
  any piece) makes `search`, `setup_stats` and `explore` use a scan
  (`Database::scan`): the filter's games replayed with `Replay` (raw
  steps, no legality checks) on up to 7 threads, each until it reaches
  the position or has lost a piece the position has; the last 8 scans
  are kept while `total_changes` stays. `Database::explore` groups the
  next moves by the position they lead to (`MoveStat`, `Tally`);
  `GameSummary::position_ply` is where a listed game first reached it.
  `Filter::exclude` leaves out one game. `Mirrored` also matches the
  mirror image (`mirror`), its next moves mirrored back, and
  `line_position` builds the position after a setup pair's keys and
  moves, for the setup explorer's line (`Library::line`,
  `library_line`). The workspace's dev profile
  optimizes `howdah-arimaa`, `howdah-db` and `libsqlite3-sys`, or a scan
  takes seconds in the dev bridge. `howdah-db explore DB [--pieces]
  [MOVES|POSITION]`.
- `crates/howdah-render`: draws positions as images with the app's image
  board themes and piece sets (`image` crate; depends only on
  `howdah-arimaa`). The classic manifests and files are embedded from
  `packages/board/src/themes/classic/` (a new image board needs adding to
  `BOARDS`, a new image piece set to `PIECE_SETS`; it reads PNG and JPEG
  only, so the SVG sets, Figurines, Wedges and Xiangqi, and the Xiangqi
  board aren't in it), and pieces are placed
  as the board does: centred in the board's `grid`, scaled by the piece
  set's `pieces.scale`. The `howdah-render` binary reads anything
  `StartPosition::parse` does, skipping `#` lines (`--board`, `--pieces`,
  `--size`, `--flip`; `.jpg` output drops alpha).
- `app/src-tauri`: thin shell.
  - `session.rs` has the pure state logic: a `GameTree`, the line being
    shown (`line`, root to a leaf) with a cursor ply on it, the in-progress
    turn, setup draft, and stable piece ids for animation (computed along
    the line). Committing anywhere adds a branch (`show` moves to it);
    nothing is truncated. Unit-tested, no Tauri types.
    - `followed` remembers the child last shown after each node, so a line
      through a node (`Session::line_through`) continues the way the user
      last went rather than down the main continuation, as lichess does.
    - `goto_sibling` (`↑`/`↓`) and `goto_branch` (`Shift+←`/`→`, the
      previous or next move on the line with alternatives) navigate the
      tree; `set_comment`, `toggle_glyph` and `toggle_collapsed` (folded
      variations, which stay open while the cursor is inside one) edit it.
    - It's either free play or a *match*: a player per side (human or
      engine), an optional time control per side (with the game time limit
      and turn limit enforced), and a `generation` counter bumped on every
      new game or match change, so stale engine replies are ignored.
    - A match plays one line, ending at `Match::live` (always on the main
      line). A human's move at the live node on their turn is played
      (`plays_live`); any other move is a plan, added as a variation and
      never sent. Setups can't be planned (`can_input`). Plans after the
      live node stay when the game ends, as analysis: only results on the
      board (`Node::is_terminal`) stop input, and the main line stops at a
      node with a result.
      `goto_live` shows the live node.
    - Continuous entry (`continue_turns`, on unless the setting turns it
      off): a step after a full turn finishes it (`full_turn`) and starts
      the other side's, so a line can be stepped through without
      committing. It never plays a move: at the live node the turn becomes
      a plan. `commit_turn(plan)` plays the turn (or keeps it as a plan);
      with no turn, it plays `plan_to_play`, the plan's move after live
      on the shown line.
    - Undo (`undo_step`) with no step to undo reopens the move into the
      shown position minus its last step (`reopen`; the move stays in the
      tree). At the live node it's a takeback, if the match allows them
      (`MatchSpec.takebacks`): `take_back_target` goes back to the last
      position with a human to move (one ply between engines, never into
      the setups), and the clocks are restored from `Match::turn_starts`.
      The taken-back moves stay as the continuation, and become a
      variation when a different move is played. The controller stops an
      engine whose turn was taken back and ignores its reply.
    - `SessionView.startSetups` writes a set position from move 2 as the
      setups that would place it, for the move list only: the tree stays
      rooted at the position, since those setups are rarely legal.
    - Games from a set position: `new_game_from` (free play) and
      `start_match_from` (`start_match` is it with none) refuse a
      position `check_start_position` finds problems with; `shown_start`
      gives the shown position to the editor, with its move number.
    - Puzzles: `load_puzzle` (from `load` for viewer variables, or
      `Backend::open_puzzle`) keeps the moves after the puzzle's start
      as its solution, out of the tree. `check_puzzle_move` (after a
      committed turn, and a continued one) checks a move from the
      frontier: the solution's position or a win is found, and the
      reply is added and animated (`take_puzzle_animation`, which
      `Backend::commit_turn` returns); anything else is `Wrong` and stays
      as a variation. Continuous entry stops at the frontier.
      `show_puzzle_answer`, `puzzle_retry` and the hint
      (`set_puzzle_page`) finish it; `SessionView.puzzle` shows it.
    - Engine moves enter through `apply_engine_move`, as the live node's
      first child (a matching plan becomes the move). The board follows
      them only if you're watching the live position.
    - A `Player::Remote` plays elsewhere (a gameroom game). Its moves
      arrive through `sync_remote`, the full list the server reports: new
      moves are played, and a shorter or different list moves the live node
      back (a takeback on the server). Several new turns at once (a long
      poll bringing a move and a quick reply, a reconnect) come back as
      `RemoteMoves` (`catch_up`): the last one's animation, and the ones
      before it as `SessionUpdate.earlier` (`QueuedMove`s, each with the
      pieces after it), which the board queues first, so they play as any
      backlog does; a setup among them (joining the game) snaps. With a remote side the server keeps
      the clock (`Match::server_clock`): `set_remote_clock` sets it,
      `finish_remote` ends the game, and the session never flags time or
      the turn limit itself. A human's move at the live node in such a
      game is *sent*, not played (`Match::outgoing`, `SessionView.sent`):
      it becomes the main continuation and is shown, `outgoing_move()`
      gives it (with capture tokens) to whoever talks to the server, and
      `sync_remote` plays it once the server's list has it. Only one move
      is on its way at a time; a different server move or the game's end
      drops it, and `move_refused` turns it back into a plan (Enter
      resends it).
    - Takeback requests in such a game (`Match.takeback`):
      `request_takeback` asks for the user's last move back (refused
      while a move is on its way or a request is open, and in rated games:
      `forbid_takeback_requests`), `answer_takeback`
      answers the opponent's. `outgoing_takeback` gives what to send,
      `takeback_sent`/`takeback_failed` record how that went, and
      `sync_takeback` follows the server's `takeback` field (after
      `sync_remote`, whose going back settles an accepted request; a
      shown request of the user's that disappears without that was
      declined). `SessionView.takeback` and `takebackBlocker` (why the
      user can't ask now, the disabled button's tooltip) show it.
  - `controller.rs`: a background coordinator task per session, plus one
    actor task per engine process. `Controller::shutdown` ends it when its
    session closes, which quits its engines.
    - It watches the session (`engine_turn`, `turn_deadline`), asks the
      engine to think, and keeps the engine's move list in sync (`newgame`
      plus `makemove`s when the history diverges).
    - It sends `stop` shortly before the deadline, flags timeouts, and turns
      engine failures into forfeits. A search that ends without a move
      after `stop` (`Profile::ends_search_without_move`, older Sharp
      builds) is over for analysis; a player is sent `go` again and
      `stop` again 100 ms later (`RESTOP_DELAY`).
    - Commands call `Controller::poke()` after every change.
    - A game from a set position carries it in `EngineTurn.start` and
      `AnalysisTarget.start`: `prepare` sends `setposition` after
      `newgame`, and keeps sending only new moves while the start and
      the moves so far match what the engine was told (`Told`).
    - Engine output goes out as `engine://output`, numbered (`seq`) and
      kept in the session too (`Session::record_engine_output`, 150 lines
      a side, cleared with the game), so an engine panel that opens or
      starts over later loads it (`engine_output`) and adds only newer
      lines.
    - A game's engine player carries options for that game
      (`Player::Engine.options`, from `PlayerSpec`), sent over the
      engine's saved ones when its process starts. `set_engine_options`
      replaces them mid-game without a restart: the actor sends the ones
      that changed (`ActorCmd::SetOptions`) at once if the engine is idle,
      otherwise after its `bestmove`, and passes on what the engine says.
      An option dropped from the list keeps its value, so the frontend
      sends the value to go back to (`gameOptions` in
      `lib/engineOptions.ts`).
    - Analysis (design in `docs/ANALYSIS.md`): a separate actor searches
      `Session::analysis_target()` (the shown node; a turn being entered
      is ignored) until it changes. A `Think` mid-search stops the search
      and waits for its `bestmove` first, and only the newest queued
      `Think` runs. PVs are checked with `Game::play_notation` into
      `PvTurn`s, scores turned to gold's side, and snapshots sent as
      `analysis://update` (`AnalysisView`) at most every 100 ms. An
      engine keeping its tree (Clew's `keep_tree`, on for analysis,
      `Profile::keeps_tree`) reports each search's own playouts and time;
      `Analysis.kept` adds what that process searched of the line before,
      so lines and runs count totals (a run's search takes only what its
      time in all adds). The
      session keeps each engine's line per node (`store_analysis`), shown as
      `SessionView.storedAnalysis` on return. `add_line` adds a PV as a
      variation (a plan in a match), and its first move takes the
      engine's line from its parent when that starts with the move
      (`carry_eval`: the PV less its first turn, kept like any line;
      `annotate_game`'s variations too); `preview_line` is the hover
      preview.
      Game mode (`AnalysisMode`, `set_analysis_mode`, the panel's mode
      menu; `begin_game_run` starts a run whenever an engine runs in it,
      and a run that ends stops its engine, saying why in
      `SessionView.runEnd`) runs `start_sweep` (a budget in all or `None` until
      stopped, which deepens everything once settled; `Session`'s `sweep`,
      a `sweep::Run`), which gives each main line position a quick look, then
      refines from priorities (self-consistency, spikes, marks near a
      threshold, closeness) in batches in game order, each visit at
      double the last; in a match it follows new moves (`sweep_live`):
      a new move cuts the search under way short (`Run::cut`, credited
      as one search of the time it had), and until the game ends only
      searches that fit the side to move's median move time
      (`Session::median_move_time`, its last 5 timed moves; else the last
      move's time) are planned, else the most
      worthwhile positions for that time (`Run::capped_search`: added to
      a kept tree, `AnalysisTarget.added`), else the live position
      (`Run::set_pace`); after the game the budget is spent even when
      every move is settled (`Run.after_live`), and `focus_sweep` (an eval graph click) refines a move next. Each
      search's time is `AnalysisTarget.time` (in all, with a kept tree's earlier search); when it's up the coordinator
      sends `stop` and moves on at the `bestmove` (`sweep_step_stop`, then
      `sweep_step_done`, which charges the time to the `stop`), or after
      `STOP_TIMEOUT` without one. A position left without an eval is
      searched again (`sweep::priorities`, up to `UNEVALUATED_QUICKS`).
      `sweep_entries` is the main line as the run sees it, and
      `MoveMark.provisional` says whether more search may change a mark.
      A node keeps the line from the most search (`more_search`: nodes,
      then depth, then time, as `howdah-db`'s merge does). `judge_move` marks moves
      from the evals around them; `annotate_game` adds the marks to the game.
      `session/retro.rs` is "Learn from your mistakes" (design in
      `docs/MISTAKES.md`): `Retro` holds the side, the mistake being
      solved and what's done; `check_retro_move` judges a move played at
      it, through timed searches (`Probe`, on `AnalysisTarget.probe`)
      whose results come back by `retro_searched` and never go to the
      frontend. While `concealed`, the view leaves out the shown and
      prior lines, and `retro_hidden` every variation and engine line in
      the move list.
      No analysis while the user plays an online game
      (`Session::plays_online`): `set_analysis` refuses an engine,
      `start_match` turns it off, and `SessionView.analysisAllowed`
      disables the button. Ending the match mid-game ("Leave game")
      sets `left_online`, which keeps it refused until another game
      replaces the session. Watching is fine.
  - `gameroom.rs`: playing and watching arimaa.com games (use cases 2
    and 3; how and why in `docs/GAMEROOM.md`). `Gameroom`
    holds the login (`login`, what was typed, a username or an email
    address; `player`, the gameroom username from `state`'s `me`, which
    `login` asks for at once and the status, the lists' `user` and
    `ends_old_login` use) and lists live and recently finished games
    (`gameroom_games`). `open` (command `open_gameroom_game`) opens a game
    by id: a finished one is loaded whole as a record, shown from the
    start (`Session::load_record_from_start`), a live one is watched as
    below. "Remember password" saves the
    login in `gameroom-login.json` in the config dir (`SavedLogin`, mode
    600): the password XORed with a fixed key and hex-encoded, which is
    obfuscation, not encryption. Lobby calls go through `with_lobby!`: an
    expired login is renewed with the saved one (`relogin`), or else the
    user is logged out. `search_players` and `player_games` find a
    player's games. The password never goes back to the
    frontend: a login with an empty password uses the saved one, and a
    login without "remember" deletes the file. `watch` seats a viewer (`Lobby::watch`), starts a match between
    two `Player::Remote`s in the session (with record tags), and spawns a
    task that long-polls the game server (`maxwait` 300 s, as the browser
    client does). Each reply goes through `apply`: `sync_remote`,
    `set_remote_clock`, `finish_remote`. The task stops when the game ends,
    on `stop_watching`, or when the session's generation changes; failed
    polls are retried with a pause growing to 30 s, or to 5 s after a
    network error (`NETWORK_BACKOFF`), so play resumes soon after the
    network does. `SleepWatch` notices the computer having slept (the
    wall clock ran ahead of the monotonic one) and drops the old poll
    for a full `gamestate`. `Http` sets TCP keepalive (15 s idle, 5 s
    probes, 3 tries), so a long poll on a connection that died silently
    fails in about half a minute, and drops pooled connections after 4 s
    idle (`POOL_IDLE`; the server closes them at 5 s). The server can
    close a long poll's connection right after a reply without saying
    so, so the first network error after a good reply is retried at once
    (`retry_at_once`) before the watch shows the connection lost. The sender checks the state before
    sending a move again and doesn't resend while that check fails
    (the server would refuse a move it already has). When the game server
    drops the seat (a server error), `reseat` takes a new one, up to
    `MAX_RESEATS` times in a row, not counting tries the network stopped
    (`ErrorKind::Network`), and also when a `gamestate` gets no reply
    (`Error::NoReply`: a cleared table); if the game ended meanwhile it asks
    `findgameid` and applies the finished game's final state and move
    times (a gameroom id alone could open an unrelated old game with the
    same number). App shows `WatchState::Reconnecting` and `Failed` over
    the board (`.connection-alert`); `set_state` never takes an ended or
    failed watch back to following or reconnecting (`stays`), since the
    sender outlives the follower. Its state goes out
    as `gameroom://watch` (`WatchView`, only when changed). Playing
    (`play`, command `play_gameroom_game`) takes the user's seat at a
    side the browser's way (`Lobby::play`); `start` makes the seat's side
    (`GameState.role`) `Player::Human`, and a second task, `send_moves`,
    posts `Session::outgoing_move` with the seat's `Actions`. It wakes on
    `Watch::poke` (from `Backend::mutate`) and on a timer: a move not back
    after `CONFIRM_WAIT` (growing with each try) is checked against a
    `gamestate` and sent again, since the server answers `ok` to moves it
    drops; an error reply calls `move_refused` and shows the message in
    `WatchView.refused` until a move goes through. The game's chat is
    `WatchView.chat`, parsed afresh from each state; `Watch::chat`
    (command `send_gameroom_chat`) posts a line from the user's seat,
    with newlines made spaces and empty messages refused (the server
    would add an empty line). `Watch::resign`
    (command `resign_gameroom_game`) posts `resign` with the seat's
    `Actions`, which the `Watch` keeps; the result arrives with the next
    update. In a server game the user's player shows their username (the
    record's tag) rather than "Human". The same task sends takeback requests and answers
    (`send_takeback`); a request the server hasn't shown after
    `CONFIRM_WAIT` is checked with a `gamestate` and dropped if missing. A player's reseat takes the same side again.
    `Gameroom::start_bot` (command `start_gameroom_bot`) starts a server
    bot and polls the lobby (`BOT_POLL`, up to `BOT_WAIT`) for the game
    it opens (`new_bot_game`: the newest open game with the bot at its
    side that wasn't there before); `play_with` (command
    `play_gameroom_game` with `unrated`) sits in the gameroom's unrated
    mode, with the player id kept from the lobby's lists.
    `create` (command `create_gameroom_game`) makes a game with `newgame`
    and sits as `play` does (the browser's way; `newgame`'s own seat goes
    unused); `cancel_gameroom_game` cancels an open one, and starts a new
    game in the session if it was playing it. Until an opponent sits
    (`WatchView.waiting`: not started, the other seat empty) the sender
    holds the user's first move, and `follow` wakes it when they arrive.
    An opponent who sits later is named from the state
    (`Session::set_remote_name`, with the record's tags), and the clock
    stands still until the server starts it (`RemoteClock.running`).
    The session's remote clock is anchored at the estimated turn start
    (`RemoteClock.turn_started`, falling back to counting back from the
    reply), and on the user's own turn it starts earlier by the one-way
    delay, so it shows the time left for a move sent now. A
    session's `Watch` lives in its `SessionHandle`; `new_game`,
    `load_game`, `start_match` and `end_match` stop and forget it. The
    record gets the archive's `Event` and `Site` (`howdah_gameroom::SITE`,
    "arimaa.com", which `FinishedGame::record` and the archive import,
    mapping the archive's "Over the Net", give too), and at
    the end the permanent id as `GameId` (`WatchView.finishedId` too): from
    the final state's `finishedId`, or else `find_id` asks `findgameid` up
    to four times, 2, 4, 6 and 8 s apart, since the server may not know it
    right after the end. `complete_record` then fetches the finished game
    and passes its moves to `Session::complete_remote`, which plays any
    beyond the ended line (`GameTree::unend_line` takes back the early
    result; the rules' own results stay) and ends it again with the same
    result, since the server can report a result before the last moves;
    then its move times fill in the line.
  - `chatroom.rs`: the gameroom's chat room (`docs/GAMEROOM.md`, "The
    chat room"). `ChatRoom` (in `Gameroom.chat`) enters with a
    `ChatClient` from `Gameroom::enter_chat` and runs a task asking the
    room for new events (5 s while its panel is shown, `set_active`, and
    busy, 10 s while shown, 30 s otherwise; the room times out at about a
    minute), keeping the last 400 as `ChatEventView`s, formatted, and
    sending `chatroom://changed` (`ChatRoomView`) when something
    changes. `leave` says `out` (also on logout and, from `lib.rs`, on
    `RunEvent::Exit`). `game_seen`, called from `gameroom.rs`'s `begin`
    and `follow` with every state at a seat, leaves the room once per
    game when `leaves_chat_for` (a rated, non-postal game between people,
    or an event game) and auto-leave is on (`set_chatroom_auto_leave`,
    from the `leaveChatForGames` setting); bots are `bot_` names or the
    lobby's flagged ones (`Gameroom.bots`). Debug builds take
    `HOWDAH_CHAT_URL` for a stand-in room. Each fetch's events also go to
    the chat archive (a visit chunk).
  - `chat_archive.rs`: the chat room's log kept locally (`ChatArchive`,
    in `Gameroom.archive`; `chat-archive/` in the app's local data dir,
    `Backend::with_chat_archive_dir`, the dev bridge's config dir). A set
    of chunks, each a stretch it covers in full plus its events
    (`index.json` and `chunks/<id>.tsv` as log lines): archive requests
    (`fetch_day` asks from the start of each gap in a local day, up to
    three requests; today only past the last half minute) and visits to
    the room (`live_begin` from the entry backlog, which is the log's
    unbroken tail, and `live_extend` with each fetch). Where chunks
    overlap, archive chunks win over visits, then the newest; events
    outside every span are merged without duplicates. `month` and `day`
    give `ChatDaySummary`s (messages, people, coverage with the kept
    stretches) and a day's events; `earlier` the log before a moment,
    for the room's log (`docs/GAMEROOM.md`, "Scrolling back in the
    room"); changes go out as `chatarchive://changed`. `chat_base` is arimaa.com's chat directory,
    or `HOWDAH_CHAT_URL` in debug builds.
  - `tourney.rs`: engine tests, as a client of howdah-tourney's daemon
    (plan in `docs/TOURNAMENTS.md`; data dir `howdah_tourney::default_data_dir`,
    or `Backend::with_tourney_dir`, which the dev bridge points at
    `dev-bridge-config/tourney`). `Tourney::status` starts a task passing
    the daemon's events on as `tourney://changed` (`TourneyUpdate`),
    reconnecting every 3 s. `test_spec` turns two engine-list entries into
    a `TestSpec`, or two or more into a pool (`NewTestSpec.pool`);
    `add_engine` adds one to a pool, named apart from its engines. `open_game` loads a finished game's record, or follows a
    running one in the session: a match of two `Player::Remote`s fed by
    `sync_remote`, `set_remote_clock` and `finish_remote` from the
    daemon's `movePlayed` and `gameFinished` events (`Follow`, ending when
    the session's generation changes or it closes). It also opens the
    game's engine output stream (`Client::output`) and passes each line
    to the engine panels, read with the `Profile` of the engine's
    `id name` from the snapshot (`LiveGame.engine_ids`), as the
    controller reads a local engine's; the snapshot's kept lines and move
    times (`fill_move_times`) go on the session as it opens. Either way the
    session is marked with the game (`Session::set_test_game`,
    `SessionView.testGame`, cleared when the game is replaced).
    `Backend::follow_tourney_test` (a window following a test) opens the
    newest running game no other session shows, under a lock so
    followers pick different games. `start_daemon` runs
    `howdah-tourney` from beside the app, detached.
  - `engines.rs`: the engine list (`engines.json` in the app config dir).
    It defaults to the bundled `aei-test-engine` when that sits next to the
    app binary (`cargo build -p howdah-aei --bin aei-test-engine`). An
    engine installed from a manifest carries `EngineSpec.installed` (the
    manifest's id and version); the Engines dialog's edit form keeps it,
    and shows a field for each option that manifest describes
    (`lib/engineOptions.ts`).
  - `engine_install.rs`: engine manifests (`howdah_aei::manifest`; plan
    in `docs/ENGINES.md`). `EngineCatalog` keeps the added manifests and
    where each came from in `engine-manifests.json` (config dir) and
    suggests `SUGGESTED` (Sharp's, OpFor's and Clew's GitHub
    `releases/latest/download/engine.json`). `install` fetches this
    platform's file (https only, redirects included, size-capped),
    checks its SHA-256, unpacks a bare file, `zip` or `tar.gz` into a
    staging directory (refusing paths that leave it, links and drive
    letters; a leading `./` and pax headers are fine) and renames it to
    `<app local data>/engines/<id>/<version>/`, marks the program
    executable, and registers it (`register`): an update is a new engine
    beside the earlier versions (taking the newest earlier one's options,
    and named with the version appended if another engine has the
    manifest's name), while reinstalling a version updates its entry.
    The Engines dialog then offers to remove the earlier versions.
    `remove_files` deletes an installed engine's version directory when
    the engine is deleted (`Backend::delete_engine`), unless another
    engine runs from it.
    `refresh` fetches the newest manifest from its `update_url` (or the
    URL it came from) without installing. The dev bridge keeps both in
    its config dir (`installed-engines/`).
  - `library.rs`: the game database (`howdah-db`, `games.db` in the
    app's local data dir; the dev bridge's config dir). `Backend` holds a
    `Library` (`with_library`; none when it can't open, with a note on
    stderr). Every session's game is saved as it changes: a task per
    session (`spawn_saver`) checks `Session::saveable` every
    `SAVE_EVERY` (2 s), and `close_session` once more; it's skipped for
    an empty board, a puzzle or a test's game. The saved game is
    `Session::db_id`, which `replace` clears, so another game gets its
    own row. `open_gameroom_game` with `finished` (the frontend's
    `gameroom.openFinished`, from finished games' rows, the rating chart
    and chat links) looks in the database first and needs no login for a
    game there; a finished game fetched is kept (`keep_fetched`).
    The past games pages give only the players' ratings now, so their
    rows get the ratings before the game from here
    (`Backend::rate_past_games`, `Database::source_ratings`), and a
    player's page fills in the player's own from their rating history
    (`PlayerPage.withRating`).
    The game list: `library_games` (a `LibraryFilter`, offset and limit;
    `howdah_db::Database::search`, newest first by start, end or added
    time, the `games_when` index), `open_library_game` (a game known
    only by its header is fetched as `open_gameroom_game` does) and
    `delete_library_game` (a board still showing it saves it again as a
    new game if it changes).
    Sharing: `library_export` (`LibraryExportSpec`), `library_import`
    (a game database or a record file, told apart by SQLite's header;
    every board is saved first, and a board showing a game the import
    joined into takes the joined game in, `Session::join_stored` with
    `GameTree::join` and `MergeReport::games_joined`, or its next save
    would write over what the import added),
    `library_sources`, `library_remove_source` and
    `library_eval_engines`, on blocking threads; an import that finds
    earlier lines (`library_import` without `earlier`) changes nothing and
    returns them (`LibraryImportView.undecided`, `earlier`), and the
    Game database panel asks: Replace earlier lines, Keep both or Cancel. Boards
    showing a joined game take it in with `Session::take_stored` (newer
    comments and removed lines only when unchanged since the save before
    the import); the file dialogs are
    `tauri-plugin-dialog`'s (`dialog:allow-open`/`allow-save`; keep the
    npm package on the crate's minor, which `tauri dev` checks), from
    `lib/files.ts`, which in the
    browser preview has none (`nativeFiles`), so the panel asks for a
    path. The import also takes analysis files (`analysis_file.rs`,
    `Database::import_analysis`; a board's ⋯ menu exports one with
    `export_analysis`, a download in the preview).
    Evals by position: the saver also writes the session's new lines
    (`Session::take_unsaved_evals`, from `store_analysis`) as
    `position_data` of kind `eval` (`StoredEval`: compact JSON with its
    fields in a fixed order; the PV in notation, checked again with
    `controller::validate_pv` on reading), and reads the database for
    nodes not looked up yet (`take_eval_lookups`) into
    `Session::merge_stored_eval`, sending `game://changed` when that
    adds something. Lines are kept under the engine's author
    (`engine_author`: its latest `id name` and `id version`, or the installed
    release's version when it gives none), which the analysis actor
    reports in `ActorEvent::Started` and the session keeps by engine id
    (`engine_authors`); the database's `local_engines` table remembers
    it, so stored evals show before the engine runs. `Session.evals` is
    keyed by author (a source), and lookups bring every author's lines,
    installed here or not. Lines of an engine whose author isn't known
    yet wait under `UNNAMED`. `Session::shown_source` picks the source
    shown: the running engine's, else the chosen one
    (`set_analysis_source`, the `analysisSource` setting) when the game
    has lines from it, else the last-used engine's. Analysis is open
    (`analysis_open`, `set_analysis_open`) with or without an engine
    running; `set_analysis(None)` stops the engine and leaves it open. Nothing stored is looked up,
    merged or shown while `analysis_allowed` is false (a game the user
    plays online), so earlier analysis never shows in a game being
    played; the lookups happen once it's over.
  - `base.rs`: the base database download (Game database panel's card).
    `Base::status` reads the manifest (`MANIFEST_URL`, the
    howdah-game-database repository's `current` release, whose assets
    are swapped; in debug builds `HOWDAH_BASE_URL` instead, which may be
    plain http to this computer, or `off`, as the e2e tests set it),
    only when a newer one is due (`manifest_due`: a day after the kept
    one's `at` plus `PUBLISH_MARGIN`, since the job publishes at the
    same time each day, then every `RETRY_EVERY` while none comes, and
    at least daily; `FAILED_PAUSE` after a failed fetch; the manifest is
    kept in `meta` as `base_manifest`, with when and from where, so
    restarts don't ask again; `base_status` with `check`, the panel's refresh button,
    fetches at once, as `install` always does), and `meta`'s `base_at`
    (the time reached),
    and offers what `base::plan` says is needed (`BaseInfo.newGames`
    when that's only a delta); `install` streams each file beside
    `games.db` (`base-download/`, removed after), checks size and
    SHA-256, unpacks, and `Library::merge_base`s it (`merge_archive`: one
    source for the whole archive), recording the
    time reached after each, sending `library://base` (`BaseProgress`,
    one download count over all the files) as it goes, and at the end
    when and what it added (`meta`'s `base_updated`,
    `BaseStatus.lastUpdate`, the line above the list in Sources…). `auto_update`
    (command `auto_update_base`) installs without asking when
    `auto_installs`: a base is in and only deltas under `AUTO_MAX_BYTES`
    are needed; the lobby asks it every 10 minutes, the first time a
    minute after it opens, while the `autoUpdateGames` setting is on
    (`lib/baseUpdate.svelte.ts`), and the Game database panel shows what an
    install added from the `done` event, whoever started it.
  - `clock_format.rs`: whether the system writes times on a 12- or a
    24-hour clock (`system_clock`, `SystemClock`), which the webview's
    own formatting misses: the desktop's GSettings clock key on Cinnamon,
    GNOME, Unity and Budgie and the `LC_TIME` locale on Linux, the time
    picture on Windows, the global preferences on macOS.
  - `dto.rs` holds the view types sent to the UI, with ts-rs derives.
  - `backend.rs`: `Backend` holds the command logic, free of Tauri types.
    It holds several sessions keyed by `SessionId`, each with its own
    controller (`open_session`, `close_session`, `list_sessions`).
    Each session is a board's (plan in `docs/WINDOWS.md`): a game
    window's, or one docked as a panel in the lobby (`set_session_docked`,
    `docked_sessions`); the main window, the lobby, has none, and the
    backend starts with none. A game window's Tauri label is
    `game-<session>` (`game_window_session`); `window_closed`, called from
    `lib.rs` when Tauri destroys a window, closes its session unless it's
    docked (a window's Dock hands it to the lobby). `close_session` also
    leaves the session's arimaa.com game (`stop_watching`). Opening,
    closing, docking or undocking a session sends `sessions://changed`
    (`SessionsChanged`, the open ones and the docked ones) for the lobby's
    list; `show_board` sends `sessions://show` (`ShowBoard`) for the
    lobby to show a docked board. `lib.rs` also hides the lobby instead of closing it
    while a game window is open (`CloseRequested`), and quits when the
    last game window goes while the lobby is hidden, unless boards are
    docked in it: then it sends `lobby://last-window-closed`, and the
    lobby quits or comes back to ask if a docked board is still playing. Every session command
    takes a `session` argument, and a session's events carry a `session`
    field (`SessionEvents` adds it).
    Commands are **intents**. Mutating commands return
    `Result<(), ApiError>`, and the new state arrives as a `game://changed`
    event (`SessionUpdate {view, animation}`). Queries (`get_state`,
    `legal_targets`, `export_game`) return data. Events go out through an
    `EventSink` (the `AppHandle` in the app). `dispatch` runs a command by
    name with JSON args for the dev bridge; a test checks it covers every
    command in `api.ts`, but a new command still needs adding to both
    `dispatch` and `commands.rs`/`lib.rs`.
    The position editor's commands need no session: `parse_position`,
    `check_position` (`PositionCheck`: problems with their squares, both
    formats, the first move's label, and the pieces left to place),
    `edit_position` (typed edits) and `default_position`; `PositionSpec`
    (short format, side to move, move number) carries a position, and
    `MatchSpec.start` and `new_game_from` take one.
    `puzzles.rs` (`PuzzleBook`) fetches arimaa.com's puzzle list once and
    keeps it (`puzzle_list`), an answer when a puzzle opens
    (`open_puzzle`, one request), and its page only for a hint
    (`puzzle_hint`).
  - `commands.rs`: thin `#[tauri::command]` wrappers over `Backend`.
  - `src/bin/dev-bridge.rs` (feature `dev-bridge`): serves `Backend` over
    HTTP on 127.0.0.1:1421 (`POST /invoke/<cmd>` with JSON arguments,
    including `"session": <id>` for session commands; SSE `GET /events`), so the
    frontend can run in a plain browser against the real session and
    engines. Its engine list lives in `target/debug/dev-bridge-config/`.
- `packages/board` (`@howdah/board`): the board components, shared with
  other sites (Maqha's web UI). It holds `board/` (with `registry.ts`, through which
  the app's dev hooks find the mounted board), `PlayerBar.svelte`,
  `clock.ts`, `geometry.ts`, `theme.ts` with `themes/`, `sound.ts`,
  `mp3.ts` and `wav.ts` with `sounds/`, and `types.ts`. They take only props and
  never import app code (no `api`, no bindings, no settings): `types.ts`
  copies the bindings they take, and `app/src/lib/boardTypes.check.ts`
  fails svelte-check if the two drift. The app imports them as
  `@howdah/board/<path>` (a Vite alias and tsconfig paths; the package
  is used from source), and its tests and Prettier run over the package
  too. The notes below on `lib/board/`, `PlayerBar`, `lib/sound.ts`,
  `lib/clock.ts` and `lib/theme.ts` are about those files there.
  `lib/playerBar.ts` (`barProps`) turns a `SessionView` into the bar's
  props; `lib/clockTicks.ts` has `ticksFor`.
- `app/src`: Svelte 5 (runes) + Vite, no SvelteKit.
  - `main.ts` is the one entry page for every window: a game window
    (`?session=<id>`) mounts `App.svelte`, the main window `Lobby.svelte`.
  - `lib/api.ts`: typed invoke wrappers. `session` is the window's
    session, `?session=<id>` in its URL (null in the lobby;
    `isGameWindow`); every session command of `api` passes it, and
    `apiFor(id)` gives the same commands on another session (the lobby
    setting up a game window's).
  - `lib/tourney.svelte.ts` (`tourney`: the daemon's state and tests for
    the lobby, followed from `tourney://changed`),
    `lib/TestsScreen.svelte` (the lobby's Engine tests panel: the
    daemon's state, then the tests as cards, in progress and finished),
    `TestPanel.svelte` (one test, a panel listed under Engine tests in
    the sidebar with a summary, until closed: results, controls, games to
    watch or open, and Follow: a board with `HandOff.follow`, whose
    game-end dialog counts down 15 s to the test's next game; Pause and
    Stop beside the engines, the settings in brief with Settings…, which
    opens `TestSettingsDialog.svelte`; Endings and colors, every kind of
    test's finished games by ending and winning engine, and each engine's record as
    gold and as silver (`endingRows`, `colorRecords` in `lib/tests.ts`); an SPRT test has
    `SprtFunnel.svelte` beside its results, small, and full size in a
    dialog on a click: the Elo at which it fails and passes after each
    game (down from the first), the observed Elo's path between them
    (rebuilt from the finished games in log order), and, full size, the
    band where it stops undecided and where it's likely to end;
    `lib/sprtFunnel.ts` works it out after `stats.rs` and the parent
    repo's SPRT cutoff chart; an SPSA run shows
    `SpsaPanel.svelte` in place of the SPRT's results: progress, a
    `SpsaChart` of θ's mean movement or one parameter's path, and the
    parameters with range bars and sparklines, its history fetched with
    `tourney_spsa_history` a step range at a time; `lib/spsa.ts` words
    and measures it; a pool shows `PoolPanel.svelte`: ratings with
    interval plots, Retire/Bring back, Add an engine, the crosstable shaded
    by `zShade`, its cells in a chosen `CrossMode` (`crossCellText`), and the outliers, worded by `lib/tests.ts`'s `eloText`,
    `matchupFor` and the like),
    `NewTestDialog.svelte` and `ArchiveDialog.svelte` (archived tests to
    restore or delete); `lib/tests.ts` words a
    test's state and SPRT.
  - `Lobby.svelte`, the main window: a sidebar beside one panel. The
    sidebar (folds to icons and boards, `lobby.sidebar` in localStorage)
    lists the panels: Home, arimaa.com (an offline mark while logged
    out; the arimaa.com panels opened from its overview indented under it), Engine tests (with the tests
    opened under it, each with its state, or the games it's playing while
    active, score, Elo, LLR and median games left (`briefText`; the row's
    tooltip, folded or not, has `detailsText`), and `TestFlask`, whose fluid shows the LLR by
    color and the share of the pair limit played by level), badges (what
    waits on the user on arimaa.com, test games playing), Open boards
    (each one's `MiniBoard` and title, "Your move" first; a click shows
    its panel or brings its window forward; a docked one has a close
    button), and the Engines, Settings and Help panels
    (`EnginesDialog`/`HelpDialog` with `panel`, `SettingsPanel`). The
    panel shown is kept as `lobby.panel` (a key: `gameroom:watch`,
    `test:<id>`, `board:<session>`, …), the panels opened as
    `lobby.gameroomPanels` and `lobby.testPanels`; closing one goes back
    to the panel shown before it. Docked boards are iframes over the
    panel area, all loaded, one shown (`serveFrames` relays their IPC,
    which a board posts as plain copies, `lib/plainCopy.ts`, since
    `postMessage` can't clone `$state` proxies;
    `docs/WINDOWS.md`, "Boards as panels"); a board docked since the last
    change is shown. In Tauri it asks before the main window closes on
    docked boards still playing when that quits (`guardMainWindow`).
    `LibraryPanel.svelte` (Games, under Home): the game database's
    list, filtered by `lib/library.ts`'s `FilterForm` (kept in
    localStorage as `lobby.gamesFilter`, reloaded 250 ms after a
    change), 50 games a page with Show more, each row opening a board
    and with Delete (a second click confirms). Its Setups view
    (`SetupExplorer.svelte`, `library_setups`, over the same filter) lists
    gold's or silver's setups, or silver's replies to one gold setup,
    drawn by `SetupDiagram.svelte` (a pattern's open squares as dots);
    with Group set to Rabbits first (the default; `lobby.setupGroup`), gold's and
    silver's setups list by rabbit structure, then by the layout of
    elephant, camel and horses within one, then the setups within that
    (`library_setups`' `group` and `within`), each level's Games
    narrowing the list by the pattern; a reply opens the moves after the
    pair and each move the next (`library_line`, `place.reply` and
    `place.moves`, with a breadcrumb); a row's Games narrows the list to it
    (the form's `goldSetup`/`silverSetup`). The filter's Setup… (or Edit
    setup… beside a setup filter) opens `SetupSearchDialog.svelte`, the
    setup search: one side's home rows, each square a piece, several
    (`[CD]`) or any piece (`lib/setupSearch.ts` reads and writes the
    pattern), on a `PatternGrid.svelte` (shared with the position
    search; `lib/patternGrid.ts`: a square's letters, '' open): pieces
    dragged from a palette (`startDrag`) onto squares one at a time
    (adding to a square's choices, drawn small by `layout`), each
    dragged off or to another square on its own, a palette piece
    clicked as a tool that puts it on and takes it off squares, a right
    click clearing a square; the board theme under the squares
    (`BoardSurface`, cropped to the rows shown by `boardSquare`), and
    the squares of each contradiction red (`conflicts` in
    `patternGrid.ts`: the smallest sets of pieces more squares are
    limited to than there are of them, Hall's condition; they also
    disable the search); started from a named setup or rabbit structure, with a live
    count, and Mirror images count too, off as the form's
    `setupsAsPlaced` (`Filter::setups_as_placed`: `howdah_setup_like`'s
    `gx`/`sx`, the setup as played), and Either, the form's
    `setupsEitherColor` (`Filter::setups_either_color`: gold's setup
    or silver's, read from gold's side, matching the pattern; drawn as
    gold's, ranks labelled `1/8` and `2/7`). `library_games` and
    `library_setups` run on a blocking thread. Import…, Export…
    (`ExportDialog.svelte`) and Sources… (`SourcesDialog.svelte`) are in
    its header; the Source filter's `db:<id>` values are
    `FilterForm.fromDb`. The filter's position
    (`FilterForm.position`, short format, side and `positionMatch`) is
    set in the position editor shown over the panel
    (`PositionEditor`'s `onSearch`: Find position, Find these pieces);
    a listed game then opens at `positionPly`. Searching, the editor's
    board is a `PatternGrid` (below) of all 64 squares, both colors'
    letters (an empty square is anything), kept in step with its
    `EditorBoard` (`toPattern`/`fromPattern`: a square's first letter
    stands there, the rest are `alts`, and `marks` holds `EMPTY` (`.`,
    the square may be empty) and `ANY` (`?`, any piece), from the
    marks beside the board, drawn by `PatternMark.svelte`;
    `addLetter` keeps any piece apart from pieces, and empty with any
    piece is an open square again); squares allowing several things go
    as the form's `positionChoices` (`SquareChoice`: a square and its
    letters, read by `howdah_db::Allowed::from_letters`) with Find these
    pieces only. A square that may be empty never counts in `conflicts`,
    and any piece counts as all of them; a pattern with one matches only
    after both setups (`Matcher.may_be_empty`). Searching, the panel
    leaves out the move number, the short format, its copy buttons and
    typed pieces, and the side to move is "Find position with" by the
    search buttons.
    `HomeScreen.svelte`: Play and
    analyse (New game, Analysis board with the last analysis engine, Open
    record, Position editor, Puzzles, as cards), a note when arimaa.com
    has invitations or postal moves due, and the open boards as larger cards
    (`lib/lobbyWindows.ts`'s `listWindow`: players from
    `lib/windowList.ts`'s `gameTitle`, what kind of game, clocks, and
    "Your move" from `waitsOnUser`; `lib/openGames.svelte.ts` follows
    every session's view and arimaa.com game, for the lobby and for game
    boards' Next game). The arimaa.com panels are in `lib/gameroom/`.
    Lobby styles shared by the panels (cards, row lists, rows that open a
    board as one button, `li.pick`, dots, badges) are in `src/lobby.css`, all
    under `.lobby`; `lib/Icon.svelte` has the line icons.
    It follows every session's `game://changed` and `gameroom://watch`
    (`onEvery` in `lib/events.ts`) and `sessions://changed`. It owns the
    app-wide notifications: invitations and postal moves due (flash,
    sound, attention, leaving out games open in a window; the message's
    Show goes to the arimaa.com panel), and an accepted invitation opens
    a board playing it. Everything it starts opens a new board, docked or
    in a window as the "New boards" setting says.
  - `lib/windows.ts`: windows and boards. `openBoard(prepare, handOff)`
    calls `open_session`, runs `prepare` on the new session (start a
    match, load a record, take an arimaa.com seat; a failure closes it and
    opens no board), and shows it: from the lobby, docked
    (`set_session_docked`) or, with the "New boards" setting at their own
    windows, `openWindowFor(id)`, which opens `index.html?session=<id>`: a
    `WebviewWindow` labelled `game-<id>` in Tauri, `window.open` in the
    browser preview (tabs are named, `nameTab`, so `showLobby` and
    `focusGameWindow` find them); from a game window, a window; from a
    docked board, as the lobby decides (`askLobby`). With `loading` (the
    lobby's arimaa.com games, puzzles and engine test games, Next game's
    postal game: whatever waits on the network or the daemon) the board is shown
    first and `prepare` runs after: `lib/boardLoading.ts` keeps the
    board's state in localStorage, and App shows a spinner with the text,
    or the error with Close (`closeThisBoard`); the lobby clears it at
    start and when the board closes. `showBoard(id)` shows
    a board wherever it is; `popOut` (a docked board) and `dockWindow` (a
    game window) move one. The hand-off (the match spec, for a rematch)
    goes through localStorage, read once by the board (`takeHandOff`;
    `saveHandOff`; also the board's sound setting, `BoardSound`). Boards
    have no New game or New board (both are in the lobby's Home); they
    have Pop out (docked) or Lobby and
    Dock (in a window) in the tools row's ⋯ menu (with Record, Position
    editor, and Pass or reopening the move when they apply), with what
    waits in the lobby on the menu's button and its Lobby item
    (invitations and postal moves due, from
    `gameroom_last_games` and `gameroom://lobby`), and Next game (`n`;
    `lib/nextGame.ts`): the next other board waiting on the user's
    move, else a postal game on their move without a board; on a test's
    game, the test's next game started after it, running or finished
    (`nextGameAfter` in `lib/tests.ts`, kept up to date from
    `tourney://changed`), shown in the same board. One board
    per arimaa.com game: the lobby asks `gameroom_game_session(gid)` and
    shows that board if there is one. A game window's title
    (`setTitle` in `lib/attention.ts`) names the players, with "Your
    move · " in front while it waits on the user. Game windows open at
    the size the last one was resized to (`rememberSize`, localStorage)
    and cascade from the newest. `guardClose` asks before a window closes while App's
    `closeWarning` says it would leave the user's arimaa.com game or stop
    a match (`CloseWindowDialog.svelte`, from Tauri's `onCloseRequested`;
    the browser preview gets only `beforeunload`'s prompt, in game
    windows). In Tauri the backend ends the session as the window is
    destroyed; in the browser preview a game window's tab closes it on
    `pagehide` (`closeSessionWithPage`, a beacon; not while docking), and
    a reloaded tab gets a new one (`useSession`). A docked board's close
    button asks the board (`requestClose`), which runs `guardClose`'s
    question and then asks the lobby to close it. The capability
    file (`capabilities/default.json`) covers `main` and `game-*`,
    including creating windows, `destroy` (which `onCloseRequested`
    needs), and showing and focusing them.
  - `lib/editor/`: the position editor (`PositionEditor.svelte`; survey
    and decisions in `docs/UI-SURVEY.md`, section 6). A game window shows
    it instead of its game while the window's hand-off has `editor` (the
    lobby's "Position editor", or a game window's "Position editor", `e`,
    which opens a new window on the shown position); Analyse
    (`new_game_from`) or a game started from Play… (New game with
    `start`) puts the game back. It has its own `BoardModel` and drives
    `Board.svelte` through its editor props (`onSquareDown`,
    `onDropOff`, `marked`, and `squareAtClient` for palette drops);
    `editorBoard.ts` lays pieces out with stable ids and does mirror and
    swap colors. Every change goes to `check_position`; the frontend
    never judges a position.
  - Puzzles: the lobby's `PuzzlesPanel.svelte` (listed under Home in the
    sidebar once opened; the list by group with a filter, solved ones
    ticked from `lib/puzzles.ts`'s localStorage set) opens each on a
    board; `PuzzlePanel.svelte` above the move list shows the question,
    the status (`puzzleStatus`), Try again, Hint, Show answer and Next
    puzzle. App plays win or illegal as the status changes, keeps the
    game-end dialog away, and turns the board to the solver.
  - `RetroPanel.svelte` (words in `lib/retro.ts`), in the same place, is
    learning from mistakes (`SessionView.retro`), started from the
    analysis panel. App hides the analysis, explorer and engine panels
    while `retro.solving`, and draws the move played in red
    (`Board`'s `mistakeMove`).
  - `lib/devBridge.ts`: in dev outside Tauri (`main.ts` checks), `mockIPC`
    forwards every `invoke` to the dev bridge (Vite proxies `/bridge`) and
    replays its event stream as Tauri events.
  - `lib/devHooks.ts`: in dev builds, `window.__arimaa` for scripted UI
    checks: `state()`, `board()` (text diagram), `message()`, `idle()`,
    `drag('d2','d5',['d3','d4'])`, `click(sq, toward?)`, `hover(sq, toward?)` (`toward` leans the
    pointer toward a neighbour, for step mode), `hoverTargets()`,
    `squareCenter(sq)`, `analysis()` (the latest `AnalysisView`), `api`,
    `rightClick(sq)`, and `editor()` (the position editor's short format,
    label, problems and tool, while it's open). `idle()` also waits for pending hover arrows.
    Input goes through the board's own pointer handlers. Board pieces carry
    accessible names ("gold camel d5, frozen") and `data-square`.
  - `MoveList.svelte` shows the whole game tree (move times with
    fractions under 10 s by `SessionView.fractionalTimes`, the clocks'
    rule) from `SessionView.tree`
    (display order, as the record format writes it: each move, then the
    variations replacing it, indented by `depth`). Moves off the shown line
    are dimmed. The list is one tab stop, the shown move (the others and
    the fold toggles have `tabindex=-1`), and focus follows the shown move
    while it's in the list. A click calls `goto_node`; the right-click menu makes a
    line main, moves it up or down (`promote`/`demote`), deletes from a
    move (`delete_from`; refused for a running match's line), or copies
    moves. The session refuses edits that would move a running match's
    line off the main line (`Session::edit_lines`). Variations with more
    than one move have a fold toggle (`MoveNodeView.collapsible`/`folded`).
  - `GameOptionsDialog.svelte`: an engine's options for one game (or,
    with `scope="analysis"`, for analysis), with the manifest's fields
    (`OptionFields.svelte`, shared with the Engines dialog's edit form)
    filled from the game's values or the saved ones, and its button
    options while the engine runs (`press_engine_button`). New game opens
    it from each engine side's "Options…" button, `EnginePanel.svelte`
    from each engine's header during a game (`set_engine_options`), and
    `AnalysisPanel.svelte` from its header (`set_analysis_options`).
  - `AnalysisPanel.svelte` (source picker: the game's sources, then
    installed engines without lines; Stop/Start; the mode menu, game
    with a time or position;
    eval/depth/speed, the line from before the shown move
    (`priorAnalysis`), PV chips with a `MiniBoard` hover preview, engine
    log), `EvalBar.svelte` beside the board, `EvalGraph.svelte` under it, and the PV's first turn drawn by `LastMoveLayer` with `pv`.
    `lib/analysis.ts` formats evals and picks the engine
    (`engineForSource`).
  - `ExplorerPanel.svelte`, under the comment box (folded until
    opened, `board.explorerOpen`): the game database's move tree at the
    shown position (`explore_library`, from `Session::explorer_position`,
    which is `None` while the user plays online; the board's own game,
    `db_id`, left out), with a Player field; a move plays as a variation
    (`add_line`), Games lists the games reaching it (`library_games`
    with the position) and opens one on a new board at its ply
    (`open_library_game`'s `ply`). Not in puzzles.
  - `CommentBox.svelte`, under the move list (folded away until opened),
    edits the shown move's comment (the game comment at the start; saved on blur or Ctrl+Enter,
    Esc reverts) and toggles its move glyphs.
  - `lib/gameroom/` (the lobby's arimaa.com panels). Their state is one
    store, `store.svelte.ts`'s `gameroom` (login, lists, the bots, postal
    games, the player search, the New game dialog), so it outlasts panel
    changes; the lobby gives it the opener for boards (`setOpener`) and
    the way to open a panel (`setNavigator`, for `show(panel)`), and gets
    the lists (`start`). `GameroomFrame.svelte` is every panel's header
    (who's logged in, Refresh, Log out or Close), `LoginForm.svelte` until
    logged in, and the last error. `GameroomScreen.svelte` (the arimaa.com
    panel): `Overview` (fresh announcements; Your games: invitations, the user's
    games and invitations sent, with New game and Play a bot; Open games;
    who's online and the first few live and recently finished games;
    its sections' buttons open the other panels: Play a bot, Live and
    postal games, More…, Players).
    `GameroomPanel.svelte` shows one of the others, each listed under
    arimaa.com in the sidebar once opened, until closed: `BotsTab` (the
    list beside the chosen bot), `WatchTab` (live and postal games, with a
    player filter), `FinishedTab` (a player's games, a game by id,
    recently finished: the lobby's five at once, then the page of 100
    behind them in the background, `loadRecentPage`, 25 rows at a time)
    and `PlayersTab` (online, with Invite; a name opens their page),
    and `PlayerTab`, one player's page, a panel per player
    (`player:<id>`; `player.svelte.ts`'s `PlayerPage`, kept by
    `playerPages`, which also keeps the open pages' usernames in
    localStorage, `lobby.playerPanels`; a panel stays its player;
    `showPlayerPage` opens one, or shows the one already open, from the
    Players panel, the overview's online chips and the record's
    opponents; the sidebar lists it by the username): the
    profile, `RatingChart` (the rating as steps, a point per rated game
    and the rating now, range buttons, a click opens the game), then
    Games (paged, with how the games fetched so far ended, won and lost,
    with rated/unrated/all rows; a row's name or count shows those
    games, the only filter, `lib/playerGames.ts`, with nothing more
    asked of the server) or Record by opponent (fetched when first shown, filters,
    each opponent's page and the games against them; sortable by any
    column, `lib/recordSort.ts`, with a Rating column, the rating before
    the opponent's newest game in the game database, only when it holds
    the whole archive: `Library::arimaa_player_ratings` checks for an
    installed base or imported archive files).
    `ChatArchiveTab` is the chat archive, which needs no login
    (`NO_LOGIN_PANELS`, `GameroomFrame`'s `noLogin`; logged out, the login
    form links to it): a month calendar (each day's messages and people,
    kept or part kept, `chatArchive.svelte.ts`) beside the day open,
    which asks arimaa.com only for what isn't kept, following
    `chatarchive://changed`. `ChatLine.svelte` draws one event of the
    room or the archive (spoilers keep their own shown state; a position
    link, `ChatPlanView`, shows a `MiniBoard` of its end, and it and the
    link open a board with `load_game`; game and puzzle links open theirs,
    and `browserCanOpen` leaves Open in browser out of a link's menu for
    pages behind the gameroom's Referer gate; a link to an analysis
    file gets "Open analysis on a board" under it, while the link still
    opens in the browser: `analysis_link.rs` says which links could be
    one (https, a `.json`, or a directory or its `index.html` with
    `analysis.json` beside it) and asks for the file's first KB
    (`analysis_link`, once a link per window, `gameroom/analysisLinks.ts`),
    and `import_analysis_link` fetches it and imports it as Import…
    would, keeping earlier lines, then the board opens the game
    (`MergeReport::first_game`) showing the file's source), and
    `darkMode.svelte.ts` follows the appearance for colors worked out in
    code.
    `ChatRoomTab` is the chat room, with `LiveGames` above its log
    (the lobby lists' live games, a line each, with the move,
    `liveMoveLabel`: from the preview's or a board's session when one
    follows the game, `gameroom.boardViews` over the lobby's
    `OpenGames` given by `setBoards`, since arimaa.com's `plycount`
    lags; once none does, the later of the list's and the last seen,
    `gameroom.seenPlies`) and a `LiveGameBoard` beside it for each live game shown
    small (`MiniBoard` given the preview's own `BoardModel`, so moves
    slide as on a board, jumping instead while the lobby is hidden;
    players and clocks), in a column that scrolls on its own, sorted by
    the live list's order (`shownGames`), its width set by dragging the
    divider (a `separator` that takes the arrow keys, Home and End;
    `chat.boardsWidth` in localStorage) and laid out as a grid, two
    boards or more across when wide enough. `livePreview.svelte.ts`'s
    `livePreviews` holds a `GamePreview` per game, each following it on
    a session of its own with no board (or a board's
    session already on that game, until that board closes: then on its
    own again, the position kept meanwhile); the lobby leaves those sessions out of
    its boards (`owns`), Watch hands one over as the board
    (`release`), and a preview is closed when hidden, all of them on
    leaving the room or logging out (`closeAll`); a finished game stays on
    its final position with its result until hidden, even once its board
    closes or it leaves the list; a lobby that reloads closes the ones it
    left (`chat.previewSession`, a JSON list of ids). The
    chat room's store is `chatroom.svelte.ts` (the
    backend's view, unread count for the sidebar's badge, the earlier
    log (`older`, `loadEarlier`, keeping what the room drops once it's
    shown), `scrollTop` and `newBelow` for the log (the archive's store
    keeps its `scrollTop` too, since panels unmount), the message being
    written (`draft`, `draftSpoiler`, for the same reason), the user's
    color and their own color, `custom`, which takes the palette's last
    slot and is typed in hex in the color popup or chosen in the
    system's color dialog (an `<input type="color">` under its Choose…
    label; WebKitGTK sends only `change`), never white;
    `lib/chatroom.ts` has the colors, spoilers (exact white,
    `SPOILER_COLOR`, which the color popup's Spoiler option sends for one
    message), times, and the faces and piece symbols for the message
    box's picker, `FACES` and `PIECE_SYMBOLS`, and
    the comings and goings as the `chatPresence` setting has them:
    `foldPresence` drops a timeout or leaving the same user's return
    follows within `PRESENCE_GAP`, from `flapIds` over the room's whole
    log, and sums up the rest between two messages as a
    `PresenceLine`). The message being written
    is previewed as the room will show it (`format_chat_message`, the
    same `format_message` the log uses, drawn by `ChatLine` with
    `preview`). Closing its panel leaves the room.
    `NewGameDialog.svelte` creates a game or, with an opponent, invites
    them (Invite anywhere opens it with the opponent filled in).
    `format.ts` words the rows. Game rows (`li.pick.split`) open
    their game only from the button at their end; a player's name
    (`Matchup` given the list's player ids) opens their page. The gameroom
    login (with "Remember password"; a saved login fills the username, and
    the password field says "Saved password"); live games have Watch,
    finished ones Open; the player search goes straight to an exact
    username's games, with "Older games" paging; a game id field loads a finished game
    by its permanent id, or watches by a gameroom id. The user's games
    have Play to take their seat again, Cancel while nobody has sat ("Your
    move" first, from `mygames`' `turn`), the open games others created
    Play as the free side, and the New game dialog takes side, time
    control in the gameroom's format with `TimeControlInput`'s presets
    (the local New game's list, the gameroom's postal ones among them,
    and its "No time limit", `0/0/0/0/0`, in place of No clock), and rated (kept in localStorage). The Watch panel lists the postal
    games being played (`gameroom_postal_games`, one page fetch, when the
    Watch panel first opens), to watch. Postal is the server's call from the time control
    (days per move, or `0/0/0/0/0`, its "No time limit", which `start`
    makes untimed); `WatchView.postal` labels the panel, and clocks of a
    day or more read `Nd h:mm` (`formatClock`). Invitations: the New
    game dialog's Opponent field invites that player instead
    (`invite_gameroom_player`; a task waits for the answer and sends it
    as `gameroom://invitation`; accepted, the lobby opens a window playing
    it), and Your games lists them with
    Accept (`accept_gameroom_invitation`, which also takes the seat;
    `acceptInvite.cgi` may answer with a redirect, and the game is the
    one in `mygames` with the invitation's `createdts`, looked for a
    few times since the list may lag, `accepted_game`),
    Decline (a message box opens in the row: the optional reason
    `declineInvite.cgi` passes on to the inviter) and Cancel. Announcements (`GameroomGames.announcements`,
    `AnnouncementView` with `age` by the server's clock) show at the top
    of the overview when edited within `FRESH_ANNOUNCEMENT_S` (90 days,
    `splitAnnouncements` in `lib/gameroom.ts`) and not hidden (Hide,
    kept in localStorage by `announcementKey`, which an edit changes);
    the rest show there too while the header's "Older announcements"
    toggle, beside the title, is on (`showOlderAnnouncements`). Links go to `open_url`
    (http(s) only, the system's browser through the `open` crate; from
    the dev bridge too). The Players panel (and the overview, in brief) lists who's logged in
    (`GameroomGames.online`; idle over `ONLINE_IDLE` left out), with
    Invite, which opens the New game dialog with them as the opponent, for those who
    take invitations and aren't busy (bots may be), once their `idle` has moved since
    first seen (`firstIdle`): only then is `inviteme` their setting, and
    bots on the bot API never move it. The Bots panel lists the server's bots
    (`gameroom_server_bots`, `ServerBotsView`: every bot and the official
    ladder, two page fetches, when the panel first opens; "Bot ladder", with the
    user's place in it, or "All bots"; filter and order); Choose reads the bot's page (`gameroom_bot_info`), and Start
    (`start_gameroom_bot`, the user's side, "Join on creation" and "Keep
    rated", kept in localStorage) starts it and, joining, plays the game
    it opens with `playGameroomGame(gid, side, unrated)`; the server's
    answer shows under the form. Play, Watch, Open and Accept each open a game
    window (`onOpen`). While logged in, `Gameroom::watch_lobby` polls
    `state` every 20 s and sends `gameroom://lobby` (with the `user`
    the lists are for; `Gameroom::games` keeps the last lists,
    `gameroom_last_games`): the lobby counts invitations to the user and
    their postal games waiting on their move (`lib/gameroom.ts`'s
    `myTurn`) and announces new ones, and game windows show the count on
    their ⋯ menu. A login that ends without the frontend asking (it
    expired and couldn't be renewed, or another window logged out)
    goes out as `gameroom://status`. The screen takes the poll's lists
    too, asks for them itself while it's shown only when they're over
    30 s old, and after an error checks
    the login, showing the login form if it has expired. `WatchPanel.svelte` under the comment box
    shows the followed game's state (spectators don't get the chat),
    "<Side>'s time is up; waiting for arimaa.com to end the game" while
    a clock shows zero and the server hasn't flagged it yet (it checks
    every few seconds), "Your opponent has left the table" while the
    server says so (`WatchView.away`, from `GameState.present`; the
    player bars show "away" too),
    "Waiting for an opponent" with Cancel game while the user's seat
    waits, and,
    at a player's seat, "Ask for takeback" or Accept/Decline for the
    opponent's request, Resign (a second click confirms), "Sending your
    move…" while `SessionView.sent` is set, and a refusal as a warning.
    TurnBar (above the move list) shows the match's state and notes and
    "Stop watching" (`end_match`; "Leave game" when the user
    plays, since the game goes on at arimaa.com), and, when watching,
    the turn buttons (`TurnActions.svelte`, beside the bottom player bar)
    only once the user starts planning a move. They show only while a
    turn or setup is being entered; the player bars show who's to move. Following the live game is the
    match's usual behaviour (the board follows at the live node, otherwise
    the missed-move alert).
  - Setup presets: `SetupMenu.svelte` (the Setups button in
    `TurnActions` during a setup) and `lib/setupPresets.ts` (named
    presets and the last setup confirmed per color, in localStorage as
    keys: the setup explorer's 16 letters from gold's side, so one
    preset serves both colors; `setupKey` reads a side's from the
    view). Picking one calls `setup_set` (`Session::setup_set`, via
    `howdah_arimaa::parse_setup_key`), which slides the draft's pieces
    to the new squares, keeping ids, and sends the update with
    `SessionUpdate.animationTogether`, which `BoardModel.apply`'s
    `together` slides all at once in `TOGETHER_STEPS` steps' time with
    one sound; App's `commit` remembers the setup confirmed.
    Drafts start from `Session.default_setup` (a key; `None` is
    arimaa.com's default, `howdah_arimaa::starting_setup`, from
    `DEFAULT_SETUP_KEYS`; `standard_setup` is the older HDCMECDH layout
    the core's tests use as a fixture, and the app's tests set it as the
    default through `test_session`). The `defaultSetup` setting (Settings'
    Board section; its preview shows both sides in it) goes to
    `set_default_setup`, which `Backend` keeps for new sessions and
    applies to every open one, replacing drafts still as they started;
    the menu marks the default (a preset that is the default can't be
    deleted). Named setups: `lib/setupNames.ts`'s `SETUP_NAMES`, the
    names players used (research in the parent repo; add names as
    players ask, never crowd-sourced), each a 16-square `pattern` (a
    letter, `?` or a set such as `[CD]`), most specific first, mirror
    images matching (`setupName`); `main` ones are single setups still
    played as such, which the menu's Named section puts on the board (Omar, `BUILT_IN_SETUP`, as
    `ARIMAA_COM_SETUPS` by color) and Settings offers as defaults. The
    setup explorer shows a row's name, and presets can't take a named
    setup's name (`isNamedSetup`). `RABBIT_NAMES` names rabbit
    structures (`rabbitName`, either way round: 99of9 rabbits, All back,
    Fritzlein rabbits; Brian chose them), shown on the explorer's rabbit
    rows, and `heavyLabel` words a layout of elephant, camel and horses
    (`EHH/M`, `EMH/H`, Balanced) by the wing rule in its comment, shown on
    its layout rows.
  - `ChatPanel.svelte`, below the bottom player bar as in the
    arimaa.com web client, shows a gameroom game's chat (names from the
    player bars, the move label, text as plain text) with a message box
    while `WatchView.chatOpen` (at the user's seat, also after the game:
    `after_end` keeps long-polling the table for chat, `follow_chat`,
    until the user leaves or the server stops answering for it, which
    closes the chat and puts a note in place of the box); App shows it at a player's seat, or when a
    watched game has chat.
  - `GameComments.svelte`, in the same place for a finished arimaa.com
    game (a `GameId` tag and no live game), shows its comments, read
    only (`gameroom_game_comments`, which works logged out). It asks for
    them at once when the board opened the game from arimaa.com
    (`HandOff.gameroom`, with the comment count when the list gave one:
    `PastGameView.comments`, also in the row's text; a count of 0 skips
    the request), and otherwise, as for a record from a file, only on
    Show.
  - `RecordDialog.svelte` exports the full record or, with "Main line
    only", a plain record (`export_game(mainLineOnly)`), and with
    "Evals" and "Win %" (offered from `SessionView.recordEvals`/
    `recordChances`: the shown engine's or the comments') the shown
    engine's evals as `[%eval]` and win chances as `[%win]`
    (`Session::export_record`, `eval_command`, `win_command`; unticked,
    those commands are left out even from the comments). Copy is its
    main button, and Load waits for an edit, since loading the export
    back would only put the commands into the game's comments; without
    `onExport` it only opens one (the lobby's Open record).
  - Time controls in words: `lib/timeControl.ts` reads `M/R/P/L/G/T` as
    `howdah_arimaa::timecontrol` does (keep the two in step) and words
    each field; `TimeControl.svelte` shows one with a tooltip per field,
    `TimeControlWords.svelte` the whole under a time control's field.
    Meta lines (`lib/meta.ts`'s `MetaPart`s: text, or a time control)
    go through `MetaLine.svelte`, so a list's time control gets them.
  - `lib/events.ts`: typed `on()`. It drops events from other sessions;
    `onEvery()` (the lobby's) passes every session's, with its id.
  - `lib/board/`: SVG board. `BoardModel` plays `AnimStep`s: slide, then
    fade out on capture, with fade-in for restored pieces going backward.
    Frozen marks stay on through an animation: each step, or a push's or
    pull's two steps together (`frozenUnits`), works out the flags after
    it from the displayed pieces (`frozenFlags`, display only), so a mark
    fades only with the step that freezes or frees its piece, and the
    backend's flags settle the board at the end.
    - Drag-to-route: `DragPath` records the squares the pointer crosses
      (cutting back on revisits, subdividing fast moves). The board previews
      `plan_route` while dragging, and a drop calls `try_route`, which always
      takes a shortest route. A piece dropped one step away stays where it
      was dropped; after a longer route it jumps back and replays the steps
      at `ROUTE_STEP_MS` each (`BoardModel.dropAt`).
    - Animated updates are queued and played in order (an update's
      `earlier` moves first, each its own entry). Duration per step is
      the base speed (`setBaseSpeed`; default `STEP_MS`, 220 ms), made
      faster for each move waiting behind the current one.
    - Once a later move waits behind it, the rest of a live move's
      animation is also fitted into the time the move took off the clock
      (`SessionUpdate.animationBudgetMs`). Until then it plays at the base
      speed, so an engine's instant reply to a human or a slow engine
      isn't rushed.
    - With more than `MAX_BEHIND` (6) moves waiting, each is shown instantly,
      `INSTANT_GAP_MS` apart, until it catches up.
    - An update without animation that doesn't change the position (a clock
      or "thinking" change) doesn't interrupt; any other one cancels the
      queue and snaps.
    - Sounds (see `lib/sound.ts`): `AnimHooks.onSlide(last)` gives a
      step sound per step and a firmer one for a move's last (all plain
      steps while a turn is being entered; the firm one comes on Play),
      and `onCapture(own)` tells a capture from losing the mover's own
      piece, using `AnimStep.mover`. A capturing step plays its step sound
      as it slides, then the capture's as the captured piece fades out
      (4steps plays only the capture's; Brian wants both, to be judged in
      the real app). `onRestore` is a captured piece coming back as a
      step is undone.
    - Hover input (setting `hoverInput`: off, arrows or step mode) reads
      each square's legal single steps from a cache filled from
      `legal_targets` and cleared when `positionKey` changes. Arrows: a
      hovered piece's steps (red for pushes/pulls of an enemy piece), kept
      while the pointer is on one; a click on an arrow calls `try_step`. Step
      mode (`hoverInput.ts`, after 4steps): the step toward the nearest edge
      of the square under the pointer, or a neighbour's step into an empty
      square. A click on a piece takes its step only if released on the
      same square, so dragging still works.
    - Forward at the latest move replays it: `move_replay` gives the pieces
      before the move and its animation, and `BoardModel.replay` jumps back
      and plays it.
    - `LastMoveLayer` draws `SessionView.lastMove` under the pieces once the
      board is at rest: `lastMoveTrails` joins each piece's steps into one
      trail (dashed when pushed or pulled), and captured pieces show as
      ghosts. It's hidden once the player takes a step.
  - `PlayerBar.svelte` shows names, clocks and captures (from
    `SessionView.captured`: the opponent's pieces, rabbits grouped as ×n).
    Its clocks are `SessionView.shownClock`: the live `clock` while a
    match goes on or at its live node, otherwise `Session::past_clock`,
    the clocks after the shown move as arimaa.com's game viewer shows
    them (`ClockView.past`): reserves worked out from the move times
    (`%emt`) on the line and the time control (the match's, or else a
    side's `GoldTimeControl`/`SilverTimeControl` tag or the shared
    `TimeControl`; `start_match` writes `TimeControl` when both sides
    share one, otherwise a tag per timed side, after cutechess's
    `WhiteTimeControl`, which the reader maps; and the `SetupMinimum`
    tag, which `start_match` writes for engine-only matches, whose
    setups get no minute), with the time the move took (`SideClockView.lastUsedMs`) in
    place of the mover's move time. The live clock gives it too, from
    the live move's `%emt`, while the other side runs or the clocks
    stand, as the gameroom shows it. `GameLimits.svelte` under the
    TurnBar shows `ClockView.gameRemainingMs` (counted down while a
    clock runs, `gameTimeLeft`) and `turnsLeft`. None if a move on the line has no
    time. The viewer (`arimaa.js`, `buildUsedResvTimeArrays`) adds all
    unused move time, ignoring the percentage; we follow the time control.
    The bars show in free play too, named from the record's `Gold`/`Silver`
    tags (`SessionView.tagNames`) when there's no match, and show ratings
    from `GoldRating`/`SilverRating` (`SessionView.tagRatings`).
    `SessionView.gameInfo` (`GameInfoView`: time controls, `Event`,
    `Date`, `Rated`, `GameId`) is the line above the move list
    (`lib/gameInfo.ts`), shown when no `WatchPanel` or puzzle is;
    finished arimaa.com games and watched ones get a `Rated` tag (`1`/`0`).
    With a move time under 10 s, except in arimaa.com games (their
    `Site`; times there are whole seconds), (`SideClockView.fractional`,
    `Session::shows_fractions`) the bar uses `formatFractional`: tenths
    while running and milliseconds when stopped, under 10 s, with hidden
    `spare` digits so its width stays put; App ticks at 50 ms for them.
  - `lib/sound.ts`: Web Audio. Sounds are embedded (`?inline`), decoded
    once, and played as buffer sources, so overlapping sounds mix. The
    app's are MP3s (LAME, 64 kbit/s mono, 48 kHz; about a tenth of the
    size of the WAVs they replaced), decoded by the platform's
    `decodeAudioData`; a sound asked for while still decoding plays if
    it's ready within `LATE_MS`. A theme's WAV still goes through our
    own `lib/wav.ts` (8/16-bit PCM).
    - WebKit (WebKitGTK, checked with 2.52) leaves the encoder's silence
      on an MP3 (1105 samples, 23 ms, before the sound, and padding
      after); Chromium takes it off. `lib/mp3.ts` reads the LAME
      header's delay and padding (`mp3Gapless`) and trims a buffer
      decoded whole (`trimGapless`, by its length), so every platform
      plays the same samples. Encode new sounds with LAME (`ffmpeg -c:a
      libmp3lame`), which writes that header; the sound lab does.
    - On Linux, MP3 decoding is GStreamer's (`mpg123audiodec` in
      gst-plugins-good, which WebKitGTK's packages recommend).
    - Don't go back to `HTMLAudioElement`: in WebKitGTK, short clips and
      overlapping plays were often silent.
    - Clipped sounds in WebKitGTK: playing sources are kept in a set until
      they end (unreferenced ones were cut short, probably collected
      mid-play; that fixed most of it). Sounds also go through one
      long-lived gain node with a silent loop playing into it, so the
      output never goes idle between sounds. The loop is what fixed the
      rest; the shared node alone didn't. Keep both.
    - Each board has its own sound setting under the app's (App's sound
      button, `BoardSound` in `lib/windows.ts`): every sound, quiet
      (`setBoardSounds(false)`: no `BOARD_SOUNDS`) or muted. Each board is
      its own page, so the module's state is per board.
    - Sounds are named by event (`SoundName`, each commented with when it
      plays). The board sounds (`BOARD_SOUNDS`: step, lastStep, capture,
      ownLoss, restore) default to `sounds/board/`, mixed from Kenney CC0
      samples (`preset.json` beside them has the settings); a theme's `sounds` replaces any of them
      (`setThemeSounds`, from `App.svelte`), and each play varies their
      pitch by up to ±8% (`BOARD_VARIATION`). The other twelve are
      app-wide and fixed in pitch, one `sounds/app/<event>.mp3` each (a
      test in `mp3.test.ts` checks none is missing). Dev builds log each
      event as `sound: <name>` (`console.debug`).
      A match starting plays gameStart; the game ending plays timeout
      for a loss on time, else loss when the lone human player (or, in
      a test's game, the engine under test, `TestGameTag.tested`) lost,
      otherwise win, once the final move has animated, with the game-end
      dialog (`gameEndSound`; at once in a hidden window). yourTurn is for a player who doesn't see the
      opponent's move (or setup) come in: with the window unfocused it
      plays after the move's animation (`yourTurnPending`; at once if
      the window is hidden, where animations wait), and away from the
      live position it plays instead of the missed move's lastStep
      (spectators keep lastStep). setupDone for other committed setups; illegal
      when a drop is refused. At an arimaa.com seat `watchSounds`
      (`lib/gameroom.ts`) gives join, leave, chat and illegal (a move the
      server refused); chat also plays for others' messages in the
      chat room (`newRoomMessages` in `lib/chatroom.ts`, from the
      `chatroom` store, unless the `chatRoomSound` setting is off: the
      room's sound button or Settings); notification plays for an opponent's takeback
      request, invitations and their answers, and postal moves due. The
      low-time tick (`tick`) plays while a human's clock runs, on
      4steps' schedule (`lib/clock.ts`).
  - Game end: `GameEndDialog.svelte` shows the result in words
    (`lib/result.ts`) after the final move's animation, with rematch and
    swap sides (repeating the last New game spec). After an arimaa.com
    game it offers nothing that leaves the table (players stay to chat),
    only Analyse and Review; WatchPanel has "New game as Gold/Silver"
    instead, an open game with its time control and rating
    (`WatchView`'s `timeControl` and `rated`). `justEnded` keeps it to
    games ending as they're played, not loaded records or going to the end.
  - Away from the live position in a match, an engine's or remote
    player's move shows an alert over the board (`missedMove` in `App.svelte`, from
    `SessionView.liveMove`) with a sound, until the user goes back (End,
    or the alert or TurnBar's button). The board doesn't follow; going
    back replays the missed move from the position before it
    (`replayShownMove`), unless the return already animated it.
  - The turn's main button is Play (Enter, `commit_turn`); while planning
    away from the live game it's End turn.
  - `lib/attention.ts`: when a human's opponent has moved (or, at a
    gameroom seat, written in the chat: `newOpponentChat`) and the window
    isn't focused, the OS attention request (Tauri permission
    `core:window:allow-request-user-attention`), or a title prefix in a
    browser.
  - Keyboard: `lib/shortcuts.ts` is the one table of shortcuts; the key
    handler in `App.svelte` and the `?` help (`HelpDialog.svelte`) both
    read it. Add a key there, with its action in `shortcutActions`. The
    help's mouse section and the lobby's keys are lists in
    `HelpDialog.svelte`. The lobby's keys (`lobbyKey` in `lib/frames.ts`:
    Alt+↑/↓ through the sidebar's entries, Alt+1–9 by number) work in the
    lobby and from a docked board, which passes them on (`askLobby`); the
    lobby then focuses the panel (its `h1`, or the board's frame, unless
    the panel took the focus itself, as the chat room's message box does), as it
    does when the button that opened a panel goes away with the old one.
    Fast-forward (`p`, the nav row's button between Forward and End,
    `playToEnd` in App) steps through the shown line to its end, each
    move animated, a pause of one step's animation time after each (`playbackPause`); again, any other
    move through the game, or the shown move changing, stops it.
  - Dialogs share one frame (border, corners, padding, shadow, backdrop)
    from `app.css`'s `dialog` rule; each component sets only its width.
    `SidePicker.svelte` is the Random/Gold/Silver toggle (arimaa.com's New
    game and Bots). `EngineStarter.svelte` is Home's first-run card: with
    no engine but the bundled test engine, one Download button for the
    catalog's suggested engines marked `starter` (Sharp and Clew; OpFor is
    on the Engines page only), installed one after
    another. `boardTitle`
    (`lib/windowList.ts`) names a board without players ("Analysis
    board", "Game record", "New board"); the lobby's list shows a loading
    board as "Loading…" (`followAllBoardLoading`). The sidebar keeps the
    opened tests' names (`lobby.testNames`) for while the daemon is away.
    `EnginePanel.svelte` puts each engine on one line (name truncated,
    Log as a toggle beside Options).
  - `lib/theme.ts` plus `themes/<dir>/*.board.json` and `*.pieces.json`:
    data-driven board themes and piece sets, chosen apart (image or
    procedural); `findTheme(board, pieces)` puts them together as the
    `Theme` the board components take (one object per pair).
  - `lib/settings.svelte.ts`: display preferences (light/dark appearance,
    applied by `lib/appearance.ts`, which also gives GTK's `<select>`
    popups and tooltips the page's colors through
    `set_native_appearance`, since WebKitGTK draws them with the GTK
    theme; board theme and piece set, coordinates, `lastMoveArrows` and
    `engineLineArrows` (whether App passes the last move's trails and
    the engine line's first turn to the board),
    sound and volume, animation speed (`stepMs`, the board's base speed),
    hover input, `humanAtBottom`, which turns the board when a match
    with one human side starts, `boardsInWindows`, where the lobby
    opens new boards, and `chatFontSize`, which `appearance.ts`'s
    `setChatFontSize` passes to the chat panels as `--chat-font`, and
    `autoUpdateGames`, the base database's daily updates, and
    `timeFormat`: system, 12- or 24-hour; `lib/clock.svelte.ts`'s
    `clock.options` are the `toLocaleTimeString` options for it, with
    the system's clock asked from `system_clock` at first use and on
    window focus, and `lib/timeFormat.ts` the pure part; every time of
    day shown goes through it) as one reactive `settings` object,
    saved to localStorage as JSON (`parse` validates and reads the older
    `theme`/`muted` keys, and the single `theme` from before boards and
    pieces were chosen apart, through `splitThemeId`).
    `HelpDialog.svelte`'s panel also has About: `app_version` and links.
    `lib/update.svelte.ts` (`update`, followed by the lobby at the start
    and daily while `checkForUpdates` is on) asks `check_for_update`
    (`update.rs`: GitHub's newest release, compared with this version;
    debug builds ask only `HOWDAH_UPDATE_RELEASE`, a stand-in for the
    reply; a build made with `HOWDAH_NO_UPDATE_CHECK=1`, for packages
    that bring their own updates, never asks, `update::BUILT_IN`, and
    `update_checks` tells Settings to leave the option out). Home shows a new one until dismissed, for that version
    (`update.dismissed` in localStorage), and About always.
    `SettingsPanel.svelte` (the lobby's Settings panel) binds to it directly; add new
    options to both.
    A `storage` event (another window saved) reloads it, so changes apply
    in every window; App's effects reapply the appearance and sound.

## Conventions

- **The frontend never decides legality.** It renders state and sends intents.
  Drag hints come from `legal_targets` and `plan_route`, but `try_route`
  (or `try_step`) is authoritative.
- Copy to the clipboard with `api.copyText` (the backend's `copy_text`,
  arboard), never `navigator.clipboard`: WebKitGTK refuses its writes
  at times, even from a click.
- Event names are `domain://event`.
  The dev bridge's frontend (`devBridge.ts`) forwards a fixed list of
  event names; add new ones there. Analysis uses an event
  (`analysis://update`, throttled to 10 Hz) rather than a Tauri
  `Channel<T>`, since the dev bridge forwards events; revisit for several
  engines at once.
- TypeScript types come from Rust via ts-rs into `app/src/lib/bindings/`
  (committed; don't hand-edit). Regenerate after changing DTOs or core serde
  types: `cd app && npm run bindings`. `.cargo/config.toml` sets
  `TS_RS_EXPORT_DIR`.
- Core serde/ts derives are behind the `serde`/`ts` features. Only the app
  enables `ts`.
- Square serializes as its index (0..63). Enums serialize lowercase/camelCase.
- rustfmt: `max_width = 110`. The frontend is formatted with Prettier
  (`app/.prettierrc.json`: single quotes, width 120, the Svelte plugin;
  `npm run format`), leaving out the bindings and the themes' and sounds'
  JSON. Conventional commits.
- The reference implementation for rules questions is `../AEI/pyrimaa/board.py`.
  `crates/howdah-arimaa/tests/movegen.rs` checks move-generation counts
  against it (both sides to move). To add cases, compute counts with
  pyrimaa's `get_moves()`. `tests/pyrimaa_cases.rs` ports the step-level
  cases from `pyrimaa/tests/test_board.py`.

## Build / test / run

```bash
cargo test --workspace            # all Rust tests (test profile uses opt-level 1)
cargo run -p howdah-aei --example match -- --gold "CMD" --silver "CMD" [--tc 2s/10s] [--transcript]
cargo run -p howdah-tourney -- new SPEC.toml DIR   # then: run DIR [-j N], show DIR
cargo run -p howdah-tourney -- daemon              # then: submit SPEC.toml, list, watch, ... (--data-dir DIR)
cargo run -p howdah-render -- [--board stone] [--pieces classic] [--size 360] POSITION OUT.png
cargo run -p howdah-gameroom --example probe -- live   # live server; ARIMAA_USERNAME/ARIMAA_PASSWORD
cargo clippy --workspace --all-targets
cd app && npm install
npm run check                     # svelte-check
npm run format                    # Prettier (CI runs format:check)
npm test                          # vitest (frontend unit tests, e.g. BoardModel)
npm run bindings                  # regenerate TS types
npm run tauri dev                 # run the app
npm run bridge                    # dev bridge for the browser preview (port 1421)
npm run sidecar                   # howdah-tourney for a release build (see Releases)
npm run dev -- --port 1430        # Vite for a browser; it uses the bridge (1420 is for tauri dev)
npm run e2e                       # Playwright smoke tests (starts both if needed)
npm run bridge -- -- --port 1422  # a second bridge, when 1421 is taken
BRIDGE_PORT=1422 npm run dev -- --port 1431   # a Vite that uses it
```

- **Checking UI changes:** run `npm run bridge` and `npm run dev -- --port 1430`
  (not 1420, which `tauri dev` needs for its own Vite), then use
  a browser: the accessibility tree reads the board, and `window.__arimaa`
  drives it. `/` is the lobby; a game window is `/?session=<id>` with an
  open session (`POST /invoke/open_session` on the bridge). Use the full Tauri app only for what differs in the webview
  (WebKitGTK rendering, sound, window behavior).
- Playwright uses a system Chromium when it finds one (`CHROMIUM_PATH`
  overrides); otherwise run `npx playwright install chromium`. The bridge
  is shared, so tests run serially; each starts by closing every session
  (`e2e/helpers.ts`), and the game tests open a game window on a new one.

- CI (`.github/workflows/ci.yml`, Linux, Windows and macOS) runs the
  checks above with clippy's warnings as errors, builds the frontend
  first (the app crate embeds `app/dist`), and on Linux also checks
  rustfmt, Prettier, that the TS bindings are regenerated, and the e2e
  tests. Keep
  it free of anything that talks to arimaa.com.
- Releases (`.github/workflows/release.yml`): a `v*` tag builds the
  installers on Ubuntu 22.04 (for older glibc), Windows and macOS and
  uploads them with `SHA256SUMS` to a *draft* GitHub release, published
  by hand. Versions are semver (0.x for now), kept in `tauri.conf.json`,
  the app's and `howdah-tourney`'s `Cargo.toml` and `package.json` (and
  their lock files; the app compares the running daemon's version with
  its own, `TourneyStatusView.daemon_version`); the
  run stops if the tag doesn't match them all. Run by hand, it only
  keeps the installers as artifacts. No code signing (macOS is signed ad
  hoc, `bundle.macOS.signingIdentity`) and no auto-updater yet (the app
  only says when a new release is out).
  Installers bundle `howdah-tourney` as a sidecar: `npm run sidecar`
  (`app/scripts/sidecar.mjs`) builds it into `src-tauri/binaries/`
  (gitignored) with the target triple in its name, and `tauri build
  --config src-tauri/tauri.sidecar.conf.json` adds the `externalBin`.
  It's only in that overlay because `tauri-build` needs the file for
  every build of the app crate and copies it over
  `target/<profile>/howdah-tourney`. Installed, it sits beside the app's
  program, where `tourney.rs` looks for it; on Windows and in an
  AppImage the app runs a copy in the data directory's `bin/` instead.
- To release: bump the version (not needed for the first, `v0.1.0`),
  add a `<release>` for it at the top of the AppStream metadata's
  `<releases>` (`app/src-tauri/linux/io.github.janzert.howdah.metainfo.xml`;
  `tests/metainfo.rs` fails without it; `appstreamcli validate` checks
  the file), push a `v*` tag, look over the draft and publish it.
- The Linux bundles (`bundle.linux` in `tauri.conf.json`) install the
  metainfo in `/usr/share/metainfo/`. Its `launchable` is the desktop
  file Tauri writes, `Howdah.desktop`; a Flatpak would rename that to
  the app id.
- App icon: the master is `app/src-tauri/app-icon.svg` (an elephant
  carrying a howdah; the blanket shows a board's edge and its four
  traps). Render it to `app-icon.png` (1024 px), then run
  `npx tauri icon src-tauri/app-icon.png` in `app/` to remake `icons/`,
  and delete the `android/` and `ios/` directories it also writes.
- Linux system packages: see README.md (WebKitGTK 4.1 is the essential one).
- The workspace's `rust-version` (every crate, the app included) is
  the stable CI builds with, raised as stable moves (1.100 since
  2026-11-19): the 2024 edition's resolver picks dependencies that
  support it, so a lower one holds them back for nothing CI tests.
- TypeScript is pinned to 6.x because svelte-check doesn't support TS 7 yet.
- Tauri 3 is in alpha; stay on 2.x.

## Adding a board theme or piece set

Boards and pieces are chosen apart (as on lichess), so any board goes
with any piece set. Create `packages/board/src/themes/<dir>/<name>.board.json`
for a board or `<name>.pieces.json` for pieces (see `lib/theme.ts` for
the schemas, `BoardTheme` and `PieceSet`) next to its files. A board
theme holds the board, the colors drawn over it (`ui`: highlight,
arrows, targets, coordinates, last move), since they must stand out
against it, and its `sounds`; a piece set holds the pieces,
`frozen` and `captured`. Check a new one against every existing board or piece set.
For image boards, `grid` is the 8×8 playing area in image pixels. It's
picked up automatically. Image pieces may be SVG: Figurines and Wedges
(`themes/animals/`) are drawn by `packages/board/scripts/animal-pieces.mjs`
(the six silhouettes, each traced as one outline, and both treatments;
edit it and run it with node rather than editing the SVGs), and so is
Xiangqi, from character outlines in `scripts/xiangqi-glyphs.json`
(`scripts/glyph-outlines.py`); its board is drawn by
`scripts/xiangqi-board.mjs`. An image
set's `turnedSrcs` (optional, every letter) are drawn on a turned board
(`PieceGlyph`'s `flipped`), for pieces that show a direction: Wedges
point at the opponent, and Xiangqi's names face their owner. Off the
board (captures, chat symbols, the editor's trays) such pieces are
drawn base down: `flipped` for silver's. Procedural pieces take
`pieces.sizes` (optional): each kind's disc radius and border width
(Abstract grows both with strength) and `flatBack`, the disc cut flat
toward its own home row (Abstract's rabbits, which can't step back;
`PieceGlyph`'s `flipped` keeps it facing home on a turned board).
Procedural boards take `board.ranks` (a color per rank, replacing the
checkerboard), `board.files` (overlays for the outer, trap and centre
files, or one for each file) and `board.trapStyle` (`fill`, `ring` or
`frame`). `boardThemeProblems` and `pieceSetProblems` check a manifest as it loads and
warns in the console with what's wrong (a rank list not of 8, an
unknown piece kind, a size past half a square); `theme.test.ts` checks
the bundled ones have none. A piece set's `frozen` (optional) tunes
the frozen-piece marker, an SVG filter drawn from each piece's alpha
(`board/FrozenFilter.svelte`): how far colors cool, the rim and speck
strength, and the glow and outline colors; anything left out takes
`FROZEN_DEFAULTS`. Its `captured` (optional) tunes the ghost of a piece
captured on the last move (`board/LastMoveLayer.svelte`): `opacity` and
`grayscale`, 0 to 1, defaults in `CAPTURED_DEFAULTS`. Pale pieces need a
lower opacity (Figurines' silver ghosts passed for frozen pieces). `sounds` (optional) maps board sounds (`step`,
`lastStep`, `capture`, `ownLoss`, `restore`) to sound files beside the
manifest (MP3, as the sound lab saves them, or 8- or 16-bit PCM WAV);
any left out keep the app's default, as the
classic stone board does for all but its steps. Renaming or replacing
a manifest's id leaves saved choices on the default unless `COMBINED`
or the settings map it.
