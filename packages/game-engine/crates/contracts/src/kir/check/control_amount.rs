use super::*;

impl Walk<'_, '_> {
    pub(super) fn audit_control_amount(
        &self,
        amount: &Amount,
        members: &[u32],
    ) -> Result<(), KirError> {
        let member = |player: &PlayerExpr| {
            matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } }
                if self.bound_player(*id) || members.contains(id))
        };
        let scoped = self.player_filter || !members.is_empty();
        // CR 402.3, 119.1, 608.2h: a live quantifier member or a player
        // already bound by a choice has a public hand size and life total.
        // This read needs no player filter and never inspects a hidden card.
        let public_measure = |value: &Amount| match value {
            Amount::LifeOf { player } => player.is_you() || member(player),
            Amount::Count {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Hand { of },
                        filter,
                    },
            } => filter.is_empty() && (of.is_you() || member(of)),
            _ => false,
        };
        match amount {
            value if public_measure(value) => Ok(()),
            Amount::Sum { terms }
                if !scoped
                    && terms.len() >= 2
                    && terms.iter().all(|term| {
                        matches!(term, Amount::Fixed { .. }) || public_measure(term)
                    }) =>
            {
                Ok(())
            }
            Amount::Fixed { .. }
            | Amount::CostPayments { .. }
            | Amount::Mutations {}
            | Amount::History { .. } => Ok(()),
            Amount::Var {
                of: Ref::AnnouncedX,
            } => Ok(()),
            // CR 608.2h, 615.5: the amount of the event the ability or body
            // reads; the scope proves that the event has one.
            Amount::Var {
                of: Ref::EventAmount,
            } if self.env.event.is_some() => Ok(()),
            // CR 607.2d, 608.2c-d: the chosen number, which the reference
            // audit proves.
            Amount::Var {
                of: Ref::Answer { .. },
            } => Ok(()),
            // A control step's numeric projection is local to this sequence.
            Amount::Var {
                of:
                    Ref::Past {
                        of: Past::Kept { id },
                        role: StepRole::Amount,
                        ..
                    },
            } if self
                .producer(*id)
                .is_some_and(|producer| producer.signature.is_none()) =>
            {
                Ok(())
            }
            // CR 705.2: the result a resolving coin flip bound (1 won or
            // heads, else 0), settled before its body runs.
            Amount::Var {
                of: Ref::BoundVar { id },
            } if self.bound_kind(*id) == Some(RefKind::Number) => Ok(()),
            Amount::Count {
                set: SetExpr::Past { .. },
            } => Ok(()),
            Amount::Count {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
            } if scoped
                && filter.0.iter().any(
                    |atom| matches!(atom, Atom::ControlledBy { player } if member(player)),
                ) =>
            {
                for atom in &filter.0 {
                    if let Atom::ControlledBy { player } = atom
                        && !player.is_you()
                        && !member(player)
                    {
                        return unaudited("control count controller");
                    }
                }
                self.reads(&ZoneExpr::Battlefield, filter)
            }
            Amount::Count { set } => self.audit_control_set(set),
            // CR 205.2a, 404.2: the card types among the public cards of
            // every graveyard or of yours, read as the condition is checked.
            Amount::Distinct { .. } if amount.counts_graveyard_types() => Ok(()),
            // CR 208.3, 608.2h: total power or toughness of the matching
            // permanents, read as the condition is checked.
            Amount::Total {
                set:
                    set @ SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    },
                stat: Stat::Power | Stat::Toughness,
            } => self.audit_control_set(set),
            // CR 701.20a, 701.30d: the total over cards every player sees.
            Amount::Total {
                set: set @ SetExpr::Revealed { var, .. },
                ..
            } if self.shown_vars.contains(var) => self.audit_control_set(set),
            // CR 607.2a, 607.3: the total over the linked exiled cards.
            Amount::Total {
                set: SetExpr::LinkedExile { .. },
                ..
            } => Ok(()),
            // CR 122.1, 800.4a: a player's counters; one who has left has
            // none, so no last-known read is needed.
            Amount::PlayerCounters { player, .. } if player.is_you() || member(player) => Ok(()),
            Amount::PlayerCounters { player, .. } => self.audit_evaluated_player(player),
            // CR 208.1, 608.2h: the source's stat, read from its current
            // information or, once it has left, the last-known facts its
            // stack entry saved; the consumer clamps a negative (CR 107.1b).
            Amount::StatOf {
                object: Ref::Source,
                ..
            } => Ok(()),
            // A target's or an event object's, as it is now or last was.
            Amount::StatOf {
                object: Ref::Target { .. } | Ref::EventObject { .. },
                ..
            } => self.audit_quantity(amount),
            // "Less than" compares with one more.
            Amount::Sum { terms }
                if matches!(
                    terms.as_slice(),
                    [Amount::StatOf { .. }, Amount::Fixed { .. }]
                ) =>
            {
                self.audit_control_amount(&terms[0], members)
            }
            // CR 122.1, 608.2h: the source's counters, read the same way.
            Amount::CountersOn {
                object: Ref::Source,
                counter,
            } if counter.as_ref().is_none_or(CounterKind::admitted) => Ok(()),
            // CR 701.38b: a word's tally of the enclosing vote, a positive
            // multiple of it, or it plus a fixed margin ("gets more votes").
            Amount::Votes { .. } => Ok(()),
            Amount::Times { factor, of }
                if *factor >= Quantity::from(1) && matches!(**of, Amount::Votes { .. }) =>
            {
                Ok(())
            }
            // A vote tally can be offset by fixed values only.
            Amount::Sum { terms }
                if terms.len() >= 2
                    && terms
                        .iter()
                        .any(|term| matches!(term, Amount::Votes { .. }))
                    && terms.iter().all(|term| {
                        matches!(term, Amount::Votes { .. } | Amount::Fixed { .. })
                    }) =>
            {
                Ok(())
            }
            Amount::Sum { terms } if scoped && terms.len() >= 2 => terms
                .iter()
                .try_for_each(|term| self.audit_control_amount(term, members)),
            Amount::Difference {
                minuend,
                subtrahend,
            } if scoped => {
                self.audit_control_amount(minuend, members)?;
                self.audit_control_amount(subtrahend, members)
            }
            // A life subject may be absent or have departed (CR 800.4i).
            // Cast-history amounts require a paid spell, including when a
            // program can also be run by a spell copy (CR 707.10).
            _ => unaudited("control amount"),
        }
    }
}
