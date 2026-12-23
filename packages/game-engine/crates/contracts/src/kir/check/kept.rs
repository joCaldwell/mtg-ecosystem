//! Named steps ([`Node::Keep`]): what each saves, and who may read it.
use super::*;

/// The entries a resolution has saved so far (CR 608.2c), in performed
/// order. A program's instructions share one, so a later instruction reads
/// what an earlier one saved ([`check_next`]).
#[derive(Default)]
pub struct Names {
    /// The entries in scope: those of the program and of every enclosing
    /// sequence, before the reader.
    kept: Vec<KeptStep>,
    /// Every name given, in scope or not. A name is given once.
    pub(super) given: BTreeSet<u32>,
    /// CR 603.12: the name of the step just before the reader.
    pub(super) latest: Option<u32>,
    /// CR 603.7c: the entry a created trigger took ([`Take`]).
    taken: Option<(u32, Taken)>,
}

/// CR 603.7c: what a created trigger's text may read of the entry it took.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Taken {
    /// The incarnations.
    Objects,
    /// A departed target's facts, which name its controller when its domain
    /// records one (CR 608.2h).
    Facts { records_controller: bool },
}

/// What one named step saves.
struct KeptStep {
    id: u32,
    producer: Option<StepProducer>,
    /// CR 118.12: for a step that records a decision, whether an `If`
    /// guards it ([`crate::kir::decided_step`]'s path is not empty).
    decision: Option<bool>,
    /// CR 611.2c: how long the step's own continuous effect lasts, for a
    /// later effect over the set it captured.
    until: Option<Until>,
}

pub(super) struct StepProducer {
    /// Control results (a number, or the players who said yes) have no
    /// verb or object projection.
    pub(super) signature: Option<&'static VerbSignature>,
    /// What a control result supplies when `signature` is `None`.
    control_role: StepRole,
    /// CR 400.7j: what a later step finds of its objects.
    supply: Option<Supply>,
    /// CR 608.2h: whether the object a hidden zone took was public before.
    known_before: bool,
    /// CR 701.17c: the player a mill step's cards belong to, the only one
    /// who may pick among them.
    pub(super) miller: Option<PlayerExpr>,
    /// CR 608.2c: the set the step acts on where it is.
    acts_on: Option<SetExpr>,
    /// Even an empty mandatory discard or sacrifice round settles its
    /// player projection. A guarded leaf can skip the round altogether.
    pub(super) settled_group_movement: bool,
    /// CR 603.12: whether "When you do" may read this step, and whether
    /// it is then a move ([`signatures::performed_producer`]).
    pub(super) performed: Result<bool, signatures::PerformedRejection>,
}

/// Checks the program's next instruction, which may read what the earlier
/// ones saved in `names` (CR 608.2c); `last` when none follows it.
pub fn check_next(
    node: &Node,
    env: &Env<'_>,
    names: &mut Names,
    last: bool,
) -> Result<DerivedRequirements, KirError> {
    check_step(node, env, false, names, last)
}

impl Names {
    /// The names of a created trigger's text, which starts with `taken`.
    pub(super) fn taking(taken: Option<(u32, Taken)>) -> Self {
        Self {
            given: taken.iter().map(|(id, _)| *id).collect(),
            taken,
            ..Self::default()
        }
    }

    /// Whether the entry `id` is in scope.
    pub(super) fn saved(&self, id: u32) -> bool {
        self.kept.iter().any(|step| step.id == id)
    }

    /// How many entries are in scope, for [`Self::leave`].
    pub(super) fn kept(&self) -> usize {
        self.kept.len()
    }

    /// Leaves a program or sequence that began with `outer` entries.
    pub(super) fn leave(&mut self, outer: usize) {
        self.kept.truncate(outer);
    }
}

impl StepProducer {
    fn of(node: &Node, singles: Singles<'_>, shown: &dyn Fn(u32) -> bool) -> Option<Self> {
        if node.projects_number() || node.projects_players() {
            return Some(Self {
                signature: None,
                control_role: if node.projects_players() {
                    StepRole::Player
                } else {
                    StepRole::Amount
                },
                supply: None,
                known_before: false,
                miller: None,
                acts_on: None,
                settled_group_movement: false,
                performed: Err(signatures::PerformedRejection::Producer),
            });
        }
        let producer = step_producer_verb(node)?;
        let verb = producer.verb;
        Some(Self {
            signature: Some(signatures::producer_signature(verb)?),
            control_role: StepRole::Amount,
            supply: producer.supply(singles),
            known_before: moved_from_view(verb).is_none_or(shown),
            miller: match verb {
                Verb::Mill { player, .. } => Some(player.clone()),
                _ => None,
            },
            acts_on: verb.acted_set().cloned(),
            settled_group_movement: node.verb().and_then(group_movement_player).is_some(),
            performed: signatures::performed_producer(node)
                .map(|verb| matches!(verb, Verb::Move { .. })),
        })
    }

    /// Whether a later step finds the live objects at `reached`, the one
    /// way the entry's set is written ([`Supply::live`]).
    pub(super) fn finds(&self, reached: Option<&ZoneExpr>) -> bool {
        self.supply
            .as_ref()
            .is_some_and(|supply| match &supply.home {
                Home::Stay | Home::Public => reached.is_none(),
                Home::Reached(zone) => reached == Some(zone),
                Home::Hidden => false,
            })
    }

    /// CR 400.7j: the one zone the step put its objects in.
    pub(super) fn reaches(&self) -> Option<&ZoneExpr> {
        match &self.supply.as_ref()?.home {
            Home::Reached(zone) => Some(zone),
            _ => None,
        }
    }

    /// Whether the step has at most one object.
    pub(super) fn one(&self) -> bool {
        self.supply.as_ref().is_some_and(|supply| supply.one)
    }

    /// CR 608.2h: whether a value can be read of the one object the step
    /// acted on, or, for `Became`, of what it made of it.
    pub(super) fn measured(&self, side: Option<Side>) -> bool {
        self.supply.as_ref().is_some_and(|supply| {
            supply.one
                && (supply.home != Home::Hidden || side == Some(Side::Was) && self.known_before)
        })
    }

    pub(super) fn verb(&self) -> Option<EvaluatedVerb> {
        self.signature.map(|signature| signature.verb)
    }
}

impl Walk<'_, '_> {
    /// CR 603.7c: whether `set` is the objects this created trigger took.
    pub(super) fn takes(&self, set: &SetExpr) -> bool {
        matches!(self.names.taken, Some((id, Taken::Objects)) if *set == SetExpr::kept(id))
    }

    /// CR 603.7c, 608.2h: whether `object` is the target this created
    /// trigger took, with the controller it had.
    pub(super) fn took_controller(&self, object: &Ref) -> bool {
        matches!(
            self.names.taken,
            Some((id, Taken::Facts { records_controller: true }))
                if *object == Ref::kept(id, StepRole::Objects)
        )
    }

    /// CR 608.2c: whether an instruction reads an entry an earlier one of its
    /// own program saved. A created trigger takes one instead.
    pub(super) fn joins(&self, node: &Node) -> bool {
        !matches!(node, Node::Delayed { .. })
            && past_reads(node).is_none_or(|reads| {
                (reads.iter()).any(|of| of.kept_id() != self.names.taken.map(|(id, _)| id))
            })
    }

    /// CR 111.1, 603.7c: whether `node` names every pass of a token creation
    /// distributed over players, which only a created trigger takes.
    pub(super) fn gathers(&self, node: &Node) -> bool {
        node.kept().is_some() && node.verb().is_none() && node.controller_creation().is_some()
    }

    pub(super) fn gathering(&mut self, node: &Node) -> Result<(), KirError> {
        let id = self.give(node)?;
        self.names.latest = None;
        if self.joins(node) {
            self.member(node.unnamed(), false, false)?;
        } else {
            self.node(node.unnamed(), false)?;
        }
        self.names.kept.extend(id.map(|id| KeptStep {
            id,
            producer: None,
            decision: None,
            until: None,
        }));
        Ok(())
    }

    /// Gives `node`'s name, once.
    fn give(&mut self, node: &Node) -> Result<Option<u32>, KirError> {
        let id = node.kept();
        if let Some(id) = id
            && !self.names.given.insert(id)
            && !self.scan
        {
            return scope(format!("name {id} is given twice"));
        }
        Ok(id)
    }

    fn kept_step(&self, id: u32) -> Option<&KeptStep> {
        self.names.kept.iter().rev().find(|step| step.id == id)
    }

    /// What the entry `id` holds, wherever its reader stands.
    pub(super) fn producer(&self, id: u32) -> Option<&StepProducer> {
        self.kept_step(id)?.producer.as_ref()
    }

    /// CR 400.7j, 608.2c: "it", "those permanents": the live permanents an
    /// earlier step acted on where they were or put onto the battlefield.
    pub(super) fn earlier_permanents(&self, what: &SetExpr) -> bool {
        what.kept_id().is_some_and(|id| {
            let supply = self.producer(id).and_then(|step| step.supply.as_ref());
            supply
                .is_some_and(|supply| supply.permanents() && supply.live(id).as_ref() == Some(what))
        })
    }

    /// CR 400.7j, 608.2c: "that card", "those cards", "the nonland card": the
    /// cards an earlier step left in exile or in a graveyard, still there.
    pub(super) fn earlier_cards(&self, what: &SetExpr) -> bool {
        let SetExpr::Past { of, reached, .. } = what else {
            return false;
        };
        (of.kept_id().and_then(|id| self.producer(id))).is_some_and(|step| {
            step.finds(reached.as_ref())
                && (step.supply.as_ref()).is_some_and(|supply| {
                    matches!(supply.home, Home::Public | Home::Reached(ZoneExpr::Exile))
                })
        })
    }

    /// Whether the entry `id` holds at most one object.
    pub(super) fn kept_one(&self, id: u32) -> bool {
        self.producer(id).is_some_and(StepProducer::one)
    }

    /// Whether every member of `what` was a creature as an earlier step
    /// acted on it.
    pub(super) fn acted_creatures(&self, what: &SetExpr) -> bool {
        let Some(on) = (self.acting_step(what)).and_then(|producer| producer.acts_on.as_ref())
        else {
            return false;
        };
        matches!(on, SetExpr::Matching { zone: ZoneExpr::Battlefield, filter } if filter.only_creatures())
            || self.chosen_creatures(on)
            || self.acted_creatures(on)
    }

    fn acting_step(&self, what: &SetExpr) -> Option<&StepProducer> {
        match what {
            SetExpr::Past {
                of: Past::Kept { id },
                reached: None,
                filter,
            } if filter.is_empty() => self.producer(*id),
            _ => None,
        }
    }

    /// CR 118.12: whether an `If` guards the decision saved as `id`.
    pub(super) fn kept_decision(&self, id: u32) -> Result<bool, KirError> {
        match self.kept_step(id).and_then(|step| step.decision) {
            Some(guarded) => Ok(guarded),
            None => scope("decision does not precede its reader"),
        }
    }

    /// CR 608.2c: `role` of the entry `id`, read as itself and not as a
    /// settled result set ([`Self::counted_past`]).
    pub(super) fn kept_projection(
        &self,
        id: u32,
        role: StepRole,
    ) -> Result<&StepProducer, KirError> {
        let Some(producer) = self.producer(id) else {
            return scope(format!("name {id} has no dominating projection"));
        };
        if self.member_steps {
            return scope("a player member reads an earlier step only as its result set");
        }
        if !self.direct_sequence_member
            || !producer
                .signature
                .map_or(role == producer.control_role, |s| {
                    s.projections.contains(&role)
                })
        {
            return scope(format!("name {id} does not supply {role:?} here"));
        }
        if self.player_group.is_some()
            && !matches!(
                (role, producer.verb()),
                (StepRole::Objects, Some(EvaluatedVerb::CreateTokens))
                    | (StepRole::Amount, Some(EvaluatedVerb::Discard))
            )
        {
            return scope("unproved player member result");
        }
        Ok(producer)
    }

    /// Runs `check` with no name in scope: a body performed for each member
    /// or choice reads none of the entries outside it.
    pub(super) fn without_names<T>(&mut self, check: impl FnOnce(&mut Self) -> T) -> T {
        let kept = std::mem::take(&mut self.names.kept);
        let member = std::mem::take(&mut self.member_steps);
        let result = check(self);
        self.names.kept = kept;
        self.member_steps = member;
        result
    }

    /// A `Seq`'s members, each reading the entries saved before it; `again`,
    /// a repeat's condition, reads them all.
    pub(super) fn sequence(
        &mut self,
        nodes: &[Node],
        in_control: bool,
        again: Option<&Cond>,
    ) -> Result<(), KirError> {
        let outer = self.names.kept();
        let mut result = nodes
            .iter()
            .enumerate()
            .try_for_each(|(index, node)| self.member(node, in_control, index + 1 == nodes.len()));
        // CR 608.2c: a repeat's `again` is read after the body's
        // last step, over this pass's steps and decisions.
        if let (Ok(()), Some(again)) = (&result, again) {
            let direct = std::mem::replace(&mut self.direct_sequence_member, true);
            result = self.condition(again);
            self.direct_sequence_member = direct;
        }
        self.names.leave(outer);
        result
    }

    /// One instruction that joins its neighbours: a member of a sequence, or
    /// a program's instruction that saves or reads an entry (CR 608.2c).
    /// `last` when none follows it there.
    pub(super) fn member(
        &mut self,
        node: &Node,
        in_control: bool,
        last: bool,
    ) -> Result<(), KirError> {
        let kept = self.give(node)?;
        let node = node.unnamed();
        let final_followup = !in_control
            && last
            && (matches!(
                node,
                Node::Reflexive {
                    when: ReflexiveWhen::Did { .. },
                    ..
                }
            ) || matches!(node, Node::IfPays { .. }) && node.reflexive_payment().is_some());
        // CR 608.2c, 611.2c: a direct member may be a continuous instruction
        // over a battlefield query; later members read the set it captured.
        let own_until = match node {
            Node::Do(Verb::Continuous {
                what:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    },
                until,
                ..
            }) if !in_control => Some(until),
            _ => None,
        };
        // CR 608.2c, 611.2c: a later member may be a continuous
        // instruction over the set that member captured
        // ("... Untap them. They gain haste ..."), lasting as
        // long. Core proves it at restore by that sibling effect.
        let reads_own_effect = !in_control
            && matches!(
                node,
                Node::Do(Verb::Continuous { what, until, .. })
                    if what.kept_id().is_some_and(|id| *what == SetExpr::kept(id)
                        && self.kept_step(id).is_some_and(|step| step.until.as_ref() == Some(until)))
            );
        // CR 110.2a, 608.2f: the owner return still moves its whole set
        // in one event, and that set may be an earlier step's result.
        let owners = !in_control && node.returned_to_owners().is_some();
        // CR 608.2c: a member reads earlier steps directly or
        // through single-child control bodies (`control_body`);
        // an object choice reads them in its domain only (its
        // body is walked `nested`, without them).
        let direct = final_followup
            || matches!(
                node,
                Node::Do(_)
                    | Node::If { .. }
                    | Node::Optional { .. }
                    | Node::IfPays { .. }
                    | Node::UnlessPays { .. }
                    | Node::Choose {
                        domain: ChoiceDomain::Objects { .. },
                        ..
                    }
                    | Node::ForEach {
                        over: Domain::Players { .. },
                        ..
                    }
            )
            || owners;
        // CR 608.2c: a repeat can also be the producer in a top-level sequence.
        let repeat = !in_control && node.repeated_flipper().is_some();
        // A single token distribution still performs once and may
        // read earlier results when it follows a direct action.
        let tokens = !in_control && node.distributes_tokens();
        // CR 106.4, 608.2c: mana joins the actions of its sequence.
        let mana = !in_control && matches!(node, Node::Do(Verb::AddMana { .. }));
        let direct = std::mem::replace(&mut self.direct_sequence_member, direct);
        let checked = self.node(
            node,
            !(final_followup
                || own_until.is_some()
                || reads_own_effect
                || repeat
                || tokens
                || owners
                || mana),
        );
        self.direct_sequence_member = direct;
        checked?;
        if let Some(id) = kept
            && !self.scan
        {
            let singles = Singles {
                kept: &|id| self.kept_one(id),
                var: &|var| self.single_vars.contains(&var),
            };
            let producer = StepProducer::of(node, singles, &|var| self.shown_vars.contains(&var));
            let decision = crate::kir::decided_step(node).map(|(_, path)| !path.is_empty());
            if producer.is_none() && decision.is_none() {
                return scope(format!("the step named {id} saves nothing"));
            }
            self.names.kept.push(KeptStep {
                id,
                producer,
                decision,
                until: own_until.cloned(),
            });
        }
        self.names.latest = kept;
        Ok(())
    }
}
