//! Reference, binding, target-domain and player scoping for KIR nodes.
use super::*;

/// A read whose value can be absent when a step resolves (CR 608.2b, 608.2h).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum AbsentRead {
    Ref(Ref),
    EventMembers(EventObjectRole),
    Players(PlayerExpr),
}

pub(super) fn event_supplies(event: &EventPattern, role: EventPlayerRole) -> bool {
    event.supplies_player(role)
}

impl<'a, 'e> Walk<'a, 'e> {
    pub(super) fn target(&self, slot: u32) -> Result<&'e TargetSpec, KirError> {
        match self.env.targets.get(slot as usize) {
            Some(target) if target.slot == slot => Ok(target),
            _ => scope(format!("target slot {slot} is not announced")),
        }
    }

    // The permanent filter is checked at both target boundaries (CR 601.2c,
    // 608.2b). A disjunction that includes another type cannot prove creature.
    pub(super) fn creature_target(&self, slot: u32) -> Result<bool, KirError> {
        Ok(self.target(slot)?.is_creature())
    }

    // CR 208.3, 301.7b: an announced Vehicle has its own printed stats.
    pub(super) fn vehicle_target(&self, slot: u32) -> Result<bool, KirError> {
        Ok((self.target(slot)?.permanent()).is_some_and(Pred::only_vehicles))
    }

    // CR 109.2, 608.2b: one announced battlefield permanent, its filter
    // checked at both target boundaries.
    pub(super) fn permanent_target(&self, slot: u32) -> Result<bool, KirError> {
        Ok(self.target(slot)?.on_battlefield())
    }

    pub(super) fn unqualified_creature_target(&self, slot: u32) -> Result<bool, KirError> {
        Ok(self.target(slot)?.permanent() == Some(&Pred::creatures()))
    }

    /// The target group of a player expression that names one target.
    pub(super) fn player_target(
        &self,
        player: &PlayerExpr,
    ) -> Result<Option<&'e TargetSpec>, KirError> {
        player
            .target_slot()
            .map(|slot| self.target(slot))
            .transpose()
    }

    /// The player named is a target that may be any player (CR 102.1).
    pub(super) fn any_player_target(&self, player: &PlayerExpr) -> Result<bool, KirError> {
        Ok((self.player_target(player)?)
            .is_some_and(|target| target.players() == Some(&PlayerExpr::EachPlayer)))
    }

    /// CR 608.2h: the resolving frame records this target's current or
    /// last-known controller.
    pub(super) fn target_records_controller(&self, slot: u32) -> bool {
        self.target(slot).is_ok_and(TargetSpec::records_controller)
    }

    /// Filtered battlefield targets save current or last-known facts.
    pub(super) fn target_has_facts(&self, slot: u32) -> bool {
        self.permanent_target(slot) == Ok(true)
    }

    /// CR 608.2h: a read that measures an object of an earlier action says
    /// which side of the action it means; any other read has none. A scan
    /// does not know what a created trigger took.
    pub(super) fn sided(&self, reference: &Ref, measured: bool) -> Result<(), KirError> {
        match reference {
            Ref::Past { side, .. } if !self.scan && side.is_some() != measured => {
                kind("the side of an earlier action's object")
            }
            _ => Ok(()),
        }
    }

    fn names_target(&mut self, slot: u32, member: Option<u32>) {
        self.out.target_slots.insert(slot);
        self.out.target_uses.insert(TargetUse { slot, member });
    }

    /// CR 115.1: a step that acts on one pick of a group that can hold
    /// several says which, so none meant for all acts on the first alone.
    fn names_member(&self, slot: u32, member: Option<u32>) -> Result<(), KirError> {
        self.target(slot)?;
        let number = &self.env.targets[slot as usize].number;
        let most = number.fixed().map(|(_, most)| most);
        match member {
            None if number.is_several() => scope("one pick of a target group of several"),
            Some(member) if !number.is_several() || most.is_none_or(|most| member >= most) => {
                scope("a member the target group may not hold")
            }
            _ => Ok(()),
        }
    }

    /// Every pick of target group `slot`, as one set.
    pub(super) fn target_group(
        &mut self,
        slot: u32,
        kinds: &[RefKind],
        role: &'static str,
    ) -> Result<(), KirError> {
        if self.scan {
            // Group reads are not a reference to an individual member.
            self.names_target(slot, None);
            return Ok(());
        }
        self.names_target(slot, None);
        if !kinds.contains(&target_kind(self.target(slot)?)) {
            return kind(role);
        }
        Ok(())
    }

    pub(super) fn reference(&mut self, reference: &Ref) -> Result<RefKind, KirError> {
        if self.scan {
            self.reads.insert(*reference);
            match reference {
                Ref::Target { slot, member } => {
                    self.names_target(*slot, *member);
                }
                Ref::Past {
                    of: of @ (Past::Step { .. } | Past::Cost { .. }),
                    ..
                } => {
                    self.past_reads.insert(*of);
                }
                Ref::EventObject { .. } | Ref::EventPlayer { .. } => {
                    if let Some(found) = &mut self.event_subject {
                        *found = true;
                    }
                }
                Ref::BoundVar { id }
                | Ref::Answer {
                    of: Answered::Var { id },
                    ..
                } => {
                    self.bound_reads.insert(*id);
                }
                _ => {}
            }
            if let Some(reads) = &mut self.absent_reads {
                // Present for as long as the program resolves.
                if !matches!(
                    reference,
                    Ref::Source
                        | Ref::Grantor
                        | Ref::Controller { .. }
                        | Ref::ActivePlayer
                        | Ref::AnnouncedX
                        | Ref::DividedShare { .. }
                ) {
                    reads.insert(AbsentRead::Ref(*reference));
                }
            }
            if let Some(reads) = &mut self.event_reads {
                match reference {
                    Ref::EventObject { role } => {
                        reads.objects.insert(*role);
                    }
                    Ref::EventPlayer { role } => {
                        reads.players.insert(*role);
                    }
                    Ref::EventAmount => reads.amount = true,
                    Ref::EventStackObject => reads.stack = true,
                    _ => {}
                }
            }
            return Ok(RefKind::Object);
        }
        let found = match reference {
            Ref::Source if self.env.context == Context::Spell => {
                return unaudited("spell source as an object operand");
            }
            Ref::Source => RefKind::Object,
            Ref::Grantor if self.env.granted => RefKind::Object,
            Ref::Grantor => return scope("grantor outside a granted ability"),
            Ref::Recipient if self.recipient => RefKind::Object,
            // Read only by its enclosing per-recipient change.
            Ref::Recipient => return scope("recipient outside a per-recipient amount"),
            // Read only by the comparison of its own description.
            Ref::Described => return scope("the thing described outside its description"),
            // Read only through a per-player slot's filter ([`TargetSite`]).
            Ref::PickPlayer => return scope("pick player outside a per-player target filter"),
            Ref::ActivePlayer => RefKind::Player,
            // CR 601.2d, 608.2d: a slot's announced share, read only as the
            // amount of the damage hit dealt to, or the counters put on,
            // that slot's target.
            Ref::DividedShare { slot } => {
                self.target(*slot)?;
                if !self.env.divided || self.divided_hit != Some(*slot) {
                    return scope("divided share outside its slot's damage hit or counter part");
                }
                RefKind::Number
            }
            Ref::Controller { role } => {
                if *role != self.env.context.controller_role() {
                    return scope(format!(
                        "controller role {role:?} in a {:?} context",
                        self.env.context
                    ));
                }
                RefKind::Player
            }
            Ref::Target { slot, member } => {
                self.names_member(*slot, *member)?;
                self.names_target(*slot, *member);
                target_kind(self.target(*slot)?)
            }
            Ref::EventPlayer { role } => {
                let Some(event) = self
                    .env
                    .event
                    .filter(|_| self.env.context == Context::Triggered)
                else {
                    return scope("event player outside a triggered ability");
                };
                if !event_supplies(event, *role) {
                    return scope(format!("event has no {role:?}"));
                }
                self.out.event_player = true;
                RefKind::Player
            }
            Ref::EventStackObject => {
                if !self.targeting_event() && !self.cast_stack_event() {
                    return scope("event does not bind a stack object");
                }
                RefKind::StackObject
            }
            Ref::EventAmount => {
                let Some(event) = self
                    .env
                    .event
                    .filter(|_| self.env.context == Context::Triggered)
                else {
                    return scope("event amount outside a triggered ability");
                };
                if !event.supplies_amount(EventAmountRole::Occurrence) {
                    return scope("event carries no amount");
                }
                RefKind::Number
            }
            Ref::AnnouncedX => {
                if !self.env.announced_x {
                    return scope("X is not announced for this object");
                }
                self.out.announced_x = true;
                RefKind::Number
            }
            // CR 101.4: one of several answers is read by whose it is.
            Ref::Answer { of, by }
                if by.is_some()
                    != matches!(of, Answered::Var { id } if self.each_values.contains(id)) =>
            {
                return scope("an answer read by whose it is");
            }
            // CR 607.2d: the source keeps the answer.
            Ref::Answer {
                of: Answered::Kept { link },
                ..
            } => {
                self.reads_links = true;
                match self.env.links.kind(*link) {
                    Some(kind) => kind,
                    None => return scope(format!("the card chooses nothing as {link}")),
                }
            }
            // CR 608.2c-d: one answer has a kind of its own; what was picked
            // is read as a whole.
            Ref::BoundVar { id }
            | Ref::Answer {
                of: Answered::Var { id },
                ..
            } => {
                if let Ref::Answer { by: Some(by), .. } = reference {
                    let who = PlayerExpr::Is {
                        who: Ref::BoundVar { id: by.var() },
                    };
                    self.player(&who)?;
                }
                self.bound_reads.insert(*id);
                match self.bound.iter().rev().find(|(bound, _)| bound == id) {
                    Some((_, kind)) => *kind,
                    None => return scope(format!("variable {id} is not bound")),
                }
            }
            // CR 601.2h, 602.2b: a spell's or an activated ability's total
            // cost is paid before it resolves. When the cost records exactly
            // one object, the resolving invocation reads it, from last known
            // information once it has left (CR 608.2h). A trigger pays no
            // cost.
            Ref::Past {
                of: Past::Cost { term },
                role,
                ..
            } => {
                let removal_amount = *role == StepRole::Amount
                    && self.env.context == Context::Activated
                    && !self.env.granted
                    && self.env.chosen_counter_removal
                    && !self.env.paid.one(*term);
                if !removal_amount
                    && (self.env.context == Context::Triggered
                        || !self.env.paid.one(*term)
                        || self.env.chosen_counter_removal)
                {
                    return scope("invocation cost records no single object");
                }
                match role {
                    StepRole::Objects => RefKind::Object,
                    StepRole::Player => RefKind::Player,
                    StepRole::Amount => RefKind::Number,
                    StepRole::Excess | StepRole::ExcessToNamed => {
                        return scope("a cost deals no excess damage");
                    }
                }
            }
            Ref::ChosenOpponent => {
                let entering = self.env.context == Context::Triggered
                    && self.env.event == Some(&EventPattern::self_enters());
                if !(entering || self.env.context == Context::Spell)
                    || !self.env.cast_options.iter().any(|o| o.opponent)
                {
                    return scope("no opponent was chosen for this object's cast");
                }
                RefKind::Player
            }
            Ref::Past {
                of: Past::Linked { link: 1 },
                role: StepRole::Player,
                ..
            } => {
                self.reads_links = true;
                if !self.scan
                    && (!self.env.links.affected_player
                        || self.env.context != Context::Triggered
                        || self.env.granted)
                {
                    return scope("no linked player on this permanent");
                }
                RefKind::Player
            }
            Ref::Past {
                of: Past::Step { id },
                role,
                ..
            } => {
                self.kept_projection(*id, *role)?;
                match role {
                    StepRole::Objects => RefKind::Pool,
                    StepRole::Player => RefKind::Player,
                    StepRole::Amount | StepRole::Excess | StepRole::ExcessToNamed => {
                        RefKind::Number
                    }
                }
            }
            // CR 301.5f, 303.4m: a permanent's ability names the object its
            // source is attached to; a spell has no host.
            Ref::AttachedTo if self.env.context == Context::Spell => {
                return unaudited("spell host as an object operand");
            }
            Ref::AttachedTo => RefKind::Object,
            // CR 303.4m, 608.2h: whom the source enchants, or last did.
            Ref::AttachedPlayer if self.env.context == Context::Spell => {
                return scope("a spell enchants nobody");
            }
            Ref::AttachedPlayer => RefKind::Player,
            // CR 400.7f, 603.6e, 704.5m: an Aura's host-departure trigger
            // finds the card the Aura became in its owner's graveyard.
            Ref::Past {
                of: Past::Next { of: Next::Source },
                ..
            } if self.env.aura
                && self.env.context == Context::Triggered
                && self.env.event.is_some_and(|event| event.host_departs()) =>
            {
                RefKind::Object
            }
            // CR 400.7j: a cost's exile finds the card it exiled.
            Ref::Past {
                of: Past::Next { of: Next::Source },
                ..
            } if self.env.exiles_source
                && self.env.context == Context::Activated
                && self.env.source_zone == crate::FunctioningZone::Battlefield =>
            {
                RefKind::Object
            }
            Ref::Past {
                of: Past::Next { of: Next::Source },
                ..
            } => {
                return scope("source successor outside a departure that names it");
            }
            Ref::Past { .. } => return scope("one object of what names a set or a take"),
            Ref::EventObject { role } => {
                if self.env.event.is_none() || self.env.context != Context::Triggered {
                    return scope("event object outside a triggered ability");
                }
                let event = self.env.event.unwrap();
                if !event.supplies_object(*role) {
                    return scope(format!("event does not bind object {role:?}"));
                }
                if matches!(event, EventPattern::Grouped { .. })
                    && !event.supplies_battlefield_object(*role)
                {
                    RefKind::StackOrBattlefield
                } else {
                    RefKind::Object
                }
            }
        };
        Ok(found)
    }

    pub(super) fn expect(
        &mut self,
        reference: &Ref,
        wanted: &[RefKind],
        operand: &str,
    ) -> Result<RefKind, KirError> {
        let found = self.reference(reference)?;
        if self.scan || wanted.contains(&found) {
            Ok(found)
        } else if found == RefKind::Pool
            && wanted.contains(&RefKind::Object)
            && match reference {
                Ref::BoundVar { id } => self.single_vars.contains(id),
                Ref::Past {
                    of: Past::Step { id },
                    side: side @ Some(_),
                    ..
                } => (self.producer(*id)).is_some_and(|step| step.measured(*side)),
                _ => false,
            }
        {
            // CR 608.2d, 608.2h: the one object an enclosing choice picked or
            // an earlier step acted on, if any.
            Ok(RefKind::Object)
        } else {
            kind(format!("{operand} is a {found:?}"))
        }
    }

    /// CR 115.1, 603.2: a triggered ability whose event is a stack object
    /// targeting a permanent supplies that stack object.
    pub(super) fn targeting_event(&self) -> bool {
        self.env.context == Context::Triggered
            && self.env.event.is_some_and(|event| {
                event
                    .alternatives()
                    .all(|branch| matches!(branch, EventPattern::BecomesTarget { .. }))
            })
    }

    pub(super) fn cast_stack_event(&self) -> bool {
        self.env.context == Context::Triggered
            && self.env.event.is_some_and(|event| {
                event.alternatives().all(|branch| {
                    matches!(
                        branch,
                        EventPattern::Cast { .. } | EventPattern::ManaSpent { .. }
                    )
                })
            })
    }

    /// CR 608.2b: a compound operand can retain a value or recipients
    /// without one of its inputs. Scan it in isolation with the same walk
    /// as target_slots so a read elsewhere cannot mask a partial read.
    pub(super) fn partial_operand(
        &self,
        read: impl FnOnce(&mut Self) -> Result<(), KirError>,
    ) -> Result<(), KirError> {
        if let Some(target) = self.required_target {
            let mut part = Self::scan(self.env, None);
            read(&mut part)?;
            if part.out.target_uses.contains(&target) {
                return unaudited("optional target inside a compound operand");
            }
        }
        Ok(())
    }

    pub(super) fn player(&mut self, player: &PlayerExpr) -> Result<(), KirError> {
        // CR 115.4, 608.2h: one target of either sort, read both ways.
        if let Some(slot) = player.target_or_controller_slot() {
            return self
                .expect(
                    &Ref::target(slot),
                    &[RefKind::Entity],
                    "player or permanent",
                )
                .map(drop);
        }
        if matches!(player, PlayerExpr::Union { .. } | PlayerExpr::Where { .. }) {
            self.partial_operand(|part| part.player(player))?;
        }
        match player {
            PlayerExpr::Is { who } => self
                .expect(who, &[RefKind::Player, RefKind::Players], "player")
                .map(drop),
            PlayerExpr::ControllerOf { object } if self.took_controller(object) => Ok(()),
            PlayerExpr::ControllerOf { object } => self
                .expect(
                    object,
                    &[
                        RefKind::Object,
                        RefKind::StackObject,
                        RefKind::StackOrBattlefield,
                    ],
                    "controlled object",
                )
                .map(drop),
            PlayerExpr::OwnerOf { object } => self
                .expect(
                    object,
                    &[
                        RefKind::Object,
                        RefKind::StackObject,
                        RefKind::StackOrBattlefield,
                    ],
                    "owned object",
                )
                .map(drop),
            PlayerExpr::EachPlayer => Ok(()),
            PlayerExpr::Targets { slot } => self.target_group(*slot, &[RefKind::Player], "player"),
            PlayerExpr::OpponentsOf { player } => self.single_player(player),
            PlayerExpr::Union { members } => {
                if members.is_empty() {
                    return kind("empty union of players");
                }
                members.iter().try_for_each(|player| self.player(player))
            }
            PlayerExpr::Where {
                players,
                var,
                condition,
            } => {
                // A filtered measure can match no player.
                if let Some(reads) = &mut self.absent_reads {
                    reads.insert(AbsentRead::Players(player.clone()));
                }
                self.player(players)?;
                self.bind(*var, RefKind::Player)?;
                self.filter_members.push(*var);
                let outer_filter = std::mem::replace(&mut self.player_filter, true);
                let result = self.condition(condition);
                self.player_filter = outer_filter;
                self.filter_members.pop();
                self.bound.pop();
                result
            }
        }
    }

    pub(super) fn single_player(&mut self, player: &PlayerExpr) -> Result<(), KirError> {
        if player.is_group() {
            return kind("one player required");
        }
        self.player(player)
    }

    /// Whether `player` is one the trigger's event names. A scan, which knows
    /// no event, takes every such reference.
    pub(super) fn supplies_event_player(&self, player: &PlayerExpr) -> bool {
        matches!(player, PlayerExpr::Is { who: Ref::EventPlayer { role } }
            if self.scan || self.env.event.is_some_and(|event| event_supplies(event, *role)))
    }

    /// Bind `var` over a body. The one scope rule for every binder: an id
    /// already bound by an enclosing node is rejected, so no variable
    /// shadows another, while siblings may reuse an id once its scope has
    /// been popped.
    pub(super) fn bind(&mut self, var: u32, kind: RefKind) -> Result<(), KirError> {
        if self.bound.iter().any(|(bound, _)| *bound == var) {
            return scope(format!("variable {var} is already bound"));
        }
        self.bound.push((var, kind));
        Ok(())
    }

    /// What a later step may know of the objects `var` names: whether they
    /// are at most one, and whether every player saw them.
    pub(super) fn pick(&mut self, var: u32, single: bool, shown: bool) {
        for (known, vars) in [
            (single, &mut self.single_vars),
            (shown, &mut self.shown_vars),
        ] {
            if known {
                vars.insert(var);
            } else {
                vars.remove(&var);
            }
        }
    }

    /// What an enclosing choice or count took as `id`, when it took cards.
    pub(super) fn card_pool(&self, id: u32) -> Option<&CardPool> {
        self.card_pools.iter().rev().find(|pool| pool.var == id)
    }

    /// The one player's library or hand that `id` shows cards of.
    pub(super) fn inspected_zone(&self, id: u32) -> Option<&InspectedZone> {
        (self.inspected_zones.iter().rev()).find(|zone| zone.var == id)
    }

    /// CR 608.2d: only a battlefield selection proves that every
    /// member of a bound pool is a permanent.
    pub(super) fn chosen_permanents(&self, what: &SetExpr) -> bool {
        match what {
            SetExpr::Pool {
                pool: Ref::BoundVar { id },
            } => self.permanent_choices.iter().any(|(var, ..)| var == id),
            SetExpr::One { object } => self.chosen_permanent(object),
            _ => false,
        }
    }

    /// CR 608.2c-d: the one permanent an enclosing choice or loop is at.
    pub(super) fn chosen_permanent(&self, object: &Ref) -> bool {
        matches!(object, Ref::BoundVar { id }
            if (self.permanent_choices.iter()).any(|(var, _, one)| var == id && *one))
    }

    /// CR 608.2c, 608.2h: the battlefield snapshot of the enclosing
    /// [`Node::BindObjects`], never a graveyard one, or the permanents an
    /// earlier step acted on or put there.
    pub(super) fn counted_permanents(&self, what: &SetExpr) -> bool {
        matches!(what, SetExpr::Pool { pool: Ref::BoundVar { id } }
            if self.counted_pool == Some(*id) && self.card_pool(*id).is_none())
            || self.earlier_permanents(what)
    }

    /// CR 109.2, 608.2d, 701.15a: a pool chosen from among creatures.
    pub(super) fn chosen_creatures(&self, what: &SetExpr) -> bool {
        matches!(what, SetExpr::Pool { pool: Ref::BoundVar { id } }
        if self.permanent_choices.iter().any(|(var, set, _)| {
            var == id && matches!(set, SetExpr::Matching { filter, .. } if filter.only_creatures())
        }))
    }

    /// The variable kind supplied by the enclosing binder.
    pub(super) fn bound_kind(&self, id: u32) -> Option<RefKind> {
        self.bound
            .iter()
            .rev()
            .find(|(var, _)| *var == id)
            .map(|(_, kind)| *kind)
    }

    pub(super) fn bound_player(&self, id: u32) -> bool {
        (self.bound.iter().rev())
            .find(|(var, _)| *var == id)
            .is_some_and(|(_, kind)| *kind == RefKind::Player)
    }
}

/// What a pick of this group is.
fn target_kind(target: &TargetSpec) -> RefKind {
    match target.route() {
        Some(TargetRoute::Object) | None => RefKind::Object,
        Some(TargetRoute::Entity) => RefKind::Entity,
        Some(TargetRoute::Player) => RefKind::Player,
        Some(TargetRoute::Stack) => RefKind::StackObject,
        Some(TargetRoute::StackOrBattlefield) => RefKind::StackOrBattlefield,
    }
}
