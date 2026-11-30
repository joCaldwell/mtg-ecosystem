//! Tap and untap operands (CR 701.26).
use super::*;

impl Walk<'_, '_> {
    pub(super) fn battlefield_target_set(&self, slots: &[u32]) -> Result<(), KirError> {
        for slot in slots {
            if !matches!(
                self.domain(*slot)?,
                TargetDomain::BattlefieldPermanent
                    | TargetDomain::ControlledBattlefieldPermanent
                    | TargetDomain::BattlefieldCreature
            ) {
                return unaudited("simultaneous battlefield target domain");
            }
        }
        Ok(())
    }

    /// CR 701.26, 608.2b, 608.2h: read the same permanent operand for
    /// either status change. A targeted-player filter uses the shared
    /// status executor’s live query for that player’s creatures.
    pub(super) fn check_tap_status(&self, what: &SetExpr) -> Result<(), KirError> {
        match what {
            SetExpr::One {
                object: Ref::Source,
            } => Ok(()),
            SetExpr::One {
                object: Ref::Target { slot },
            } => self.battlefield_target_set(std::slice::from_ref(slot)),
            SetExpr::Targets { slots } => self.battlefield_target_set(slots),
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } if matches!(filter.0.as_slice(), [Atom::Type { kind: CardKind::Creature },
                    Atom::ControlledBy { player: PlayerExpr::Is { who: Ref::Target { slot } } }]
                    if self.domain(*slot)? == TargetDomain::AnyPlayer) =>
            {
                Ok(())
            }
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } if matches!(filter.0.as_slice(), [Atom::NotType { kind: CardKind::Land },
                Atom::ControlledBy { player }] if *player == PlayerExpr::event(EventPlayerRole::AttackingOpponent))
                && self.env.event.is_some_and(|event| {
                    matches!(event.pattern(), EventPattern::AttachedPlayerAttacked)
                }) =>
            {
                Ok(())
            }
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => Self::audited_filter(
                &ZoneExpr::Battlefield,
                &self.without_source_exclusion(filter)?,
            ),
            _ => unaudited("tap status needs a battlefield permanent set"),
        }
    }
}

pub(super) fn tap_capabilities(what: &SetExpr, out: &mut BTreeSet<Capability>) {
    if matches!(
        what,
        SetExpr::One { .. } | SetExpr::Matching { .. } | SetExpr::Targets { .. }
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
        SetExpr::Matching { .. } | SetExpr::Targets { .. } => {
            out.insert(Capability::UntapPermanentV1);
        }
        SetExpr::Pool { .. }
        | SetExpr::Result { .. }
        | SetExpr::LiveResult { .. }
        | SetExpr::Revealed { .. } => {}
    }
}
