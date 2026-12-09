//! Check slots after the shared scope and sort walk.
use super::*;

impl Walk<'_, '_> {
    pub(super) fn check_signature(
        &self,
        signature: &'static VerbSignature,
        operands: Evaluated<'_>,
    ) -> Result<Tiers, KirError> {
        for (slot, class) in operands.classes(signature) {
            slot.check_class(class)?;
        }
        if let Some(amount) = operands.amount() {
            self.audit_quantity(amount)?;
        }
        match operands {
            Evaluated::PlayerAmount { player, amount }
                if signature.verb == EvaluatedVerb::AdditionalLandPlays =>
            {
                if *player != PlayerExpr::you(self.env.context)
                    || !amount.as_fixed().is_some_and(|n| *n > Quantity::zero())
                {
                    return unaudited("additional land-play allowance");
                }
                Ok(Tiers::EXECUTES)
            }
            Evaluated::PlayerAmount { player, amount } => {
                self.audit_evaluated_player(player)?;
                self.player_amount_tiers(signature.verb, player, amount)
            }
            Evaluated::Discard {
                player,
                amount,
                random,
                what,
            } => {
                self.audit_evaluated_player(player)?;
                if random && amount.is_none() && what.is_none() {
                    return kind("random discard requires a count");
                }
                // CR 701.9b: only cards an inspection or choice of this
                // resolution bound are discarded by name.
                if let Some(what) = what {
                    if random {
                        return kind("discard of named cards is not random");
                    }
                    if amount.is_some() {
                        return kind("discard of named cards takes no count");
                    }
                    if !matches!(what, SetExpr::Revealed { .. }) {
                        return unaudited("discarded set");
                    }
                }
                Ok(Tiers::SEARCH_HOSTING)
            }
            Evaluated::Damage { source, hits } => self.audit_evaluated_damage(source, hits),
            // CR 122.6, 608.2c: the placement is as hosted as its least
            // hosted part.
            Evaluated::Counters { parts } => {
                let mut tiers = Tiers::HOSTING;
                for CounterPart {
                    on,
                    counter,
                    amount,
                } in parts
                {
                    self.audit_quantity(amount)?;
                    tiers = tiers.meet(self.audit_evaluated_counters(on, counter, amount)?);
                }
                Ok(tiers)
            }
            // CR 701.34a: the chosen permanents and players (both bound by
            // enclosing choices) get a fixed number more of each kind.
            Evaluated::ExistingCounters { amount, .. } => {
                if amount.as_fixed().is_none() {
                    return unaudited("existing counter amount");
                }
                Ok(Tiers::EXECUTES)
            }
            Evaluated::Sacrifice {
                player,
                count,
                what,
                greatest_power,
            } => self.audit_evaluated_sacrifice(&operands, player, count, what, greatest_power),
            Evaluated::Tokens {
                controller,
                count,
                token,
                ..
            } => self.audit_evaluated_tokens(controller, count, token),
            Evaluated::Move { what, to } => self.audit_move(what, to),
            // CR 702.26b: the same battlefield permanent operands as a tap.
            Evaluated::TapStatus { what, .. } | Evaluated::PhaseOut { what } => {
                self.check_tap_status(what)?;
                Ok(Tiers::EXECUTES)
            }
            Evaluated::Destroy {
                what,
                regeneration_forbidden,
            } => self.audit_destroy(what, regeneration_forbidden),
            Evaluated::Counter { what } => {
                self.audit_counter(what)?;
                Ok(Tiers::EXECUTES)
            }
            // CR 611.2a-b, 400.7: the permission names only the exact exiled
            // successors of an earlier step and lasts through a stated turn,
            // until a stated step of the controller's, while that card
            // remains exiled, or for as long as a bound on
            // the source or its controller holds.
            Evaluated::GrantPlay {
                what,
                action,
                until,
            } => {
                let exile = matches!(
                    what,
                    SetExpr::LiveResult {
                        zone: ResultZone::Exile,
                        ..
                    }
                ) && match until {
                    Until::EndOfTurn | Until::EndOfControllerNextTurn | Until::Indefinite => true,
                    // CR 500.4: only the steps a card names. A main phase or
                    // combat step raises its own questions (CR 500.5a, extra
                    // combat phases) and waits for a card.
                    Until::ControllerNextStep { step } => {
                        if !matches!(step, BeginningStep::Upkeep | BeginningStep::End) {
                            return unaudited("play permission until a step no card names");
                        }
                        true
                    }
                    Until::AsLongAs { cond } => {
                        self.audit_play_permission_bound(cond)?;
                        true
                    }
                    _ => false,
                };
                let graveyard = *until == Until::EndOfTurn
                    && match what {
                        SetExpr::One {
                            object: Ref::Target { slot },
                        } => matches!(
                            self.domain(*slot)?,
                            TargetDomain::OwnGraveyardCard | TargetDomain::OwnGraveyardCreatureCard
                        ),
                        SetExpr::Matching {
                            zone: ZoneExpr::Graveyard { of },
                            filter,
                        } if of.is_you() && action == PlayAction::Cast => {
                            Self::audited_filter(&ZoneExpr::Graveyards, filter)?;
                            true
                        }
                        _ => false,
                    };
                if !exile && !graveyard {
                    return unaudited("play permission subject or duration");
                }
                Ok(Tiers::EXECUTES)
            }
            // CR 608.2g, 400.7: the cards are the live exiled results of an
            // earlier step, an announced target, the controller's own hand or
            // graveyard, or a linked pool; each is read as it is offered.
            // Only a cast without paying the mana cost is executed so far.
            Evaluated::Play {
                without_mana_cost: false,
                ..
            } => unaudited("resolution cast paying its mana cost"),
            Evaluated::Play { what, .. } => {
                let admitted = match what {
                    SetExpr::LiveResult { zone, .. } => *zone == ResultZone::Exile,
                    SetExpr::One {
                        object: Ref::Target { .. },
                    }
                    | SetExpr::Targets { .. } => true,
                    SetExpr::Matching {
                        zone: ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of },
                        filter,
                    } => of.is_you() && Self::audited_filter(&ZoneExpr::Graveyards, filter).is_ok(),
                    SetExpr::Pool { .. } | SetExpr::One { .. } => true,
                    SetExpr::Matching { .. }
                    | SetExpr::Revealed { .. }
                    | SetExpr::Captured {}
                    | SetExpr::LinkedExile {}
                    | SetExpr::EventMembers { .. }
                    | SetExpr::Result { .. }
                    | SetExpr::Union { .. } => false,
                };
                if !admitted {
                    return unaudited("resolution cast subject");
                }
                Ok(Tiers::EXECUTES)
            }
            // CR 707.12: the cards an earlier exile of this instruction
            // moved, or the source's linked exile, a fixed number of times.
            Evaluated::CopyCard { what, count } => {
                let exiled = match what {
                    SetExpr::LiveResult { zone, .. } => *zone == ResultZone::Exile,
                    SetExpr::LinkedExile {} => true,
                    _ => false,
                };
                if !exiled || count.as_fixed().is_none() {
                    return unaudited("card copy subject or count");
                }
                Ok(Tiers::EXECUTES)
            }
            Evaluated::Shuffle { player } => {
                self.audit_shuffle(player)?;
                Ok(Tiers::EXECUTES)
            }
            Evaluated::Search { player, search } => {
                self.audit_search(player, search)?;
                Ok(Tiers::EXECUTES)
            }
            Evaluated::PartitionLibrary { player, amount, .. } => {
                self.audit_look(player, amount)?;
                Ok(Tiers::EXECUTES)
            }
            // CR 701.27a,f: a permanent's own ability transforms that permanent.
            Evaluated::ChangeFace {
                what: Ref::Source,
                change: FaceChange::OtherPrintedFace,
            } if matches!(self.env.context, Context::Activated | Context::Triggered) => {
                Ok(Tiers::EXECUTES)
            }
            Evaluated::ChangeFace { .. } => unaudited("face change operand"),
        }
    }

    /// CR 107.1, 107.1b, 608.2h: a quantity the evaluator reads once when the
    /// step is performed. Arithmetic stays signed; the verb applies its
    /// quantity rule at use.
    fn audit_quantity(&self, amount: &Amount) -> Result<(), KirError> {
        match amount {
            Amount::Fixed { value } if value.is_negative() => kind("negative quantity"),
            Amount::Fixed { .. } | Amount::Var { .. } => Ok(()),
            // CR 701.38b: a word's tally, bound and ranged by `amount`.
            Amount::Votes { .. } => Ok(()),
            Amount::Count {
                set: SetExpr::Result { .. },
            } => Ok(()),
            Amount::Count {
                set:
                    SetExpr::Pool {
                        pool: Ref::StepResult { .. },
                    },
            } => Ok(()),
            Amount::Count { set } if self.audit_control_set(set).is_ok() => Ok(()),
            Amount::Count { set } => self.audit_counted_set(set),
            Amount::Greatest {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                ..
            } => self.audited_relative_filter(filter),
            Amount::CountersOn {
                object:
                    Ref::Source
                    | Ref::EventObject { .. }
                    | Ref::CostResult { .. }
                    | Ref::BoundVar { .. },
                counter,
            } if counter.as_ref().is_none_or(CounterKind::admitted) => Ok(()),
            // CR 113.7a, 608.2h: a granted ability's grantor, read as it is
            // now or from the facts its stack entry recorded.
            Amount::CountersOn {
                object: Ref::Grantor,
                counter,
            } if self.env.granted && counter.as_ref().is_none_or(CounterKind::admitted) => Ok(()),
            Amount::CountersOn {
                object: Ref::Target { slot },
                counter,
            } if matches!(
                self.domain(*slot)?,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            ) && counter.as_ref().is_none_or(CounterKind::admitted) =>
            {
                Ok(())
            }
            Amount::StatOf {
                object:
                    Ref::Source
                    | Ref::Target { .. }
                    | Ref::EventObject { .. }
                    | Ref::BoundVar { .. }
                    | Ref::CostResult { .. }
                    | Ref::StepResult {
                        role: StepRole::Objects,
                        ..
                    },
                ..
            } => Ok(()),
            // CR 105.2, 608.2h: the colours of one event object, which the
            // program walk admits only for a public appearance.
            Amount::Distinct {
                set:
                    SetExpr::One {
                        object: Ref::EventObject { .. },
                    },
                characteristic: DistinctCharacteristic::Color,
            } => Ok(()),
            // CR 105.2, 608.2h: the colours among the permanents a
            // battlefield set matches, read as the step is performed.
            Amount::Distinct {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                characteristic: DistinctCharacteristic::Color,
            } => self.audited_relative_filter(filter),
            Amount::LifeOf { player } if Self::evaluated_singleton(player) => {
                self.audit_evaluated_player(player)
            }
            Amount::Times { factor, of } if *factor >= Quantity::from(1) => self.audit_quantity(of),
            // CR 107.1a: half of an evaluated number, rounded as printed.
            Amount::Half { of, .. } => self.audit_quantity(of),
            Amount::Sum { terms } if terms.len() >= 2 => {
                terms.iter().try_for_each(|term| self.audit_quantity(term))
            }
            Amount::Difference {
                minuend,
                subtrahend,
            } => {
                self.audit_quantity(minuend)?;
                self.audit_quantity(subtrahend)
            }
            Amount::History { .. } => Ok(()),
            Amount::CountPlayers { players } => self.audit_evaluated_player(players),
            amount => self.audit_verb_amount(amount),
        }
    }

    /// CR 608.2h, 109.5: a counted battlefield set relative to one denoted
    /// player, the controller's graveyard or hand size, or an audited set.
    fn audit_counted_set(&self, set: &SetExpr) -> Result<(), KirError> {
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.audited_relative_filter(filter),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } if Self::evaluated_singleton(of) => {
                self.audit_evaluated_player(of)?;
                Self::audited_filter(&ZoneExpr::Graveyards, filter)
            }
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if Self::evaluated_singleton(of) && filter.is_empty() => {
                self.audit_evaluated_player(of)
            }
            _ => self.audit_verb_count(set),
        }
    }

    /// The battlefield atoms the evaluator reads, where a controller may be
    /// any singleton player expression it can denote.
    pub(super) fn audited_relative_filter(&self, filter: &Pred) -> Result<(), KirError> {
        let mut rest = Vec::new();
        for atom in &filter.0 {
            match atom {
                Atom::ControlledBy { player } if Self::evaluated_singleton(player) => {}
                Atom::IsNot {
                    object: Ref::Source,
                } => {}
                atom => rest.push(atom.clone()),
            }
        }
        Self::audit_set_filter(&ZoneExpr::Battlefield, &Pred(rest), true, &self.bound)
    }

    /// A player expression that denotes at most one player when read.
    pub(super) fn evaluated_singleton(player: &PlayerExpr) -> bool {
        match player {
            PlayerExpr::Is { who } => matches!(
                who,
                Ref::Controller { .. }
                    | Ref::Target { .. }
                    | Ref::EventPlayer { .. }
                    | Ref::BoundVar { .. }
            ),
            PlayerExpr::ControllerOf { object } | PlayerExpr::OwnerOf { object } => matches!(
                object,
                Ref::Source
                    | Ref::Grantor
                    | Ref::EventObject { .. }
                    | Ref::BoundVar { .. }
                    | Ref::Target { .. }
                    | Ref::CostResult { .. }
            ),
            PlayerExpr::Where { players, .. } => Self::evaluated_singleton(players),
            PlayerExpr::Union { members } => {
                matches!(members.as_slice(), [player] if Self::evaluated_singleton(player))
            }
            PlayerExpr::OpponentsOf { .. } | PlayerExpr::EachPlayer => false,
        }
    }

    pub(super) fn audit_evaluated_player(&self, player: &PlayerExpr) -> Result<(), KirError> {
        match player {
            PlayerExpr::OpponentsOf { player }
            | PlayerExpr::Where {
                players: player, ..
            } => self.audit_evaluated_player(player),
            PlayerExpr::Union { members } => members
                .iter()
                .try_for_each(|player| self.audit_evaluated_player(player)),
            PlayerExpr::OwnerOf { object } | PlayerExpr::ControllerOf { object } => match object {
                Ref::Source
                | Ref::EventObject { .. }
                | Ref::BoundVar { .. }
                | Ref::CostResult { .. } => Ok(()),
                // CR 113.7a, 608.2h: a granted ability's stack entry records
                // the grantor's facts when it is put on the stack; the
                // relation reads the grantor as it is now, or those facts.
                Ref::Grantor if self.env.granted => Ok(()),
                Ref::Target { slot }
                    if !matches!(
                        self.domain(*slot)?,
                        TargetDomain::Stack { .. } | TargetDomain::StackOrBattlefield
                    ) =>
                {
                    Ok(())
                }
                _ => unaudited("player relation without object facts"),
            },
            PlayerExpr::Is {
                who: Ref::ActivePlayer,
            } => unaudited("active_player"),
            _ => Ok(()),
        }
    }

    fn player_amount_tiers(
        &self,
        verb: EvaluatedVerb,
        player: &PlayerExpr,
        amount: &Amount,
    ) -> Result<Tiers, KirError> {
        // CR 121.2: the old lowering emitted two single draws for a fixed
        // count of two. The sequence still commits each attempt on its own.
        if let Some(fixed) = amount.as_fixed() {
            let target = self.player_target(player)? == Some(&TargetDomain::AnyPlayer);
            match verb {
                EvaluatedVerb::Draw if amount.is_reviewed_fixed_draw() => {
                    if player.is_you() {
                        return Ok(Tiers::ALL);
                    }
                    if target {
                        return Ok(Tiers::HOSTING);
                    }
                }
                EvaluatedVerb::GainLife | EvaluatedVerb::LoseLife if *fixed > Quantity::zero() => {
                    if player.is_you() {
                        return Ok(Tiers::ALL);
                    }
                    if target {
                        return Ok(Tiers::ALL);
                    }
                }
                _ => {}
            }
        }
        Ok(Tiers::EXECUTES)
    }

    /// CR 120.1-120.3, 608.2b, 608.2h: the source deals damage to every
    /// recipient in one event. A recipient that is not a player, planeswalker
    /// or creature cannot be dealt damage.
    fn audit_evaluated_damage(&self, source: &Ref, hits: &[DamageHit]) -> Result<Tiers, KirError> {
        if hits.is_empty() {
            return kind("empty damage hits");
        }
        let mut tiers = Tiers::SEARCH_HOSTING;
        for DamageHit { to, amount } in hits {
            self.audit_quantity(amount)?;
            self.audit_damage_source(source, amount)?;
            if to.is_empty() {
                return kind("empty damage recipients");
            }
            for part in to {
                self.audit_damage_part(part)?;
            }
            // CR 115.3: every hit must be a reviewed directed path for the
            // step to keep Search and Hosting.
            if !self.reviewed_damage_hit(source, to, amount)? {
                tiers = Tiers::EXECUTES;
            }
        }
        Ok(tiers)
    }

    fn reviewed_damage_hit(
        &self,
        source: &Ref,
        to: &[DamageTo],
        amount: &Amount,
    ) -> Result<bool, KirError> {
        if *source != Ref::Source || !amount.as_fixed().is_some_and(|n| *n >= Quantity::from(1)) {
            return Ok(false);
        }
        Ok(match to {
            [
                DamageTo::Ref {
                    who: Ref::Target { slot },
                },
            ] => self.reviewed_damage_target(*slot)?,
            [
                DamageTo::Ref {
                    who:
                        Ref::Controller { .. }
                        | Ref::EventPlayer {
                            role: EventPlayerRole::ActivatingPlayer,
                        },
                },
            ] => true,
            _ => false,
        })
    }

    fn audit_damage_source(&self, source: &Ref, amount: &Amount) -> Result<(), KirError> {
        match source {
            Ref::Source | Ref::BoundVar { .. } => {}
            Ref::Target { slot } if self.creature_target(*slot)? => {}
            // CR 120.1: any permanent can deal damage ("Destroy target
            // artifact. That artifact deals damage ..."). CR 208.3: a
            // noncreature has no power or toughness, so only a creature
            // target proves a read of its own.
            Ref::Target { slot }
                if matches!(
                    self.domain(*slot)?,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                ) =>
            {
                if let Amount::StatOf {
                    object: Ref::Target { slot: read },
                    stat: Stat::Power | Stat::Toughness,
                } = amount
                    && read == slot
                {
                    return unaudited("noncreature target's power or toughness");
                }
            }
            Ref::EventObject { .. } => {
                // An entry can name a noncreature. Only a creature predicate
                // proves a power read of the entering object.
                if let Amount::StatOf {
                    object: Ref::EventObject { .. },
                    stat: Stat::Power,
                } = amount
                {
                    let event = self.env.event.ok_or_else(|| {
                        KirError::Scope("event object damage without event".into())
                    })?;
                    if matches!(event.pattern(), EventPattern::Enters { object }
                        if !object.0.contains(&Atom::Type { kind: CardKind::Creature }))
                    {
                        return unaudited("entered creature's power");
                    }
                }
            }
            _ => return unaudited("damage source"),
        }
        Ok(())
    }

    /// The target domains whose directed-damage path earned Search and Hosting.
    fn reviewed_damage_target(&self, slot: u32) -> Result<bool, KirError> {
        Ok(self.creature_target(slot)?
            || self.creature_or_planeswalker_filter(slot)?
            || matches!(
                self.domain(slot)?,
                TargetDomain::AnyDamageTarget
                    | TargetDomain::OpponentPlayer
                    | TargetDomain::PlayerOrPlaneswalker
            ))
    }

    /// A filtered permanent target restricted to creatures and planeswalkers.
    fn creature_or_planeswalker_filter(&self, slot: u32) -> Result<bool, KirError> {
        Ok(matches!(
            self.domain(slot)?,
            TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
        ) && self.env.targets[slot as usize]
            .filter
            .as_ref()
            .is_some_and(|filter| {
                filter.types.contains(&CardKind::Planeswalker)
                    && filter
                        .types
                        .iter()
                        .all(|kind| matches!(kind, CardKind::Creature | CardKind::Planeswalker))
            }))
    }

    fn audit_damage_part(&self, part: &DamageTo) -> Result<(), KirError> {
        match part {
            DamageTo::Ref { who } => self.audit_damage_ref(who),
            DamageTo::Players { players } => self.audit_evaluated_player(players),
            DamageTo::Objects { set } => match set {
                SetExpr::One { object } => self.audit_damage_ref(object),
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } if damageable_set(filter) => self.audited_relative_filter(filter),
                SetExpr::Pool {
                    pool: Ref::BoundVar { .. } | Ref::StepResult { .. },
                } => Ok(()),
                // CR 120.2: one object part of a hit can join sets of
                // different shapes; each must be a damage recipient set.
                SetExpr::Union { parts } => parts.iter().try_for_each(|set| {
                    self.audit_damage_part(&DamageTo::Objects { set: set.clone() })
                }),
                _ => unaudited("set damage recipient"),
            },
        }
    }

    fn audit_damage_ref(&self, who: &Ref) -> Result<(), KirError> {
        match who {
            Ref::Target { slot } => {
                if self.reviewed_damage_target(*slot)?
                    || self.creature_target(*slot)?
                    || self.domain(*slot)? == &TargetDomain::AnyPlayer
                {
                    Ok(())
                } else {
                    unaudited("damage target domain")
                }
            }
            // CR 120.1, 608.2c: a step or cost result is a recipient only as
            // the player who acted, or the one object a cost sacrificed;
            // an amount or a step's object set names no recipient.
            Ref::Source
            | Ref::AttachedTo
            | Ref::Controller { .. }
            | Ref::EventPlayer { .. }
            | Ref::EventObject { .. }
            | Ref::BoundVar { .. }
            | Ref::StepResult {
                role: StepRole::Player,
                ..
            }
            | Ref::CostResult {
                role: StepRole::Player | StepRole::Objects,
            } => Ok(()),
            _ => unaudited("damage recipient"),
        }
    }

    /// CR 122.1, 122.6: every recipient gets the same number of counters in
    /// one placement.
    fn audit_evaluated_counters(
        &self,
        on: &SetExpr,
        counter: &CounterKind,
        amount: &Amount,
    ) -> Result<Tiers, KirError> {
        if !counter.admitted() {
            return unaudited("verb");
        }
        match on {
            SetExpr::One { object } => match object {
                Ref::Source
                | Ref::AttachedTo
                | Ref::EventObject { .. }
                | Ref::BoundVar { .. }
                | Ref::CostResult { .. } => {}
                Ref::Target { slot } => self.audit_counter_target_domain(*slot)?,
                _ => return unaudited("counter recipient"),
            },
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.audited_relative_filter(filter)?,
            SetExpr::Pool {
                pool: Ref::BoundVar { .. } | Ref::StepResult { .. },
            } => {}
            SetExpr::LiveResult {
                zone: ResultZone::Battlefield,
                ..
            } => {}
            SetExpr::EventMembers { role } => self.event_members(*role)?,
            // CR 608.2b, 608.2f: one placement on each legal target of the
            // counted occurrence.
            SetExpr::Targets { slots } => {
                for slot in slots {
                    self.audit_counter_target_domain(*slot)?;
                }
            }
            _ => return unaudited("counter recipient"),
        }
        let fixed = amount.as_fixed().is_some_and(|n| *n >= Quantity::from(1));
        if *counter == CounterKind::PlusOnePlusOne && fixed {
            if *on == SetExpr::source() {
                return Ok(Tiers::HOSTING);
            }
            if let SetExpr::One {
                object: Ref::Target { slot },
            } = on
                && self.creature_target(*slot)?
            {
                return Ok(Tiers::HOSTING);
            }
        }
        Ok(Tiers::EXECUTES)
    }

    /// CR 122.1, 122.1a-b, 208.3: counters can be placed on any permanent the
    /// target domain admits. P/T and keyword counters act while their meaning applies.
    fn audit_counter_target_domain(&self, slot: u32) -> Result<(), KirError> {
        match self.domain(slot)? {
            TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent => {
                Ok(())
            }
            _ => unaudited("counter target domain"),
        }
    }

    /// CR 701.21a: one designated permanent, or each denoted player's choice
    /// of permanents they control, collected in APNAP order (CR 101.4).
    fn audit_evaluated_sacrifice(
        &self,
        operands: &Evaluated<'_>,
        player: &PlayerExpr,
        count: Option<&Amount>,
        what: &SetExpr,
        greatest_power: bool,
    ) -> Result<Tiers, KirError> {
        self.audit_evaluated_player(player)?;
        match count {
            Some(Amount::Fixed { value }) if *value >= Quantity::from(1) => {}
            Some(Amount::Fixed { .. }) => return unaudited("sacrifice count"),
            // CR 701.21a: "sacrifices all" takes every qualifying permanent
            // each player controls; nobody chooses among them.
            None if greatest_power => return unaudited("sacrifice all greatest power"),
            _ => {}
        }
        if matches!(what, SetExpr::Captured {}) && count.is_none() {
            return Ok(Tiers::EXECUTES);
        }
        let count = count.and_then(Amount::as_fixed);
        if let Some(object) = operands.designated() {
            if count != Some(&Quantity::from(1)) || greatest_power {
                return unaudited("designated sacrifice count");
            }
            // CR 113.7a, 400.7: a granted ability's grantor is the exact
            // incarnation recorded on its stack entry; a new object is not it.
            let grantor = self.env.granted && *object == Ref::Grantor;
            if !grantor && !matches!(object, Ref::Source | Ref::EventObject { .. }) {
                return unaudited("designated sacrifice object");
            }
            return Ok(Tiers::EXECUTES);
        }
        let SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        } = what
        else {
            return unaudited("sacrifice permanent set");
        };
        for atom in &filter.0 {
            // CR 608.2c-d: a resolution choice's value is read as the one
            // type atom it names before the candidates are evaluated.
            if matches!(atom, Atom::ChosenValue { .. }) {
                continue;
            }
            // Top-level source exclusion is evaluated by exact object ID.
            battlefield_target_atom(atom, true)?;
        }
        if greatest_power && *filter != Pred::creatures() {
            return unaudited("sacrifice greatest power");
        }
        if !greatest_power
            && count == Some(&Quantity::from(1))
            && matches!(
                self.player_target(player)?,
                Some(TargetDomain::OpponentPlayer | TargetDomain::AnyPlayer)
            )
        {
            return Ok(Tiers::ALL);
        }
        Ok(Tiers::EXECUTES)
    }
}

/// CR 120.3: a board set whose every member can be dealt damage. A
/// conjunct proves it for the whole filter; a disjunction needs every
/// alternative to prove it (CR 120.1a, 120.3h: battles are not admitted).
fn damageable_set(filter: &Pred) -> bool {
    let damageable = |kind: &CardKind| matches!(kind, CardKind::Creature | CardKind::Planeswalker);
    filter.0.iter().any(|atom| match atom {
        Atom::Type { kind } => damageable(kind),
        Atom::AnyType { kinds } => !kinds.is_empty() && kinds.iter().all(damageable),
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(damageable_set)
        }
        _ => false,
    })
}
