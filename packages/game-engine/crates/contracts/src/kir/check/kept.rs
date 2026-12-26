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
    /// CR 603.7c: the entries a created trigger took ([`Take`]).
    taken: Vec<TakenEntry>,
    /// Whether the program's first instruction is behind the reader.
    begun: bool,
}

/// CR 603.7c: what a created trigger's text may read of one entry it took.
pub(super) struct TakenEntry {
    id: u32,
    /// The objects, as a step left them.
    objects: Option<StepProducer>,
    /// CR 608.2h: a departed target's controller, when its domain records one.
    controller: bool,
}

impl TakenEntry {
    /// The objects of the entry, at most `one`, found at `home`.
    pub(super) fn objects(id: u32, one: bool, home: Home) -> Self {
        let supply = Supply { one, home };
        Self {
            id,
            objects: Some(StepProducer {
                supply: Some(supply),
                ..StepProducer::projection(StepRole::Objects)
            }),
            controller: false,
        }
    }

    /// What a step left, as [`StepProducer::taken`] says.
    pub(super) fn step(id: u32, left: StepProducer) -> Self {
        Self {
            id,
            objects: Some(left),
            controller: false,
        }
    }

    /// A target that is no permanent: only its controller, if any.
    pub(super) fn facts(id: u32, controller: bool) -> Self {
        Self {
            id,
            objects: None,
            controller,
        }
    }
}

impl TakenEntry {
    /// Whether `of` is a number the entry holds.
    pub(super) fn tells(&self, of: &Ref) -> bool {
        let Ref::Past {
            of: Past::Step { id },
            role: role @ (StepRole::Amount | StepRole::Excess | StepRole::ExcessToNamed),
            ..
        } = of
        else {
            return false;
        };
        *id == self.id
            && (self.objects.as_ref()).is_some_and(|objects| objects.roles.contains(role))
    }

    /// The entry's name, when it holds at most one object.
    pub(super) fn single(&self) -> Option<u32> {
        let supply = self.objects.as_ref()?.supply.as_ref()?;
        supply.one.then_some(self.id)
    }
}

/// What one named step saves.
struct KeptStep {
    id: u32,
    producer: Option<StepProducer>,
    /// CR 118.12: for a step that records a decision, whether an `If`
    /// guards it, so that "doesn't" has no answer
    /// ([`crate::kir::decided_step`]).
    decision: Option<Result<bool, &'static str>>,
    /// CR 603.12: the payment itself, for "When you do".
    pay: Option<Box<Pay>>,
    /// CR 611.2c: how long the step's own continuous effect lasts, for a
    /// later effect over the set it captured.
    until: Option<Until>,
    /// CR 603.7c: what a created trigger that takes the entry holds, if it
    /// may. Restore proves it from the tokens' creation, from the step's own
    /// movements or from the entry itself.
    provable: Option<StepProducer>,
}

#[derive(Clone)]
pub(super) struct StepProducer {
    /// `None` for a control result: a number, or the players who said yes.
    verb: Option<EvaluatedVerb>,
    /// What its record answers for.
    roles: Vec<StepRole>,
    /// CR 608.2h: whether each object is shown as it was and became.
    moves: bool,
    /// CR 400.7j: what a later step finds of its objects.
    supply: Option<Supply>,
    /// CR 608.2h: whether the object a hidden zone took was public before.
    known_before: bool,
    /// CR 608.2h: whether the step took every object off the battlefield.
    left_battlefield: bool,
    /// CR 608.2c: the set the step acts on where it is.
    acts_on: Option<SetExpr>,
    /// Even an empty mandatory discard or sacrifice round settles its
    /// player projection. A guarded leaf can skip the round altogether.
    pub(super) settled_players: bool,
    /// CR 701.23a: whether players search their libraries in it, who can be
    /// read of it besides its own result.
    searched: bool,
    /// CR 603.12: whether "When you do" may read this step, and whether
    /// it then leaves one movement ([`StepRow::arrival`]).
    pub(super) performed: Result<bool, &'static str>,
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
    pub(super) fn taking(taken: Vec<TakenEntry>) -> Self {
        Self {
            given: taken.iter().map(|entry| entry.id).collect(),
            taken,
            ..Self::default()
        }
    }

    /// CR 603.7c: what a trigger created now takes of the entry `id`.
    pub(super) fn provable(&self, id: u32) -> Option<StepProducer> {
        let mut kept = self.kept.iter().rev();
        kept.find(|step| step.id == id)?.provable.clone()
    }

    /// The next instruction is not the program's first.
    pub(super) fn begin(&mut self) {
        self.begun = true;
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
    /// What supplies `role` and nothing else, with no verb of its own.
    fn projection(role: StepRole) -> Self {
        Self {
            verb: None,
            roles: vec![role],
            moves: false,
            supply: None,
            known_before: false,
            left_battlefield: false,
            acts_on: None,
            settled_players: false,
            searched: false,
            performed: Err("reflexive trigger producer"),
        }
    }

    fn of(node: &Node, singles: Singles<'_>, shown: &dyn Fn(u32) -> bool) -> Option<Self> {
        let searched = node.searches_library();
        if node.projects_players() {
            return Some(Self {
                // An empty round of answers is recorded too.
                settled_players: node.done_by().is_none(),
                searched,
                ..Self::projection(StepRole::Player)
            });
        }
        if node.projects_number() {
            return Some(Self::projection(StepRole::Amount));
        }
        let Some(producer) = step_of(node) else {
            return searched.then(|| Self {
                settled_players: true,
                searched,
                ..Self::projection(StepRole::Player)
            });
        };
        let verb = producer.verb;
        let row = verb.row();
        let roles = [
            StepRole::Amount,
            StepRole::Excess,
            StepRole::ExcessToNamed,
            StepRole::Objects,
            StepRole::Player,
        ];
        Some(Self {
            searched,
            verb: Some(row.kind?),
            roles: roles.into_iter().filter(|role| row.tells(*role)).collect(),
            moves: row.moves,
            supply: producer.supply(singles),
            known_before: row.on().is_some() && row.viewed_pool().is_none_or(shown),
            left_battlefield: matches!(
                (verb, producer.out_of()),
                (
                    Verb::Move { .. },
                    Some(SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    })
                )
            ),
            acts_on: verb.acted_set().cloned(),
            settled_players: node.verb().and_then(group_movement_player).is_some(),
            performed: you_did(node).map(|step| step.verb.row().arrival().is_some()),
        })
    }

    /// CR 400.7j, 603.7c: what a trigger created after the step takes of it.
    /// The entry itself knows the zone the step alone put its objects in. The
    /// sets of the creator's text mean nothing in the trigger's.
    fn taken(&self) -> Option<Self> {
        self.verb?;
        let supply = self.supply.clone().map(|supply| Supply {
            home: match supply.home {
                Home::Reached(ZoneExpr::Battlefield) => Home::Stay,
                Home::Reached(ZoneExpr::Exile) => Home::Public,
                home => home,
            },
            ..supply
        });
        let performed = Err("reflexive trigger producer");
        Some(Self {
            supply,
            acts_on: None,
            searched: false,
            performed,
            ..self.clone()
        })
    }

    /// Whether a later step finds the live objects at `reached`, the one
    /// way the entry's set is written ([`Supply::live`]).
    pub(super) fn finds(&self, reached: Option<&ZoneExpr>) -> bool {
        self.supply
            .as_ref()
            .is_some_and(|supply| match &supply.home {
                Home::Stay => reached.is_none(),
                // CR 614.6: "put into a graveyard this way" leaves out what a
                // replacement sent elsewhere.
                Home::Public => matches!(
                    reached,
                    None | Some(ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. })
                ),
                Home::Reached(zone) => reached == Some(zone),
                Home::Hidden => false,
            })
    }

    /// CR 701.23a: whether players search their libraries in the step.
    pub(super) fn searched(&self) -> bool {
        self.searched
    }

    /// CR 608.2h: whether every object of the step was a permanent.
    pub(super) fn left_battlefield(&self) -> bool {
        self.left_battlefield
    }

    /// CR 400.7j: whether its objects are cards in a public zone.
    pub(super) fn left_cards(&self) -> bool {
        (self.supply.as_ref()).is_some_and(|supply| supply.home == Home::Public)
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

    /// CR 707.2: whether the one object of the step, a permanent or a card it
    /// left in view, has copiable values.
    pub(super) fn copied(&self, side: Option<Side>) -> bool {
        self.measured(side)
            && !matches!(
                self.verb(),
                Some(EvaluatedVerb::Counter | EvaluatedVerb::Play | EvaluatedVerb::CopyCard)
            )
            && (self.left_battlefield
                || (self.supply.as_ref()).is_some_and(|supply| supply.home != Home::Hidden))
    }

    /// CR 608.2h: whether a value can be read of the one object the step
    /// acted on, or, for `Became`, of what it made of it.
    pub(super) fn measured(&self, side: Option<Side>) -> bool {
        self.supply.as_ref().is_some_and(|supply| {
            supply.one
                && (supply.home != Home::Hidden || side == Some(Side::Was) && self.known_before)
        })
    }

    /// CR 608.2h: whether each of the step's objects keeps characteristics
    /// a reader sees, now or as last known.
    pub(super) fn shows_objects(&self) -> bool {
        self.moves || self.stay()
    }

    /// CR 608.2h: whether its objects are permanents it left where they were.
    pub(super) fn stay(&self) -> bool {
        (self.supply.as_ref()).is_some_and(|supply| supply.home == Home::Stay)
    }

    pub(super) fn verb(&self) -> Option<EvaluatedVerb> {
        self.verb
    }
}

impl Walk<'_, '_> {
    /// CR 603.7c: whether `set` is the objects this created trigger took.
    pub(super) fn takes(&self, set: &SetExpr) -> bool {
        set.kept_id().is_some_and(|id| {
            *set == SetExpr::kept(id)
                && (self.taken(id)).is_some_and(|entry| entry.objects.is_some())
        })
    }

    fn taken(&self, id: u32) -> Option<&TakenEntry> {
        self.names.taken.iter().find(|entry| entry.id == id)
    }

    /// CR 603.7c, 608.2h: whether `object` is the target this created
    /// trigger took from the stack, with the controller and mana value it
    /// had.
    pub(super) fn took_controller(&self, object: &Ref) -> bool {
        (self.names.taken.iter())
            .any(|entry| entry.controller && *object == Ref::kept(entry.id, StepRole::Objects))
    }

    /// CR 608.2c: whether an instruction reads an entry an earlier one of its
    /// own program saved, or follows one and reads what its trigger took.
    pub(super) fn joins(&self, node: &Node) -> bool {
        !matches!(node, Node::Delayed { .. })
            && past_reads(node).is_none_or(|reads| {
                (reads.iter().filter_map(|of| of.kept_id()))
                    .any(|id| self.names.begun || self.taken(id).is_none())
            })
    }

    /// CR 111.1, 603.7c: whether `node` names every pass of a token creation
    /// distributed over players, which only a created trigger takes.
    pub(super) fn gathers(&self, node: &Node) -> bool {
        node.kept().is_some()
            && node.verb().is_none()
            && !matches!(node.unnamed(), Node::If { .. } | Node::Optional { .. })
            && node.controller_creation().is_some()
    }

    pub(super) fn gathering(&mut self, node: &Node) -> Result<(), KirError> {
        let id = self.give(node)?;
        if self.joins(node) {
            self.member(node.unnamed(), false, false)?;
        } else {
            self.node(node.unnamed(), false)?;
        }
        if let Some(id) = id {
            let producer = self.saved(node);
            self.names.kept.push(KeptStep {
                id,
                producer,
                decision: None,
                pay: None,
                until: None,
                provable: Some(StepProducer {
                    supply: Some(Supply {
                        one: false,
                        home: Home::Stay,
                    }),
                    ..StepProducer::projection(StepRole::Objects)
                }),
            });
        }
        Ok(())
    }

    /// What a reader after `node` finds of it.
    fn saved(&self, node: &Node) -> Option<StepProducer> {
        let singles = Singles {
            kept: &|id| self.kept_one(id),
            var: &|var| self.single_vars.contains(&var),
        };
        StepProducer::of(node, singles, &|var| self.shown_vars.contains(&var))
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
    /// CR 400.7j: whether the step `id` left its cards in whichever public
    /// zone it took them to: a graveyard, or exile instead.
    pub(super) fn left_public(&self, id: u32) -> bool {
        let supply = self.producer(id).and_then(|step| step.supply.as_ref());
        supply.is_some_and(|supply| supply.home == Home::Public)
    }

    pub(super) fn producer(&self, id: u32) -> Option<&StepProducer> {
        match self.kept_step(id) {
            Some(step) => step.producer.as_ref(),
            None => self.taken(id)?.objects.as_ref(),
        }
    }

    /// CR 400.7j, 608.2c: "it", "those permanents": the live permanents an
    /// earlier step acted on where they were or put onto the battlefield.
    pub(super) fn earlier_permanents(&self, what: &SetExpr) -> bool {
        what.kept_id().is_some_and(|id| {
            let supply = self.producer(id).and_then(|step| step.supply.as_ref());
            // CR 608.2c: "a creature dealt damage this way" is some of them.
            let mut all = what.clone();
            if let SetExpr::Past { filter, .. } = &mut all {
                *filter = Pred::default();
            }
            supply.is_some_and(|supply| supply.permanents() && supply.live(id) == Some(all))
        })
    }

    /// The one permanent an earlier step left, or a created trigger took.
    pub(super) fn earlier_permanent(&self, object: &Ref) -> bool {
        let Ref::Past {
            of: Past::Step { id },
            role: StepRole::Objects,
            ..
        } = object
        else {
            return false;
        };
        (self.producer(*id).and_then(|step| step.supply.as_ref()))
            .is_some_and(|supply| supply.one && supply.permanents())
    }

    /// CR 400.7j, 608.2c: "that card", "those cards", "the nonland card": the
    /// cards an earlier step left in exile or in a graveyard, still there.
    pub(super) fn earlier_cards(&self, what: &SetExpr) -> bool {
        // CR 607.2a: nor are those the source's linked abilities exiled.
        if what.reads_links() || what.event_cards() {
            return true;
        }
        let SetExpr::Past { of, reached, .. } = what else {
            return false;
        };
        if let Past::Cost { term } = of {
            return self.env.paid.finds(*term);
        }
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
                of: Past::Step { id },
                reached: None,
                filter,
            } if filter.is_empty() => self.producer(*id),
            _ => None,
        }
    }

    /// CR 118.12: the payment saved as `id`.
    pub(super) fn kept_payment(&self, id: u32) -> Option<Box<Pay>> {
        self.kept_step(id)?.pay.clone()
    }

    /// CR 118.12: whether an `If` guards the decision saved as `id`.
    pub(super) fn kept_decision(&self, id: u32) -> Result<bool, KirError> {
        match self.kept_step(id).and_then(|step| step.decision) {
            Some(Ok(guarded)) => Ok(guarded),
            Some(Err(reason)) => unaudited(reason),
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
        // CR 603.7c: what the trigger took is there wherever its text is.
        if self.kept_step(id).is_none()
            && (role == StepRole::Objects || producer.roles.contains(&role))
        {
            return Ok(producer);
        }
        if self.member_steps {
            return scope("a player member reads an earlier step only as its result set");
        }
        if !self.direct_sequence_member
            || !(role == StepRole::Player && producer.searched) && !producer.roles.contains(&role)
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
        let final_followup = !in_control && last && matches!(node, Node::Reflexive { .. });
        // CR 603.7a: a condition may guard one delayed trigger.
        let delay =
            !in_control && (matches!(node, Node::Delayed { .. }) || node.guarded_delay().is_some());
        // CR 608.2c, 611.2c: a direct member may be a continuous instruction
        // over a battlefield query; later members read the set it captured.
        let own_until = match node {
            Node::Do(Verb::Continuous(Lasting {
                hold:
                    Fixed {
                        what:
                            SetExpr::Matching {
                                zone: ZoneExpr::Battlefield,
                                ..
                            },
                        until,
                    },
                ..
            })) if !in_control => Some(until),
            _ => None,
        };
        // CR 608.2c, 611.2c: a later member may be a continuous
        // instruction over the set that member captured
        // ("... Untap them. They gain haste ..."), lasting as
        // long. Core proves it at restore by that sibling effect.
        let reads_own_effect = !in_control
            && matches!(
                node,
                Node::Do(Verb::Continuous(Lasting { hold: Fixed { what, until }, .. }))
                    if what.kept_id().is_some_and(|id| *what == SetExpr::kept(id)
                        && self.kept_step(id).is_some_and(|step| step.until.as_ref() == Some(until)))
            );
        // CR 110.2a, 608.2f: the owner return still moves its whole set
        // in one event, and that set may be an earlier step's result.
        let owners = !in_control && node.returned_to_owners().is_some();
        // CR 608.2c: a member reads earlier steps directly or
        // through control bodies performed once (`control_body`,
        // a choice's body or option).
        let direct = final_followup
            || matches!(
                node,
                Node::Do(_)
                    | Node::If { .. }
                    | Node::Optional { .. }
                    | Node::Attempt { .. }
                    | Node::Pay(_)
                    | Node::Read { .. }
                    | Node::Choose { .. }
                    | Node::ForEach {
                        over: Domain::Players { .. },
                        ..
                    }
            )
            // CR 608.2c: a search for "up to that many".
            || node.searches()
            || node.performed_n_times()
            // CR 608.2c, 608.2f: "for each of those tokens".
            || matches!(node, Node::ForEach { over: Domain::Objects { set }, .. }
                if set.kept_id().is_some())
            || owners;
        // CR 608.2c: a repeat can also be the producer in a top-level sequence.
        let repeat = !in_control && node.repeated_flipper().is_some();
        // A single token distribution still performs once and may
        // read earlier results when it follows a direct action.
        let tokens = !in_control && node.distributes_tokens();
        // CR 106.4, 608.2c: mana joins the actions of its sequence.
        let mana = !in_control && matches!(node, Node::Do(Verb::AddMana { .. }));
        // CR 701.24c: so does a shuffle of cards into a library.
        let shuffled = !in_control
            && matches!(
                node,
                Node::Do(Verb::Move {
                    to: Destination::Library {
                        at: LibraryPlace::Shuffled { .. },
                        ..
                    },
                    ..
                })
            );
        let direct = std::mem::replace(&mut self.direct_sequence_member, direct);
        let checked = self.node(
            node,
            !(final_followup
                || delay
                || own_until.is_some()
                || reads_own_effect
                || repeat
                || tokens
                || owners
                || mana
                || shuffled),
        );
        self.direct_sequence_member = direct;
        checked?;
        if let Some(id) = kept
            && !self.scan
        {
            let producer = self.saved(node);
            let decided = crate::kir::decided_step(node);
            // CR 118.12, 121.2b: only a reader of the decision treats
            // the whole action as a cost. A draw in a reveal's consequence
            // is an effect, as is a draw no later instruction depends on.
            let decision = decided.map(|(step,path)| {
                if let Node::Optional {node:action,..} | Node::Attempt{node:action,..} = step
                    && action.any_node(&mut |n| matches!(n,Node::Do(Verb::Draw{..})))
                    && !matches!(action.unnamed(),Node::Do(Verb::Draw{player,..}) if !player.is_group()) {
                    Err("compound draw cost")
                } else {Ok(!path.is_empty() && !crate::kir::plays(step))}
            });
            if producer.is_none() && decision.is_none() {
                return scope(format!("the step named {id} saves nothing"));
            }
            let provable = producer.as_ref().and_then(StepProducer::taken);
            self.names.kept.push(KeptStep {
                provable,
                id,
                producer,
                decision,
                pay: match node {
                    Node::Pay(pay) => Some(Box::new(pay.clone())),
                    _ => None,
                },
                until: own_until.cloned(),
            });
        }
        Ok(())
    }
}
