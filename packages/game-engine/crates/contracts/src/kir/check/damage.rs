//! Damage verbs: dealt damage and fights (CR 120, 701.14).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Damage;

impl VerbDesc for Damage {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Fight { first, second } => {
                walk.sided(first, false)?;
                walk.expect(first, &[RefKind::Object, RefKind::Pool], "first fighter")?;
                walk.expect(second, &[RefKind::Object], "second fighter")
                    .map(|_| ())
            }
            Verb::Damage { source, hits } => {
                // CR 120.1: a spell can deal damage as its own source. This
                // attribution does not select the spell as a permanent.
                if *source != Ref::Source {
                    walk.sided(source, true)?;
                    walk.expect(source, &[RefKind::Object, RefKind::Pool], "damage source")?;
                }
                walk.damage_hits(hits)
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
        match (verb, evaluated) {
            (_, Some((_, Evaluated::Damage { source, hits }))) => {
                walk.audit_evaluated_damage(source, hits)
            }
            (Verb::Fight { first, second }, None) => {
                walk.audit_fight(first, second)?;
                Ok(Tiers::EXECUTES)
            }
            _ => foreign(verb),
        }
    }

    fn nested(&self, _walk: &Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Fight { .. } => unaudited("keyword action needs a top-level instruction"),
            _ => nested_default(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::Fight { .. } => {
                out.extend([Capability::FightV1, Capability::NoncombatDamageV1]);
            }
            Verb::Damage { hits, .. } => capabilities(hits, out),
            _ => foreign(verb),
        }
    }
}

impl Walk<'_, '_> {
    fn audit_fight(&self, first: &Ref, second: &Ref) -> Result<(), KirError> {
        let fighter = |fighter: &Ref| match fighter {
            Ref::Target { slot, .. } => self.creature_target(*slot),
            Ref::Source => Ok(self.env.context != Context::Spell),
            // CR 701.14b: whether it is a creature is checked as it fights.
            Ref::AttachedTo | Ref::EventObject { .. } => Ok(true),
            earlier => Ok(self.earlier_permanent(earlier)),
        };
        if fighter(first)? && fighter(second)? {
            Ok(())
        } else {
            unaudited("fight participants")
        }
    }

    pub(super) fn damage_to(&mut self, to: &DamageTo) -> Result<(), KirError> {
        match to {
            DamageTo::Attacked { attacker } => self
                .expect(attacker, &[RefKind::Object], "attacker")
                .map(drop),
            DamageTo::Ref { who } => self
                .expect(
                    who,
                    &[RefKind::Object, RefKind::Player, RefKind::Entity],
                    "damage recipient",
                )
                .map(drop),
            // CR 120.1: one player is one recipient, written as a reference
            // for damage and prevention alike. A one-member player set would
            // be a second form of it with another capability and tier.
            DamageTo::Players {
                players: PlayerExpr::Is { .. },
            } => kind("one damaged player as a player set"),
            DamageTo::Players { players } => self.player(players),
            // CR 115.4: the members of an "any target" group, players and
            // permanents alike.
            DamageTo::Objects {
                set: SetExpr::Targets { slots },
            } if matches!(slots.as_slice(), [slot]
                if matches!(self.domain(*slot), Ok(TargetDomain::AnyDamageTarget))) =>
            {
                self.target_group(slots[0], &[RefKind::Entity], "damage recipient")
            }
            DamageTo::Objects { set } => self.set(set),
        }
    }

    /// CR 115.3, 120.2: each hit names at least one recipient part, and at
    /// most one part of each kind; same-kind parts fold into one union.
    fn damage_hits(&mut self, hits: &[DamageHit]) -> Result<(), KirError> {
        if self.required_target.is_some()
            && (hits.len() > 1 || hits.iter().any(|hit| hit.to.len() > 1))
        {
            return unaudited("optional target in multipart damage");
        }
        if hits.is_empty() {
            return kind("empty damage hits");
        }
        for hit in hits {
            if hit.to.is_empty() {
                return kind("empty damage recipients");
            }
            let count =
                |want: fn(&DamageTo) -> bool| hit.to.iter().filter(|part| want(part)).count();
            if count(|part| matches!(part, DamageTo::Objects { .. })) > 1
                || count(|part| matches!(part, DamageTo::Players { .. })) > 1
                || count(|part| matches!(part, DamageTo::Ref { .. } | DamageTo::Attacked { .. }))
                    > 1
            {
                return kind("same-kind damage recipient parts");
            }
            hit.to.iter().try_for_each(|part| self.damage_to(part))?;
            // CR 601.2d: a pick's share is dealt only to that pick.
            self.divided_hit = match hit.to.as_slice() {
                [
                    DamageTo::Ref {
                        who: Ref::Target { slot, member: None },
                    },
                ] => Some(*slot),
                [
                    DamageTo::Objects {
                        set: SetExpr::Targets { slots },
                    },
                ] => sole_slot(slots),
                [
                    DamageTo::Attacked { .. }
                    | DamageTo::Players { .. }
                    | DamageTo::Objects { .. }
                    | DamageTo::Ref { .. },
                ]
                | []
                | [_, _, ..] => None,
            };
            let read = self.amount(&hit.amount);
            self.divided_hit = None;
            read?;
        }
        self.part_reads(&hits.iter().map(|hit| &hit.amount).collect::<Vec<_>>())
    }

    /// CR 120.1-120.3, 608.2b, 608.2h: the source deals damage to every
    /// recipient in one event. A recipient that is not a player, planeswalker
    /// or creature cannot be dealt damage.
    fn audit_evaluated_damage(&self, source: &Ref, hits: &[DamageHit]) -> Result<Tiers, KirError> {
        if hits.is_empty() {
            return kind("empty damage hits");
        }
        let mut tiers = Tiers::SEARCH_HOSTING;
        for DamageHit { to, amount } in hits {
            self.audit_quantity(amount)?;
            self.audit_damage_source(source)?;
            if to.is_empty() {
                return kind("empty damage recipients");
            }
            for part in to {
                self.audit_damage_part(part)?;
            }
            // CR 115.3: every hit must be a reviewed directed path for the
            // step to keep Search and Hosting.
            if !self.reviewed_damage_hit(source, to, amount)? {
                tiers = Tiers::EXECUTES;
            }
        }
        Ok(tiers)
    }

    fn reviewed_damage_hit(
        &self,
        source: &Ref,
        to: &[DamageTo],
        amount: &Amount,
    ) -> Result<bool, KirError> {
        if *source != Ref::Source || !amount.as_fixed().is_some_and(|n| *n >= Quantity::from(1)) {
            return Ok(false);
        }
        Ok(match to {
            [
                DamageTo::Ref {
                    who: Ref::Target { slot, .. },
                },
            ] => self.reviewed_damage_target(*slot)?,
            [
                DamageTo::Ref {
                    who:
                        Ref::Controller { .. }
                        | Ref::EventPlayer {
                            role: EventPlayerRole::ActivatingPlayer,
                        },
                },
            ] => true,
            [
                DamageTo::Attacked { .. }
                | DamageTo::Players { .. }
                | DamageTo::Objects { .. }
                | DamageTo::Ref { .. },
            ]
            | []
            | [_, _, ..] => false,
        })
    }

    fn audit_damage_source(&self, source: &Ref) -> Result<(), KirError> {
        match source {
            Ref::Source | Ref::BoundVar { .. } => {}
            Ref::Target { slot, .. } if self.creature_target(*slot)? => {}
            // CR 120.1: any permanent can deal damage ("Destroy target
            // artifact. That artifact deals damage ..."). CR 208.3, 120.8: a
            // noncreature target or entered object has no power, so it
            // deals 0, which is no damage.
            Ref::Target { slot, .. }
                if matches!(
                    self.domain(*slot)?,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                ) => {}
            Ref::EventObject { .. } => {}
            earlier if self.earlier_permanent(earlier) => {}
            _ => return unaudited("damage source"),
        }
        Ok(())
    }

    /// The target domains whose directed-damage path earned Search and Hosting.
    fn reviewed_damage_target(&self, slot: u32) -> Result<bool, KirError> {
        Ok(self.creature_target(slot)?
            || self.creature_or_planeswalker_filter(slot)?
            || matches!(
                self.domain(slot)?,
                TargetDomain::AnyDamageTarget
                    | TargetDomain::OpponentPlayer
                    | TargetDomain::PlayerOrPlaneswalker
            ))
    }

    /// A filtered permanent target restricted to creatures and planeswalkers.
    fn creature_or_planeswalker_filter(&self, slot: u32) -> Result<bool, KirError> {
        Ok(matches!(
            self.domain(slot)?,
            TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
        ) && self.env.targets[slot as usize]
            .filter
            .as_ref()
            .is_some_and(|filter| {
                filter.types.contains(&CardKind::Planeswalker)
                    && filter
                        .types
                        .iter()
                        .all(|kind| matches!(kind, CardKind::Creature | CardKind::Planeswalker))
            }))
    }

    pub(super) fn audit_damage_part(&self, part: &DamageTo) -> Result<(), KirError> {
        match part {
            DamageTo::Attacked { attacker } => match attacker {
                Ref::Source | Ref::EventObject { .. } => Ok(()),
                _ => unaudited("attacker without live or last-known facts"),
            },
            DamageTo::Ref { who } => self.audit_damage_ref(who),
            DamageTo::Players { players } => self.audit_evaluated_player(players),
            DamageTo::Objects { set } => match set {
                SetExpr::One { object } => self.audit_damage_ref(object),
                SetExpr::Targets { slots } => slots
                    .iter()
                    .try_for_each(|&slot| self.audit_damage_ref(&Ref::target(slot))),
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } if damageable_set(filter) => {
                    self.audited_relative_filter(self.comparison_terms(filter, false)?.as_ref())
                }
                SetExpr::Pool {
                    pool: Ref::BoundVar { .. },
                } => Ok(()),
                set if self.earlier_permanents(set) => Ok(()),
                // CR 120.2: one object part of a hit can join sets of
                // different shapes; each must be a damage recipient set.
                SetExpr::Union { parts } => parts.iter().try_for_each(|set| {
                    self.audit_damage_part(&DamageTo::Objects { set: set.clone() })
                }),
                _ => unaudited("set damage recipient"),
            },
        }
    }

    fn audit_damage_ref(&self, who: &Ref) -> Result<(), KirError> {
        match who {
            Ref::Target { slot, .. } => {
                if self.reviewed_damage_target(*slot)?
                    || self.creature_target(*slot)?
                    || self.domain(*slot)? == &TargetDomain::AnyPlayer
                {
                    Ok(())
                } else {
                    unaudited("damage target domain")
                }
            }
            // CR 120.1, 608.2c: a step or cost result is a recipient only as
            // the player who acted, or the one object a cost sacrificed;
            // an amount or a step's object set names no recipient.
            Ref::Source
            | Ref::AttachedTo
            | Ref::Controller { .. }
            | Ref::EventPlayer { .. }
            | Ref::EventObject { .. }
            | Ref::BoundVar { .. }
            | Ref::Past {
                role: StepRole::Player,
                ..
            }
            | Ref::Past {
                of: Past::Cost,
                role: StepRole::Objects,
                ..
            } => Ok(()),
            _ => unaudited("damage recipient"),
        }
    }
}

/// CR 120.3: a board set whose every member can be dealt damage. A
/// conjunct proves it for the whole filter; a disjunction needs every
/// alternative to prove it (CR 120.1a, 120.3h: battles are not admitted).
fn damageable_set(filter: &Pred) -> bool {
    let damageable = |kind: &CardKind| matches!(kind, CardKind::Creature | CardKind::Planeswalker);
    filter.0.iter().any(|atom| match atom {
        Atom::Type { kind } => damageable(kind),
        Atom::AnyType { kinds } => !kinds.is_empty() && kinds.iter().all(damageable),
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(damageable_set)
        }
        _ => false,
    })
}

/// CR 120.2b: directed noncombat damage; an announced X names its surface
/// too. Board-wide damage shares the reviewed wipe surface, and a
/// cast-history amount names the history surface.
fn capabilities(hits: &[DamageHit], out: &mut BTreeSet<Capability>) {
    for hit in hits {
        for to in &hit.to {
            part(to, &hit.amount, out);
        }
    }
}

fn part(to: &DamageTo, amount: &Amount, out: &mut BTreeSet<Capability>) {
    match to {
        DamageTo::Ref { .. }
        | DamageTo::Attacked { .. }
        | DamageTo::Objects {
            set: SetExpr::Targets { .. },
        } => {
            out.insert(Capability::NoncombatDamageV1);
            if amount.is_announced_x() {
                out.insert(Capability::AnnouncedXEffectsV1);
            }
        }
        DamageTo::Players { .. } | DamageTo::Objects { .. } => {
            out.insert(Capability::BoardWipesV1);
            if matches!(amount, Amount::History { query } if matches!(query.aggregate, HistoryAggregate::Sum { field: HistoryField::ManaValue {} }))
            {
                out.extend([Capability::CastManaValueSweepV1, Capability::CastHistoryV1]);
            }
        }
    }
}

pub(super) fn sole_slot(slots: &[u32]) -> Option<u32> {
    match slots {
        [slot] => Some(*slot),
        _ => None,
    }
}
