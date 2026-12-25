//! CR 608.2c: player anaphor resolution ("that player", "they", "their").

use super::position::{instruction, sentence_of};
use super::{Candidate, Named, PlayerAnaphor, PlayerRow, Pronoun, within};
use crate::ast;
use crate::compose::block_account::{
    Proof, RefEntry, ResolvedRef, StepResultRole, Walker, admission, antecedents::prior_sentence,
    bound_var, entry_path, event_mention, mode_split, no, step_result, target_ref,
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
                .is_some_and(admission::opponent_choice),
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
        // CR 118.12, 608.2c: the subject of "if [that player / they / the
        // player] does / doesn't / can't" is the preceding decision's one
        // decider, as accounted at its own printed path.
        if let Some(decider) = self.decision_subject(path) {
            return Ok(decider);
        }
        // A personal pronoun in an instruction's operand names that
        // instruction's own printed subject ("target opponent exiles a
        // creature they control and their graveyard").
        if anaphor.pronoun == Pronoun::Personal
            && let Some(subject) = self.own_subject(path)?
        {
            return Ok(subject);
        }
        let (option, _) = mode_split(path);
        let mut candidates: Vec<&Result<Candidate, &'static str>> = vec![];
        let mut unplaced = false;
        let mut members: Vec<&Result<Candidate, &'static str>> = vec![];
        let mut member_depth = 0;
        let mut unplaced_member = None;
        let mut replaced = None;
        let rows: Vec<PlayerRow> = (self.player_rows.iter().cloned())
            .map(|row| self.related_row(row))
            .collect();
        for row in &rows {
            let at = row.at.as_str();
            // CR 700.2: another mode's players are not this mode's; a
            // description does not name the player it describes.
            let (at_option, _) = mode_split(at);
            if (!at_option.is_empty() && at_option != option) || within(at, path) {
                continue;
            }
            // CR 608.2c: a group's member exists only within the
            // instruction that names the group, outside the group's phrase.
            let member = if row.member {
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
            if !candidates.iter().any(|c| match (c, &row.named) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            }) {
                candidates.push(&row.named);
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
        if let Some(attacked) = self.beside_attacker(anaphor, &candidates) {
            return Ok(attacked);
        }
        match candidates.as_slice() {
            [] => self
                .returned_owner(anaphor)
                .ok_or_else(|| no("ref:unbound")),
            [only] => Result::clone(only).map_err(no),
            _ => (self.last_subject(path, &candidates)).ok_or_else(|| no("ref:ambiguous")),
        }
    }

    /// CR 608.2c, 608.2h: "that source's controller" is the controller of
    /// what the words inside it name.
    fn related_row(&self, row: PlayerRow) -> PlayerRow {
        let relation = match self.paths.player(&row.at) {
            Some(ast::PlayerRef::Controller(_)) => PlayerRelation::Controller,
            Some(ast::PlayerRef::Owner(_)) => PlayerRelation::Owner,
            Some(ast::PlayerRef::ThatPlayerOrController(_)) => PlayerRelation::ItselfOrController,
            _ => return row,
        };
        if row.named.is_ok() || event_mention(&row.at) {
            return row;
        }
        let of = format!("{}/of", row.at);
        let named = self.out.iter().find_map(|entry| match entry {
            RefEntry::Ref(r) if r.path == of => Some((*r.r#ref).clone()),
            _ => None,
        });
        match named {
            Some(of) => PlayerRow {
                named: Ok(Candidate::Related(relation, of)),
                ..row
            },
            None => row,
        }
    }

    /// CR 608.2c: of several players the text named, the one the latest
    /// clause before `path` is about: its own sentence's condition or
    /// earlier instruction, then the sentence before it.
    fn last_subject(
        &self,
        path: &str,
        candidates: &[&Result<Candidate, &'static str>],
    ) -> Option<Candidate> {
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
        let named = |at: &String| {
            self.out.iter().find_map(|entry| match entry {
                RefEntry::Ref(r) if r.path == *at => Some(Candidate::Named((*r.r#ref).clone())),
                RefEntry::Derived(d) if d.path == *at => Some(Candidate::Related(
                    d.derived.relation,
                    (*d.derived.of).clone(),
                )),
                RefEntry::Evaluated(e) if e.path == *at => {
                    (self.player_rows.iter().find(|row| row.at == *at))
                        .and_then(|row| self.related_row(row.clone()).named.ok())
                }
                _ => None,
            })
        };
        (subjects.iter())
            .filter(|at| !within(at, path) && self.before(at, path) == Some(true))
            .filter_map(named)
            .find(|player| candidates.iter().any(|c| c.as_ref() == Ok(player)))
    }

    /// CR 608.2c, 608.2h: "Return target permanent to its owner's hand. Then
    /// that player discards a card": with no other player named, the owner
    /// the return named.
    fn returned_owner(&self, anaphor: &PlayerAnaphor) -> Option<Candidate> {
        let path = anaphor.path.as_str();
        let returned = |(named, at): &(Named, String)| {
            let Named::Target(slot) = named else {
                return None;
            };
            let step = at.strip_suffix("/what")?;
            let ast::Effect::ReturnToHand(back) = self.paths.effect(step)? else {
                return None;
            };
            (back.to == ast::EffectReturnToHandTo::Owner
                && self.one_object(at)
                && self.before(at, path) == Some(true))
            .then(|| Candidate::Related(PlayerRelation::Owner, target_ref(*slot)))
        };
        let mut owners = self.named.iter().filter_map(returned);
        let owner = owners.next()?;
        (anaphor.pronoun == Pronoun::Demonstrative && owners.next().is_none()).then_some(owner)
    }

    /// CR 508.3e, 608.2c: a trigger names the attacking player and the
    /// attacked one. When the ability also prints "that attacking player",
    /// a bare "that player" or "that opponent" is the attacked one.
    fn beside_attacker(
        &self,
        anaphor: &PlayerAnaphor,
        candidates: &[&Result<Candidate, &'static str>],
    ) -> Option<Candidate> {
        use mtg_contracts::kir::EventPlayerRole::{AttackingPlayer, DefendingPlayer};
        let role = |named: &Result<Candidate, &'static str>| match named {
            Ok(Candidate::Named(ResolvedRef::EventPlayer(player))) => {
                resolution::player_role(&player.role)
            }
            _ => None,
        };
        let [a, b] = candidates else {
            return None;
        };
        let attacked = match (role(a), role(b)) {
            (Some(AttackingPlayer), Some(DefendingPlayer)) => b,
            (Some(DefendingPlayer), Some(AttackingPlayer)) => a,
            _ => return None,
        };
        let names_attacker = self.paths.nodes().any(|(path, node)| {
            !event_mention(path)
                && matches!(
                    node,
                    ast::AbilityNode::Player(ast::PlayerRef::AttackingPlayer(_))
                )
        });
        (matches!(
            self.paths.player(&anaphor.path),
            Some(ast::PlayerRef::ThatPlayer(_))
        ) && names_attacker)
            .then(|| attacked.as_ref().ok().cloned())
            .flatten()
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

    /// The player an instruction's printed subject names, when `path` lies
    /// in one of its other operands: the step's `who`, or, in a sentence
    /// binding, the one `who` every step of the sentence prints. `None`
    /// when there is no such third-person subject ("you", whose zones are
    /// "your", is not one).
    fn own_subject(&self, path: &str) -> Proof<Option<Candidate>> {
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
        let subjects: Vec<String> = match instruction(path) {
            Some(step) => vec![subject(step)],
            None => {
                let Some(sentence) = path
                    .strip_prefix("/effects/")
                    .and_then(|path| path.split_once("/bindings/"))
                    .map(|(index, _)| index)
                    .filter(|index| index.parse::<usize>().is_ok())
                else {
                    return Ok(None);
                };
                let sentence = format!("/effects/{sentence}");
                let Some(steps) = self.paths.sentence(&sentence).map(|s| s.steps.len()) else {
                    return Ok(None);
                };
                (0..steps)
                    .map(|i| subject(&format!("{sentence}/steps/{i}")))
                    .collect()
            }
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
            // A counted player selection may name several players.
            let several = |count: Option<&ast::Amount>| {
                count.is_some_and(|n| !matches!(n, ast::Amount::Fixed(n) if n.value == 1))
            };
            if matches!(who,
                ast::PlayerRef::TargetPlayer(t) if several(t.count.as_deref()))
                || matches!(who, ast::PlayerRef::TargetOpponent(t) if several(t.count.as_deref()))
            {
                return Err(no("ref:ambiguous"));
            }
            let entry = self.out.iter().find(|entry| entry_path(entry) == subject);
            let candidate =
                if let Some(subject) = self.player_anaphors.iter().find(|a| a.path == *subject) {
                    self.player_antecedent(subject)?
                } else if matches!(entry, Some(RefEntry::Evaluated(_)))
                    && matches!(
                        who,
                        ast::PlayerRef::Controller(_) | ast::PlayerRef::Owner(_)
                    )
                {
                    // "Its controller searches their library": the one player
                    // the instruction evaluated.
                    Candidate::Named(step_result(subject.clone(), StepResultRole::Selection))
                } else if let Some(row) = self.player_rows.iter().find(|row| row.at == *subject) {
                    row.named.clone().map_err(no)?
                } else {
                    match entry {
                        Some(RefEntry::Ref(row)) => Candidate::Named((*row.r#ref).clone()),
                        Some(RefEntry::Derived(d)) => {
                            Candidate::Related(d.derived.relation, (*d.derived.of).clone())
                        }
                        _ => return Ok(None),
                    }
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
