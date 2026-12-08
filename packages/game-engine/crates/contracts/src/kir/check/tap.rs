//! Tap and untap operands (CR 701.26).
use super::*;

impl Walk<'_, '_> {
    pub(super) fn battlefield_target_set(&self, slots: &[u32]) -> Result<(), KirError> {
        for slot in slots {
            if !matches!(
                self.domain(*slot)?,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            ) {
                return unaudited("simultaneous battlefield target domain");
            }
        }
        Ok(())
    }

    /// CR 608.2c, 700.1: a union of battlefield parts, each admitted by
    /// `audit` alone. The core reads each part as that verb would and
    /// combines the members once, so every part must name permanents: a
    /// part in another zone would need its own zone-change rules.
    pub(super) fn union_audit(
        &self,
        parts: &[SetExpr],
        audit: impl Fn(&SetExpr) -> Result<Tiers, KirError>,
    ) -> Result<Tiers, KirError> {
        union_shape(parts)?;
        parts.iter().try_fold(Tiers::ALL, |tiers, part| {
            let battlefield = match part {
                SetExpr::One {
                    object: Ref::Source,
                } => self.env.source_zone == FunctioningZone::Battlefield,
                SetExpr::One {
                    object: Ref::AttachedTo,
                } => true,
                SetExpr::One {
                    object: Ref::Target { slot },
                } => self
                    .battlefield_target_set(std::slice::from_ref(slot))
                    .is_ok(),
                SetExpr::Targets { slots } => self.battlefield_target_set(slots).is_ok(),
                SetExpr::Matching { zone, .. } => *zone == ZoneExpr::Battlefield,
                _ => false,
            };
            if !battlefield {
                return unaudited("union part outside the battlefield");
            }
            Ok(tiers.meet(audit(part)?))
        })
    }

    /// CR 701.26, 608.2b, 608.2h: read the same permanent operand for
    /// either status change. A targeted-player filter uses the shared
    /// status executor’s live query for that player’s creatures.
    pub(super) fn check_tap_status(&self, what: &SetExpr) -> Result<(), KirError> {
        match what {
            // CR 301.5f, 303.4m: the source's host.
            SetExpr::One {
                object: Ref::Source | Ref::AttachedTo,
            } => Ok(()),
            SetExpr::One {
                object: Ref::Target { slot },
            } => self.battlefield_target_set(std::slice::from_ref(slot)),
            SetExpr::Targets { slots } => self.battlefield_target_set(slots),
            // CR 608.2c, 611.2c: "them" is the set the immediately
            // preceding continuous step captured, every member a
            // battlefield incarnation.
            SetExpr::Pool {
                pool:
                    Ref::StepResult {
                        step,
                        role: StepRole::Objects,
                    },
            } if *step as usize + 1 == self.steps.len()
                && self.steps[*step as usize]
                    .as_ref()
                    .is_some_and(|p| p.signature.verb == EvaluatedVerb::Continuous) =>
            {
                Ok(())
            }
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => {
                let mut filter =
                    self.without_source_exclusion(&self.battlefield_set_history(filter)?)?;
                // The evaluated set reader resolves these top-level relations
                // before applying its ordinary battlefield query.
                filter.0.retain(|atom| {
                    !matches!(atom, Atom::ControlledBy { player }
                        if self.supplies_event_player(player)
                            || matches!(player, PlayerExpr::Is { who: Ref::Target { slot } }
                                if matches!(self.domain(*slot), Ok(TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer))))
                });
                Self::audited_filter(&ZoneExpr::Battlefield, &filter)
            }
            _ => unaudited("tap status needs a battlefield permanent set"),
        }
    }
}

pub(super) fn tap_capabilities(what: &SetExpr, out: &mut BTreeSet<Capability>) {
    if matches!(
        what,
        SetExpr::One { .. }
            | SetExpr::Matching { .. }
            | SetExpr::Targets { .. }
            | SetExpr::Pool {
                pool: Ref::StepResult { .. }
            }
    ) {
        out.insert(Capability::TapPermanentV1);
    }
}

pub(super) fn untap_capabilities(what: &SetExpr, out: &mut BTreeSet<Capability>) {
    match what {
        SetExpr::One { .. } => {
            out.insert(Capability::UntapPermanentV1);
        }
        SetExpr::Matching { .. }
            if [Context::Spell, Context::Activated, Context::Triggered]
                .into_iter()
                .any(|context| *what == SetExpr::lands_you_control(context)) =>
        {
            out.insert(Capability::UntapControllerLandsV1);
        }
        SetExpr::Matching { .. }
        | SetExpr::Targets { .. }
        | SetExpr::Pool {
            pool: Ref::StepResult { .. },
        } => {
            out.insert(Capability::UntapPermanentV1);
        }
        SetExpr::Pool { .. }
        | SetExpr::Result { .. }
        | SetExpr::LiveResult { .. }
        | SetExpr::Captured {}
        | SetExpr::LinkedExile {}
        | SetExpr::EventMembers { .. }
        | SetExpr::Revealed { .. }
        | SetExpr::Union { .. } => {}
    }
}
