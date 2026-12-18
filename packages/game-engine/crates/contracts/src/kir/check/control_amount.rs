use super::*;

impl Walk<'_, '_> {
    pub(super) fn audit_control_amount(&self, amount: &Amount, members: &[u32]) -> Result<(), KirError> {
        let member = |player: &PlayerExpr| {
            matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } }
                if self.bound_player(*id) || members.contains(id))
        };
        let scoped = self.player_filter || !members.is_empty();
        match amount {
            Amount::LifeOf { player } if player.is_you() => Ok(()),
            Amount::Fixed { .. } | Amount::CostPayments { .. } | Amount::History { .. } => Ok(()),
            Amount::Var {
                of: Ref::AnnouncedX,
            } => Ok(()),
            // A control step's numeric projection is local to this sequence.
            Amount::Var {
                of:
                    Ref::StepResult {
                        step,
                        role: StepRole::Amount,
                    },
            } if self
                .steps
                .get(*step as usize)
                .and_then(Option::as_ref)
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
                set: SetExpr::Result { .. },
            } => Ok(()),
            Amount::Count {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Hand { of },
                        filter,
                    },
            } if scoped && filter.is_empty() && (of.is_you() || member(of)) => Ok(()),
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
                self.audited_relative_filter(filter)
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
            // CR 122.1, 800.4a: a player's counters; one who has left has
            // none, so no last-known read is needed.
            Amount::PlayerCounters { player, .. } if player.is_you() || member(player) => Ok(()),
            // CR 208.1, 608.2h: the source's stat, read from its current
            // information or, once it has left, the last-known facts its
            // stack entry saved; the consumer clamps a negative (CR 107.1b).
            Amount::StatOf {
                object: Ref::Source,
                ..
            } => Ok(()),
            // CR 701.38b: a word's tally of the enclosing vote, a positive
            // multiple of it, or it plus a fixed margin ("gets more votes").
            Amount::Votes { .. } => Ok(()),
            Amount::Times { factor, of }
                if *factor >= Quantity::from(1) && matches!(**of, Amount::Votes { .. }) =>
            {
                Ok(())
            }
            // This arm serves every unscoped control amount, so it admits
            // only a sum that reads a tally; an all-fixed sum is admitted
            // only where the scoped arm below audits its terms.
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
