//! "Learn from your mistakes", after lichess (design in
//! `docs/MISTAKES.md`): goes through the positions where one side's moves
//! lost ground, by the shown analysis, and asks for a better move at each.
//!
//! A try that isn't the engine's choice is judged by searching the
//! positions after both for the same time: the two have the same side to
//! move, so the swing Arimaa engines' evals have from one side's turn to
//! the other's cancels. Those searches are [`Probe`]s, which the
//! coordinator runs as [`AnalysisTarget`]s and hands back through
//! [`Session::retro_searched`].

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use howdah_arimaa::{Color, GameTree, NodeId};

use super::{
    ANNOTATED_TURNS, AnalysisEngine, AnalysisTarget, Session, UNNAMED, gold_share, same_move, steps_view,
};
use crate::dto::{AnalysisLine, ApiError, Eval, RetroAction, RetroMove, RetroStatus, RetroView};
use crate::sweep;

/// How long each search that judges a try runs.
pub const SEARCH_TIME: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 3000 });

/// How much less of the eval bar's share than the engine's choice a try
/// may keep and still be right (lichess's margin in winning chance).
pub const MARGIN: f64 = 0.04;

/// A proven win in at most this many turns that a move lets go is a
/// mistake whatever the eval after it (as on lichess).
const SHORT_WIN: u32 = 3;

/// A search that judges moves instead of `mistake` (the move played).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Probe {
    pub mistake: NodeId,
    pub kind: ProbeKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProbeKind {
    /// After the engine's choice.
    Choice,
    /// After the move played, to see whether it was a mistake at all.
    Played,
    /// After this move of the user's.
    Try(NodeId),
}

/// The state of the mode, for as long as it's open.
#[derive(Clone, Debug)]
pub(super) struct Retro {
    side: Color,
    /// The engine that judges tries: the one analysing, if one is. It
    /// stays up between searches, and may be one whose lines aren't shown.
    engine: Option<AnalysisEngine>,
    /// The mistake being looked at (the move played).
    current: Option<NodeId>,
    status: RetroStatus,
    /// Mistakes solved, skipped or shown.
    done: HashSet<NodeId>,
    /// Moves that turned out not to be mistakes on a closer look.
    fine: HashSet<NodeId>,
    /// The engine's line at each mistake as it was first asked about: a
    /// run going on may change its mind.
    lines: HashMap<NodeId, AnalysisLine>,
    /// What the searches found (`None`: the engine gave no eval).
    found: HashMap<Probe, Option<Eval>>,
    /// The move being judged and whether it was new to the game.
    trying: Option<(NodeId, bool)>,
    /// The last try that was wrong, and whether that's only because
    /// nothing could judge it.
    last_try: Option<RetroMove>,
    unchecked: bool,
}

/// The moves whose variations and engine lines the move list leaves out.
pub(super) enum Hidden {
    /// Every move's, while the user looks for one: the list is the game
    /// alone, whoever a variation is from.
    All,
    /// These mistakes', still to be done.
    Beside(HashSet<NodeId>),
}

impl Hidden {
    pub(super) fn beside(&self, node: NodeId) -> bool {
        match self {
            Hidden::All => true,
            Hidden::Beside(mistakes) => mistakes.contains(&node),
        }
    }
}

impl Retro {
    /// Looking for a move: the engine's answers are kept off the screen.
    fn solving(&self) -> bool {
        self.current.is_some()
            && matches!(self.status, RetroStatus::Find | RetroStatus::Checking | RetroStatus::Wrong)
    }
}

impl Session {
    /// `side`'s moves in the game that lost enough to be a `?` or `??`
    /// (lichess leaves out inaccuracies here too), by the shown evals
    /// alone: a glyph already on the move changes nothing.
    fn mistakes(&self, side: Color) -> Vec<NodeId> {
        self.played_line()
            .into_iter()
            .filter(|&n| {
                self.tree[n].parent().is_some_and(|p| self.tree[p].position().side_to_move() == side)
                    && self.is_mistake(n, side)
            })
            .collect()
    }

    fn is_mistake(&self, node: NodeId, mover: Color) -> bool {
        let Some((drop, line)) = self.drop_of(node) else { return false };
        if line.pv.is_empty() {
            return false;
        }
        let won = |e: Option<Eval>| match e {
            Some(Eval::Decided { winner, turns }) if winner == mover => Some(turns),
            _ => None,
        };
        let short_win = won(line.eval).flatten().is_some_and(|t| t <= SHORT_WIN);
        drop >= sweep::DROP_THRESHOLDS[1]
            || (short_win && won(self.shown_eval(node).and_then(|l| l.eval)).is_none())
    }

    /// How many mistakes each side (gold, silver) has to learn from; none
    /// where the mode isn't offered.
    pub(super) fn mistake_counts(&self) -> [u32; 2] {
        if self.check_retro_allowed().is_err() {
            return [0, 0];
        }
        [Color::Gold, Color::Silver].map(|c| self.mistakes(c).len() as u32)
    }

    fn check_retro_allowed(&self) -> Result<(), ApiError> {
        self.check_analysis_allowed()?;
        if self.puzzle.is_some() {
            return Err(ApiError::state("this is a puzzle"));
        }
        if self.matchup.is_some() && self.live_result().is_none() {
            return Err(ApiError::state("the game is still being played"));
        }
        Ok(())
    }

    /// Starts going through `side`'s mistakes, at the first. `engine`
    /// judges the tries, unless one is analysing already.
    pub fn start_retro(&mut self, side: Color, engine: Option<AnalysisEngine>) -> Result<(), ApiError> {
        self.check_retro_allowed()?;
        self.retro = Some(Retro {
            side,
            engine: self.analysis.clone().or(engine),
            current: None,
            status: RetroStatus::Done,
            done: HashSet::new(),
            fine: HashSet::new(),
            lines: HashMap::new(),
            found: HashMap::new(),
            trying: None,
            last_try: None,
            unchecked: false,
        });
        self.next_mistake();
        Ok(())
    }

    /// What the panel's buttons do.
    pub fn retro_action(&mut self, action: RetroAction) -> Result<(), ApiError> {
        let r = self.retro.as_mut().ok_or_else(|| ApiError::state("not learning from mistakes"))?;
        match action {
            RetroAction::Close => {
                self.drop_try();
                self.retro = None;
            }
            RetroAction::Next => self.next_mistake(),
            RetroAction::Skip => {
                r.done.extend(r.current);
                self.next_mistake();
            }
            RetroAction::Again => {
                let side = r.side;
                let tree = &self.tree;
                r.done.retain(|&n| mover(tree, n) != Some(side));
                self.next_mistake();
            }
            RetroAction::OtherSide => {
                r.side = r.side.opponent();
                self.next_mistake();
            }
            RetroAction::Resume => {
                if let Some(at) = r.current.and_then(|n| self.tree[n].parent()) {
                    self.turn = None;
                    self.show(at);
                }
            }
            RetroAction::Answer => return self.show_retro_answer(),
        }
        Ok(())
    }

    /// Mistakes of the side being looked at that are still to do.
    fn mistakes_left(&self) -> Vec<NodeId> {
        let Some(r) = &self.retro else { return Vec::new() };
        let mut left = self.mistakes(r.side);
        left.retain(|n| !r.done.contains(n) && !r.fine.contains(n));
        left
    }

    /// Shows the position before the next mistake, or says they're done.
    fn next_mistake(&mut self) {
        self.drop_try();
        let next = self.mistakes_left().first().copied();
        if let Some(n) = next {
            self.keep_line(n);
        }
        let Some(r) = &mut self.retro else { return };
        r.current = next;
        r.status = if next.is_some() { RetroStatus::Find } else { RetroStatus::Done };
        r.last_try = None;
        r.unchecked = false;
        if let Some(at) = next.and_then(|n| self.tree[n].parent()) {
            self.turn = None;
            self.show(at);
        }
    }

    /// Fixes the engine's line at `mistake` for the rest of the mode.
    fn keep_line(&mut self, mistake: NodeId) {
        let line = self.tree[mistake].parent().and_then(|p| self.shown_eval(p)).cloned();
        if let (Some(r), Some(line)) = (&mut self.retro, line) {
            r.lines.entry(mistake).or_insert(line);
        }
    }

    /// Adds the engine's line as a variation and shows its first move.
    fn show_retro_answer(&mut self) -> Result<(), ApiError> {
        let r = self.retro.as_ref().expect("checked");
        let (Some(current), true) = (r.current, r.solving()) else {
            return Err(ApiError::state("no mistake to answer"));
        };
        self.drop_try();
        let at = self.tree[current].parent().expect("a move");
        let line = self.retro_line(current).cloned();
        let turns = line.map(|l| l.pv).unwrap_or_default();
        let mut tree = self.tree.clone();
        let mut end = at;
        let mut first = None;
        for t in turns.iter().take(ANNOTATED_TURNS) {
            let Ok(n) = tree.add_notation(end, &t.notation) else { break };
            first.get_or_insert(n);
            end = n;
        }
        let first = first.ok_or_else(|| ApiError::state("the engine's line can't be played"))?;
        self.tree = tree;
        if end != first {
            self.collapsed.insert(first);
        }
        self.carry_eval(first);
        let r = self.retro.as_mut().expect("checked");
        r.done.insert(current);
        r.status = RetroStatus::Shown;
        self.turn = None;
        self.show(first);
        Ok(())
    }

    /// Whether the user is looking for a move, so nothing may give the
    /// engine's away.
    pub(super) fn concealed(&self) -> bool {
        self.retro.as_ref().is_some_and(Retro::solving)
    }

    /// Whether a move from the shown position is a try, which is judged
    /// when it's played and not run into the reply.
    pub(super) fn at_mistake(&self) -> bool {
        self.retro
            .as_ref()
            .filter(|r| r.solving() && r.status != RetroStatus::Checking)
            .and_then(|r| self.tree[r.current?].parent())
            == Some(self.cursor_node())
    }

    /// Judges a move just played from `parent` (`new`: it wasn't in the
    /// game before), if it's a try at the current mistake.
    pub(super) fn check_retro_move(&mut self, parent: NodeId, node: NodeId, new: bool) {
        let Some(r) = &self.retro else { return };
        let Some(current) = r.current.filter(|_| r.solving() && r.status != RetroStatus::Checking) else {
            return;
        };
        if self.tree[current].parent() != Some(parent) {
            return;
        }
        let same_as_played = self.tree[node].position() == self.tree[current].position();
        let choice = self.retro_line(current).and_then(|l| l.pv.first());
        let same_as_choice = choice.is_some_and(|t| same_move(&self.tree, parent, &t.notation, node));
        let ends = self.tree[node].is_terminal().then(|| self.tree[node].result()).flatten();
        let won = ends.map(|e| e.winner == r.side);
        let can_check = r.engine.is_some();
        let r = self.retro.as_mut().expect("checked");
        r.trying = Some((node, new));
        r.unchecked = false;
        if same_as_choice || won == Some(true) {
            self.carry_eval(node);
            self.right_try();
        } else if same_as_played || won == Some(false) {
            self.wrong_try(false);
        } else if can_check {
            r.status = RetroStatus::Checking;
            self.judge_try();
        } else {
            self.wrong_try(true);
        }
    }

    fn right_try(&mut self) {
        let Some(r) = &mut self.retro else { return };
        r.trying = None;
        r.last_try = None;
        r.done.extend(r.current);
        r.status = RetroStatus::Right;
    }

    /// Back to the position for another try, unless the user has gone
    /// elsewhere meanwhile.
    fn wrong_try(&mut self, unchecked: bool) {
        let Some(node) = self.retro.as_ref().and_then(|r| r.trying).map(|(n, _)| n) else { return };
        let tried = self.retro_move(node);
        self.drop_try();
        let Some(r) = &mut self.retro else { return };
        r.last_try = tried;
        r.unchecked = unchecked;
        r.status = RetroStatus::Wrong;
    }

    /// Takes a try that isn't right out of the game again, if it was new
    /// and nothing was played after it, and leaves it if it's shown.
    fn drop_try(&mut self) {
        let Some((node, new)) = self.retro.as_mut().and_then(|r| r.trying.take()) else { return };
        if !self.tree.contains(node) {
            return;
        }
        if self.cursor_node() == node {
            self.turn = None;
            self.show(self.tree[node].parent().expect("a move"));
        }
        if new && self.tree[node].children().is_empty() {
            // Can't fail: it's a leaf beside the move played.
            let _ = self.delete_from(node);
            self.line = self.line_through(self.cursor_node());
            self.refresh();
        }
    }

    /// Lines were edited: drops what the mode knew of deleted moves.
    pub(super) fn retro_tree_changed(&mut self) {
        let Some(r) = &mut self.retro else { return };
        if r.trying.is_some_and(|(n, _)| !self.tree.contains(n)) {
            r.trying = None;
            if r.status == RetroStatus::Checking {
                r.status = RetroStatus::Find;
            }
        }
        if r.current.is_some_and(|n| !self.tree.contains(n)) {
            r.current = None;
            r.status = RetroStatus::Done;
        }
        r.done.retain(|&n| self.tree.contains(n));
    }

    /// The engine that judges tries, for the coordinator to keep up.
    pub(super) fn retro_engine(&self) -> Option<&AnalysisEngine> {
        self.retro.as_ref()?.engine.as_ref()
    }

    /// The user started analysing with `engine`: it judges the tries too.
    /// Another engine's evals don't compare with the last one's.
    pub(super) fn set_retro_engine(&mut self, engine: AnalysisEngine) {
        let Some(r) = &mut self.retro else { return };
        if r.engine.as_ref().is_none_or(|e| e.id != engine.id) {
            r.found.clear();
        }
        r.engine = Some(engine);
    }

    /// Engine `id` failed: tries can't be judged with it, the one waiting
    /// included.
    pub fn retro_engine_failed(&mut self, id: &str) {
        let Some(r) = &mut self.retro else { return };
        if r.engine.as_ref().is_none_or(|e| e.id != id) {
            return;
        }
        r.engine = None;
        if r.status == RetroStatus::Checking {
            self.wrong_try(true);
        }
    }

    /// The share `side` has after `kind`'s move: 1 or 0 if it ends the
    /// game, else what the search found. `None` if it isn't searched yet.
    fn probed(&self, probe: Probe) -> Option<Option<f64>> {
        let r = self.retro.as_ref()?;
        let of_side = |gold: f64| if r.side == Color::Gold { gold } else { 1.0 - gold };
        if let Some(winner) = self.probe_winner(probe) {
            return Some(Some(if winner == r.side { 1.0 } else { 0.0 }));
        }
        Some(r.found.get(&probe)?.map(|e| of_side(gold_share(e))))
    }

    /// Who has won after a probe's move, if it ends the game.
    fn probe_winner(&self, probe: Probe) -> Option<Color> {
        let node = match probe.kind {
            ProbeKind::Played => probe.mistake,
            ProbeKind::Try(n) => n,
            ProbeKind::Choice => {
                let line = self.retro_line(probe.mistake)?;
                let mut game = self.tree.to_game(self.tree[probe.mistake].parent()?).ok()?;
                game.reopen();
                return game.play_notation(&line.pv.first()?.notation).ok()?.map(|r| r.winner);
            }
        };
        let n = &self.tree[node];
        n.result().filter(|_| n.is_terminal()).map(|r| r.winner)
    }

    /// The share the engine's choice keeps: searched, or if the engine
    /// said nothing, the eval of the position before it.
    fn choice_share(&self, mistake: NodeId) -> Option<f64> {
        let r = self.retro.as_ref()?;
        self.probed(Probe { mistake, kind: ProbeKind::Choice })?.or_else(|| {
            let gold = gold_share(self.retro_line(mistake)?.eval?);
            Some(if r.side == Color::Gold { gold } else { 1.0 - gold })
        })
    }

    /// Settles the try waiting, once both its searches are in.
    fn judge_try(&mut self) {
        let Some(r) = self.retro.as_ref().filter(|r| r.status == RetroStatus::Checking) else { return };
        let (Some(mistake), Some((node, _))) = (r.current, r.trying) else { return };
        let Some(tried) = self.probed(Probe { mistake, kind: ProbeKind::Try(node) }) else { return };
        let Some(choice) = self.choice_share(mistake) else { return };
        match tried {
            Some(t) if t >= choice - MARGIN => self.right_try(),
            Some(_) => self.wrong_try(false),
            None => self.wrong_try(true),
        }
    }

    /// Lets off a move that holds up against the engine's choice after
    /// all. The one being looked at only while the user hasn't begun on
    /// it.
    fn judge_played(&mut self, mistake: NodeId) {
        let Some(Some(played)) = self.probed(Probe { mistake, kind: ProbeKind::Played }) else { return };
        let Some(choice) = self.choice_share(mistake) else { return };
        if played < choice - MARGIN {
            return;
        }
        let begun = self.turn.is_some() || !self.at_mistake();
        let Some(r) = &mut self.retro else { return };
        if r.current != Some(mistake) {
            r.fine.insert(mistake);
        } else if r.status == RetroStatus::Find && !begun {
            r.fine.insert(mistake);
            r.status = RetroStatus::Fine;
        }
    }

    /// Whether to check that `mistake` is one: only with the engine whose
    /// lines are shown, and only if they came from no more search than the
    /// check gets, or a quick look would overrule a deep one.
    fn worth_checking(&self, mistake: NodeId) -> bool {
        let source = self.retro_engine().map(|e| self.source_of(&e.id));
        let parent = self.tree[mistake].parent();
        source.is_some_and(|s| !s.starts_with(UNNAMED) && self.shown_source() == Some(s))
            && [parent, Some(mistake)].into_iter().all(|n| {
                n.and_then(|n| self.shown_eval(n)?.time_ms)
                    .is_some_and(|ms| Duration::from_millis(ms) <= SEARCH_TIME)
            })
    }

    /// The next search `mistake` needs, if any: the engine's choice, then
    /// the try waiting, then the move played.
    fn next_probe(&self, mistake: NodeId) -> Option<Probe> {
        let r = self.retro.as_ref()?;
        let trying = r
            .trying
            .filter(|_| r.current == Some(mistake) && r.status == RetroStatus::Checking)
            .map(|(n, _)| ProbeKind::Try(n));
        let played = (trying.is_none() && self.worth_checking(mistake)).then_some(ProbeKind::Played);
        [Some(ProbeKind::Choice), trying, played]
            .into_iter()
            .flatten()
            .map(|kind| Probe { mistake, kind })
            .find(|&p| self.probed(p).is_none())
    }

    /// The search the position being solved needs now, ahead of any other
    /// analysis.
    pub(super) fn retro_target(&self) -> Option<AnalysisTarget> {
        let r = self.retro.as_ref().filter(|r| r.solving() && r.engine.is_some())?;
        self.probe_target(self.next_probe(r.current?)?)
    }

    /// With nothing else to search: the next mistake's, so that it's
    /// checked before the user gets there.
    pub(super) fn retro_ahead(&self) -> Option<AnalysisTarget> {
        let r = self.retro.as_ref().filter(|r| r.engine.is_some())?;
        let next = self.mistakes_left().into_iter().find(|&n| Some(n) != r.current)?;
        self.probe_target(self.next_probe(next)?)
    }

    fn probe_target(&self, probe: Probe) -> Option<AnalysisTarget> {
        let parent = self.tree[probe.mistake].parent()?;
        let (node, choice) = match probe.kind {
            ProbeKind::Choice => (parent, Some(self.retro_line(probe.mistake)?.pv.first()?.notation.clone())),
            ProbeKind::Played => (probe.mistake, None),
            ProbeKind::Try(n) => (n, None),
        };
        let mut game = self.tree.to_game(node).ok()?;
        game.reopen();
        let (start, mut moves) = self.tree.engine_line(node);
        if let Some(m) = choice {
            game.play_notation(&m).ok()?;
            moves.push(m);
        }
        Some(AnalysisTarget {
            generation: self.generation,
            node,
            label: self.tree.label_after(probe.mistake),
            start,
            moves,
            game,
            time: Some(SEARCH_TIME),
            added: false,
            probe: Some(probe),
        })
    }

    /// A probe's search by `engine` is over, with the `line` it found.
    pub fn retro_searched(
        &mut self,
        generation: u64,
        engine: &str,
        probe: Probe,
        line: Option<&AnalysisLine>,
    ) {
        if generation != self.generation
            || self.retro_engine().is_none_or(|e| e.id != engine)
            || !self.tree.contains(probe.mistake)
        {
            return;
        }
        self.keep_line(probe.mistake);
        let Some(r) = &mut self.retro else { return };
        r.found.insert(probe, line.and_then(|l| l.eval));
        self.judge_try();
        self.judge_played(probe.mistake);
        // A try that stays in the game keeps what was found about it.
        if let (ProbeKind::Try(n), Some(line)) = (probe.kind, line)
            && self.tree.contains(n)
        {
            self.store_analysis(generation, engine, line);
        }
    }

    /// The engine's line at `mistake`: as it was first asked about, or as
    /// it stands.
    fn retro_line(&self, mistake: NodeId) -> Option<&AnalysisLine> {
        let kept = self.retro.as_ref()?.lines.get(&mistake);
        kept.or_else(|| self.shown_eval(self.tree[mistake].parent()?))
    }

    fn retro_move(&self, node: NodeId) -> Option<RetroMove> {
        let mv = self.tree[node].mv()?;
        let side = self.tree[self.tree[node].parent()?].position().side_to_move();
        Some(RetroMove {
            label: self.tree.label_of(node)?,
            notation: mv.notation(),
            steps: steps_view(side, mv),
        })
    }

    /// What the move list keeps to itself.
    pub(super) fn retro_hidden(&self) -> Hidden {
        if self.concealed() {
            return Hidden::All;
        }
        Hidden::Beside(self.mistakes_left().into_iter().collect())
    }

    pub(super) fn retro_view(&self) -> Option<RetroView> {
        let r = self.retro.as_ref()?;
        let position = r.current.and_then(|n| self.tree[n].parent());
        let done = r.done.iter().filter(|&&n| mover(&self.tree, n) == Some(r.side)).count();
        // A mistake being looked at that more search has cleared still counts.
        let left = self.mistakes_left();
        let odd = r.solving() && r.current.is_some_and(|n| !left.contains(&n));
        let first = r.current.and_then(|n| self.retro_line(n)?.pv.first());
        Some(RetroView {
            side: r.side,
            status: r.status,
            solving: r.solving(),
            position,
            at_position: position == Some(self.cursor_node()),
            played: r.current.and_then(|n| self.retro_move(n)),
            choice: first.filter(|_| !r.solving()).map(|t| RetroMove {
                label: t.label.clone(),
                notation: t.notation.clone(),
                steps: t.steps.clone(),
            }),
            last_try: r.last_try.clone(),
            unchecked: r.unchecked,
            engine: r.engine.as_ref().map(|e| e.name.clone()),
            done: done as u32,
            total: (done + left.len() + usize::from(odd)) as u32,
            running: self.sweep.is_some(),
        })
    }
}

/// The side that made `node`'s move.
fn mover(tree: &GameTree, node: NodeId) -> Option<Color> {
    Some(tree[tree[node].parent()?].position().side_to_move())
}
