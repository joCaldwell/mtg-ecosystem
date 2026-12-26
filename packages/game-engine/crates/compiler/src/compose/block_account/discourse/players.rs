//! CR 608.2c: player anaphor resolution ("that player", "they", "their").

use super::position::{instruction, sentence_of};
use super::{Candidate, Participant, PlayerAnaphor, Pronoun, Reach, within};
use crate::ast;
use crate::compose::block_account::{
    Past, Proof, RefEntry, ResolvedRef, Walker, admission, antecedents::prior_sentence, bound_var,
    entry_path, event_mention, kernel_player_ref, no,
};
use crate::resolution::{self, PlayerRelation};

impl Walker<'_> {
    /// CR 608.2c: what a player anaphor names (module docs). Beside "you"
    /// in a listed group it must name a player who is always an opponent,
    /// so the two are never one player.
    pub(in super::super) fn player_antecedent(&self, anaphor: &PlayerAnaphor) -> Proof<Candidate> {
        let named = self.named_player(anaphor);
        let listed = anaphor
            .path
            .rsplit_once("/members/")
            .is_some_and(|(list, _)| {
                matches!(self.paths.player(list), Some(ast::PlayerRef::Group(_)))
            });
        if listed
            && !named
                .as_ref()
                .is_ok_and(|player| self.always_opponent(player))
        {
            return Err(no("player:group"));
        }
        named
    }

    /// An opponent you chose (CR 608.2d), or the player the source dealt
    /// combat damage to: a creature attacks only its controller's opponents
    /// and leaves combat when its controller changes (CR 506.2a, 506.4).
    /// This holds while no redirection can move that damage to the source's
    /// controller (CR 614.9).
    fn always_opponent(&self, player: &Candidate) -> bool {
        use mtg_contracts::kir::EventPlayerRole::DamagedPlayer;
        match player {
            Candidate::Named(ResolvedRef::BoundVar(bound)) => bound
                .id
                .strip_suffix("/what")
                .and_then(|step| self.paths.effect(step))
                .and_then(admission::player_choice)
                .is_some_and(|who| matches!(who, ast::PlayerRef::AnOpponent(_))),
            Candidate::Named(ResolvedRef::EventPlayer(player)) => {
                resolution::player_role(&player.role) == Some(DamagedPlayer)
                    && matches!(self.trigger, Some(ast::Trigger::DealsDamage(damage))
                    if damage.combat == Some(true)
                        && matches!(
                            damage.what.as_ref(),
                            ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
                        ))
            }
            _ => false,
        }
    }

    fn named_player(&self, anaphor: &PlayerAnaphor) -> Proof<Candidate> {
        let path = anaphor.path.as_str();
        if let Some(subject) = self.clause_subject(anaphor)? {
            return Ok(subject);
        }
        let mut candidates: Vec<&Result<Candidate, &'static str>> = vec![];
        let mut unplaced = false;
        let mut members: Vec<&Result<Candidate, &'static str>> = vec![];
        let mut member_depth = 0;
        let mut unplaced_member = None;
        let mut replaced = None;
        let named: Vec<_> = (self.players())
            .filter(|(player, _)| player.reach != Reach::Implied)
            .map(|(player, at)| (self.related_player(player, at), player.reach, at))
            .collect();
        for (who, reach, at) in &named {
            let at = *at;
            // CR 700.2: another mode's players are not this mode's; a
            // description does not name the player it describes.
            if self.untaken(at, path, true) || within(at, path) {
                continue;
            }
            // CR 608.2c: a group's member exists only within the
            // instruction that names the group, outside the group's phrase.
            let member = if reach == &Reach::Member {
                let Some(step) = instruction(at).filter(|step| within(step, path)) else {
                    // CR 614.15: both halves may mean the replaced half's
                    // group ("each opponent discards a card and loses 1
                    // life. If ..., they discard two cards instead").
                    if self.before(at, path) != Some(false) {
                        let halves = self.originals(at).filter(|base| within(base, path));
                        replaced = replaced.max(halves.map(str::len).max());
                    }
                    // CR 118.12a: "each player sacrifices a permanent unless
                    // they discard a card" asks every member, not one player.
                    let sentence = sentence_of(path);
                    if within(&format!("{sentence}/condition"), path)
                        && within(&sentence, at)
                        && self.before(at, path) == Some(true)
                    {
                        let asks = self.paths.condition(&format!("{sentence}/condition"));
                        if matches!(asks, Some(ast::Condition::Pays(_)))
                            && at == format!("{sentence}/steps/0/who")
                        {
                            return Ok(Candidate::Named(bound_var(at)));
                        }
                        return Err(no("ref:evaluated"));
                    }
                    continue;
                };
                Some(step.len())
            } else {
                None
            };
            match self.before(at, path) {
                Some(true) => {}
                Some(false) => continue,
                None => {
                    if let Some(depth) = member {
                        unplaced_member = unplaced_member.max(Some(depth));
                    } else {
                        unplaced = true;
                    }
                    continue;
                }
            }
            let candidates = if let Some(depth) = member {
                if depth < member_depth {
                    continue;
                }
                if depth > member_depth {
                    members.clear();
                    member_depth = depth;
                }
                &mut members
            } else {
                &mut candidates
            };
            if !candidates.iter().any(|c| match (*c, who) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            }) {
                candidates.push(who);
            }
        }
        if unplaced_member.is_some_and(|depth| depth >= member_depth) {
            return Err(no("ref:unplaced"));
        }
        // Only a member its own instruction names is nearer than that group.
        if replaced.is_some_and(|depth| depth >= member_depth) {
            return Err(no("ref:evaluated"));
        }
        if !members.is_empty() {
            candidates = members;
        } else if unplaced {
            return Err(no("ref:unplaced"));
        }
        match candidates.as_slice() {
            // CR 400.3: with no player named, the one an instruction concerned.
            [] => {
                let mut implied = (self.players()).filter(|(player, at)| {
                    player.reach == Reach::Implied
                        && anaphor.pronoun == Pronoun::Demonstrative
                        && self.before(at, path) == Some(true)
                });
                match (implied.next(), implied.next()) {
                    (Some((player, _)), None) => player.who.clone().map_err(no),
                    _ => Err(no("ref:unbound")),
                }
            }
            [only] => Result::clone(only).map_err(no),
            _ => (self.last_subject(path, &candidates)).ok_or_else(|| no("ref:ambiguous")),
        }
    }

    /// CR 608.2c, 608.2h: "that source's controller" is the controller of
    /// what the words inside it name.
    fn related_player(&self, player: &Participant, at: &str) -> Result<Candidate, &'static str> {
        let relation = match self.paths.player(at) {
            Some(ast::PlayerRef::Controller(_)) => PlayerRelation::Controller,
            Some(ast::PlayerRef::Owner(_)) => PlayerRelation::Owner,
            Some(ast::PlayerRef::ThatPlayerOrController(_)) => PlayerRelation::ItselfOrController,
            _ => return player.who.clone(),
        };
        if player.who.is_ok() || event_mention(at) {
            return player.who.clone();
        }
        let of = format!("{at}/of");
        let named = self.out.iter().find_map(|entry| match entry {
            RefEntry::Ref(r) if r.path == of => Some((*r.r#ref).clone()),
            _ => None,
        });
        named.map_or(player.who.clone(), |of| {
            Ok(Candidate::Related(relation, of))
        })
    }

    /// The player the account names at `at`; `None` when no player is there.
    fn player_at(&self, at: &str) -> Proof<Option<Candidate>> {
        if let Some(anaphor) = self.player_anaphors.iter().find(|a| a.path == at) {
            return self.player_antecedent(anaphor).map(Some);
        }
        let entry = (self.out.iter()).find(|entry| entry_path(entry) == at);
        Ok(match entry {
            Some(RefEntry::Ref(row)) => Some(Candidate::Named((*row.r#ref).clone())),
            Some(RefEntry::Derived(d)) => Some(Candidate::Related(
                d.derived.relation,
                (*d.derived.of).clone(),
            )),
            _ => match self.player_mentioned(at) {
                Some(player) => Some(self.related_player(player, at).map_err(no)?),
                None => None,
            },
        })
    }

    /// CR 608.2c: of several players the text named, the one the words mean:
    /// not one the text calls by a name of its own ("that attacking player",
    /// CR 508.3e), then the one the latest clause before `path` is about: its
    /// own sentence's condition or earlier instruction, then the sentence
    /// before it.
    fn last_subject(
        &self,
        path: &str,
        candidates: &[&Result<Candidate, &'static str>],
    ) -> Option<Candidate> {
        use mtg_contracts::kir::EventPlayerRole::AttackingPlayer;
        let attacker = Candidate::Named(kernel_player_ref(AttackingPlayer));
        let bare = matches!(self.paths.player(path), Some(ast::PlayerRef::ThatPlayer(_)));
        let called = bare
            && self.paths.nodes().any(|(path, node)| {
                !event_mention(path)
                    && matches!(
                        node,
                        ast::AbilityNode::Player(ast::PlayerRef::AttackingPlayer(_))
                    )
            });
        let meant: Vec<_> = (candidates.iter())
            .filter(|c| !called || c.as_ref() != Ok(&attacker))
            .collect();
        if let [only] = meant.as_slice() {
            return only.as_ref().ok().cloned();
        }
        let mut subjects = vec![];
        let mut sentence = Some(sentence_of(path));
        for _ in 0..2 {
            let Some(at) = sentence else { break };
            let steps = self.paths.sentence(&at).map_or(0, |s| s.steps.len());
            for step in (0..steps).rev() {
                for field in ["who", "decidedBy"] {
                    subjects.push(format!("{at}/steps/{step}/{field}"));
                }
            }
            subjects.push(format!("{at}/condition/who"));
            sentence = prior_sentence(&at);
        }
        (subjects.iter())
            .filter(|at| !within(at, path) && self.before(at, path) == Some(true))
            .filter(|at| !self.player_anaphors.iter().any(|a| a.path == **at))
            .filter_map(|at| self.player_at(at).ok()?)
            .find(|player| meant.iter().any(|c| c.as_ref() == Ok(player)))
    }

    /// CR 608.2c: whether the mention at `at` is printed before `path`;
    /// `None` when the printed evidence does not order them. A node the
    /// evidence does not locate (or a scalar field) lies within its
    /// nearest located ancestor, so it is ordered only against mentions
    /// outside that ancestor; a trigger condition is printed first
    /// (CR 603.1).
    pub(in super::super) fn before(&self, at: &str, path: &str) -> Option<bool> {
        let trigger = |p: &str| within("/trigger", p);
        if trigger(at) != trigger(path) {
            return Some(trigger(at));
        }
        let (Some((mention, from, exact)), Some((anaphor, to, anaphor_exact))) =
            (self.locate(at), self.locate(path))
        else {
            return steps_apart(at, path);
        };
        if !(exact && anaphor_exact) && (within(mention, anaphor) || within(anaphor, mention)) {
            return steps_apart(at, path);
        }
        Some(from < to)
    }

    /// The node that places `path`: itself when the printed evidence
    /// locates it, else its nearest located ancestor; with that node's
    /// start and whether it is `path` itself.
    fn locate<'p>(&self, path: &'p str) -> Option<(&'p str, usize, bool)> {
        let mut at = path;
        loop {
            if let Some(Some(start)) = self.starts.get(at) {
                return Some((at, *start, at == path));
            }
            at = at.rsplit_once('/')?.0;
        }
    }

    /// The account reads the object at `path` from the trigger's event.
    fn names_event_object(&self, path: &str) -> bool {
        (self.out.iter()).any(|entry| {
            matches!(entry, RefEntry::Ref(row)
                if row.path == path && matches!(*row.r#ref, ResolvedRef::EventObject(_)))
        })
    }

    /// The player the clause of the anaphor is about. CR 118.12: "if [that
    /// player / they] does" asks the preceding decision's one decider. A
    /// personal pronoun in an instruction's operand names that instruction's
    /// own printed subject ("target opponent exiles a creature they control
    /// and their graveyard"), or, in a sentence binding, the one every step of
    /// the sentence prints. `None` when there is no such third-person subject
    /// ("you", whose zones are "your", is not one).
    fn clause_subject(&self, anaphor: &PlayerAnaphor) -> Proof<Option<Candidate>> {
        let path = anaphor.path.as_str();
        if let Some(decider) = self.decider(path)
            && let Ok(Some(decider)) = self.player_at(&decider)
        {
            return Ok(Some(decider));
        }
        if anaphor.pronoun != Pronoun::Personal {
            return Ok(None);
        }
        // "Target opponent may have ~ deal 4 damage to them": a step that
        // prints no player of its own has its decider as its subject.
        let subject = |step: &str| {
            let who = format!("{step}/who");
            if self.paths.player(&who).is_some() {
                who
            } else {
                format!("{step}/decidedBy")
            }
        };
        let sentence = || {
            let (index, _) = path.strip_prefix("/effects/")?.split_once("/bindings/")?;
            index.parse::<usize>().ok()?;
            let sentence = format!("/effects/{index}");
            let steps = self.paths.sentence(&sentence)?.steps.len();
            Some((sentence, steps))
        };
        let subjects: Vec<String> = match (instruction(path), sentence()) {
            (Some(step), _) => vec![subject(step)],
            (None, Some((sentence, steps))) => (0..steps)
                .map(|i| subject(&format!("{sentence}/steps/{i}")))
                .collect(),
            (None, None) => return Ok(None),
        };
        let mut named: Option<Candidate> = None;
        for subject in &subjects {
            if within(subject, path) {
                return Ok(None);
            }
            let who = match self.paths.player(subject) {
                None | Some(ast::PlayerRef::You(_)) => return Ok(None),
                Some(who) => who,
            };
            let evaluated = matches!(
                who,
                ast::PlayerRef::Controller(_) | ast::PlayerRef::Owner(_)
            ) && (self.out.iter())
                .any(|entry| matches!(entry, RefEntry::Evaluated(e) if e.path == *subject));
            // CR 603.3d: who chooses a target is read as it is chosen, from
            // the event.
            let entered = || {
                matches!(who, ast::PlayerRef::Controller(_))
                    && self.names_event_object(&format!("{subject}/of"))
            };
            let candidate = if evaluated && path.ends_with("/chosenBy") && entered() {
                Candidate::Named(kernel_player_ref(
                    mtg_contracts::kir::EventPlayerRole::ControllerOfEventObject,
                ))
            } else if evaluated {
                // "Its controller searches their library": the one player
                // the instruction evaluated.
                Candidate::Named(ResolvedRef::Past(Past::Picked(subject.clone())))
            } else if let Some(player) = self.player_at(subject)? {
                player
            } else {
                return Ok(None);
            };
            if named.as_ref().is_some_and(|named| *named != candidate) {
                return Err(no("ref:ambiguous"));
            }
            named = Some(candidate);
        }
        Ok(named)
    }
}

/// CR 608.2c: of two steps of one sentence, the earlier is printed first.
fn steps_apart(at: &str, path: &str) -> Option<bool> {
    let shared = (at.split('/').zip(path.split('/')))
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len() + 1)
        .sum::<usize>();
    let own = |full: &str| -> Option<usize> {
        full.get(..shared)?.ends_with("/steps/").then_some(())?;
        full[shared..].split('/').next()?.parse().ok()
    };
    Some(own(at)? < own(path)?)
}
