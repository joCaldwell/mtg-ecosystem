//! Resolving power/toughness pumps, base-stat reads, and P/T switches.
use crate::kir::check::{KirError, Tiers, Walk, unaudited};
use crate::kir::{Amount, Context, EventObjectRole, Past, Ref, SetExpr, Stat, StepRole, ZoneExpr};

impl Walk<'_, '_> {
    /// CR 208.3a, 611.2c, 613.4c, 514.2: a signed P/T change captures the
    /// printed permanent recipients for as long as
    /// [`Until::admits`] says. Layer 7 applies
    /// the change while a captured permanent is a creature.
    pub(super) fn audit_pump(
        &self,
        what: &SetExpr,
        power: &Amount,
        toughness: &Amount,
    ) -> Result<Tiers, KirError> {
        // A fixed signed P/T modification of the exact source, announced
        // recipients or a board-wide set.
        if power.as_fixed().is_some() && toughness.as_fixed().is_some() {
            return match what {
                SetExpr::One {
                    object: Ref::Source,
                } => Ok(Tiers::ALL),
                // CR 301.5f, 303.4m: the source's host.
                SetExpr::One {
                    object: Ref::AttachedTo,
                } => Ok(Tiers::EXECUTES),
                SetExpr::One {
                    object: Ref::EventObject { role },
                } => self.audit_continuous_event_object(*role),
                SetExpr::One {
                    object: Ref::Target { slot, .. },
                } => match self.permanent_target(*slot)? {
                    true => Ok(Tiers::ALL),
                    false => unaudited("pump target domain"),
                },
                SetExpr::EventMembers {
                    role: EventObjectRole::Attacked,
                } => Ok(Tiers::EXECUTES),
                // CR 608.2b: each announced permanent still legal as the
                // effect begins ("they each get").
                SetExpr::Targets { slots } => {
                    for slot in slots {
                        if !self.permanent_target(*slot)? {
                            return unaudited("pump target domain");
                        }
                    }
                    Ok(Tiers::EXECUTES)
                }
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } => {
                    // CR 702.91a, 109.1: "each other": a permanent's own
                    // ability may exclude its exact source from the set.
                    self.resolving_board_filter(filter, false, &[])
                        .map(|()| Tiers::EXECUTES)
                }
                _ => unaudited("pump set"),
            };
        }
        // CR 107.1b, 611.2c, 701.10b-c: "double its power": each delta is
        // fixed or the member's own stat on that axis, sign kept, read for
        // every member as the effect begins.
        let own = [(power, Stat::Power), (toughness, Stat::Toughness)];
        if own
            .iter()
            .any(|(delta, axis)| delta.is_recipient_signed_stat(*axis))
        {
            if !own.iter().all(|(delta, axis)| {
                delta.as_fixed().is_some() || delta.is_recipient_signed_stat(*axis)
            }) {
                return unaudited("mixed recipient stat pump");
            }
            return self.counted_pump_recipient(what);
        }
        // Each delta is fixed, or the magnitude of a value read as the
        // effect begins: the announced X or one resolution count.
        let read = [power, toughness]
            .into_iter()
            .map(|delta| delta.sign_split().1)
            .filter(|magnitude| magnitude.as_fixed().is_none())
            .collect::<Vec<_>>();
        if read.iter().any(|magnitude| magnitude.is_announced_x()) {
            // CR 107.3: announced X is never mixed with a count.
            if !read.iter().all(|magnitude| magnitude.is_announced_x()) {
                return unaudited("mixed pump counts");
            }
            let valid = match what {
                SetExpr::One {
                    object: Ref::Source,
                } => self.env.context == Context::Activated,
                SetExpr::One {
                    object: Ref::Target { slot, .. },
                } => self.permanent_target(*slot)?,
                // CR 107.3a, 611.2c: a board-wide set reads the announced
                // X as the effect begins, like a resolution count.
                SetExpr::Matching { .. } => return self.counted_pump_recipient(what),
                _ => false,
            };
            return if valid {
                Ok(Tiers::EXECUTES)
            } else {
                unaudited("announced X pump recipient")
            };
        }
        // CR 608.2h, 611.2c, 613.4c: a P/T change by a resolution count,
        // read once as the effect begins, of the exact source of an
        // ability, one announced permanent or a board-wide set.
        // Both counted deltas read the same count.
        let x = read[0];
        if read.iter().any(|magnitude| *magnitude != x) {
            return unaudited("mixed pump counts");
        }
        self.audit_size_read(x)?;
        self.counted_pump_recipient(what)
    }

    /// CR 608.2h: a value a change to power or toughness reads once, as the
    /// effect begins.
    fn audit_size_read(&self, value: &Amount) -> Result<(), KirError> {
        match value {
            Amount::StatOf {
                object: Ref::Source,
                ..
            } if self.env.context != Context::Spell => Ok(()),
            Amount::StatOf {
                object: Ref::Target { slot, .. },
                ..
            } if self.target_has_facts(*slot) => Ok(()),
            Amount::Distinct { .. } if value.counts_graveyard_types() => Ok(()),
            Amount::StatOf {
                object:
                    Ref::Past {
                        of: Past::Kept { .. },
                        ..
                    },
                ..
            }
            | Amount::Var {
                of:
                    Ref::Past {
                        of: Past::Kept { .. },
                        role: StepRole::Amount,
                        ..
                    },
            } => Ok(()),
            Amount::Total { set, .. } | Amount::Distinct { set, .. } if set.kept_id().is_some() => {
                Ok(())
            }
            _ => self.audit_verb_amount(value),
        }
    }

    /// CR 107.1b, 107.3, 613.4b: a base stat is fixed, the announced X, one
    /// value read as the effect begins or a sum of those, sign kept.
    pub(super) fn audit_base_stat(&self, value: &Amount) -> Result<(), KirError> {
        match value {
            Amount::Fixed { .. } => Ok(()),
            value if value.is_announced_x() => Ok(()),
            Amount::Sum { terms } => terms.iter().try_for_each(|t| self.audit_base_stat(t)),
            value => self.audit_size_read(value),
        }
    }

    /// CR 611.2c, 613.4d: a P/T switch captures the exact source of an
    /// ability, an event's permanent, its announced permanents or a board
    /// set.
    pub(super) fn audit_switch(&self, what: &SetExpr) -> Result<(), KirError> {
        let slots = match what {
            SetExpr::One {
                object: Ref::Source,
            } if self.env.context != Context::Spell => return Ok(()),
            SetExpr::One {
                object: Ref::EventObject { .. },
            }
            | SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            } => return self.audit_continuous_objects(what),
            SetExpr::One {
                object: Ref::Target { slot, .. },
            } => std::slice::from_ref(slot),
            SetExpr::Targets { slots } => slots,
            _ => return unaudited("power and toughness switch recipient"),
        };
        for slot in slots {
            if !self.permanent_target(*slot)? {
                return unaudited("power and toughness switch recipient");
            }
        }
        Ok(())
    }

    /// CR 608.2h, 611.2c: the recipients of a P/T change that reads a
    /// value as it begins: the exact source of an ability, its host, an
    /// event's creature, one announced permanent or a board-wide set.
    fn counted_pump_recipient(&self, what: &SetExpr) -> Result<Tiers, KirError> {
        match what {
            SetExpr::One {
                object: Ref::Source,
            } if self.env.context != Context::Spell => Ok(Tiers::EXECUTES),
            SetExpr::One {
                object: Ref::AttachedTo,
            } => Ok(Tiers::EXECUTES),
            SetExpr::One {
                object: Ref::EventObject { role },
            } => self.audit_continuous_event_object(*role),
            SetExpr::One {
                object: Ref::Target { slot, .. },
            } if self.permanent_target(*slot)? => Ok(Tiers::EXECUTES),
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self
                .resolving_board_filter(filter, false, &[])
                .map(|()| Tiers::EXECUTES),
            _ => unaudited("counted pump recipient"),
        }
    }
}
