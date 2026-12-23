//! Destroy and sacrifice verbs (CR 701.8, 701.21).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Destroy;

impl VerbDesc for Destroy {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Destroy { what, .. } => walk.set(what),
            Verb::Sacrifice {
                player,
                count,
                what,
                ..
            } => {
                walk.player(player)?;
                if let Some(count) = count {
                    walk.amount(count)?;
                }
                // CR 701.21a: "sacrifice it" names one permanent, which a
                // spell's own source never is.
                if let SetExpr::One { object } = what {
                    return walk
                        .expect(object, &[RefKind::Object], "sacrificed object")
                        .map(|_| ());
                }
                walk.set(what)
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
        match evaluated {
            Some((
                _,
                operands @ Evaluated::Sacrifice {
                    player,
                    count,
                    up_to,
                    what,
                },
            )) => {
                // CR 608.2d: fewer than the count is a choice among several.
                if up_to && !matches!(what, SetExpr::Matching { .. }) {
                    return kind("up to a number of named permanents");
                }
                walk.audit_evaluated_sacrifice(&operands, player, count, what)
            }
            Some((
                _,
                Evaluated::Destroy {
                    what,
                    regeneration_forbidden,
                },
            )) => walk.audit_destroy(what, regeneration_forbidden),
            _ => foreign(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::Destroy { what, .. } => capabilities(what, out),
            Verb::Sacrifice { player, what, .. } => sacrifice_capabilities(player, what, out),
            _ => foreign(verb),
        }
    }
}

impl Walk<'_, '_> {
    fn audit_destroy(
        &self,
        what: &SetExpr,
        regeneration_forbidden: bool,
    ) -> Result<Tiers, KirError> {
        match what {
            // CR 603.7c, 701.8: the permanent the trigger took, if that
            // incarnation is still present.
            what if self.takes(what) && !regeneration_forbidden => Ok(Tiers::EXECUTES),
            // CR 400.7, 603.7e, 701.8: a battlefield ability can destroy
            // its own source if that incarnation is still a permanent.
            SetExpr::One {
                object: Ref::Source,
            } if self.env.source_zone == FunctioningZone::Battlefield => Ok(Tiers::EXECUTES),
            // CR 301.5f, 303.4m, 701.8: destroy the source's host.
            SetExpr::One {
                object: Ref::AttachedTo,
            } => Ok(Tiers::EXECUTES),
            // CR 400.7, 701.8: destroy the permanent the event names only
            // if that incarnation is still present.
            SetExpr::One {
                object: Ref::EventObject { role },
            } if (self.env.event).is_some_and(|event| event.supplies_battlefield_object(*role)) => {
                Ok(Tiers::EXECUTES)
            }
            // CR 701.8, 608.2b: destroy one announced permanent or creature.
            // CR 701.19c: forbidding regeneration is audited for a permanent.
            SetExpr::One {
                object: Ref::Target { slot, .. },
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
            _ if !regeneration_forbidden && self.chosen_permanents(what) => Ok(Tiers::EXECUTES),
            // CR 400.7, 608.2c: what an earlier step acted on or put there.
            what if self.earlier_permanents(what) => Ok(Tiers::EXECUTES),
            SetExpr::Targets { slots } if !regeneration_forbidden => {
                self.battlefield_target_set(slots)?;
                Ok(Tiers::EXECUTES)
            }
            // CR 701.8, 608.2h: destroy every battlefield permanent that
            // satisfies the filter as the instruction is performed.
            // CR 701.19c: each destruction in the batch has the same
            // regeneration permission.
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => {
                let ordinary = self.battlefield_set_history(filter)?;
                let ordinary = self.comparison_terms(&ordinary, false)?;
                self.resolving_board_filter(
                    &self.without_attachment_host(&ordinary),
                    true,
                    &self.bound,
                )?;
                Ok(if *filter == Pred::creatures() && !regeneration_forbidden {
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

    /// CR 701.21a: one designated permanent, or each denoted player's choice
    /// of permanents they control, collected in APNAP order (CR 101.4).
    fn audit_evaluated_sacrifice(
        &self,
        operands: &Evaluated<'_>,
        player: &PlayerExpr,
        count: Option<&Amount>,
        what: &SetExpr,
    ) -> Result<Tiers, KirError> {
        self.audit_evaluated_player(player)?;
        match count {
            Some(Amount::Fixed { value }) if *value >= Quantity::from(1) => {}
            Some(Amount::Fixed { .. }) => return unaudited("sacrifice count"),
            _ => {}
        }
        if count.is_none() && self.earlier_permanents(what) {
            return Ok(Tiers::EXECUTES);
        }
        let count = count.and_then(Amount::as_fixed);
        if let Some(object) = operands.designated() {
            if count != Some(&Quantity::from(1)) {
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
        let mut measured = false;
        for atom in &filter.0 {
            // CR 608.2c-d: a resolution choice's value is read as the one
            // type atom it names before the candidates are evaluated.
            if matches!(atom, Atom::ChosenValue { .. }) {
                continue;
            }
            // CR 608.2h: a computed stat comparison is measured once, as the
            // sacrifice is performed, before each chooser's candidates are
            // read.
            if let Atom::Power { value, .. }
            | Atom::Toughness { value, .. }
            | Atom::ManaValue { value, .. } = atom
                && value.as_fixed().is_none()
            {
                Self::audit_set_filter(
                    &ZoneExpr::Battlefield,
                    &Pred(vec![atom.clone()]),
                    true,
                    &self.bound,
                    Controllers::Plain,
                )?;
                measured = true;
                continue;
            }
            // CR 608.2c: "the rest" excludes an enclosing kept set (core
            // `pool_exclusions`).
            if let Atom::IsNot {
                object: Ref::BoundVar { id },
            } = atom
                && self
                    .bound
                    .iter()
                    .any(|(var, kind)| var == id && *kind == RefKind::Pool)
            {
                continue;
            }
            // Top-level source exclusion is evaluated by exact object ID.
            battlefield_target_atom(atom, true, None)?;
        }
        if !measured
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

/// CR 701.8: destroying every creature names the reviewed creature
/// destruction surface; every other board-wide destruction shares the
/// reviewed wipe surface. A target destroy's surface depends on its target
/// filter and is named with the program (`Definition::requirements`).
fn capabilities(what: &SetExpr, out: &mut BTreeSet<Capability>) {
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
        | SetExpr::Past { .. }
        | SetExpr::LinkedExile { .. }
        | SetExpr::DamageSources { .. }
        | SetExpr::TappedFor { .. }
        | SetExpr::EventMembers { .. }
        | SetExpr::Revealed { .. } => {}
    }
}

/// CR 701.21a: a designated permanent ("sacrifice it") uses the exact-object
/// surface. Other sacrifices are made by the checked player operand.
fn sacrifice_capabilities(player: &PlayerExpr, what: &SetExpr, out: &mut BTreeSet<Capability>) {
    if matches!(what, SetExpr::One { .. }) {
        out.insert(Capability::SacrificeSourceV1);
        return;
    }
    out.insert(match player {
        player if player.is_group() => Capability::SacrificeV1,
        PlayerExpr::Is {
            who: Ref::Controller { .. },
        } => Capability::SacrificeV1,
        PlayerExpr::Is {
            who: Ref::Target { .. },
        } => Capability::TargetPlayerSacrificeCreatureV1,
        _ => Capability::EventPlayerSacrificeV1,
    });
}
