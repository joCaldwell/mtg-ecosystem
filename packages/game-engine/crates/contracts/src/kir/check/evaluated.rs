//! Check an evaluated verb's slots and quantity after the shared scope and
//! sort walk; its family audits the rest.
use super::*;

impl Walk<'_, '_> {
    pub(super) fn check_signature(
        &self,
        signature: &'static VerbSignature,
        operands: Evaluated<'_>,
    ) -> Result<(), KirError> {
        for (slot, class) in operands.classes(signature) {
            slot.check_class(class)?;
        }
        if let Some(amount) = operands.amount() {
            self.audit_quantity(amount)?;
        }
        Ok(())
    }

    /// CR 107.1, 107.1b, 608.2h: a quantity the evaluator reads once when the
    /// step is performed. Arithmetic stays signed; the verb applies its
    /// quantity rule at use.
    pub(super) fn audit_quantity(&self, amount: &Amount) -> Result<(), KirError> {
        match amount {
            Amount::Fixed { value } if value.is_negative() => kind("negative quantity"),
            Amount::Fixed { .. } | Amount::Var { .. } => Ok(()),
            // CR 701.38b: a word's tally, bound and ranged by `amount`.
            Amount::Votes { .. } => Ok(()),
            Amount::Count {
                set: SetExpr::Past { .. },
            } => Ok(()),
            Amount::Count { set } if self.audit_control_set(set).is_ok() => Ok(()),
            Amount::Count { set } => self.audit_counted_set(set),
            Amount::Total {
                set: SetExpr::Past { .. } | SetExpr::Revealed { .. },
                ..
            }
            | Amount::Distinct {
                set: SetExpr::Past { .. },
                ..
            }
            | Amount::Greatest {
                over:
                    Domain::Objects {
                        set: SetExpr::Past { .. },
                    },
                ..
            } => Ok(()),
            greatest @ Amount::Greatest { .. }
                if let Some((
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                    _,
                )) = greatest.greatest_stat() =>
            {
                self.audited_relative_filter(filter)
            }
            Amount::CountersOn {
                object:
                    Ref::Source
                    | Ref::EventObject { .. }
                    | Ref::Past { of: Past::Cost, .. }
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
                    | Ref::Past { of: Past::Cost, .. }
                    | Ref::Past {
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
            // CR 607.2a, 607.3: the total over the linked exiled cards.
            Amount::Total {
                set: SetExpr::LinkedExile { .. },
                ..
            } => Ok(()),
            Amount::LifeOf { player } if Self::evaluated_singleton(player) => {
                self.audit_evaluated_player(player)
            }
            // CR 122.1: one player's counters, or a group's added together.
            Amount::PlayerCounters { player, .. } => self.audit_evaluated_player(player),
            Amount::Times { factor, of } if *factor >= Quantity::from(1) => self.audit_quantity(of),
            // CR 107.1a: a fraction of an evaluated number, rounded as printed.
            Amount::Fraction { of, .. } => self.audit_quantity(of),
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
            Amount::CostPayments { .. } | Amount::Mutations {} | Amount::History { .. } => Ok(()),
            Amount::CountPlayers { players } => self.audit_evaluated_player(players),
            // CR 102.2-102.3, 608.2h: the greatest value for one player of a
            // group; `amount` checks the member binding.
            Amount::Greatest {
                over: Domain::Players { players, .. },
                of,
                ..
            } => {
                self.audit_evaluated_player(players)?;
                self.audit_quantity(of)
            }
            amount => self.audit_verb_amount(amount),
        }
    }

    /// CR 608.2b,h: one permanent target for an action, or the bound
    /// attacker for a count. Only that count can exclude the same occurrence.
    pub(super) fn comparison_terms<'p>(
        &self,
        filter: &'p Pred,
        count: bool,
    ) -> Result<std::borrow::Cow<'p, Pred>, KirError> {
        let mut terms = std::borrow::Cow::Borrowed(filter);
        let mut relations = filter
            .0
            .iter()
            .filter(|a| matches!(a, Atom::SharesValue { .. }));
        let Some(relation) = relations.next() else {
            return Ok(terms);
        };
        let Atom::SharesValue {
            set: SetExpr::One { object },
            ..
        } = relation
        else {
            return unaudited("shared characteristic operand");
        };
        if relations.next().is_some() {
            return unaudited("multiple shared characteristics");
        }
        match object {
            Ref::Target { slot } if !count && self.permanent_target(*slot)? => {}
            Ref::EventObject {
                role: EventObjectRole::Attacked,
            } if count
                && self
                    .env
                    .event
                    .is_some_and(|e| matches!(e, EventPattern::Attacks { .. })) =>
            {
                if let Some(at) = terms
                    .0
                    .iter()
                    .position(|a| matches!(a, Atom::IsNot { object: other } if other == object))
                {
                    terms.to_mut().0.remove(at);
                }
            }
            _ => return unaudited("shared characteristic reference"),
        }
        terms.to_mut().0.retain(|a| a != relation);
        Ok(terms)
    }

    /// CR 608.2h, 109.5: a counted battlefield set relative to one denoted
    /// player, the controller's graveyard or hand size, or an audited set.
    fn audit_counted_set(&self, set: &SetExpr) -> Result<(), KirError> {
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.audited_relative_filter(
                self.comparison_terms(&Self::battlefield_count_terms(filter), true)?
                    .as_ref(),
            ),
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
                Atom::IsNot {
                    object: Ref::Source,
                } => {}
                atom => rest.push(atom.clone()),
            }
        }
        Self::audit_set_filter(
            &ZoneExpr::Battlefield,
            &Pred(rest),
            true,
            &self.bound,
            Controllers::Evaluated,
        )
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
                    | Ref::ChosenOpponent
            ),
            PlayerExpr::ControllerOf { object } | PlayerExpr::OwnerOf { object } => matches!(
                object,
                Ref::Source
                    | Ref::Grantor
                    | Ref::EventObject { .. }
                    | Ref::BoundVar { .. }
                    | Ref::Target { .. }
                    | Ref::Past { of: Past::Cost, .. }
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
                // CR 608.2h: the frame records a battlefield or stack
                // target's controller. An owner is read from a target's
                // object facts, which a stack target has none of.
                Ref::Target { slot } if matches!(player, PlayerExpr::ControllerOf { .. }) => {
                    if self.target_records_controller(*slot) {
                        Ok(())
                    } else {
                        unaudited("player relation without object facts")
                    }
                }
                // CR 603.7c, 608.2h: as for the creator's target slot.
                object
                    if matches!(player, PlayerExpr::ControllerOf { .. })
                        && self.took_controller(object) =>
                {
                    Ok(())
                }
                Ref::Source
                | Ref::EventObject { .. }
                | Ref::BoundVar { .. }
                | Ref::Past { of: Past::Cost, .. } => Ok(()),
                // CR 108.3, 301.5f, 303.4m: the host's owner while it is one.
                Ref::AttachedTo if matches!(player, PlayerExpr::OwnerOf { .. }) => Ok(()),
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

    /// A player and amount evaluated verb (`Evaluated::PlayerAmount`).
    pub(super) fn audit_player_amount(
        &self,
        verb: EvaluatedVerb,
        player: &PlayerExpr,
        amount: &Amount,
    ) -> Result<Tiers, KirError> {
        self.audit_evaluated_player(player)?;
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
}
