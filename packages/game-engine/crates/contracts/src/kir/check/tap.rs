//! Permanent status verbs: tap, untap, phase out, clear a status and face
//! change (CR 701.26, 702.26, 120.6, 506.4, 701.27).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Status;

impl VerbDesc for Status {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Tap { what } | Verb::PhaseOut { what } | Verb::ClearStatus { what, .. } => {
                walk.set(what)
            }
            Verb::ChangeFace { what, to } => {
                if let FaceTurn::Down(entry) = to {
                    entry.check()?;
                }
                walk.set(what)
            }
            Verb::Untap { what } => walk.battlefield_recipient(what),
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
            // CR 702.26b: the same battlefield permanent operands as a tap.
            Evaluated::TapStatus { what, .. }
            | Evaluated::PhaseOut { what }
            | Evaluated::ChangeFace { what, .. }
            | Evaluated::ClearStatus { what, .. } => walk.recipients(what, Recipient::Status),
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
            if !self.permanent_target(*slot)? {
                return unaudited("simultaneous battlefield target domain");
            }
        }
        Ok(())
    }

    /// CR 608.2c, 700.1: a union whose parts are each admitted by `audit`
    /// alone. The core reads each part as that verb would and combines the
    /// members once.
    pub(super) fn union_audit(
        parts: &[SetExpr],
        audit: impl Fn(&SetExpr) -> Result<Tiers, KirError>,
    ) -> Result<Tiers, KirError> {
        union_shape(parts)?;
        parts
            .iter()
            .try_fold(Tiers::ALL, |tiers, part| Ok(tiers.meet(audit(part)?)))
    }
}

fn tap_capabilities(what: &SetExpr, out: &mut BTreeSet<Capability>) {
    if matches!(
        what,
        SetExpr::One { .. }
            | SetExpr::Matching { .. }
            | SetExpr::Targets { .. }
            | SetExpr::Past {
                of: Past::Step { .. },
                ..
            }
    ) {
        out.insert(Capability::TapPermanentV1);
    }
}

fn untap_capabilities(what: &SetExpr, out: &mut BTreeSet<Capability>) {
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
        | SetExpr::Past {
            of: Past::Step { .. },
            ..
        } => {
            out.insert(Capability::UntapPermanentV1);
        }
        SetExpr::Pool { .. }
        | SetExpr::Past { .. }
        | SetExpr::Without { .. }
        | SetExpr::DamageSources { .. }
        | SetExpr::TappedFor { .. }
        | SetExpr::Union { .. } => {}
    }
}
