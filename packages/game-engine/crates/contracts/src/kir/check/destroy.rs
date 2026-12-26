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
            )) => walk.recipients(
                what,
                Recipient::Destroy {
                    no_regeneration: regeneration_forbidden,
                },
            ),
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
    /// CR 701.21a: one designated permanent, or each denoted player's choice
    /// of permanents they control, collected in APNAP order (CR 101.4).
    fn audit_evaluated_sacrifice(
        &self,
        operands: &Evaluated<'_>,
        player: &PlayerExpr,
        count: Option<&Amount>,
        what: &SetExpr,
    ) -> Result<Tiers, KirError> {
        self.names(player)?;
        match count {
            Some(Amount::Fixed { value }) if *value >= Quantity::from(1) => {}
            Some(Amount::Fixed { .. }) => return unaudited("sacrifice count"),
            _ => {}
        }
        if count.is_none() && (self.earlier_permanents(what) || self.chosen_permanents(what)) {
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
            let target = match object {
                Ref::Target { slot, .. } => self.permanent_target(*slot)?,
                _ => false,
            };
            if !grantor
                && !target
                && !matches!(
                    object,
                    Ref::Source | Ref::AttachedTo | Ref::EventObject { .. }
                )
                && !self.chosen_permanent(object)
            {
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
        self.reads(&ZoneExpr::Battlefield, filter)?;
        if filter.computed_bounds().next().is_none()
            && count == Some(&Quantity::from(1))
            && (self.player_target(player)?).is_some_and(TargetSpec::is_player)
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
        | SetExpr::DamageSources { .. }
        | SetExpr::TappedFor { .. }
        | SetExpr::Without { .. } => {}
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
