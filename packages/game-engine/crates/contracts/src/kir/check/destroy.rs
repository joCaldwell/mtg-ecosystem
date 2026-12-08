//! Destruction operands (CR 701.8).
use super::*;

impl Walk<'_, '_> {
    pub(super) fn audit_destroy(
        &self,
        what: &SetExpr,
        regeneration_forbidden: bool,
    ) -> Result<Tiers, KirError> {
        match what {
            // CR 603.7c, 701.8: the checked delayed capture supplies the
            // original battlefield incarnation if it is still present.
            SetExpr::Captured {} if self.capture && !regeneration_forbidden => Ok(Tiers::EXECUTES),
            // CR 400.7, 603.7e, 701.8: a battlefield ability can destroy
            // its own source if that incarnation is still a permanent.
            SetExpr::One {
                object: Ref::Source,
            } if self.env.source_zone == FunctioningZone::Battlefield => Ok(Tiers::EXECUTES),
            // CR 301.5f, 303.4m, 701.8: destroy the source's host.
            SetExpr::One {
                object: Ref::AttachedTo,
            } => Ok(Tiers::EXECUTES),
            // CR 120.1, 400.7, 701.8: the dealt-damage event named a
            // permanent. Destroy its original incarnation if still present.
            SetExpr::One {
                object:
                    Ref::EventObject {
                        role: EventObjectRole::Damaged,
                    },
            } if self.env.context == Context::Triggered && !regeneration_forbidden => {
                Ok(Tiers::EXECUTES)
            }
            // CR 701.8, 608.2b: destroy one announced permanent or creature.
            // CR 701.19c: forbidding regeneration is audited for a permanent.
            SetExpr::One {
                object: Ref::Target { slot },
            } => match self.domain(*slot)? {
                // CR 109.5, 701.8: "you control" narrows only which
                // permanent is announced; destroying it is the same event.
                TargetDomain::ControlledBattlefieldPermanent => Ok(Tiers::EXECUTES),
                TargetDomain::BattlefieldPermanent => Ok(
                    if self.unqualified_creature_target(*slot)? && !regeneration_forbidden {
                        Tiers::HOSTING
                    } else {
                        Tiers::EXECUTES
                    },
                ),
                _ => unaudited("destroy target domain"),
            },
            SetExpr::Targets { slots } if !regeneration_forbidden => {
                self.battlefield_target_set(slots)?;
                Ok(Tiers::EXECUTES)
            }
            // CR 701.8, 608.2h: destroy every battlefield permanent that
            // satisfies the filter as the instruction is performed.
            // CR 701.19c: forbidding regeneration is audited for the nonland
            // permanent wave only.
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => {
                for atom in &filter.0 {
                    if let Atom::History { query, value, .. } = atom {
                        if value.is_negative() || query.player != HistoryPlayer::CandidateController
                        {
                            return unaudited(
                                "history requires a candidate controller and nonnegative threshold",
                            );
                        }
                        self.history_query(query, true)?;
                    }
                }
                let ordinary = Pred(
                    filter
                        .0
                        .iter()
                        .filter(|atom| !matches!(atom, Atom::History { .. }))
                        .cloned()
                        .collect(),
                );
                Self::audit_set_filter(
                    &ZoneExpr::Battlefield,
                    &self.without_source_exclusion(&self.without_attachment_host(&ordinary))?,
                    true,
                    &self.bound,
                )?;
                if regeneration_forbidden && *filter != Pred::nonland_permanents() {
                    return unaudited("regeneration prohibition for this set");
                }
                Ok(if *filter == Pred::creatures() {
                    Tiers::HOSTING
                } else {
                    Tiers::EXECUTES
                })
            }
            // CR 608.2c, 700.1: "destroy A and B" destroys each battlefield
            // part this audit admits alone, in one event.
            SetExpr::Union { parts } => self.union_audit(parts, |part| {
                self.audit_destroy(part, regeneration_forbidden)
            }),
            _ => unaudited("verb"),
        }
    }
}

/// CR 701.8: destroying every creature names the reviewed creature
/// destruction surface; every other board-wide destruction shares the
/// reviewed wipe surface. A target destroy's surface depends on its target
/// filter and is named with the program (`Definition::requirements`).
pub(super) fn capabilities(what: &SetExpr, out: &mut BTreeSet<Capability>) {
    match what {
        SetExpr::Matching { zone, filter }
            if *zone == ZoneExpr::Battlefield && *filter == Pred::creatures() =>
        {
            out.insert(Capability::DestroyCreatureV1);
        }
        SetExpr::Matching { .. } | SetExpr::Targets { .. } => {
            out.insert(Capability::BoardWipesV1);
        }
        SetExpr::Union { parts } => {
            for part in parts {
                capabilities(part, out);
            }
        }
        SetExpr::One { .. }
        | SetExpr::Pool { .. }
        | SetExpr::Result { .. }
        | SetExpr::LiveResult { .. }
        | SetExpr::Captured {}
        | SetExpr::LinkedExile {}
        | SetExpr::EventMembers { .. }
        | SetExpr::Revealed { .. } => {}
    }
}
