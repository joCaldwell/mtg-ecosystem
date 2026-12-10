//! Continuous effect and replacement operands (CR 611.2c, 613).
use super::*;

impl Walk<'_, '_> {
    /// CR 611.2a-c, 613: one resolving continuous effect. Each
    /// [`ContinuousKind`] keeps its own recipient rule and lasts as
    /// [`ContinuousKind::admits_until`] says:
    /// - control (layer 2) alone;
    /// - a signed power/toughness change (7c) alone;
    /// - a keyword grant (6) alone;
    /// - otherwise a characteristic setter over layers 4-7b.
    pub(super) fn audit_continuous(
        &self,
        what: &SetExpr,
        changes: &[Change],
        until: &Until,
    ) -> Result<Tiers, KirError> {
        self.audit_continuous_source(what)?;
        // CR 400.7, 611.2c: an event object is captured as the battlefield
        // incarnation its event names. An object that died, was cast or
        // left, or a damage source that may be a spell, is not one.
        if let SetExpr::One {
            object: Ref::EventObject { role },
        } = what
            && !matches!(
                role,
                EventObjectRole::Entered
                    | EventObjectRole::Attacked
                    | EventObjectRole::CombatCounterpart
                    | EventObjectRole::Damaged
            )
        {
            return unaudited("continuous event object zone");
        }
        if changes
            .iter()
            .enumerate()
            .any(|(i, c)| changes[..i].iter().any(|d| same_change_kind(c, d)))
        {
            return unaudited("repeated continuous change");
        }
        if let Some(refusal) = ContinuousKind::duration_refusal(what, changes, until) {
            return unaudited(refusal);
        }
        // CR 500.5a, 511.2: an effect "until end of combat" ends as its
        // combat phase ends. It is made only where the program runs inside
        // a combat phase, so it ends as that combat phase ends.
        if *until == Until::EndOfCombat && !self.env.in_combat {
            return unaudited("end of combat outside a combat phase");
        }
        // CR 608.2c, 701.47a: each member of a bound pool (Amass's Army)
        // gains one creature subtype for as long as it remains.
        if let SetExpr::Pool {
            pool: Ref::BoundVar { .. },
        } = what
        {
            return match changes {
                [
                    Change::Subtypes {
                        op: ChangeOp::Add,
                        family: SubtypeFamily::Creature,
                        subtypes,
                    },
                ] if creature_subtypes(subtypes) => Ok(Tiers::EXECUTES),
                _ => unaudited("bound characteristic setter type or duration"),
            };
        }
        match Shape::of(changes) {
            Shape::Control(controller) => self
                .audit_gain_control(what, controller, until)
                .map(|()| Tiers::EXECUTES),
            // CR 611.2a, 800.4m: a pump that outlives its turn is reviewed
            // for execution only.
            Shape::Pump(power, toughness) => {
                let tiers = self.audit_pump(what, power, toughness)?;
                Ok(match until {
                    Until::EndOfTurn => tiers,
                    _ => tiers.meet(Tiers::EXECUTES),
                })
            }
            Shape::Grant(keywords) => {
                if let Until::AsLongAs { cond } = until {
                    self.audit_grant_bound(cond, what)?;
                }
                self.audit_temporary_grant(what, keywords)
            }
            Shape::Setter => self
                .audit_characteristic_set(what, changes, until)
                .map(|()| Tiers::EXECUTES),
        }
    }

    /// CR 611.2b: an "as long as" bound, read at [`CondSite::Duration`]
    /// with the source and the effect's controller. A spell's source is
    /// never on the battlefield, so only a permanent's ability has one.
    /// The recipient is `objects` when it is one announced target, captured
    /// as the effect begins (CR 611.2c).
    fn audit_as_long_as(&self, cond: &Cond, objects: &SetExpr, what: &str) -> Result<(), KirError> {
        if self.env.context == Context::Spell {
            return unaudited(what);
        }
        let recipient = match objects {
            SetExpr::One {
                object: Ref::Target { slot },
            } => Some(*slot),
            _ => None,
        };
        check_cond(CondSite::Duration { recipient }, cond)
    }

    /// CR 611.2b: a keyword grant's bound reads only the source or the
    /// effect's controller. A bound that reads its recipient is refused by
    /// name until a grant with one is proven to survive its source leaving.
    fn audit_grant_bound(&self, cond: &Cond, what: &SetExpr) -> Result<(), KirError> {
        const WHAT: &str = "keyword grant duration";
        if self.env.context == Context::Spell {
            return unaudited(WHAT);
        }
        match check_cond(CondSite::Duration { recipient: None }, cond) {
            Ok(()) => Ok(()),
            Err(err) => match self.audit_as_long_as(cond, what, WHAT) {
                Ok(()) => unaudited("keyword grant bound reads its recipient"),
                Err(_) => Err(err),
            },
        }
    }

    /// CR 611.2b: a play permission's bound reads only the source or the
    /// effect's controller ("for as long as you control [this]"). A bound
    /// that reads the permitted card or any other object is refused by name:
    /// its card stops being the same object when it leaves exile (CR 400.7).
    pub(super) fn audit_play_permission_bound(&self, cond: &Cond) -> Result<(), KirError> {
        const WHAT: &str = "play permission bound";
        if self.env.context == Context::Spell {
            return unaudited(WHAT);
        }
        check_cond(CondSite::Duration { recipient: None }, cond).or_else(|_| unaudited(WHAT))
    }

    fn audit_gain_control(
        &self,
        what: &SetExpr,
        controller: &PlayerExpr,
        until: &Until,
    ) -> Result<(), KirError> {
        if let Until::AsLongAs { cond } = until {
            self.audit_as_long_as(cond, what, "gain control duration")?;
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
        // CR 603.7c, 611.2c: a delayed ability can fix control on the
        // battlefield incarnation proved by its creator's event.
        match what {
            SetExpr::Captured {} => self.audit_control_set(what),
            _ => self.audit_continuous_objects(what),
        }
    }

    /// CR 611.2c-d, 613.1d-f, 613.4b: fixed values a resolving effect
    /// installs on its captured recipients. Layer 4 adds artifact, or
    /// animates (creature, optionally artifact, with fixed creature
    /// subtypes) or grants every creature type. An animation sets both base
    /// stats, except an activated source that becomes an artifact creature
    /// with its printed stats (CR 208.3).
    fn audit_characteristic_set(
        &self,
        what: &SetExpr,
        changes: &[Change],
        until: &Until,
    ) -> Result<(), KirError> {
        if let Until::AsLongAs { cond } = until {
            self.audit_as_long_as(cond, what, "characteristic setter values or duration")?;
        }
        // CR 707.2, 613.2a: a copy effect's shape is checked with its verb.
        if let [Change::Copy { .. }] = changes {
            return self.audit_continuous_objects(what);
        }
        let mut animation = None;
        let mut subtypes = None;
        let mut base = None;
        let mut grants = false;
        let mut removes = false;
        for change in changes {
            let valid = match change {
                Change::AddTypes { kinds } => match kinds.as_slice() {
                    [CardKind::Artifact] => true,
                    [CardKind::Creature] => {
                        animation = Some(false);
                        true
                    }
                    [CardKind::Artifact, CardKind::Creature] => {
                        animation = Some(true);
                        true
                    }
                    _ => false,
                },
                Change::Subtypes {
                    op,
                    family: SubtypeFamily::Creature,
                    subtypes: listed,
                } => {
                    subtypes = Some(*op);
                    creature_subtypes(listed)
                }
                Change::AllCreatureTypes => true,
                // CR 105.4: distinct colors, never colorless; a chosen set
                // is checked as it is named (`ChosenValue::within`).
                Change::Colors { colors, .. } => match colors {
                    ColorsValue::Listed { colors } => colors_within(colors, 0, 5),
                    ColorsValue::Chosen { .. } => true,
                    // A source's entry choice is read only by a static.
                    ColorsValue::SourceChosen {} => false,
                },
                Change::AddKeywords { keywords } => {
                    grants = true;
                    crate::supported_temporary_keywords(keywords)
                }
                Change::SetPowerToughness { power, toughness } => {
                    base = Some((power, toughness));
                    match (power, toughness) {
                        (Some(power), Some(toughness))
                            if power.as_fixed().is_none() || toughness.as_fixed().is_none() =>
                        {
                            // CR 611.2d: one value read once for both stats.
                            if power != toughness {
                                return unaudited("characteristic setter values or duration");
                            }
                            if !power.is_announced_x() {
                                self.audit_verb_amount(power)?;
                            }
                            true
                        }
                        _ => [power, toughness]
                            .into_iter()
                            .flatten()
                            .all(|amount| amount.as_fixed().is_some()),
                    }
                }
                // CR 113.10, 613.1f: a recipient loses every ability.
                Change::RemoveAllAbilities {
                    except_own_grants: false,
                } => {
                    removes = true;
                    true
                }
                _ => false,
            };
            if !valid {
                return unaudited("characteristic setter values or duration");
            }
        }
        // CR 205.1a-b, 205.3d: creature subtypes belong to an animation or
        // to an announced creature ("becomes a blue Frog").
        let both_stats = matches!(base, Some((Some(_), Some(_))));
        let crew = self.env.context == Context::Activated
            && *what == SetExpr::source()
            && animation == Some(true)
            && subtypes.is_none()
            && base.is_none();
        let creature_target = match what {
            SetExpr::One {
                object: Ref::Target { slot },
            } => self.creature_target(*slot)?,
            _ => false,
        };
        if (subtypes.is_some() && animation.is_none() && !creature_target)
            || (animation.is_some() && !both_stats && !crew)
            // One effect's grants and its ability loss apply together in
            // layer 6 (CR 613.6); no admitted card has both.
            || (removes && grants)
        {
            return unaudited("characteristic setter values or duration");
        }
        if self.spell_target(what)? {
            // CR 611.2c, 400.7a: a colour set on a spell lasts while it is on
            // the stack and carries to the permanent it becomes; a later
            // zone change ends it (CR 400.7).
            if matches!(until, Until::AsLongAs { .. })
                || !changes
                    .iter()
                    .all(|change| matches!(change, Change::Colors { .. }))
            {
                return unaudited("characteristic setter on a spell");
            }
            return Ok(());
        }
        self.audit_continuous_objects(what)?;
        Ok(())
    }

    /// An announced spell, or a spell or permanent (CR 109.2-b).
    fn spell_target(&self, what: &SetExpr) -> Result<bool, KirError> {
        let SetExpr::One {
            object: Ref::Target { slot },
        } = what
        else {
            return Ok(false);
        };
        Ok(match self.domain(*slot)? {
            TargetDomain::Stack {
                classes,
                target_count: None,
                ..
            } => classes.as_slice() == [crate::StackTargetClass::Spell],
            domain => *domain == TargetDomain::StackOrBattlefield,
        })
    }

    /// CR 611.2c, 613.1f, 514.2: admitted keywords, for as long as
    /// [`ContinuousKind::admits_until`] says, on the
    /// source of an ability that functions on the battlefield (the
    /// incarnation it names, CR 400.7), one announced permanent, the
    /// source's host or a checked board set. The keyword's own rules govern
    /// its operation (CR 702).
    fn audit_temporary_grant(
        &self,
        what: &SetExpr,
        keywords: &[KeywordAbility],
    ) -> Result<Tiers, KirError> {
        // An empty list is a grant of quoted abilities alone.
        if !keywords.is_empty() && !crate::supported_temporary_keywords(keywords) {
            return unaudited("keyword grant targets");
        }
        match what {
            SetExpr::One {
                object: Ref::Source,
            } => self.audit_continuous_source(what).map(|()| Tiers::EXECUTES),
            SetExpr::One {
                object: Ref::Target { slot },
            } if matches!(
                self.domain(*slot)?,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            ) =>
            {
                Ok(Tiers::EXECUTES)
            }
            // CR 301.5f, 303.4m: the source's host.
            SetExpr::One {
                object: Ref::AttachedTo,
            } => Ok(Tiers::EXECUTES),
            // CR 608.2b: each announced permanent still legal as the effect
            // begins ("each gain double strike").
            SetExpr::Targets { slots } => {
                self.battlefield_target_set(slots).map(|()| Tiers::EXECUTES)
            }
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
            // CR 611.2c, 608.2c: "they" is the set an earlier continuous
            // step of this sequence captured, every member a battlefield
            // incarnation. The reference walk proves the step dominates.
            SetExpr::Pool {
                pool:
                    Ref::StepResult {
                        step,
                        role: StepRole::Objects,
                    },
            } if self
                .steps
                .get(*step as usize)
                .and_then(Option::as_ref)
                .is_some_and(|p| p.signature.verb == EvaluatedVerb::Continuous) =>
            {
                Ok(Tiers::EXECUTES)
            }
            _ => unaudited("keyword grant targets"),
        }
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
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            ) =>
            {
                Ok(())
            }
            // CR 608.2b: each announced permanent still legal as the effect
            // begins.
            SetExpr::Targets { slots } => self.battlefield_target_set(slots),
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
        // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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
        until: &Until,
    ) -> Result<(), KirError> {
        if *until != Until::EndOfTurn {
            return unaudited("prevention duration");
        }
        let any_kind = matches!(
            prevention.kind,
            DamageKindFilter::All | DamageKindFilter::Combat
        );
        match (&prevention.shield, &prevention.to, &prevention.by) {
            (PreventionShield::All, None, None) if any_kind => Ok(()),
            (
                PreventionShield::All,
                Some(DamageTo::Players {
                    players: PlayerExpr::EachPlayer,
                }),
                None,
            ) if any_kind => Ok(()),
            (PreventionShield::All, Some(DamageTo::Ref { who }), None)
                if any_kind && *who == Ref::controller(self.env.context) =>
            {
                Ok(())
            }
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
            // CR 615.7: the shield belongs to the chosen permanent or player.
            // CR 120.1 governs whether the recipient can be dealt damage.
            (
                PreventionShield::Next { amount },
                Some(DamageTo::Ref {
                    who: Ref::Target { slot },
                }),
                None,
            ) if prevention.kind == DamageKindFilter::All
                && *amount > Quantity::zero()
                && matches!(
                    self.domain(*slot)?,
                    TargetDomain::AnyDamageTarget
                        | TargetDomain::PlayerOrPlaneswalker
                        | TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                ) =>
            {
                Ok(())
            }
            _ => unaudited("prevention shape"),
        }
    }

    pub(super) fn audit_combat_prohibition(
        &self,
        affects: &CombatProhibitionScope<SetExpr>,
        restriction: CombatRequirement,
        until: &Until,
    ) -> Result<(), KirError> {
        use CombatRequirement as R;
        if !affects.admits_until(until) {
            return unaudited("combat prohibition duration");
        }
        match (affects, restriction) {
            // CR 608.2b, 611.2c: one announced permanent with any printed
            // qualifier; the filter is rechecked as resolution starts, and
            // whether it is a creature is read as it would attack or block
            // (CR 508.1a, 509.1a), so a noncreature target is restricted
            // once it becomes one (detain, CR 701.35a).
            (
                CombatProhibitionScope::Target {
                    target:
                        SetExpr::One {
                            object: Ref::Target { slot },
                        },
                },
                R::CantAttack | R::CantBlock | R::CantAttackOrBlock | R::CantBeBlocked,
            ) if self.permanent_target(*slot)? => Ok(()),
            // CR 508.1d, 609.4: "attacks this turn if able" and "can attack
            // this turn as though it didn't have defender" on one announced
            // creature or the ability's own source.
            (
                CombatProhibitionScope::Target {
                    target:
                        SetExpr::One {
                            object: Ref::Target { slot },
                        },
                },
                R::AttackEachCombat,
            ) if self.unqualified_creature_target(*slot)? => Ok(()),
            (
                CombatProhibitionScope::Target {
                    target:
                        SetExpr::One {
                            object: Ref::Target { slot },
                        },
                },
                R::AttackAsThoughNoDefender,
            ) if self.creature_target(*slot)? => Ok(()),
            // CR 611.2c, 301.5f, 303.4m: the ability's own source or the
            // permanent it is attached to, while it remains a battlefield
            // creature at resolution.
            // CR 601.2c, 608.2b, 611.2c: every legal member of an announced
            // group or a variable occurrence's sole slot, each restricted
            // alone as its one-target form.
            (
                CombatProhibitionScope::Target {
                    target: SetExpr::Targets { slots },
                },
                restriction,
            ) if slots.len() >= 2 || slots == &[0] => slots.iter().try_for_each(|slot| {
                self.audit_combat_prohibition(
                    &CombatProhibitionScope::Target {
                        target: SetExpr::target(*slot),
                    },
                    restriction,
                    until,
                )
            }),
            (
                CombatProhibitionScope::Target {
                    target:
                        SetExpr::One {
                            object: Ref::Source | Ref::AttachedTo,
                        },
                },
                R::CantAttack
                | R::CantBlock
                | R::CantAttackOrBlock
                | R::CantBeBlocked
                | R::AttackEachCombat
                | R::AttackAsThoughNoDefender,
            ) => Ok(()),
            // CR 611.2c, 109.5: a class read at each declaration, its "you"
            // the saved controller; it names no source object.
            (CombatProhibitionScope::Matching { filter }, R::CantBlock)
                if !filter.0.is_empty()
                    && super::super::statics::declaration_pred_valid(filter)
                    && !names_object(filter) =>
            {
                Ok(())
            }
            _ => unaudited("combat prohibition recipient or action"),
        }
    }

    /// CR 611.2a-c: each installed rule lasts as
    /// [`InstallableRule::admits_until`] says. An unpreventable-damage rule
    /// names no source or recipient (CR 615.12). An activation ban names one
    /// announced permanent and forbids all its activated abilities (detain,
    /// CR 701.35a); no resolving producer forbids only nonmana abilities.
    /// An installed spell grant names one caster, read as it is installed,
    /// and neither a spell filter nor an ordinal: the turn's casts before it
    /// was installed are not its to count. An untap skip names one
    /// battlefield permanent.
    pub(super) fn audit_installed_rule(
        &self,
        rule: &InstallableRule,
        until: &Until,
    ) -> Result<(), KirError> {
        if !rule.admits_until(until) {
            return unaudited("installed rule duration");
        }
        match rule {
            InstallableRule::Activation(ActivationProhibition {
                affects: Ref::Target { slot },
                abilities: ActivationBan::All,
            }) if self.permanent_target(*slot)? => Ok(()),
            InstallableRule::Activation(_) => unaudited("installed activation ban scope"),
            InstallableRule::Player(_) => Ok(()),
            InstallableRule::DamageCantBePrevented {
                event:
                    DamageEvent {
                        by: None,
                        to: None,
                        involving: None,
                        ..
                    },
            } => Ok(()),
            InstallableRule::DamageCantBePrevented { .. } => {
                unaudited("qualified unpreventable damage")
            }
            InstallableRule::SpellRule(rule)
                if matches!(rule.caster, PlayerExpr::Is { .. }) && rule.admitted() =>
            {
                Ok(())
            }
            InstallableRule::SpellRule(_) => unaudited("installed spell rule scope"),
            // CR 400.7, 502.3: one announced permanent, or the battlefield
            // object its trigger event names.
            InstallableRule::UntapSkip {
                affects: Ref::Target { slot },
                ..
            } if self.permanent_target(*slot)? => Ok(()),
            InstallableRule::UntapSkip {
                affects: Ref::EventObject { role },
                ..
            } if self
                .env
                .event
                .is_some_and(|event| event.pattern().supplies_battlefield_object(*role)) =>
            {
                Ok(())
            }
            InstallableRule::UntapSkip { .. } => unaudited("installed untap skip scope"),
        }
    }

    /// CR 208.3a, 611.2c, 613.4c, 514.2: a signed P/T change captures the
    /// printed permanent recipients for as long as
    /// [`ContinuousKind::admits_until`] says. Layer 7 applies
    /// the change while a captured permanent is a creature.
    fn audit_pump(
        &self,
        what: &SetExpr,
        power: &Amount,
        toughness: &Amount,
    ) -> Result<Tiers, KirError> {
        let permanent_target = |slot| -> Result<bool, KirError> {
            Ok(matches!(
                self.domain(slot)?,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            ))
        };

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
                // CR 702.83a, 603.10: the creature an attack event names
                // ("that creature"), bound to the exact declared incarnation.
                SetExpr::One {
                    object: Ref::EventObject { .. },
                } => Ok(Tiers::EXECUTES),
                SetExpr::One {
                    object: Ref::Target { slot },
                } => match permanent_target(*slot)? {
                    true => Ok(Tiers::ALL),
                    false => unaudited("pump target domain"),
                },
                // CR 608.2b: each announced permanent still legal as the
                // effect begins ("they each get").
                SetExpr::Targets { slots } => {
                    for slot in slots {
                        if !permanent_target(*slot)? {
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
                    Self::audited_filter(
                        &ZoneExpr::Battlefield,
                        &self.without_source_exclusion(filter)?,
                    )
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
                    object: Ref::Target { slot },
                } => permanent_target(*slot)?,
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
        self.counted_pump_recipient(what)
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
            // CR 603.2, 608.2c, 608.2h: the creature an attack event names,
            // bound to the exact declared incarnation.
            SetExpr::One {
                object: Ref::EventObject { .. },
            } => Ok(Tiers::EXECUTES),
            SetExpr::One {
                object: Ref::Target { slot },
            } if matches!(
                self.domain(*slot)?,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            ) =>
            {
                Ok(Tiers::EXECUTES)
            }
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => Self::audited_filter(
                &ZoneExpr::Battlefield,
                &self.without_source_exclusion(filter)?,
            )
            .map(|()| Tiers::EXECUTES),
            _ => unaudited("counted pump recipient"),
        }
    }
}

/// How the checker groups a resolving effect's changes (CR 613.1).
enum Shape<'a> {
    Control(&'a PlayerExpr),
    Pump(&'a Amount, &'a Amount),
    Grant(&'a [KeywordAbility]),
    Setter,
}

impl<'a> Shape<'a> {
    /// The operands of [`ContinuousKind::of`], whose duration rule the
    /// caller has already applied.
    fn of(changes: &'a [Change]) -> Self {
        match changes {
            [Change::Controller { player }] => Self::Control(player),
            [Change::PowerToughness { power, toughness }] => Self::Pump(power, toughness),
            [Change::AddKeywords { keywords }, ..] if ContinuousKind::grants(changes) => {
                Self::Grant(keywords)
            }
            _ if ContinuousKind::grants(changes) => Self::Grant(&[]),
            _ => Self::Setter,
        }
    }
}

fn same_change_kind(a: &Change, b: &Change) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// Distinct creature subtypes (CR 205.3m).
fn creature_subtypes(subtypes: &[String]) -> bool {
    !subtypes.is_empty()
        && subtypes
            .iter()
            .enumerate()
            .all(|(i, subtype)| is_creature_subtype(subtype) && !subtypes[..i].contains(subtype))
}

/// CR 613.4c: a targeted pump names the temporary P/T surface and a
/// board-wide pump the reviewed wipe surface; a pump that reads a value as
/// it begins names resolved characteristics. The source pump is named by
/// its complete ability (`Definition::requirements`). CR 613.1b: a control
/// change; CR 613.1d-f, 613.4b: a characteristic setter. CR 613.1f: the
/// source's own keyword grant.
pub(super) fn capabilities(
    what: &SetExpr,
    changes: &[Change],
    until: &Until,
    out: &mut BTreeSet<Capability>,
) {
    for change in changes {
        match change {
            Change::AddKeywords { keywords } => grant_capabilities(keywords, out),
            // CR 113.10a: the surface a static's activated grant names.
            Change::GrantAbility {
                ability: GrantedAbility::Activated(_),
            } => {
                out.insert(Capability::GrantedActivatedAbilitiesV1);
            }
            _ => {}
        }
    }
    match (Shape::of(changes), what) {
        (Shape::Control(_), _) => {
            out.insert(Capability::ResolvedControlV1);
        }
        // CR 611.2a-b: a pump or grant that outlives its turn names the
        // lasting resolved-characteristics surface.
        (Shape::Pump(..) | Shape::Grant(_), _) if *until != Until::EndOfTurn => {
            out.insert(Capability::ResolvedCharacteristicsV1);
        }
        (Shape::Pump(power, toughness), _)
            if power.as_fixed().is_none() || toughness.as_fixed().is_none() =>
        {
            out.insert(Capability::ResolvedCharacteristicsV1);
        }
        (
            Shape::Pump(..),
            SetExpr::One {
                object: Ref::Target { .. } | Ref::EventObject { .. } | Ref::AttachedTo,
            }
            | SetExpr::Targets { .. },
        ) => {
            out.insert(Capability::TemporaryPowerToughnessV1);
        }
        (Shape::Pump(..), SetExpr::Matching { .. }) => {
            out.insert(Capability::BoardWipesV1);
        }
        (
            Shape::Grant(_),
            SetExpr::One {
                object: Ref::Source,
            },
        ) => {
            out.insert(Capability::ActivatedSourceKeywordGrantV1);
        }
        (Shape::Setter, _) => {
            out.insert(Capability::ResolvedCharacteristicsV1);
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

/// Whether a filter reads its source object: names it, or reads the
/// choice it made on entry. A resolved prevention or combat class outlives
/// its stack object, so it has no source to read: such an atom at any depth
/// is unaudited.
fn names_object(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::Is { .. }
        | Atom::IsNot { .. }
        | Atom::SourceChosenColor {}
        | Atom::SourceChosenCreatureType {} => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(names_object),
        _ => false,
    })
}
