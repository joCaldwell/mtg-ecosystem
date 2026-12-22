//! Permanent status verbs: tap, untap, phase out, clear a status and face
//! change (CR 701.26, 702.26, 120.6, 506.4, 701.27).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Status;

impl VerbDesc for Status {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Tap {
                what: SetExpr::Union { parts },
            }
            | Verb::Untap {
                what: SetExpr::Union { parts },
            } => {
                union::status_parts(parts)?;
                parts.iter().try_for_each(|part| walk.set(part))
            }
            Verb::Tap { what } | Verb::PhaseOut { what } | Verb::ClearStatus { what, .. } => {
                walk.set(what)
            }
            Verb::Untap { what } => walk.battlefield_recipient(what),
            Verb::ChangeFace { what, .. } => {
                walk.expect(what, &[RefKind::Object], "object").map(drop)
            }
            _ => foreign(verb),
        }
    }

    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError> {
        let Some((_, operands)) = evaluated else {
            foreign(verb)
        };
        match operands {
            Evaluated::TapStatus {
                what: SetExpr::Union { parts },
                ..
            } => {
                for part in parts {
                    walk.check_tap_status(part)?;
                }
                Ok(Tiers::EXECUTES)
            }
            // CR 701.26b: only untap reads such an arrival.
            Evaluated::TapStatus {
                what:
                    SetExpr::LiveResult {
                        zone: ResultZone::Battlefield,
                        ..
                    },
                ..
            } if matches!(verb, Verb::Untap { .. }) => Ok(Tiers::EXECUTES),
            // CR 400.7, 608.2c: the live battlefield object of the event,
            // acted on only while it is the same incarnation.
            Evaluated::TapStatus {
                what:
                    SetExpr::One {
                        object: Ref::EventObject { role },
                    },
                ..
            }
            | Evaluated::ClearStatus {
                what:
                    SetExpr::One {
                        object: Ref::EventObject { role },
                    },
                ..
            } if walk
                .env
                .event
                .is_some_and(|event| event.supplies_battlefield_object(*role)) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 702.26b: the same battlefield permanent operands as a tap.
            Evaluated::TapStatus { what, .. }
            | Evaluated::PhaseOut { what }
            | Evaluated::ClearStatus { what, .. } => {
                walk.check_tap_status(what)?;
                Ok(Tiers::EXECUTES)
            }
            // CR 701.27a,g: a permanent's own ability transforms that permanent.
            Evaluated::ChangeFace {
                what: Ref::Source,
                change: FaceChange::OtherPrintedFace,
            } if matches!(walk.env.context, Context::Activated | Context::Triggered) => {
                Ok(Tiers::EXECUTES)
            }
            Evaluated::ChangeFace { .. } => unaudited("face change operand"),
            _ => foreign(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::Tap { what } => what
                .parts()
                .iter()
                .for_each(|part| tap_capabilities(part, out)),
            Verb::ChangeFace { .. } => {
                out.insert(Capability::TransformSourceV1);
            }
            Verb::Untap { what } => what
                .parts()
                .iter()
                .for_each(|part| untap_capabilities(part, out)),
            // CR 702.26.
            Verb::PhaseOut { .. } => {
                out.insert(Capability::PhaseOutV1);
            }
            Verb::ClearStatus { .. } => {
                out.insert(Capability::ClearStatusV1);
            }
            _ => foreign(verb),
        }
    }
}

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
    fn check_tap_status(&self, what: &SetExpr) -> Result<(), KirError> {
        match what {
            // CR 301.5f, 303.4m: the source's host.
            SetExpr::One {
                object: Ref::Source | Ref::AttachedTo,
            } => Ok(()),
            SetExpr::One {
                object: Ref::Target { slot },
            } => self.battlefield_target_set(std::slice::from_ref(slot)),
            SetExpr::Targets { slots } => self.battlefield_target_set(slots),
            _ if self.chosen_permanents(what) || self.counted_permanents(what) => Ok(()),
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
                    .and_then(|p| p.signature)
                    .is_some_and(|s| s.verb == EvaluatedVerb::Continuous) =>
            {
                Ok(())
            }
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.resolving_board_filter(&self.battlefield_set_history(filter)?, false, &[]),
            _ => unaudited("tap status needs a battlefield permanent set"),
        }
    }
}

fn tap_capabilities(what: &SetExpr, out: &mut BTreeSet<Capability>) {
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

fn untap_capabilities(what: &SetExpr, out: &mut BTreeSet<Capability>) {
    match what {
        SetExpr::One { .. }
        | SetExpr::LiveResult {
            zone: ResultZone::Battlefield,
            ..
        } => {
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
        | SetExpr::LinkedExile { .. }
        | SetExpr::DamageSources { .. }
        | SetExpr::TappedFor { .. }
        | SetExpr::EventMembers { .. }
        | SetExpr::Revealed { .. }
        | SetExpr::Union { .. } => {}
    }
}
