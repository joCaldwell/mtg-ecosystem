//! CR 608.2c: the block's discourse, and the one lookup that finds what a
//! back-referring phrase names.
//!
//! The walker records each **mention** in printed order ([`Named`]): the
//! source (CR 201.5), the trigger's subject and other event objects
//! (CR 603.2), targets (CR 115), cost objects (CR 601.2h, 602.2b), what an
//! instruction selected, and the objects an instruction moved, made or
//! looked at (CR 400.7). An **anaphor** ("it", "them", "that creature", a
//! recipient pronoun) is resolved by [`Walker::antecedent`] in stages:
//!
//! 1. **Scope.** Mentions the anaphor cannot see: its own description,
//!    another mode (CR 700.2), what a condition checks (CR 603.4), the
//!    chooser's own selection (CR 701.21a), an object a move hid
//!    (CR 400.2), an instruction's objects before it acts, what the half an
//!    "instead" replaces would have acted on (CR 614.15), cards a later
//!    choice chose among in place (CR 608.2d). After one card is picked from
//!    several, "that card" does not see the several, and the "them" of a
//!    later pick sees only the cards of the library both picks draw from
//!    (CR 608.2c-d).
//! 2. **Agreement.** Sort, number and noun (CR 608.2c): "that card" is not
//!    a permanent (CR 109.2), "it" is one object, "that creature" agrees
//!    with a described type.
//! 3. **Referent.** Every mention maps to its referent. A mention whose
//!    referent this account cannot name yet is a candidate like any other
//!    and rejects when it is the one chosen; a member of an evaluated or a
//!    refined group rejects as soon as the anaphor sees it. A target of the
//!    anaphor's own instruction ranks as named, below what an earlier
//!    instruction acted on.
//! 4. **Coreference.** An instruction's objects and the earlier mention it
//!    acted on are one entity, named as the latest object (CR 400.7); a
//!    permanent's noun after a move off the battlefield reads the
//!    permanent it was (CR 608.2h).
//! 5. **Salience** ([`Tier`]). A singular "it" whose own sentence mentions
//!    exactly one object before it (a leading condition's source, then
//!    earlier instructions) names that object over the tiers. Within a
//!    tier, an instruction's operand names its own sentence's object; any
//!    other tie is ambiguous.
//! 6. **Liveness.** A pick an intervening move leaves unproved (CR 400.7,
//!    608.2h) rejects.
//!
//! Outcomes, the reason family of every reference rejection here:
//! `ref:unbound` (no candidate), `ref:ambiguous` (a tie, a refined group,
//! or an amount whose instruction names another object), `ref:evaluated`
//! (a member of a group a description evaluates, which needs a bound
//! variable),
//! `ref:unrepresented` (a referent with no accounted role yet: a trigger
//! object besides its subject, a grouped event, a delayed trigger's event)
//! and `ref:moved` (liveness). "Other" resolves through [`Walker::other`].
//!
//! A **player anaphor** ("that player", "the player", "they", "their") is
//! resolved by [`Walker::player_antecedent`] once the walk has recorded
//! every player mention ([`PlayerRow`]): the trigger's event player, target
//! players, a target's controller or owner, the defending player and each
//! group's member. "You" is a role, never a mention. In order:
//!
//! 1. **Decision.** The subject of "if [that player / they] does" is the
//!    preceding decision's decider (CR 118.12).
//! 2. **Subject.** "They" or "their" in an instruction's operand names the
//!    instruction's own third-person subject.
//! 3. **Position.** Otherwise the one referent mentioned before it in
//!    printed order (CR 608.2c), in its own mode, outside its own phrase; a
//!    group's member only within its own instruction. A mention or anaphor
//!    the printed evidence does not locate rejects as `ref:unplaced`.

mod noun;
mod position;

use super::*;
pub(super) use position::mode_step;
pub(super) use position::sentence_of;
use position::{acts_on, instruction, next_sentence, order};

#[derive(Clone, PartialEq)]
pub(super) enum Named {
    Source,
    Target(i64),
    /// A printed trigger object that does not have an accounted role.
    UnprovedTriggerObject,
    TriggerRole {
        role: EventObjectRole,
        alias: bool,
    },
    Selection,
    /// The objects an instruction moved, made or looked at (CR 400.7), and
    /// what it named.
    Produced {
        moved: Vec<(Named, String)>,
        onto_battlefield: bool,
    },
    Player,
    /// CR 301.5, 303.4: the permanent the source is attached to.
    Attached,
}

/// A player "that player" may name (CR 603.2, 608.2h).
#[derive(Clone, PartialEq)]
pub(super) enum Candidate {
    /// The trigger's player or a target player.
    Named(ResolvedRef),
    /// The player a named object's description relates to it: "a creature
    /// an opponent controls" names the opponent who controlled it as the
    /// event occurred or as it was targeted, and "target card from an
    /// opponent's graveyard" the opponent who owns it.
    Related(PlayerRelation, ResolvedRef),
}

/// A player mention (CR 608.2c): what it names, or why this account
/// cannot name it yet.
#[derive(Clone)]
pub(super) struct PlayerRow {
    pub(super) at: String,
    pub(super) named: Result<Candidate, &'static str>,
    /// A member of a group the mention evaluates ("each opponent"): in
    /// scope only within its own instruction.
    pub(super) member: bool,
}

/// How a player anaphor finds its antecedent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pronoun {
    /// "They", "their": its own instruction's subject first.
    Personal,
    /// "That player", "the player".
    Demonstrative,
}

/// A player anaphor, resolved once the block's mentions are all recorded.
#[derive(Clone)]
pub(super) struct PlayerAnaphor {
    pub(super) path: String,
    pub(super) pronoun: Pronoun,
}

/// An object anaphor and its agreement features.
pub(super) struct Anaphor<'p> {
    pub(super) path: &'p str,
    /// "It" (or an entry's "it"): one object of any description.
    pub(super) it: bool,
    /// The anaphor's number is one object.
    pub(super) one: bool,
    pub(super) cls: Option<ast::ObjectFilterCls>,
    pub(super) types: &'p [String],
    pub(super) described: bool,
}

/// How prominent a mention is as an antecedent, most prominent first.
/// CR 608.2c fixes no order; these tiers rank what the printed text acts on
/// over what it only names, and the source last: an object an earlier
/// instruction acted on, then the trigger's subject, then an object only
/// named (a target that is not acted on, the enchanted permanent), then a
/// cost's object, then the source (CR 201.5: meant only when nothing else
/// is named).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tier {
    Acted,
    Counted,
    Subject,
    Named,
    Cost,
    Fallback,
}

/// A candidate referent: what it names, or why it cannot be named yet.
#[derive(Clone)]
struct Referent {
    named: Result<ResolvedRef, &'static str>,
    tier: Tier,
    at: String,
    /// The earlier mention an instruction's objects replaced, and whether
    /// they are cards off the battlefield.
    produced_from: Option<(ResolvedRef, bool)>,
    /// The entity is mentioned in the anaphor's own sentence.
    near: bool,
}

/// Candidates are one referent when they name the same object; unnamed
/// ones only when they are the same mention.
impl PartialEq for Referent {
    fn eq(&self, other: &Self) -> bool {
        match (&self.named, &other.named) {
            (Ok(a), Ok(b)) => a == b,
            (a, b) => a == b && self.at == other.at,
        }
    }
}

impl Walker<'_> {
    /// CR 608.2c: what a player anaphor names (module docs). Beside "you"
    /// in a listed group it must name a player who is always an opponent,
    /// so the two are never one player.
    pub(super) fn player_antecedent(&self, anaphor: &PlayerAnaphor) -> Proof<Candidate> {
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
        for row in &self.player_rows {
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
            [only] => (*only).clone().map_err(no),
            _ => Err(no("ref:ambiguous")),
        }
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
    fn before(&self, at: &str, path: &str) -> Option<bool> {
        let trigger = |p: &str| within("/trigger", p);
        if trigger(at) != trigger(path) {
            return Some(trigger(at));
        }
        let (mention, from, exact) = self.locate(at)?;
        let (anaphor, to, anaphor_exact) = self.locate(path)?;
        if !(exact && anaphor_exact) && (within(mention, anaphor) || within(anaphor, mention)) {
            return None;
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
        let subjects: Vec<String> = match mode_step(path) {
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
            if matches!(who,
                ast::PlayerRef::TargetPlayer(t) if t.count.is_some())
                || matches!(who, ast::PlayerRef::TargetOpponent(t) if t.count.is_some())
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

    /// CR 608.2c: what an object anaphor names (module docs).
    pub(super) fn antecedent(&self, anaphor: &Anaphor<'_>) -> Proof<ResolvedRef> {
        self.antecedent_at(anaphor).map(|(entry, _)| entry)
    }

    /// [`Self::antecedent`] with the path of the mention it picked, when
    /// one named mention was picked.
    pub(super) fn antecedent_at(
        &self,
        anaphor: &Anaphor<'_>,
    ) -> Proof<(ResolvedRef, Option<String>)> {
        let path = anaphor.path;
        if let Some((entry, at)) = self.dealt_by(anaphor) {
            self.live(path, &entry)?;
            super::super::meanings::note(|| self.meaning(anaphor, &entry, Some(&at), vec![]));
            return Ok((entry, Some(at)));
        }
        // CR 603.7c–e: a delayed body's event is independent of the
        // registering ability. Run the same antecedent proof with its own
        // printed event roles. Its registration header was read separately.
        let local = self.delayed_body(path).and_then(|(at, delayed)| {
            let header = format!("{at}/trigger");
            let roles = trigger_object_mentions(&delayed.trigger, &header);
            (!roles.is_empty() || self.tree.filled(&format!("{header}/what"))).then(|| {
                let named = roles
                    .into_iter()
                    .map(|(at, role)| (Named::TriggerRole { role, alias: false }, at))
                    .collect::<Vec<_>>();
                (&*delayed.trigger, named)
            })
        });
        let (trigger, named) = match &local {
            Some((trigger, named)) if anaphor.one => (Some(*trigger), named.as_slice()),
            Some(_) => return Err(no("ref:unrepresented")),
            None => (self.trigger, self.named.as_slice()),
        };
        let grouped = trigger.is_some_and(ast::Trigger::grouped);
        let mut agreement = Agreement::default();
        let mut candidates: Vec<Referent> = vec![];
        // An elided subject names what it named where it was printed, never
        // an object its own sentence has since acted on.
        let elided = self.elided_subject(path);
        for (named, at) in self.before_acting(path, named) {
            if elided
                .as_ref()
                .is_some_and(|subject| sentence_of(at) == sentence_of(path) && !within(subject, at))
                || !self.visible(anaphor, named, at)?
                || !self.agrees(anaphor, named, at, trigger)
            {
                continue;
            }
            let Some(candidate) = self.referent(anaphor, named, at, grouped)? else {
                continue;
            };
            agreement.observe(self, anaphor, named, at, &candidate);
            push(&mut candidates, candidate);
        }
        // CR 608.2h: counting objects and acting on objects are separate
        // mentions. Recency cannot decide between these sets.
        if !anaphor.one && local.is_none() {
            for at in self.counted_groups(path) {
                if candidates
                    .iter()
                    .any(|c| matches!(c.tier, Tier::Acted | Tier::Counted))
                {
                    return Err(no("ref:ambiguous"));
                }
                candidates.push(Referent {
                    named: Ok(step_result(&at, StepResultRole::Group)),
                    tier: Tier::Counted,
                    at,
                    produced_from: None,
                    near: false,
                });
            }
        }
        agreement.filter(&mut candidates);
        if local.is_some() && candidates.is_empty() {
            return Err(no("ref:unrepresented"));
        }
        // What may restate the replaced half's object names only the
        // "instead" half's own mention, never an earlier object in its place.
        let restated = self.restated(anaphor, trigger);
        if local.is_none()
            && restated.is_none()
            && let Some((entry, at)) = self.stack_subject(anaphor, candidates.is_empty())
        {
            self.live(path, &entry)?;
            super::super::meanings::note(|| self.meaning(anaphor, &entry, Some(at), vec![]));
            return Ok((entry, Some(at.to_owned())));
        }
        if restated.is_some() && candidates.is_empty() {
            return Err(no("ref:evaluated"));
        }
        if candidates.is_empty()
            && let Some(entry) = self.group_or_earlier_target(anaphor)?
        {
            self.live(path, &entry)?;
            super::super::meanings::note(|| self.meaning(anaphor, &entry, None, vec![]));
            return Ok((entry, None));
        }
        let places: Vec<String> = candidates.iter().map(|c| c.at.clone()).collect();
        let pick = self.salient(anaphor, candidates, &agreement)?;
        if restated.is_some_and(|base| !within(&format!("{base}/instead"), &pick.at)) {
            return Err(no("ref:evaluated"));
        }
        let mut entry = pick.named.map_err(no)?;
        if local.is_some() && !matches!(entry, ResolvedRef::EventObject(_)) {
            return Err(no("ref:unrepresented"));
        }
        // CR 400.7, 603.7e: when the enclosing event explicitly names
        // the source, its object is the creating ability's source
        // incarnation. A delayed ability has no enclosing event binding.
        if self.source_event
            && !self.left
            && pick.at == "/trigger/what"
            && matches!(entry, ResolvedRef::EventObject(_))
            && self.delayed.iter().any(|scope| path.starts_with(scope))
        {
            entry = source();
        }
        self.live(path, &entry)?;
        super::super::meanings::note(|| self.meaning(anaphor, &entry, Some(&pick.at), places));
        Ok((entry, Some(pick.at)))
    }

    /// The mentions `path` can name, in printed order. CR 608.2c: a condition
    /// printed after its own instruction ("Exile target creature if its power
    /// is 3 or less") is tested before that instruction acts, so there the
    /// instruction's operands are still the objects it names.
    fn before_acting<'n>(
        &self,
        path: &str,
        named: &'n [(Named, String)],
    ) -> Vec<(&'n Named, &'n String)> {
        let sentence = sentence_of(path);
        let trailing = within(&format!("{sentence}/condition"), path)
            && (self.paths.sentence(&sentence))
                .is_some_and(|sentence| sentence.condition_position.is_some());
        named
            .iter()
            .flat_map(|(entry, at)| match entry {
                Named::Produced { moved, .. } if trailing && within(&sentence, at) => {
                    self.before_acting(path, moved)
                }
                _ => vec![(entry, at)],
            })
            .collect()
    }

    /// CR 112.1, 603.2, 702.21a: the spell or ability that did the targeting
    /// ("counter that spell or ability unless its controller pays {2}") or,
    /// with nothing else to name (`alone`), the spell the trigger saw cast
    /// ("if at least four mana was spent to cast it").
    fn stack_subject(
        &self,
        anaphor: &Anaphor<'_>,
        alone: bool,
    ) -> Option<(ResolvedRef, &'static str)> {
        use ast::ObjectFilterCls::Spell;
        let targeting = match self.trigger? {
            ast::Trigger::Cast(_) if anaphor.it && alone => {
                let entry = event_object(EventObjectRole::CastSpell);
                return Some((entry, "/trigger/what"));
            }
            ast::Trigger::BecomesTarget(event) => &event.of,
            _ => return None,
        };
        let noun = !anaphor.it
            && anaphor.one
            && anaphor.types.is_empty()
            && match anaphor.cls {
                Some(cls) => cls == Spell && targeting.cls == Some(Spell),
                None => anaphor.described && targeting.all_of.is_some(),
            };
        let countered = || {
            let sentence = sentence_of(anaphor.path);
            within(&format!("{sentence}/condition"), anaphor.path)
                && matches!(
                    self.paths.effect(&format!("{sentence}/steps/0")),
                    Some(ast::Effect::Counter(_))
                )
        };
        (noun || anaphor.it && countered()).then(|| {
            let object = Box::new(resolution::vocabulary::ResolvedRefEventStackObject {});
            (ResolvedRef::EventStackObject(object), "/trigger/of")
        })
    }

    /// The dump's line for `anaphor` ([`super::super::meanings`]).
    fn meaning(
        &self,
        anaphor: &Anaphor<'_>,
        entry: &ResolvedRef,
        at: Option<&str>,
        candidates: Vec<String>,
    ) -> super::super::meanings::Meaning {
        let path = anaphor.path;
        let (scope, _) = instruction_scope(path);
        let nearest = (self.named.iter())
            .filter(|(named, other)| {
                let (mode, _) = instruction_scope(other);
                order(other) < order(path)
                    && (mode.is_empty() || mode == scope)
                    && !path.starts_with(&format!("{other}/"))
                    && self.agrees(anaphor, named, other, self.trigger)
            })
            .max_by_key(|(_, other)| order(other))
            .map(|(_, other)| other.clone());
        let noun = match (anaphor.cls, anaphor.types) {
            (_, types @ [_, ..]) => types.join(" "),
            (Some(cls), []) => format!("{cls:?}"),
            (None, []) => String::new(),
        };
        let word = match (anaphor.it, anaphor.one) {
            (true, _) => "it".to_owned(),
            (false, true) => format!("that {noun}"),
            (false, false) if anaphor.described => format!("those {noun}"),
            (false, false) => "them".to_owned(),
        };
        super::super::meanings::Meaning {
            face: 0,
            block: None,
            path: path.to_owned(),
            word,
            answer: entry.clone(),
            at: at.map(str::to_owned),
            step: at
                .and_then(mode_step)
                .and_then(|step| self.paths.effect(step))
                .map(crate::operands::variant),
            nearest,
            candidates,
        }
    }

    /// Recency within a noun class: of `Acted` candidates printed in
    /// different sentences of one mode, the one in the latest sentence. It
    /// is not applied to a later instruction's elided repeat of its
    /// sentence's subject, which names what that subject named; nor when
    /// the latest candidate's sentence holds only under a state condition
    /// (its object may not exist), a typed noun's candidate is not
    /// described with that type, or a plural names one chosen object.
    fn most_recent<'r>(
        &self,
        anaphor: &Anaphor<'_>,
        ranked: &'r [Referent],
        tier: Tier,
    ) -> Option<&'r Referent> {
        if tier != Tier::Acted {
            return None;
        }
        let index = |c: &Referent| {
            let sentence = sentence_of(&c.at);
            let (mode, local) = mode_split(&sentence);
            let n = local.strip_prefix("/effects/")?.parse::<usize>().ok()?;
            Some((mode.to_owned(), n))
        };
        let placed: Vec<(String, usize)> = ranked.iter().map(index).collect::<Option<_>>()?;
        let mut sentences: Vec<usize> = placed.iter().map(|(_, n)| *n).collect();
        sentences.sort_unstable();
        sentences.dedup();
        if sentences.len() != ranked.len() || placed.iter().any(|(mode, _)| *mode != placed[0].0) {
            return None;
        }
        let latest = sentences.last()?;
        let (pick, _) = ranked.iter().zip(&placed).find(|(_, (_, n))| n == latest)?;

        if self.elided_subject(anaphor.path).is_some() {
            return None;
        }
        let sentence = self.paths.sentence(&sentence_of(&pick.at))?;
        if !matches!(
            sentence.condition.as_deref(),
            None | Some(
                ast::Condition::YouDo(_) | ast::Condition::YouDont(_) | ast::Condition::Pays(_)
            )
        ) {
            return None;
        }
        if !anaphor.types.is_empty() {
            let described = self
                .paths
                .filter(&format!("{}/filter", pick.at))
                .or_else(|| self.paths.filter(&format!("{}/what/filter", pick.at)))
                .and_then(|filter| filter.types.as_deref())?;
            if !anaphor.types.iter().all(|t| described.contains(t)) {
                return None;
            }
        }
        if self.one_object(&pick.at) && !anaphor.one {
            return None;
        }
        Some(pick)
    }

    /// CR 608.2c: the subject an earlier instruction of the sentence
    /// printed, when `path` lies in a later one's elided repeat of it ("each
    /// of its controller's opponents draws a card and gains 2 life").
    fn elided_subject(&self, path: &str) -> Option<String> {
        let first = format!("{}/steps/0", sentence_of(path));
        if mode_step(path)? == first {
            return None;
        }
        let subject = format!("{first}/who");
        let who = self.paths.player(&subject)?;
        std::iter::successors(path.strip_suffix("/of"), |player| {
            player.strip_suffix("/of")
        })
        .any(|player| self.paths.player(player) == Some(who))
        .then_some(subject)
    }

    /// CR 608.2c, 614.15: the self-replacement at whose condition or
    /// "instead" half `path` lies, when `at` lies in its original. The
    /// condition is checked before either half happens and only one half
    /// does, so nothing the original would have selected, found or made is
    /// there to name ("If this spell was kicked, instead search your library
    /// for two basic land cards, put them ..."; "If that token is a
    /// Squirrel, instead create two tokens that are copies of it"). What
    /// another replacement replaces is an event that "it" does name.
    fn replaced_half<'p>(&self, at: &'p str, path: &str) -> Option<&'p str> {
        self.originals(at).find(|base| {
            path.strip_prefix(base)
                .is_some_and(|half| within("/condition", half) || within("/instead", half))
        })
    }

    /// The self-replacements in whose original `at` lies.
    fn originals<'p>(&self, at: &'p str) -> impl Iterator<Item = &'p str> {
        at.match_indices("/original").filter_map(|(end, field)| {
            let (base, rest) = (&at[..end], &at[end + field.len()..]);
            ((rest.is_empty() || rest.starts_with('/'))
                && matches!(
                    self.paths.effect(base),
                    Some(ast::Effect::SelfReplacement(_))
                ))
            .then_some(base)
        })
    }

    /// The self-replacement whose hidden original chose or found an object
    /// the anaphor may restate ("Put a +1/+1 counter on a creature you
    /// control. If ..., put two +1/+1 counters on it instead"; "Look at the
    /// top card of your library. If ..., put that card into your hand
    /// instead"): one it agrees with in noun and number. Outside its own
    /// instruction an "each" set is a group, so "it deals 4 damage ...
    /// instead" does not restate one. A token the original would create is
    /// not there to restate: "instead create two tokens that are copies of
    /// it" names an earlier object.
    fn restated(&self, anaphor: &Anaphor<'_>, trigger: Option<&ast::Trigger>) -> Option<&str> {
        let chosen = self.named.iter().find_map(|(named, at)| {
            let base = self.replaced_half(at, anaphor.path)?;
            let one = match self.paths.object(at) {
                Some(ast::ObjectRef::Each(_)) => Some(false),
                object => object.and_then(printed_number),
            };
            (matches!(named, Named::Selection)
                && one.is_none_or(|one| one == anaphor.one)
                && !recipient_as_source(anaphor, at)
                && self.agrees(anaphor, named, at, trigger))
            .then_some(base)
        });
        chosen.or_else(|| {
            let cards = Named::Produced {
                moved: vec![],
                onto_battlefield: false,
            };
            self.paths.nodes().find_map(|(at, node)| {
                matches!(node, ast::AbilityNode::Effect(effect) if object_evidence::finds(effect))
                    .then(|| self.replaced_half(at, anaphor.path))
                    .flatten()
                    .filter(|_| self.agrees(anaphor, &cards, at, trigger))
            })
        })
    }

    /// Stage 1: whether `at`'s mention is visible from the anaphor.
    fn visible(&self, anaphor: &Anaphor<'_>, named: &Named, at: &str) -> Proof<bool> {
        let path = anaphor.path;
        // An object's own description ("from among them") cannot name
        // the object it describes.
        if path
            .strip_prefix(at)
            .is_some_and(|rest| rest.starts_with('/'))
        {
            return Ok(false);
        }
        // CR 700.2, 706.3a: only the chosen mode or row supplies objects.
        let (option, _) = instruction_scope(path);
        let (at_option, _) = instruction_scope(at);
        if !at_option.is_empty() && at_option != option {
            return Ok(false);
        }
        if matches!(named, Named::Selection | Named::Produced { .. })
            && self.replaced_half(at, path).is_some()
        {
            return Ok(false);
        }
        // CR 608.2c: a leading condition is read before the instructions of
        // its sentence print the source ("If it has three or more counters on
        // it, sacrifice this Aura").
        if matches!(named, Named::Source)
            && within(&format!("{}/condition", sentence_of(path)), path)
            && mode_step(at).is_some_and(|step| sentence_of(step) == sentence_of(path))
            && self
                .paths
                .sentence(&sentence_of(path))
                .is_some_and(|sentence| {
                    sentence.condition_position.is_none()
                        && sentence.condition_kind != Some(ast::SentenceConditionKind::Unless)
                })
        {
            return Ok(false);
        }
        if matches!(named, Named::Selection) {
            // CR 608.2c: an instruction printed after the anaphor ("if that
            // creature was green, its controller discards a card") has not
            // selected anything yet.
            if mode_step(at) != mode_step(path) && order(path) < order(at) {
                return Ok(false);
            }
            // CR 603.4, 608.2c: a condition's objects are what it checks,
            // not objects its instructions act on.
            if at.contains("/condition/") || at.starts_with("/trigger/condition") {
                return Ok(false);
            }
            // CR 701.21a: the player an instruction names chooses what it
            // selects, so does not refer to it.
            if let Some(step) = mode_step(path)
                && mode_step(at) == Some(step)
                && ["who", "chosenBy"]
                    .iter()
                    .any(|f| path.starts_with(&format!("{step}/{f}/")))
            {
                return Ok(false);
            }
        }
        // CR 509.1a, 701.3a: the two sides of "attach ... to it" and of
        // "[a creature] blocks it" cannot name each other. Resolve the
        // host or the attacker from the preceding discourse.
        let one_side = |step: &str| match self.paths.effect(step) {
            Some(ast::Effect::Attach(_)) => path.strip_prefix(step) == Some("/to"),
            Some(ast::Effect::CombatRule(_)) => path.strip_prefix(step) == Some("/rule/attackers"),
            _ => false,
        };
        if anaphor.it && at.strip_suffix("/what").is_some_and(one_side) {
            return Ok(false);
        }
        if matches!(named, Named::Target(_) | Named::Selection) && recipient_as_source(anaphor, at)
        {
            return Ok(false);
        }
        // CR 400.2, 608.2h: an object a move hid is not an object a later
        // instruction can act on, and its last known information is not a
        // card's (CR 109.2).
        let (_, path_local) = mode_split(path);
        if let Named::Target(slot) = named
            && (direct(path_local) || self.tests_card(path))
            && self
                .hidden
                .iter()
                .any(|(hidden, by)| *hidden == target_ref(*slot) && after(by, path))
        {
            return Ok(false);
        }
        // CR 608.2c: under "if you don't put the card [there]", the card is
        // still the one the earlier instruction named, not one it moved.
        if matches!(named, Named::Produced { .. }) && self.undone(at, path) {
            return Ok(false);
        }
        // CR 608.2c: an instruction's objects exist only for the
        // instructions after it, not its own sentence's definitions.
        if matches!(named, Named::Produced { .. }) && !after(at, path) {
            return Ok(false);
        }
        if matches!(named, Named::Produced { .. } | Named::Selection)
            && self.gone_from_play(at.strip_suffix("/what").unwrap_or(at), path)
        {
            return Ok(false);
        }
        // CR 608.2c: objects an instruction inside a step introduces exist
        // only for the instructions after it, not for its own instruction.
        if self.introduced.iter().any(|introduced| introduced == at) {
            let later = instruction(at)
                .zip(instruction(path))
                .is_some_and(|(made, reads)| {
                    !within(made, reads) && !within(reads, made) && after(made, reads)
                });
            if !later {
                return Ok(false);
            }
        }
        // CR 608.2c, 608.2d: after "you choose a card from it", the chosen
        // cards are what a later anaphor names; the cards chosen among
        // stay where they were and are no antecedent.
        if matches!(named, Named::Produced { .. })
            && self
                .chosen
                .iter()
                .any(|(pool, choice)| pool == at && after(choice, path))
        {
            return Ok(false);
        }
        // CR 608.2c: once one object is selected from among an
        // instruction's objects, "it" names the selected object; any other
        // pronoun could mean either.
        if matches!(named, Named::Produced { .. } | Named::Selection)
            && self.refined.iter().any(|r| r == at)
        {
            // CR 701.20a: "reveal cards until you reveal a creature card.
            // Put that card ...": one card named after a reveal "until" is
            // the card found, and "those cards" after "until you reveal a
            // card" are all the cards revealed. "All other cards" excludes
            // the found one, not them.
            let until = until_count(self.paths.effect(at));
            if anaphor.it || (anaphor.one && until.is_some()) {
                return Ok(false);
            }
            if until == Some(true) && !path.ends_with("/other") {
                return Ok(true);
            }
            // CR 608.2c: "that card" after one card of several was picked
            // is the pick; it cannot be the several.
            if anaphor.one
                && anaphor.described
                && self.produced_number(at) == Some(false)
                && matches!(self.picks(at).as_slice(), [pick]
                    if self.one_object(pick) && after(pick, path))
            {
                return Ok(false);
            }
            // CR 608.2c, 701.20a: "reveal up to two creature cards from
            // among them and put them into your hand": those just revealed.
            if !pool(anaphor)
                && let Some(before) = path.strip_suffix("/what").and_then(previous_step)
                && matches!(self.paths.effect(&before), Some(ast::Effect::Reveal(_)))
                && (self.picks(at).iter()).any(|pick| pick.strip_suffix("/what") == Some(&before))
            {
                return Ok(false);
            }
            // CR 608.2c-d: a later pick is drawn from the same cards.
            if picks_again(anaphor) && self.library_pool(at) {
                return Ok(true);
            }
            return Err(no("ref:ambiguous"));
        }
        if picks_again(anaphor)
            && matches!(named, Named::Produced { .. } | Named::Selection)
            && self
                .refined
                .iter()
                .filter(|pool| self.library_pool(pool))
                .any(|pool| self.picks(pool).iter().any(|pick| within(at, pick)))
        {
            return Ok(false);
        }
        Ok(true)
    }

    /// Whether the instruction at `step` shows cards of a library where
    /// they are (CR 701.20a, e).
    fn library_pool(&self, step: &str) -> bool {
        self.paths
            .effect(step)
            .is_some_and(|effect| library_cards(effect).is_some())
    }

    /// CR 608.2c-d: the objects picked so far from the instruction at
    /// `pool`, read from the references that name it as their pool.
    pub(super) fn picks(&self, pool: &str) -> Vec<&str> {
        self.out
            .iter()
            .filter_map(|entry| match entry {
                RefEntry::Ref(row)
                    if matches!(row.r#ref.as_ref(), ResolvedRef::StepResult(result)
                        if result.step == pool && result.role == StepResultRole::Objects) =>
                {
                    let path = entry_path(entry);
                    path.strip_suffix("/filter/fromAmong")
                        .or_else(|| path.strip_suffix("/source/pool"))
                        .or_else(|| path.strip_suffix("/pool"))
                        .or_else(|| {
                            matches!(self.paths.object(path), Some(ast::ObjectRef::All(_)))
                                .then_some(path)
                        })
                }
                _ => None,
            })
            .collect()
    }

    /// Whether the object at `at` is printed as one object.
    fn one_object(&self, at: &str) -> bool {
        self.paths.object(at).and_then(printed_number) == Some(true)
    }

    /// "If it's a permanent card": a condition testing its object as a card.
    fn tests_card(&self, path: &str) -> bool {
        path.strip_suffix("/what")
            .and_then(|condition| self.paths.condition(condition))
            .is_some_and(|condition| {
                matches!(condition, ast::Condition::IsFilter(test)
                    if test.time.is_none() && test.filter.cls == Some(ast::ObjectFilterCls::Card))
            })
    }

    /// Stage 2: whether the mention agrees with the anaphor's noun.
    fn agrees(
        &self,
        anaphor: &Anaphor<'_>,
        named: &Named,
        at: &str,
        trigger: Option<&ast::Trigger>,
    ) -> bool {
        // A cast's bare spell filter is available to a noun restating
        // its class. It has no standalone object pronoun in the trigger.
        if matches!(
            named,
            Named::TriggerRole {
                role: EventObjectRole::CastSpell,
                ..
            }
        ) && self.paths.object(at).is_none()
        {
            return anaphor.cls.is_some() && anaphor.cls == self.paths.filter_class(at);
        }
        // CR 201.5: nor is an event's object that the trigger prints as
        // "this <type>" or by the source's name.
        if matches!(
            named,
            Named::TriggerRole { .. } | Named::UnprovedTriggerObject
        ) && !anaphor.it
            && anaphor.described
            && self.prints_source(at)
        {
            return false;
        }
        let card = anaphor.cls == Some(ast::ObjectFilterCls::Card);
        let types = anaphor.types;
        // CR 109.2, 400.7: "that card" names a card, not a targeted
        // permanent, which is a new object once it leaves the battlefield;
        // nor the permanent a battlefield event's object is.
        if card {
            if matches!(named, Named::Target(slot) if self.permanent_targets.contains(slot)) {
                return false;
            }
            // CR 109.2, 301.5, 303.4: nor is what an Aura or Equipment is
            // attached to, or a permanent an instruction left in place.
            if !within("/trigger", at)
                && matches!(self.paths.object(at), Some(ast::ObjectRef::Variant29(_)))
                || matches!(named, Named::Selection) && self.permanent_in_place(at)
            {
                return false;
            }
            // CR 111.1: a token is not a card.
            if matches!(named, Named::Produced { .. })
                && matches!(self.paths.effect(at), Some(ast::Effect::CreateToken(_)))
            {
                return false;
            }
            if matches!(named, Named::TriggerRole { .. })
                && matches!(
                    trigger,
                    Some(
                        ast::Trigger::Enters(_)
                            | ast::Trigger::Attacks(_)
                            | ast::Trigger::PlayerAttacks(_)
                            | ast::Trigger::Blocks(_)
                            | ast::Trigger::BecomesBlocked(_)
                    )
                )
            {
                return false;
            }
        }
        // CR 112.1: "that spell" is an object on the stack: not a card an
        // instruction moved or looked at, a permanent, or an object whose
        // description names another class.
        if anaphor.cls == Some(ast::ObjectFilterCls::Spell) {
            let stack = match named {
                Named::Source => self.kind == "spell",
                Named::TriggerRole { role, .. } => *role == EventObjectRole::CastSpell,
                Named::Target(slot) if self.permanent_targets.contains(slot) => false,
                Named::Target(_) | Named::Selection | Named::UnprovedTriggerObject => self
                    .paths
                    .filter(&format!("{at}/filter"))
                    .is_none_or(|filter| match filter.cls {
                        Some(cls) => cls == ast::ObjectFilterCls::Spell,
                        // CR 109.2: "a creature you control" is a permanent.
                        None => matches!(named, Named::Target(_)),
                    }),
                Named::Produced { .. } | Named::Attached | Named::Player => false,
            };
            if !stack {
                return false;
            }
        }
        // CR 112.1, 304.1: an instant or sorcery spell is one object of its
        // own types, not "them" or "that creature".
        if matches!(named, Named::Source)
            && (self.kind == "spell" || !self.permanent)
            && (!anaphor.one
                || (!types.is_empty()
                    && !types
                        .iter()
                        .any(|t| matches!(t.as_str(), "instant" | "sorcery"))))
        {
            return false;
        }
        // CR 608.2c: "that creature" does not name cards an instruction
        // described as lacking its types ("all noncreature cards revealed
        // this way"), nor cards it milled, drew or looked at, whose types
        // the text does not fix.
        if !types.is_empty() && matches!(named, Named::Produced { .. }) {
            match self.paths.filter(&format!("{at}/what/filter")) {
                Some(described) => {
                    let lacks = described
                        .non_types
                        .as_deref()
                        .is_some_and(|non| types.iter().any(|t| non.contains(t)));
                    let other = described
                        .types
                        .as_deref()
                        .is_some_and(|d| !types.iter().all(|t| d.contains(t)));
                    if lacks || other {
                        return false;
                    }
                }
                None if matches!(
                    self.paths.effect(at),
                    Some(
                        ast::Effect::Mill(_)
                            | ast::Effect::Draw(_)
                            | ast::Effect::LookAt(_)
                            | ast::Effect::Reveal(_)
                            | ast::Effect::ScanLibrary(_)
                    )
                ) =>
                {
                    return false;
                }
                None => {}
            }
        }
        // CR 608.2c: "it" is not the cards an instruction drew or milled,
        // nor "those cards" the one object it moved.
        if matches!(named, Named::Produced { .. })
            && self
                .produced_number(at)
                .is_some_and(|one| one != anaphor.one)
        {
            return false;
        }
        // CR 603.2: an object the trigger condition names besides its
        // subject ("attacks you or a planeswalker you control") is not
        // "that creature" when its description lacks the noun's types.
        if matches!(named, Named::UnprovedTriggerObject)
            && !types.is_empty()
            && self
                .paths
                .filter(&format!("{at}/filter"))
                .and_then(|filter| filter.types.as_deref())
                .is_some_and(|described| !types.iter().all(|t| described.contains(t)))
        {
            return false;
        }
        // CR 201.5: an object's text calls it "this <type>" or by name, so
        // "that <noun>" names another object, even beside a mention of the
        // source ("That creature deals damage equal to its power to this
        // creature").
        if matches!(named, Named::Source) && !anaphor.it && anaphor.described {
            return false;
        }
        true
    }

    /// The printed number of what the instruction at `step` produced: one
    /// object or several, when the text fixes it.
    fn produced_number(&self, step: &str) -> Option<bool> {
        let count = |amount: &ast::Amount| match amount {
            ast::Amount::Fixed(fixed) => fixed.value == 1,
            _ => false,
        };
        match self.paths.effect(step)? {
            ast::Effect::Draw(draw) if draw.for_each.is_none() => Some(count(&draw.amount)),
            ast::Effect::Mill(mill) if mill.for_each.is_none() => Some(count(&mill.amount)),
            // CR 608.2c: every pass of a loop made its own.
            ast::Effect::ForEach(_) => Some(false),
            ast::Effect::ManifestDread(dread) => Some(dread.times.is_none()),
            ast::Effect::Variant27(manifest) => match manifest.what.as_ref() {
                ast::ObjectRef::LibraryCards(cards) => Some(count(&cards.count)),
                object => printed_number(object),
            },
            ast::Effect::Exile(_) | ast::Effect::MoveZone(_) => {
                match self.paths.object(&format!("{step}/what"))? {
                    ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_) => Some(true),
                    object => printed_number(object),
                }
            }
            // One card of each of several libraries is several cards.
            effect => match library_cards(effect)? {
                (ast::Amount::Fixed(fixed), _) if fixed.value > 1 => Some(false),
                (ast::Amount::Fixed(_), true) => Some(true),
                _ => None,
            },
        }
    }

    /// Whether the mention at `path` names each member of the static
    /// effect's described set at `at`: the block is a static, `at` is the
    /// subject of a `modify` effect, and the mention is in one of its
    /// changes, outside a condition and outside a quoted ability (which
    /// keeps its own account). The set's own filter and the static's
    /// condition are not changes, so they keep `ref:evaluated`.
    pub(super) fn member_of(&self, at: &str, path: &str) -> bool {
        // CR 601.2f: the multiplier of a cost rule can name the spell
        // whose casting cost is being determined.
        if at == "/effect/scope/spells" && path.starts_with("/effect/multiplier/") {
            return self.kind == "static"
                && self.tree.nodes("/effect").any(|node| {
                    matches!(
                        node,
                        ast::AbilityNode::StaticEffect(ast::StaticEffect::CostModification(_))
                    )
                })
                && matches!(
                    self.paths.object(at),
                    Some(ast::ObjectRef::Each(each))
                        if each.filter.cls == Some(ast::ObjectFilterCls::Spell)
                );
        }
        // CR 608.2f, 707.2: "its controller" and the permanent a token
        // copies ("a copy of that creature") name the member of this loop.
        if let Some(step) = at.strip_suffix("/each") {
            return matches!(self.paths.effect(step), Some(ast::Effect::ForEach(_)))
                && matches!(self.paths.object(at), Some(ast::ObjectRef::Each(_)))
                && matches!(
                    path.strip_prefix(step),
                    Some("/effects/0/steps/0/who/of" | "/effects/0/steps/0/token/copyOf")
                );
        }
        // CR 120.3, 608.2h: an instruction whose damage source is "each"
        // object is dealt by every member, each with its own amount and
        // recipients, so its other operands read the member dealing it.
        if let Some(step) = at.strip_suffix("/source") {
            return matches!(self.paths.object(at), Some(ast::ObjectRef::Each(_)))
                && matches!(self.paths.effect(step), Some(ast::Effect::Damage(_)))
                && path
                    .strip_prefix(step)
                    .is_some_and(|rest| rest.starts_with('/') && !within("/source", rest))
                && !(step.len() + 1..path.len())
                    .filter(|&end| path.as_bytes()[end] == b'/')
                    .any(|end| self.paths.ability(&path[..end]).is_some());
        }
        let Some(effect) = at.strip_suffix("/what") else {
            return false;
        };
        let Some(rest) = path.strip_prefix(effect) else {
            return false;
        };
        self.kind == "static"
            && self.tree.nodes(effect).any(|node| {
                matches!(
                    node,
                    ast::AbilityNode::StaticEffect(ast::StaticEffect::Modify(_))
                )
            })
            && rest.starts_with("/modifiers/")
            && !rest.split('/').any(|segment| segment == "condition")
            && !(effect.len() + 1..path.len())
                .filter(|&end| path.as_bytes()[end] == b'/')
                .any(|end| self.paths.ability(&path[..end]).is_some())
    }

    /// CR 510.1a, 608.2c: the definite plural restates the creature group
    /// a direct action names. Combat proves the source's creature type,
    /// also when the trigger only describes the source by subtype.
    fn proves_event_member_noun(&self, anaphor: &Anaphor<'_>, at: &str) -> bool {
        let Some(ast::ObjectRef::That(that)) = self.paths.object(anaphor.path) else {
            return false;
        };
        let Some((step, "on")) = anaphor.path.rsplit_once('/') else {
            return false;
        };
        // Only the direct counter action consumes this set. Amounts and
        // other actions need their own checked group read.
        if that.plural.is_none()
            || anaphor.types != ["creature"]
            || crate::operands::present_fields(&that.filter) != ["types"]
            || !matches!(self.paths.effect(step), Some(ast::Effect::PutCounters(_)))
        {
            return false;
        }
        at.strip_suffix("/what")
            .and_then(|path| self.paths.trigger(path))
            .is_some_and(|trigger| {
                matches!(trigger, ast::Trigger::DealsDamage(event)
                if event.combat == Some(true))
            })
            || self
                .paths
                .filter(&format!("{at}/filter"))
                .and_then(|filter| crate::operands::lower_event_filter(filter).ok())
                .is_some_and(|pred| pred.only_creatures())
    }

    /// Stage 3: the mention's referent and tier. `None` is a mention that
    /// names no object (a player).
    fn referent(
        &self,
        anaphor: &Anaphor<'_>,
        named: &Named,
        at: &str,
        grouped: bool,
    ) -> Proof<Option<Referent>> {
        let path = anaphor.path;
        let (at_scope, at_local) = instruction_scope(at);
        let (path_scope, path_local) = instruction_scope(path);
        // "Where X is ..." defines an amount of its own sentence's
        // instructions, which have not acted yet.
        let binding = path_local.split('/').nth(3) == Some("bindings");
        // An instruction has not acted for the instructions it performs
        // ("for each Spirit sacrificed this way, that creature ...").
        let (at_step, path_step) = (instruction(at_local), instruction(path_local));
        let contains = at_step.zip(path_step).is_some_and(|(at, path)| {
            path.strip_prefix(at)
                .is_some_and(|rest| rest.starts_with('/') && !rest.starts_with("/instead/"))
        });
        let same_step = at_scope == path_scope
            && (at_step == path_step
                || contains
                || (binding && sentence_of(at) == sentence_of(path)));
        let cost = at.starts_with("/costs/");
        // CR 608.2c: "The owner of target permanent shuffles it": the
        // target the instruction's player is read from is the one object
        // its own operand can name.
        let possessor = matches!(named, Named::Target(_))
            && mode_step(path).is_some_and(|step| {
                at.strip_prefix(step) == Some("/who/of") && path[step.len()..].starts_with("/what/")
            });
        let acted = possessor || (acts_on(at_local) && !same_step);
        let referent = |named: Result<ResolvedRef, &'static str>, tier| Referent {
            named,
            tier,
            at: at.to_owned(),
            produced_from: None,
            near: sentence_of(at) == sentence_of(path),
        };
        Ok(Some(match named {
            // CR 601.2h, 602.2b: an object a cost names.
            Named::Target(slot) if cost => referent(Ok(target_ref(*slot)), Tier::Cost),
            Named::Selection if cost => {
                referent(Ok(step_result(at, StepResultRole::Selection)), Tier::Cost)
            }
            // CR 115.1, 608.2b: a target is fixed as the block is put on the
            // stack, so any of its instructions can name it; one acted on
            // is more prominent than one only named.
            Named::Target(slot) => referent(
                Ok(target_ref(*slot)),
                if acted { Tier::Acted } else { Tier::Named },
            ),
            // A selection an instruction evaluates in a description, or
            // its own instruction is still choosing, has members only that
            // instruction can bind.
            // CR 611.3a, 613.1: in a static, a mention in a change of the
            // effect whose described set it names reads each member as the
            // change applies to it ("each other non-Aura enchantment ...
            // its mana value").
            Named::Selection if self.member_of(at, path) => {
                referent(Ok(super::bound_var(at)), Tier::Acted)
            }
            Named::Selection if !acted => return Err(no("ref:evaluated")),
            Named::Selection => {
                referent(Ok(step_result(at, StepResultRole::Selection)), Tier::Acted)
            }
            Named::TriggerRole { role, alias } => {
                let tier = if *alias {
                    Tier::Fallback
                } else {
                    Tier::Subject
                };
                // CR 603.2c: a grouped mention names multiple objects.
                if grouped {
                    let entry = if self.proves_event_member_noun(anaphor, at) {
                        Ok(event_members(*role, at))
                    } else {
                        Err("ref:unrepresented")
                    };
                    referent(entry, tier)
                } else {
                    referent(Ok(event_object(*role)), tier)
                }
            }
            Named::UnprovedTriggerObject => referent(Err("ref:unrepresented"), Tier::Subject),
            Named::Source if self.permanent && self.kind != "spell" => {
                // An earlier sentence's instruction that acts on the source
                // makes it a pronoun's antecedent as much as the event's
                // object. A damage source is not what its instruction acts
                // on.
                let sentence = |p: &str| sentence_of(p);
                // An earlier step of the anaphor's own sentence ("Untap
                // Grimgrin and put a +1/+1 counter on it") is as near.
                let earlier_step = mode_step(at).is_some_and(|step| {
                    mode_step(path) != Some(step)
                        && sentence(at) == sentence(path)
                        && order(at) < order(path)
                        && !path.starts_with(&format!("{step}/"))
                });
                let earlier = direct(at)
                    && !at.ends_with("/source")
                    && (earlier_step
                        || (sentence(at) != sentence(path)
                            && !path.starts_with(&format!("{}/", sentence(at)))));
                // CR 113.7a, 608.2h: a source that left is still read, and
                // still deals damage, by its last known information.
                let named = if self.left && super::acts_on(path) {
                    Err("ref:moved")
                } else {
                    Ok(source())
                };
                // CR 201.5: an ability names its own source "this" or by
                // name; a demonstrative ("that creature") means it only when
                // nothing else is named.
                let tier = if earlier && anaphor.it {
                    Tier::Acted
                } else {
                    Tier::Fallback
                };
                referent(named, tier)
            }
            // CR 201.5: a spell's own name or "this spell".
            Named::Source => referent(Ok(source()), Tier::Fallback),
            Named::Attached => referent(
                Ok(ResolvedRef::AttachedTo(Box::new(ResolvedRefAttachedTo {}))),
                if acted { Tier::Acted } else { Tier::Named },
            ),
            // CR 109.2, 608.2h: "that card" is not the permanent a card
            // became on the battlefield, but the card it was.
            Named::Produced {
                moved,
                onto_battlefield: true,
            } if anaphor.cls == Some(ast::ObjectFilterCls::Card) => match moved.as_slice() {
                [(Named::Target(slot), _)] if !self.permanent_targets.contains(slot) => {
                    referent(Ok(target_ref(*slot)), Tier::Acted)
                }
                _ => return Ok(None),
            },
            // A later instruction acts on the new objects; another
            // reference reads what the instruction named (CR 608.2h).
            Named::Produced {
                moved,
                onto_battlefield: false,
            } if !operand(path_local) && !moved.is_empty() => match moved.as_slice() {
                [(Named::Target(slot), _)] => referent(Ok(target_ref(*slot)), Tier::Acted),
                _ if self.exiled_read(at, path) => {
                    referent(Ok(step_result(at, StepResultRole::Objects)), Tier::Acted)
                }
                _ => referent(Ok(step_result(at, StepResultRole::Objects)), Tier::Acted),
            },
            Named::Produced {
                onto_battlefield, ..
            } => Referent {
                produced_from: self.acted_on(at).map(|from| (from, !onto_battlefield)),
                ..referent(Ok(step_result(at, StepResultRole::Objects)), Tier::Acted)
            },
            Named::Player => return Ok(None),
        }))
    }

    /// CR 608.2c, 608.2h: whether `path` reads the one card the instruction
    /// at `step` exiled, with no other move between them but that of the
    /// cards a pick left: a present-tense
    /// "if it's a [filter]" condition, or the "remains exiled" bound of a play
    /// permission whose subject names that step. Such a read names
    /// the step's result, read as it is in exile while it stays there and by
    /// its last known information after it leaves. A condition must be its
    /// own instruction's resolving condition: a play permission's or an
    /// alternative cost's condition is read as the spell is cast (CR
    /// 601.3e), not as this instruction resolves. Whether the exile is face
    /// up is the lowering's check, on the step's kernel producer.
    fn exiled_read(&self, step: &str, path: &str) -> bool {
        let exiles = match self.paths.effect(step) {
            Some(ast::Effect::Exile(_) | ast::Effect::ExileUntil(_)) => true,
            Some(ast::Effect::MoveZone(effect)) => effect.to.zone == ast::Zone::Exile,
            _ => false,
        };
        let moved_since = self.moves.iter().any(|moved| {
            moved != step
                && after(step, moved)
                && after(moved, path)
                && in_scope(moved, path)
                && !self.moves_the_rest(moved)
        });
        // One printed object: "the top card of your library" or a single
        // chosen or named object. The lowering also checks that one player's
        // library is meant.
        let one = |amount: &ast::Amount| matches!(amount, ast::Amount::Fixed(n) if n.value == 1);
        let single = match (
            self.paths.effect(step),
            self.paths.object(&format!("{step}/what")),
        ) {
            // CR 610.3: an exile until the source leaves lists its subjects.
            (Some(ast::Effect::ExileUntil(exile)), _) => matches!(
                exile.what.as_slice(),
                [ast::ObjectRef::Target(target)] if one(&target.count)
            ),
            (_, Some(ast::ObjectRef::LibraryCards(cards))) => one(&cards.count),
            _ => self.produced_number(step) == Some(true) || self.exiles_one_looked_at(step),
        };
        // CR 400.7: "for as long as they remain exiled" bounds each card's
        // permission on its own, so it names however many the step exiled.
        exiles
            && !moved_since
            && (single && self.resolving_filter_test(path)
                || (single || self.several(path)) && self.remains_bound(step, path))
    }

    /// Whether the object printed at `path` is a plural pronoun.
    fn several(&self, path: &str) -> bool {
        match self.paths.object(path) {
            Some(ast::ObjectRef::Them(_)) => true,
            Some(ast::ObjectRef::That(mention)) => mention.plural.is_some(),
            _ => false,
        }
    }

    /// Whether the instruction at `step` exiles "it", the one card an
    /// earlier look or reveal of one library showed.
    fn exiles_one_looked_at(&self, step: &str) -> bool {
        let Some(ResolvedRef::StepResult(shown)) = self.acted_on(step) else {
            return false;
        };
        shown.role == StepResultRole::Objects
            && !self.several(&format!("{step}/what"))
            && self
                .paths
                .effect(&shown.step)
                .and_then(library_cards)
                .is_some_and(|(count, _)| matches!(count, ast::Amount::Fixed(n) if n.value == 1))
    }

    /// CR 608.2c: whether the instruction at `moved` moves "the rest", which
    /// leaves out every card picked before it.
    fn moves_the_rest(&self, moved: &str) -> bool {
        matches!(self.acted_on(moved), Some(ResolvedRef::StepResult(result))
            if result.role == StepResultRole::Remainder)
    }

    /// "If it's a [filter]", the resolving condition of an instruction.
    fn resolving_filter_test(&self, path: &str) -> bool {
        let Some(owner) = path.strip_suffix("/condition/what") else {
            return false;
        };
        owner.rsplit_once("/effects/").is_some_and(|(_, index)| {
            !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit())
        }) && matches!(
            self.paths.condition(&format!("{owner}/condition")),
            Some(ast::Condition::IsFilter(is)) if is.time.is_none()
        )
    }

    /// CR 611.2b, 400.7: "for as long as it remains exiled" bounding a play
    /// permission whose subject already names the step at `step`.
    fn remains_bound(&self, step: &str, path: &str) -> bool {
        let Some(owner) = path.strip_suffix("/duration/condition/what") else {
            return false;
        };
        let subject = format!("{owner}/permission/what");
        let exiled = step_result(step, StepResultRole::Objects);
        matches!(
            self.paths.condition(&format!("{owner}/duration/condition")),
            Some(ast::Condition::Remains(_))
        ) && self.out.iter().any(|entry| {
            matches!(entry, RefEntry::Ref(row)
                if row.path == subject && *row.r#ref == exiled)
        })
    }

    /// The referent the instruction at `step` acted on, as resolved.
    fn acted_on(&self, step: &str) -> Option<ResolvedRef> {
        let what = format!("{step}/what");
        self.out.iter().rev().find_map(|entry| match entry {
            RefEntry::Ref(row) if entry_path(entry) == what => Some(row.r#ref.as_ref().clone()),
            _ => None,
        })
    }

    /// CR 608.2c: the one object an instruction's "it" has its own sentence
    /// mention before it, in printed order: a leading condition's source
    /// ("If this spell was kicked, it ..."; the AST marks a trailing one),
    /// then each object the sentence's earlier instructions refer to.
    /// `true` when the mention is the leading condition's. Players are not
    /// objects; a condition's other reference, an object an earlier
    /// instruction introduces, or two objects leave salience to the tiers.
    fn sentence_mention(&self, anaphor: &Anaphor<'_>) -> Option<(ResolvedRef, bool)> {
        let path = anaphor.path;
        let sentence = sentence_of(path);
        let instructions = format!("{sentence}/steps/");
        if !anaphor.it || !path.starts_with(&instructions) {
            return None;
        }
        let mut mentions: Vec<(ResolvedRef, bool)> = vec![];
        let leading = self
            .paths
            .sentence(&sentence)
            .is_some_and(|s| s.condition.is_some() && s.condition_position.is_none());
        if leading {
            let condition = format!("{sentence}/condition");
            for object in &self.tree.objects {
                let within = object
                    .path
                    .strip_prefix(&condition)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
                if !within {
                    continue;
                }
                match object_evidence::reference(self.paths, &object.path) {
                    // CR 201.5: "this spell"; a trigger about its source
                    // names it as the event's object instead.
                    Some(object_evidence::Reference::Source) if !self.source_event => {
                        mentions.push((source(), true));
                    }
                    Some(_) => return None,
                    None => {}
                }
            }
        }
        // An earlier instruction of the sentence; the anaphor's own
        // instruction's subject is not its antecedent ("this enchantment
        // deals 2 damage to it").
        let index = |p: &str| {
            p.strip_prefix(&instructions)
                .and_then(|rest| rest.split('/').next())
                .and_then(|i| i.parse::<usize>().ok())
        };
        let own = index(path)?;
        let earlier = |p: &str| index(p).is_some_and(|i| i < own);
        // An object an earlier instruction introduces ("search for a
        // card", "create a token") is a mention no reference records.
        let referenced = |at: &str| {
            self.out
                .iter()
                .any(|entry| matches!(entry, RefEntry::Ref(_)) && entry_path(entry) == at)
        };
        if self
            .named
            .iter()
            .any(|(_, at)| earlier(at) && !referenced(at))
        {
            return None;
        }
        for entry in &self.out {
            let RefEntry::Ref(row) = entry else { continue };
            let at = entry_path(entry);
            if !earlier(at) {
                continue;
            }
            let object = match row.r#ref.as_ref() {
                ResolvedRef::Controller(_)
                | ResolvedRef::EventPlayer(_)
                | ResolvedRef::AnnouncedX(_) => false,
                ResolvedRef::Target(target) => self
                    .named
                    .iter()
                    .any(|(named, _)| *named == Named::Target(target.slot)),
                _ => true,
            };
            if object && !mentions.iter().any(|(m, _)| m == row.r#ref.as_ref()) {
                mentions.push((row.r#ref.as_ref().clone(), false));
            }
        }
        match mentions.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        }
    }

    /// Stage 5: the one most salient candidate.
    fn salient(
        &self,
        anaphor: &Anaphor<'_>,
        mut candidates: Vec<Referent>,
        agreement: &Agreement,
    ) -> Proof<Referent> {
        let path = anaphor.path;
        // CR 608.2c: "If this spell was kicked, it deals damage ...", "put a
        // +1/+1 counter on that creature and it gains haste": "it" names the
        // one object its own sentence mentioned before it, or what an
        // instruction made of that object (stage 4), over objects only an
        // earlier sentence names.
        if agreement.found.is_empty()
            && let Some((mention, condition)) = self.sentence_mention(anaphor)
        {
            let same = |c: &Referent| {
                c.named.as_ref() == Ok(&mention)
                    || c.produced_from
                        .as_ref()
                        .is_some_and(|(from, _)| from == &mention)
            };
            if candidates.iter().any(same) {
                candidates.retain(same);
            } else if condition {
                // The leading condition's mention is accounted after the
                // instructions it governs.
                candidates = vec![Referent {
                    named: Ok(mention),
                    tier: Tier::Fallback,
                    at: format!("{}/condition", sentence_of(path)),
                    produced_from: None,
                    near: true,
                }];
            }
        }
        if candidates.iter().any(|c| c.tier != Tier::Fallback) {
            candidates.retain(|c| c.tier != Tier::Fallback);
        }
        self.set_aside(anaphor, &mut candidates);
        // CR 701.23a: "search their library for a card, put that card (it)
        // onto the battlefield": the pronoun names the card the sentence's
        // search found, over objects an earlier sentence named; an object a
        // later instruction of the sentence made (CR 400.7) may be meant.
        // CR 701.20a: "reveal cards ... until you reveal a creature card. Put
        // that card onto the battlefield" names the card the reveal found.
        if let [card] = agreement.found.as_slice()
            && candidates.len() > 1
            && !agreement.near
        {
            candidates.retain(|c| c.named.as_ref() == Ok(card));
        }
        // Stage 4, CR 400.7, 608.2h: an instruction's objects and the
        // earlier mention it acted on are one entity, which the anaphor
        // names as the latest object. A permanent's noun after a move off
        // the battlefield ("exile it. If you do, create a token that's a
        // copy of that creature") reads the permanent it was.
        let permanent_noun = !anaphor.types.is_empty() && anaphor.cls.is_none();
        if candidates.len() > 1 {
            let chained: Vec<(usize, usize, bool)> = candidates
                .iter()
                .enumerate()
                .filter_map(|(later, c)| {
                    let (from, card) = c.produced_from.as_ref()?;
                    // "Exile target creature, then return that card": each
                    // instruction's object replaced the one before.
                    let earlier = std::iter::successors(Some(from.clone()), |from| match from {
                        ResolvedRef::StepResult(result) => {
                            self.acted_on(&result.step).filter(|next| {
                                !matches!(next, ResolvedRef::StepResult(before)
                                    if order(&before.step) >= order(&result.step))
                            })
                        }
                        _ => None,
                    })
                    .find_map(|from| {
                        candidates
                            .iter()
                            .position(|e| e.named.as_ref() == Ok(&from))
                    })
                    .filter(|earlier| *earlier != later)?;
                    Some((later, earlier, *card))
                })
                .collect();
            let (_, path_local) = mode_split(path);
            let drop: Vec<usize> = chained
                .iter()
                .map(|&(later, earlier, card)| {
                    if card && permanent_noun && !operand(path_local) {
                        later
                    } else {
                        earlier
                    }
                })
                .collect();
            let mut index = 0;
            candidates.retain(|_| {
                index += 1;
                !drop.contains(&(index - 1))
            });
        }
        let Some(best) = candidates.iter().map(|c| c.tier).min() else {
            return Err(no("ref:unbound"));
        };
        let ranked: Vec<Referent> = candidates
            .iter()
            .filter(|c| c.tier == best)
            .cloned()
            .collect();
        // CR 608.2c fixes no order within a tier. An instruction's operand
        // names what its own sentence acted on ("search ... for four land
        // cards, put them onto the battlefield", "look at the top four cards
        // ..., then put them back") over an earlier sentence's object; any
        // other tie is ambiguous, except that among objects earlier
        // instructions acted on, each in its own sentence, the anaphor names
        // the most recent one (recency within a noun class).
        let (_, path_local) = mode_split(path);
        let pick = match ranked.as_slice() {
            [one] => one.clone(),
            _ => {
                let near: Vec<&Referent> = ranked.iter().filter(|c| c.near).collect();
                match near.as_slice() {
                    [one] if operand(path_local) && best != Tier::Fallback => (*one).clone(),
                    _ => match self.most_recent(anaphor, &ranked, best) {
                        Some(latest) => latest.clone(),
                        None => return Err(no("ref:ambiguous")),
                    },
                }
            }
        };
        // "This creature deals damage equal to its power": an amount may
        // read the object its own instruction names; "it deals damage equal
        // to its power" reads the damage source both pronouns name.
        // "Each creature deals damage to itself equal to its power" reads
        // the member dealing it (CR 608.2h).
        let step = mode_step(path);
        let source = step.map(|step| format!("{step}/source"));
        let member = source.as_deref().map(super::bound_var);
        let subject = source.as_deref().and_then(|source| {
            self.out
                .iter()
                .find(|entry| entry_path(entry) == source)
                .and_then(|entry| match entry {
                    RefEntry::Ref(row) => Some(row.r#ref.as_ref()),
                    _ => member.as_ref(),
                })
        });
        if path.contains("/amount")
            && subject != pick.named.as_ref().ok()
            && self.named.iter().any(|(named, at)| {
                // CR 109.1: a player is no object, nor is what the pick names
                // another one.
                !matches!(named, Named::Player)
                    && !matches!(named, Named::Target(slot)
                        if pick.named.as_ref() == Ok(&target_ref(*slot)))
                    // CR 201.5: the source names itself "this creature", so
                    // "that creature" never competes with it ("this
                    // creature deals damage equal to that creature's power").
                    && (anaphor.it || !matches!(named, Named::Source))
                    && step.is_some()
                    && mode_step(at) == step
            })
        {
            return Err(no("ref:ambiguous"));
        }
        Ok(pick)
    }

    /// Candidates that are the same object as another, or that the anaphor's
    /// place in its instruction rules out.
    fn set_aside(&self, anaphor: &Anaphor<'_>, candidates: &mut Vec<Referent>) {
        let path = anaphor.path;
        // CR 608.2c: in the instructions of "for each creature token you
        // control", "it" is the token they are being done for, whatever an
        // earlier sentence made.
        let each = candidates
            .iter()
            .filter(|c| matches!(c.named, Ok(ResolvedRef::BoundVar(_))))
            .filter_map(|c| c.at.strip_suffix("/each"))
            .max_by_key(|step| step.len())
            .map(str::to_owned);
        if let Some(step) = each {
            candidates.retain(|c| within(&step, &c.at));
        }
        // CR 111.1, 608.2c: "those tokens", and "them" after a loop, are what
        // it made, not the group it was performed for.
        if anaphor.types.is_empty() {
            let made: Vec<_> = (candidates.iter())
                .filter(|c| matches!(self.paths.effect(&c.at), Some(ast::Effect::ForEach(_))))
                .map(|c| format!("{}/each", c.at))
                .collect();
            candidates.retain(|c| !made.contains(&c.at));
        }
        // CR 701.3a: what is attached is not what it is attached to.
        if let Some(step) = path.strip_suffix("/to")
            && matches!(self.paths.effect(step), Some(ast::Effect::Attach(_)))
            && let Some(attached) = self.acted_on(step)
            && candidates.len() > 1
        {
            candidates.retain(|c| c.named.as_ref() != Ok(&attached));
        }
        // CR 201.5: an event about the source and the source are one object.
        if candidates.len() > 1 && candidates.iter().all(|c| self.prints_source(&c.at)) {
            let event = candidates
                .iter()
                .position(|c| self.left && matches!(c.named, Ok(ResolvedRef::EventObject(_))));
            let kept = candidates.swap_remove(event.unwrap_or(candidates.len() - 1));
            *candidates = vec![kept];
        }
        // "Creatures you control get +1/+1 and gain lifelink": the later
        // instructions of a sentence repeat its one printed subject.
        if let [first, rest @ ..] = candidates.as_slice()
            && !rest.is_empty()
            && let Some(subject @ ast::ObjectRef::All(_)) = self.paths.object(&first.at)
            && rest.iter().all(|c| {
                sentence_of(&c.at) == sentence_of(&first.at)
                    && self.paths.object(&c.at) == Some(subject)
            })
        {
            candidates.truncate(1);
        }
    }

    /// Stage 6: CR 400.7, 608.2h: whether an intervening move leaves the
    /// pick unproved. A new object changes no other object's identity; it
    /// is a candidate (stage 1) instead.
    fn live(&self, path: &str, entry: &ResolvedRef) -> Proof<()> {
        // An object an instruction selected or found after the last move
        // ("sacrifice a land. If you do, search ... put them onto the
        // battlefield", "shuffles it ..., then reveals the top card") is
        // not an object that move could have named.
        // CR 608.2c: only an earlier instruction moves or introduces
        // anything before `path` is read. A sentence's or step's own
        // condition is checked before its instructions are performed
        // ("If it's an Ally, scry 2"), and an instruction's own operands
        // are fixed as it is performed.
        let reaches = |at: &&String| {
            in_scope(at, path)
                && !self.undone(at, path)
                && after(at, path)
                && path != at.as_str()
                && !path.starts_with(&format!("{at}/"))
        };
        let moved_it = self.moves.iter().filter(reaches).any(|moved| {
            let selected_after_move = matches!(entry, ResolvedRef::StepResult(result)
                if matches!(result.role, StepResultRole::Selection | StepResultRole::Objects)
                    && after(moved, &result.step)
                    && mode_step(&result.step) != Some(moved.as_str()));
            // CR 608.2c: "the rest" leaves out what an earlier pick from the
            // same cards took.
            let picked = matches!(entry, ResolvedRef::StepResult(result)
            if result.role == StepResultRole::Objects
                && self.moves_the_rest(moved)
                && matches!(
                    self.paths.object(&format!("{}/what", result.step)),
                    Some(ast::ObjectRef::FromPool(_))
                ));
            !selected_after_move && !picked && self.may_have_moved(moved, entry)
        });
        // CR 608.2h: a read of an object the move took ("draw cards equal
        // to that creature's power") uses its current information while it
        // is where it was expected, else its last-known information; only
        // an instruction acting on it would need the object it became.
        if moved_it && super::acts_on(path) {
            return Err(no("ref:moved"));
        }
        // CR 400.7j, 608.2h: a source a cost moved is read by its last
        // known information; an instruction acting on it means the object
        // it became.
        if self.source_moved && matches!(entry, ResolvedRef::Source(_)) && super::acts_on(path) {
            return Err(no("ref:moved"));
        }
        Ok(())
    }

    /// Whether `path`'s sentence is performed only if the sentence before
    /// it, which holds the move at `at`, did not put its card anywhere ("If
    /// you don't put the card onto the battlefield, ...").
    fn undone(&self, at: &str, path: &str) -> bool {
        let own = sentence_of(path);
        super::antecedents::prior_sentence(&own).is_some_and(|prior| within(&prior, at))
            && matches!(
                self.paths.sentence(&own).and_then(|sentence| sentence.condition.as_deref()),
                Some(ast::Condition::Not(not)) if matches!(&*not.of,
                    ast::Condition::PutActionHistory(put)
                        if put.scope == ast::AmountVariantLifeChangeScope::Contextual)
            )
    }

    /// Whether the move at `moved` may have moved what `entry` names.
    ///
    /// CR 400.7: a move of one named object (this permanent, a target, the
    /// event's object) or of one object its player chooses ("sacrifice a
    /// Forest") moves only that object. An action on another referent keeps
    /// it, since core object ids carry their incarnation: were the two the
    /// same object, the stale id finds nothing and the action does nothing,
    /// as CR 400.7 requires. A move of a group (several or all objects, or
    /// one each of several players) may have moved any referent.
    fn may_have_moved(&self, moved: &str, entry: &ResolvedRef) -> bool {
        if matches!(entry, ResolvedRef::StepResult(result) if mode_step(&result.step) == Some(moved))
        {
            return true;
        }
        if matches!(
            self.paths.player(&format!("{moved}/who")),
            Some(ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::EachOpponent(_))
        ) {
            return true;
        }
        let what = format!("{moved}/what");
        match self.paths.object(&what) {
            Some(object @ ast::ObjectRef::Filter(_)) => printed_number(object) != Some(true),
            Some(_) => match self.out.iter().rev().find(|row| entry_path(row) == what) {
                Some(RefEntry::Ref(row)) => match row.r#ref.as_ref() {
                    single @ (ResolvedRef::Source(_)
                    | ResolvedRef::Target(_)
                    | ResolvedRef::EventObject(_)) => single == entry,
                    _ => true,
                },
                _ => true,
            },
            None => true,
        }
    }

    /// CR 603.2: an object mentioned before `path`. A trigger alternative's
    /// subject is context for an "other" inside that alternative and for
    /// everything after the trigger, but not for a sibling alternative.
    fn context_mentioned(&self, path: &str) -> bool {
        self.mentioned
            || self.alternative_mentions.iter().any(|at| {
                super::alternative(path).is_none()
                    || path
                        .strip_prefix(at.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            })
    }

    /// CR 115.3: "another target" can exclude an earlier target occurrence.
    /// CR 201.5: in a permanent's ability "another" can exclude the source.
    pub(super) fn other(&mut self, parent: &str, path: &str) -> Proof<()> {
        match self.proved_other(parent, path) {
            Err(unproved) => {
                let excluded = self.excluded(parent, path).map_err(|_| unproved)?;
                self.refer(path.to_owned(), excluded);
                Ok(())
            }
            proved => proved,
        }
    }

    fn proved_other(&mut self, parent: &str, path: &str) -> Proof<()> {
        if let Some(object) = parent.strip_suffix("/filter")
            && self.host_opponent(object).is_some()
        {
            let host = ResolvedRef::AttachedTo(Box::new(ResolvedRefAttachedTo {}));
            self.refer(path.to_owned(), host);
            return Ok(());
        }
        if parent.ends_with("/forEach")
            && matches!(
                self.paths.trigger("/trigger"),
                Some(ast::Trigger::Attacks(_))
            )
        {
            if resolution::attack_count(self.paths, &self.out, parent) {
                self.refer(path.to_owned(), event_object(EventObjectRole::Attacked));
                return Ok(());
            }
            if self
                .paths
                .filter(parent)
                .is_some_and(|f| f.characteristic_relations.is_some())
                || self.context_mentioned(path)
            {
                return Err(no("other:context"));
            }
        }
        // CR 301.5, 303.4, 603.2: in "whenever enchanted (or equipped)
        // creature attacks, each other creature ...", "other" excludes the
        // creature that attacked, which the event names, not whatever the
        // source is attached to as the ability resolves.
        if self.kind == "triggered"
            && path.starts_with("/effects/")
            && matches!(self.paths.trigger("/trigger"), Some(ast::Trigger::Attacks(attack))
                if attack.grouping.is_none() && matches!(*attack.what, ast::ObjectRef::Variant29(_)))
            && parent
                .strip_suffix("/filter")
                .and_then(|object| self.paths.object(object))
                .and_then(recipient_filter)
                .is_some()
        {
            self.refer(path.to_owned(), event_object(EventObjectRole::Attacked));
            return Ok(());
        }
        // CR 113.6, 701.9a, 702.29d: each alternative describes the
        // discarded card relative to the observing permanent. The other
        // alternative is not a second object in the same event.
        if self.permanent
            && self.kind == "triggered"
            && event_mention(parent)
            && let Some(at) = parent.strip_suffix("/what/filter")
            && matches!(
                self.paths.trigger(at),
                Some(ast::Trigger::Cycle(_) | ast::Trigger::Discards(_))
            )
        {
            self.refer(path.to_owned(), source());
            return Ok(());
        }
        if let Some(object) = parent.strip_suffix("/filter")
            && let Some(ast::ObjectRef::Target(target)) = self.paths.object(object)
            && let Some(own) = self.paths.selection_id(object)
        {
            let mut prior: Vec<_> = self
                .out
                .iter()
                .filter_map(|entry| {
                    let RefEntry::Ref(row) = entry else {
                        return None;
                    };
                    let at = &row.path;
                    match row.r#ref.as_ref() {
                        ResolvedRef::Target(target)
                            if self.permanent_targets.contains(&target.slot)
                                && matches!(
                                    self.paths.object(at),
                                    Some(ast::ObjectRef::Target(_))
                                )
                                && self.paths.selection_id(at).is_some_and(|id| id != own)
                                && in_scope(at, path)
                                && mode_step(at).is_some_and(|step| {
                                    after(step, path)
                                        && (mode_step(path) != Some(step) || self.unordered == 0)
                                }) =>
                        {
                            Some(target.slot)
                        }
                        _ => None,
                    }
                })
                .collect();
            prior.sort_unstable();
            prior.dedup();
            match prior.as_slice() {
                [slot] => {
                    self.refer(path.to_owned(), target_ref(*slot));
                    return Ok(());
                }
                [] => {}
                _ => return Err(no("other:ambiguous-target")),
            }
            // CR 603.10a, 400.7e: the dying source is the antecedent,
            // but its graveyard card is the event's new object.
            if self.source_event_role() == Some(EventObjectRole::Died)
                && target.filter.cls == Some(ast::ObjectFilterCls::Card)
                && target
                    .filter
                    .zone
                    .as_deref()
                    .is_some_and(|z| z.zone == ast::Zone::Graveyard)
                && self.source_is_only_target_antecedent(object, own)
            {
                self.refer(
                    path.to_owned(),
                    event_object(EventObjectRole::ZoneChangeSuccessor),
                );
                return Ok(());
            }
            if !self.left
                && target.filter.zone.is_none()
                && matches!(
                    target.filter.cls,
                    None | Some(ast::ObjectFilterCls::Permanent | ast::ObjectFilterCls::Token)
                )
                && self.source_is_only_target_antecedent(object, own)
            {
                self.refer(path.to_owned(), source());
                return Ok(());
            }
        }
        let set = parent
            .strip_suffix("/filter")
            .and_then(|object| Some((object, recipient_filter(self.paths.object(object)?)?)));
        if let Some((object, filter)) = set
            && self.source_is_only_set_antecedent(object, filter)
        {
            self.refer(path.to_owned(), source());
            return Ok(());
        }
        if self.kind == "spell"
            || !self.permanent
            || self.context_mentioned(path)
            || self.unordered > 0
            || ((self.moved || self.left) && !path.starts_with("/trigger"))
        {
            // CR 608.2c: in a spell, which has no permanent source for
            // "other" to exclude (CR 109.1, 201.5), "destroy all other
            // creatures" after an instruction that acted on objects
            // excludes what the existing reference proof finds that
            // instruction named. An elided repeat of the instruction's own
            // set ("other creatures gain trample and get +1/+1") names no
            // antecedent.
            if self.kind == "spell"
                && let Some((object, filter)) = set
                // "Other" follows one object or several.
                && let Some(named) = [false, true].into_iter().find_map(|one| {
                    self.antecedent(&Anaphor {
                        path,
                        it: false,
                        one,
                        cls: filter.cls,
                        types: filter.types.as_deref().unwrap_or_default(),
                        described: false,
                    })
                    .ok()
                })
                && match &named {
                    ResolvedRef::Target(_) | ResolvedRef::SpellTarget(_) => true,
                    ResolvedRef::StepResult(result) => {
                        self.paths.object(&format!("{}/what", result.step))
                            != self.paths.object(object)
                    }
                    _ => false,
                }
            {
                self.refer(path.to_owned(), named);
                return Ok(());
            }
            return Err(no("other:context"));
        }
        if let Some((sentence, rest)) = path
            .strip_prefix("/effects/")
            .and_then(|rest| rest.split_once('/'))
            && (sentence != "0"
                || rest
                    .strip_prefix("steps/")
                    .and_then(|rest| rest.split_once('/'))
                    .is_some_and(|(step, _)| step != "0"))
        {
            return Err(no("other:later-instruction"));
        }
        if let Some((_, relative)) = path
            .strip_prefix("/costs/")
            .and_then(|rest| rest.split_once('/'))
            && relative != "what/filter/other"
        {
            return Err(no("other:cost"));
        }
        // CR 601.2c: "two other targets" are other than the instruction's
        // first target, not the source.
        if matches!(
            self.paths.object(parent),
            Some(ast::ObjectRef::AnyTarget(_))
        ) {
            return Err(no("other:target"));
        }
        self.refer(path.to_owned(), source());
        Ok(())
    }

    /// CR 113.7, 608.2c: repeated "other" sets can share the ability's
    /// source without sharing their filters. An earlier set controlled by
    /// the opposing side cannot supply a member of this set either.
    fn source_is_only_set_antecedent(&self, object: &str, filter: &ast::ObjectFilter) -> bool {
        use ast::ObjectFilterControl::{NotYou, Opponent, You};
        let Some(step) = mode_step(object) else {
            return false;
        };
        if !self.permanent
            || !matches!(self.kind, "activated" | "triggered")
            || self.left
            || self.moved
            || !self.introduced.is_empty()
            || !self.moves.is_empty()
            || self
                .named
                .iter()
                .any(|(named, _)| matches!(named, Named::Produced { .. }))
            || object.strip_prefix(step) != Some("/what")
            || filter.zone.is_some()
        {
            return false;
        }
        self.source_uncontested(object, |at| {
            if at == object {
                return true;
            }
            // CR 603.4: a condition can name the triggered source by its
            // event role ("when this enters, if you cast it ...").
            if self.out.iter().any(|entry| {
                matches!(entry, RefEntry::Ref(row)
                if row.path == at && matches!(&*row.r#ref, ResolvedRef::EventObject(event)
                    if self.is_event_source(event)))
            }) {
                return true;
            }
            let Some(prior) = mode_step(at) else {
                return false;
            };
            if prior == step || at.strip_prefix(prior) != Some("/what") {
                return false;
            }
            let Some(earlier) = self.paths.object(at).and_then(recipient_filter) else {
                return false;
            };
            let exclusion = format!("{at}/filter/other");
            self.out.iter().any(|entry| {
                matches!(entry, RefEntry::Ref(row)
                if row.path == exclusion && matches!(*row.r#ref, ResolvedRef::Source(_)))
            }) || matches!(
                (&earlier.control, &filter.control),
                (Some(Opponent | NotYou), Some(You)) | (Some(You), Some(Opponent | NotYou))
            )
        })
    }

    /// CR 109.1, 113.7a, 201.5: the permanent's ability identifies its
    /// source. After excluding any competing antecedent, that is the object
    /// "another target" excludes at announcement (CR 601.2c, 602.2b).
    fn source_is_only_target_antecedent(&self, object: &str, own: &str) -> bool {
        let Some(step) = mode_step(object) else {
            return false;
        };
        if !self.permanent
            || !matches!(self.kind, "activated" | "triggered")
            || self.instruction_moved
            || !self.introduced.is_empty()
            || !object
                .rsplit_once('/')
                .is_some_and(|(at, _)| at == step && self.paths.effect(at).is_some())
        {
            return false;
        }
        // CR 608.2c: a later action can reuse an earlier announcement.
        // For a fresh selection, an object introduced or moved by an
        // earlier action can compete with the source even if that action
        // named no target.
        if step != "/effects/0/steps/0"
            && !self.out.iter().any(|entry| {
                matches!(entry, RefEntry::Ref(row)
                if matches!(row.r#ref.as_ref(), ResolvedRef::Target(_))
                    && self.paths.selection_id(&row.path) == Some(own)
                    && mode_step(&row.path).is_some_and(|prior| {
                        prior != step && after(prior, object) && in_scope(&row.path, object)
                    }))
            })
            && (self.unordered > 0
                || !self.moves.is_empty()
                || self.named.iter().any(|(named, at)| {
                    matches!(named, Named::Produced { .. } | Named::Selection)
                        && at != step
                        && in_scope(at, object)
                        && after(at, object)
                }))
        {
            return false;
        }
        self.source_uncontested(object, |at| {
            matches!(self.paths.object(at), Some(ast::ObjectRef::Target(_)))
                && self.paths.selection_id(at) == Some(own)
        })
    }

    fn source_uncontested(&self, object: &str, recipient: impl Fn(&str) -> bool) -> bool {
        // A non-target antecedent may still own the exclusion. For example,
        // Farrel's Mantle names the enchanted attacker, whose damage goes to
        // another creature. Excluding the Aura would admit that attacker.
        // Check the whole current instruction, including deferred operands.
        self.paths.nodes().all(|(at, _)| {
            if mode_step(at).is_some_and(|other| !after(other, object)) {
                return true;
            }
            match object_evidence::reference(self.paths, at) {
                None | Some(object_evidence::Reference::Source) => true,
                Some(object_evidence::Reference::Object(_)) if recipient(at) => true,
                _ => self.out.iter().any(|entry| {
                    matches!(entry, RefEntry::Ref(row) if row.path == at
                        && matches!(*row.r#ref, ResolvedRef::Source(_)))
                }),
            }
        })
    }
}

/// "It deals 3 damage to target opponent and 3 damage to …": a recipient,
/// alone or in a list, is not a later instruction's damage source "it";
/// "that creature" restates one ("That creature deals damage equal to its
/// power to this creature").
fn recipient_as_source(anaphor: &Anaphor<'_>, at: &str) -> bool {
    let entry = at.trim_end_matches(|c: char| c.is_ascii_digit());
    anaphor.it
        && anaphor.path.ends_with("/source")
        && (at.ends_with("/to/ref") || (entry != at && entry.ends_with("/to/refs/")))
}

/// The membership test of an "all" or "each" recipient set.
fn recipient_filter(object: &ast::ObjectRef) -> Option<&ast::ObjectFilter> {
    match object {
        ast::ObjectRef::All(set) => Some(&set.filter),
        ast::ObjectRef::Each(set) => Some(&set.filter),
        _ => None,
    }
}

/// One referent per entity, at its most salient mention.
/// `inner` is `outer` or lies within it.
pub(super) fn within(outer: &str, inner: &str) -> bool {
    inner == outer || inner.starts_with(&format!("{outer}/"))
}

fn push(candidates: &mut Vec<Referent>, candidate: Referent) {
    match candidates.iter_mut().find(|c| **c == candidate) {
        Some(existing) => {
            let near = existing.near || candidate.near;
            if candidate.tier < existing.tier {
                *existing = candidate;
            }
            existing.near = near;
        }
        None => candidates.push(candidate),
    }
}

/// Agreement facts gathered across the candidates (stage 2).
#[derive(Default)]
struct Agreement {
    /// The card a search or reveal of the anaphor's sentence found.
    found: Vec<ResolvedRef>,
    /// A candidate of the anaphor's own sentence besides a found card.
    near: bool,
    /// A candidate's description restates the noun's types.
    agree: bool,
    /// Candidates whose descriptions name another noun.
    disagree: Vec<Referent>,
    /// Selections a later instruction put onto the battlefield, known
    /// afterwards only as that permanent (CR 400.7).
    superseded: Vec<ResolvedRef>,
    /// Candidates whose printed number is not the anaphor's ("all
    /// creatures ... it", "a land ... them").
    miscounted: Vec<Referent>,
}

impl Agreement {
    fn observe(
        &mut self,
        walker: &Walker<'_>,
        anaphor: &Anaphor<'_>,
        named: &Named,
        at: &str,
        candidate: &Referent,
    ) {
        let path = anaphor.path;
        if matches!(
            named,
            Named::Produced {
                onto_battlefield: true,
                ..
            }
        ) && let Some(RefEntry::Ref(row)) = walker
            .out
            .iter()
            .rev()
            .find(|entry| entry_path(entry) == format!("{at}/what"))
            && let ResolvedRef::StepResult(moved) = row.r#ref.as_ref()
            && moved.role == StepResultRole::Selection
        {
            self.superseded
                .push(step_result(&moved.step, StepResultRole::Selection));
        }
        if anaphor.one
            && matches!(named, Named::Selection)
            && let Ok(referent) = &candidate.named
            && (at.ends_with("/for")
                && sentence_of(at) == sentence_of(path)
                && after(mode_step(at).unwrap_or_default(), path)
                || at.ends_with("/until") && next_sentence(at) == Some(sentence_of(path)))
        {
            self.found.push(referent.clone());
        } else if candidate.named.is_ok() && sentence_of(at) == sentence_of(path) {
            self.near = true;
        }
        match walker.restates(path, at) {
            Some(true) => self.agree = true,
            Some(false) => self.disagree.push(candidate.clone()),
            None => {}
        }
        // CR 608.2c: "from it" and "from among them" pick from several cards.
        let one = anaphor.one && !pool(anaphor);
        if matches!(named, Named::Selection | Named::Target(_))
            && let Some(number) = walker
                .paths
                .object(at)
                .and_then(printed_number)
                .or_else(|| {
                    // "Until you reveal a land card" finds one card, so "those
                    // cards" are the revealed ones.
                    let scan = at.strip_suffix("/until")?;
                    until_count(walker.paths.effect(scan)).filter(|one| *one)
                })
            && number != one
        {
            self.miscounted.push(candidate.clone());
        }
    }

    fn filter(&self, candidates: &mut Vec<Referent>) {
        // "Put a counter on target creature. That creature gains flying":
        // the noun restates an antecedent's described type.
        if self.agree {
            candidates.retain(|c| !self.disagree.contains(c));
        }
        candidates.retain(|c| {
            !c.named
                .as_ref()
                .is_ok_and(|named| self.superseded.contains(named))
        });
        // CR 608.2c: "destroy all creatures, then return a creature card
        // ... It's a black Zombie": a singular pronoun cannot name a group
        // an instruction printed, nor a plural one a single object.
        candidates.retain(|c| !self.miscounted.contains(c));
    }
}

/// CR 701.20a, e: the printed count of the library cards `effect` shows
/// where they are, and whether they are of your one library.
fn library_cards(effect: &ast::Effect) -> Option<(&ast::Amount, bool)> {
    let (count, of, for_each) = match effect {
        ast::Effect::LookAt(look) => match look.what.as_ref() {
            ast::EffectLookAtWhat::LookTop(top) => (&top.top, &top.of, &look.for_each),
            ast::EffectLookAtWhat::ObjectRef(object) => match object.as_ref() {
                ast::ObjectRef::LibraryCards(cards) => (&cards.count, &cards.of, &look.for_each),
                _ => return None,
            },
        },
        ast::Effect::Reveal(reveal) => match reveal.what.as_ref() {
            ast::ObjectRef::LibraryCards(cards) => (&cards.count, &cards.of, &reveal.for_each),
            _ => return None,
        },
        _ => return None,
    };
    let yours = matches!(
        of.owner.as_deref(),
        Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your)
    );
    Some((count, yours && for_each.is_none()))
}

/// CR 608.2c-d: whether `anaphor` is the "them" a pick is drawn from.
fn picks_again(anaphor: &Anaphor<'_>) -> bool {
    !anaphor.one && !anaphor.described && pool(anaphor)
}

/// Whether `anaphor` names what a pick is drawn from.
fn pool(anaphor: &Anaphor<'_>) -> bool {
    anaphor.path.ends_with("/fromAmong") || anaphor.path.ends_with("/pool")
}

/// CR 701.20a: whether a reveal "until" stops at one card; `None` for any
/// other instruction.
fn until_count(step: Option<&ast::Effect>) -> Option<bool> {
    let Some(ast::Effect::ScanLibrary(scan)) = step else {
        return None;
    };
    Some(matches!(scan.until.count.as_ref(), ast::Amount::Fixed(count) if count.value == 1))
}
