//! Continuous effect and replacement operands (CR 611.2c, 613).
use super::*;

impl Walk<'_, '_> {
    pub(super) fn audit_gain_control(
        &self,
        what: &SetExpr,
        controller: &PlayerExpr,
        until: Until,
    ) -> Result<(), KirError> {
        if !matches!(
            until,
            Until::EndOfTurn | Until::Indefinite | Until::SourceLeaves
        ) || (until == Until::SourceLeaves && self.env.context == Context::Spell)
        {
            return unaudited("gain control duration");
        }
        if *controller != PlayerExpr::you(self.env.context)
            && !matches!(controller, PlayerExpr::Is { who: Ref::Target { slot } }
                if matches!(self.domain(*slot)?, TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer))
            // CR 608.2c: the player an enclosing per-player step binds.
            && !matches!(controller, PlayerExpr::Is { who: Ref::BoundVar { id } }
                if self.bound_player(*id))
        {
            return unaudited("gain control recipient");
        }
        self.audit_continuous_objects(what)?;
        Ok(())
    }

    pub(super) fn audit_characteristic_set(
        &self,
        what: &SetExpr,
        values: &CharacteristicSet,
        until: Until,
    ) -> Result<(), KirError> {
        let adds_types = matches!(&values.type_change,
            Some(Change::AddCreatureSubtypes { subtypes })
                if !subtypes.is_empty()
                    && subtypes.iter().enumerate().all(|(i, subtype)|
                        is_creature_subtype(subtype) && !subtypes[..i].contains(subtype)));
        if matches!(
            what,
            SetExpr::Pool {
                pool: Ref::BoundVar { .. }
            }
        ) {
            let expected = CharacteristicSet {
                type_change: values.type_change.clone(),
                ..Default::default()
            };
            return if adds_types && *values == expected && until == Until::Indefinite {
                Ok(())
            } else {
                unaudited("bound characteristic setter type or duration")
            };
        }
        if !matches!(
            until,
            Until::EndOfTurn | Until::ControllerNextTurn | Until::SourceLeaves
        ) || (until == Until::SourceLeaves && self.env.context == Context::Spell)
            || values == &CharacteristicSet::default()
            || (values.base_from.is_some()
                && (values.base_power.is_some() || values.base_toughness.is_some()))
            || values
                .type_change
                .as_ref()
                .is_some_and(|change| !match change {
                    Change::AddTypes { kinds } => {
                        kinds == &[CardKind::Artifact] && values.animation.is_none()
                    }
                    Change::AllCreatureTypes => true,
                    _ => false,
                })
            || values.colors.as_ref().is_some_and(|colors| {
                colors
                    .iter()
                    .enumerate()
                    .any(|(i, c)| *c == Color::C || colors[..i].contains(c))
            })
            || (!values.keywords.is_empty()
                && !crate::supported_temporary_keywords(&values.keywords))
            || values.animation.as_ref().is_some_and(|animation| {
                ((values.base_power.is_none() || values.base_toughness.is_none())
                    && values.base_from.is_none()
                    && !(self.env.context == Context::Activated
                        && *what
                            == (SetExpr::One {
                                object: Ref::Source,
                            })
                        && values.base_power.is_none()
                        && values.base_toughness.is_none()
                        && animation.add_artifact
                        && !animation.replace_creature_subtypes
                        && animation.creature_subtypes.is_empty()))
                    || (animation.replace_creature_subtypes
                        && animation.creature_subtypes.is_empty())
                    || animation
                        .creature_subtypes
                        .iter()
                        .enumerate()
                        .any(|(i, subtype)| {
                            !is_creature_subtype(subtype)
                                || animation.creature_subtypes[..i].contains(subtype)
                        })
            })
        {
            return unaudited("characteristic setter values or duration");
        }
        if let Some(amount) = &values.base_from
            && !amount.is_announced_x()
        {
            self.audit_verb_amount(amount)?;
        }
        self.audit_continuous_objects(what)?;
        Ok(())
    }

    fn audit_continuous_objects(&self, what: &SetExpr) -> Result<(), KirError> {
        self.audit_continuous_source(what)?;
        match what {
            SetExpr::One {
                object: Ref::Source,
            } => Ok(()),
            SetExpr::One {
                object: Ref::Target { slot },
            } if matches!(
                self.domain(*slot)?,
                TargetDomain::BattlefieldCreature
                    | TargetDomain::ControlledBattlefieldCreature
                    | TargetDomain::BattlefieldPermanent
                    | TargetDomain::ControlledBattlefieldPermanent
            ) =>
            {
                Ok(())
            }
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.bound_filter(
                &ZoneExpr::Battlefield,
                &self.without_source_exclusion(filter)?,
            ),
            _ => unaudited("continuous effect objects"),
        }
    }

    fn audit_continuous_source(&self, what: &SetExpr) -> Result<(), KirError> {
        // CR 113.6, 400.7, 611.2c: the executor captures battlefield
        // incarnations. An ability's off-battlefield source requires a
        // different capture, even if the card later enters the battlefield.
        // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
        if *what == SetExpr::source() && self.env.source_zone != FunctioningZone::Battlefield {
            return unaudited("continuous effect on a source outside the battlefield");
        }
        Ok(())
    }

    /// CR 615.1, 615.7, 611.2a: "prevent all [combat] damage that would be
    /// dealt this turn", optionally only by announced or matching sources,
    /// and "prevent the next N damage that would be dealt to [an announced
    /// recipient] this turn". Matching sources are read when the damage
    /// would be dealt (CR 609.7a); an announced source or recipient is bound
    /// to the incarnation it named.
    pub(super) fn audit_resolved_prevention(
        &self,
        prevention: &ResolvedPrevention,
        until: Until,
    ) -> Result<(), KirError> {
        if until != Until::EndOfTurn {
            return unaudited("prevention duration");
        }
        let any_kind = matches!(
            prevention.kind,
            DamageKindFilter::All | DamageKindFilter::Combat
        );
        match (&prevention.shield, &prevention.to, &prevention.by) {
            (PreventionShield::All, None, None) if any_kind => Ok(()),
            (PreventionShield::All, None, Some(PreventionSources::Matching { filter }))
                if any_kind
                    && !filter.0.is_empty()
                    && damage_source_pred_valid(filter)
                    && !names_object(filter) =>
            {
                Ok(())
            }
            (
                PreventionShield::All,
                None,
                Some(PreventionSources::One {
                    object: Ref::Target { slot },
                }),
            ) if any_kind && self.creature_target(*slot)? => Ok(()),
            (PreventionShield::Next { amount }, Some(Ref::Target { slot }), None)
                if prevention.kind == DamageKindFilter::All
                    && *amount > Quantity::zero()
                    && matches!(
                        self.domain(*slot)?,
                        TargetDomain::AnyDamageTarget | TargetDomain::BattlefieldCreature
                    ) =>
            {
                Ok(())
            }
            _ => unaudited("prevention shape"),
        }
    }

    pub(super) fn audit_combat_prohibition(
        &self,
        affects: &CombatProhibitionScope<Ref>,
        restriction: CombatRequirement,
        until: Until,
    ) -> Result<(), KirError> {
        use CombatRequirement as R;
        if until != Until::EndOfTurn {
            return unaudited("combat prohibition duration");
        }
        match (affects, restriction) {
            (
                CombatProhibitionScope::Target {
                    target: Ref::Target { slot },
                },
                R::CantAttack | R::CantBlock | R::CantAttackOrBlock | R::CantBeBlocked,
            ) if self.domain(*slot)? == &TargetDomain::BattlefieldCreature => Ok(()),
            // CR 508.1d, 609.4: "attacks this turn if able" and "can attack
            // this turn as though it didn't have defender" on one announced
            // creature or the ability's own source.
            (
                CombatProhibitionScope::Target {
                    target: Ref::Target { slot },
                },
                R::AttackEachCombat,
            ) if self.domain(*slot)? == &TargetDomain::BattlefieldCreature => Ok(()),
            (
                CombatProhibitionScope::Target {
                    target: Ref::Target { slot },
                },
                R::AttackAsThoughNoDefender,
            ) if self.creature_target(*slot)? => Ok(()),
            // CR 611.2c, 301.5f, 303.4m: the ability's own source or the
            // permanent it is attached to, while it remains a battlefield
            // creature at resolution.
            (
                CombatProhibitionScope::Target {
                    target: Ref::Source | Ref::AttachedTo,
                },
                R::CantAttack
                | R::CantBlock
                | R::CantAttackOrBlock
                | R::CantBeBlocked
                | R::AttackEachCombat
                | R::AttackAsThoughNoDefender,
            ) => Ok(()),
            (
                CombatProhibitionScope::Creatures {}
                | CombatProhibitionScope::CreaturesWithoutFlying {},
                R::CantBlock,
            ) => Ok(()),
            _ => unaudited("combat prohibition recipient or action"),
        }
    }

    pub(super) fn audit_modify(
        &self,
        what: &SetExpr,
        layer: Layer,
        change: &Change,
        until: Until,
    ) -> Result<Tiers, KirError> {
        self.audit_continuous_source(what)?;
        match (layer, change, until) {
            // CR 611.2c, 613.4c, 514.2: a fixed signed P/T modification of
            // the exact source, one announced creature or a board-wide set
            // until end of turn.
            (
                Layer::PowerToughnessModify,
                Change::PowerToughness { power, toughness },
                Until::EndOfTurn,
            ) if power.as_fixed().is_some() && toughness.as_fixed().is_some() => match what {
                SetExpr::One {
                    object: Ref::Source,
                } => Ok(Tiers::ALL),
                // CR 301.5f, 303.4m: the source's host.
                SetExpr::One {
                    object: Ref::AttachedTo,
                } => Ok(Tiers::EXECUTES),
                // CR 702.83a, 603.10: the creature an attack event names
                // ("that creature"), bound to the exact declared incarnation.
                SetExpr::One {
                    object: Ref::EventObject { .. },
                } => Ok(Tiers::EXECUTES),
                SetExpr::One {
                    object: Ref::Target { slot },
                } => match self.domain(*slot)? {
                    TargetDomain::BlockingBattlefieldCreature
                    | TargetDomain::ControlledBattlefieldCreature => Ok(Tiers::ALL),
                    _ if self.creature_target(*slot)? => Ok(Tiers::ALL),
                    _ => unaudited("pump target domain"),
                },
                // CR 613.4c: a P/T change applies to creatures; the set is
                // read through the general battlefield query and recovered
                // as a creature-only capture.
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } if filter.0.contains(&Atom::Type {
                    kind: CardKind::Creature,
                }) =>
                {
                    // CR 702.91a, 109.1: "each other": a permanent's own
                    // ability may exclude its exact source from the set.
                    Self::audited_filter(
                        &ZoneExpr::Battlefield,
                        &self.without_source_exclusion(filter)?,
                    )
                    .map(|()| Tiers::EXECUTES)
                }
                _ => unaudited("pump set"),
            },
            // CR 608.2h, 611.2c, 613.4c: a P/T change by a resolution count,
            // read once as the effect begins, of the exact source of an
            // ability, one announced creature or a board-wide creature set.
            // Both counted deltas read the same count; announced X is never
            // mixed in.
            (
                Layer::PowerToughnessModify,
                change @ Change::PowerToughnessX { power, toughness },
                Until::EndOfTurn,
            ) if change.counted_x().is_some() => {
                let x = change.counted_x().expect("guarded");
                if [power, toughness].iter().any(|delta| {
                    matches!(delta, PumpDelta::X { .. })
                        || delta.counted().is_some_and(|amount| amount != x)
                }) {
                    return unaudited("mixed pump counts");
                }
                match x {
                    Amount::StatOf {
                        object: Ref::Source,
                        ..
                    } if self.env.context != Context::Spell => {}
                    Amount::StatOf {
                        object: Ref::Target { slot },
                        ..
                    } if self.target_has_facts(*slot) => {}
                    _ => self.audit_verb_amount(x)?,
                }
                match what {
                    SetExpr::One {
                        object: Ref::Source,
                    } if self.env.context != Context::Spell => Ok(Tiers::EXECUTES),
                    SetExpr::One {
                        object: Ref::AttachedTo,
                    } => Ok(Tiers::EXECUTES),
                    // CR 603.2, 608.2c, 608.2h: the creature an attack event names,
                    // bound to the exact declared incarnation.
                    SetExpr::One {
                        object: Ref::EventObject { .. },
                    } => Ok(Tiers::EXECUTES),
                    SetExpr::One {
                        object: Ref::Target { slot },
                    } if self.creature_target(*slot)? => Ok(Tiers::EXECUTES),
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    } if filter.0.contains(&Atom::Type {
                        kind: CardKind::Creature,
                    }) =>
                    {
                        Self::audited_filter(
                            &ZoneExpr::Battlefield,
                            &self.without_source_exclusion(filter)?,
                        )
                        .map(|()| Tiers::EXECUTES)
                    }
                    _ => unaudited("counted pump recipient"),
                }
            }
            (
                Layer::PowerToughnessModify,
                Change::PowerToughnessX { power, toughness },
                Until::EndOfTurn,
            ) if matches!(power, PumpDelta::X { .. })
                || matches!(toughness, PumpDelta::X { .. }) =>
            {
                let valid = match what {
                    SetExpr::One {
                        object: Ref::Source,
                    } => self.env.context == Context::Activated,
                    SetExpr::One {
                        object: Ref::Target { slot },
                    } => self.creature_target(*slot)?,
                    _ => false,
                };
                if valid {
                    Ok(Tiers::EXECUTES)
                } else {
                    unaudited("announced X pump recipient")
                }
            }
            // CR 611.2c, 613.1f, 514.2: the exact source gains keywords until
            // end of turn.
            (Layer::Ability, Change::AddKeywords { keywords }, Until::EndOfTurn)
                if *what == SetExpr::source()
                    && self.env.context == Context::Activated
                    && crate::supported_temporary_keywords(keywords) =>
            {
                Ok(Tiers::EXECUTES)
            }
            (Layer::Ability, Change::AddKeywords { keywords }, Until::EndOfTurn)
                if crate::supported_temporary_keywords(keywords) =>
            {
                match what {
                    SetExpr::One {
                        object: Ref::Target { slot },
                    } if self.creature_target(*slot)? => Ok(Tiers::EXECUTES),
                    // CR 301.5f, 303.4m: the source's host.
                    SetExpr::One {
                        object: Ref::AttachedTo,
                    } => Ok(Tiers::EXECUTES),
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    } => {
                        Self::audited_filter(
                            &ZoneExpr::Battlefield,
                            &self.without_source_exclusion(filter)?,
                        )?;
                        Ok(Tiers::EXECUTES)
                    }
                    _ => unaudited("keyword grant targets"),
                }
            }
            _ => unaudited("verb"),
        }
    }
}

/// CR 613.4c: a targeted pump names the temporary P/T surface and a
/// board-wide pump the reviewed wipe surface. The source pump is named by
/// its complete ability (`Definition::requirements`). CR 613.1f: the
/// source's own keyword grant.
pub(super) fn capabilities(what: &SetExpr, change: &Change, out: &mut BTreeSet<Capability>) {
    if let Change::AddKeywords { keywords } = change {
        grant_capabilities(keywords, out);
    }
    match (what, change) {
        (
            SetExpr::One {
                object: Ref::Target { .. } | Ref::EventObject { .. } | Ref::AttachedTo,
            },
            Change::PowerToughness { .. },
        ) => {
            out.insert(Capability::TemporaryPowerToughnessV1);
        }
        (SetExpr::Matching { .. }, Change::PowerToughness { .. }) => {
            out.insert(Capability::BoardWipesV1);
        }
        (_, Change::PowerToughnessX { .. }) => {
            out.insert(Capability::ResolvedCharacteristicsV1);
        }
        (
            SetExpr::One {
                object: Ref::Source,
            },
            Change::AddKeywords { .. },
        ) => {
            out.insert(Capability::ActivatedSourceKeywordGrantV1);
        }
        _ => {}
    }
}

pub(super) fn grant_capabilities(keywords: &[KeywordAbility], out: &mut BTreeSet<Capability>) {
    // Preserve the existing grant capabilities and fence the new keywords
    // by the same consumers that implement their intrinsic forms.
    for keyword in keywords {
        if matches!(
            keyword,
            KeywordAbility::Shroud | KeywordAbility::Fear | KeywordAbility::Intimidate
        ) {
            out.extend(crate::intrinsic_keyword_capability(*keyword));
        }
    }
}

/// CR 615.1, 615.7: an all-damage prevention or a damage-budget shield.
pub(super) fn prevention_capabilities(
    prevention: &ResolvedPrevention,
    out: &mut BTreeSet<Capability>,
) {
    out.insert(match prevention.shield {
        PreventionShield::All => Capability::DamagePreventionV1,
        PreventionShield::Next { .. } => Capability::DamageBudgetPreventionV1,
    });
}

/// A resolved prevention outlives its stack object, so its damage-time
/// source filter has no source identity to compare: an `Is`/`IsNot`
/// reference at any depth is unaudited.
fn names_object(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::Is { .. } | Atom::IsNot { .. } => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(names_object),
        _ => false,
    })
}
