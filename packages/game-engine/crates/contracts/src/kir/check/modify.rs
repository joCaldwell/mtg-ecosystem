//! Resolving modifications: continuous effects, combat restrictions,
//! installed replacements and rules, and attachments (CR 611.2c, 613,
//! 614, 701.3).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Modify;

impl VerbDesc for Modify {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::InstallReplacement {
                rule: ReplacementRule::Destruction { what },
                ..
            } => walk.set(what),
            Verb::InstallReplacement {
                rule: ReplacementRule::Destroyed { .. },
                ..
            } => unaudited("installed static destruction replacement"),
            Verb::InstallReplacement {
                rule: rule @ ReplacementRule::Move { .. },
                until,
            } => match walk.audit_resolved_move(rule, until)? {
                MoveSubject::Target { target: slot } => walk
                    .expect(
                        &Ref::Target { slot },
                        &[RefKind::Object],
                        "move replacement target",
                    )
                    .map(drop),
                MoveSubject::Captured { objects: step, .. } => walk
                    .expect(
                        &Ref::StepResult {
                            step,
                            role: StepRole::Objects,
                        },
                        &[RefKind::Pool],
                        "move replacement damage result",
                    )
                    .map(drop),
                MoveSubject::Matching { .. } => Ok(()),
            },
            Verb::Attach { what, to } => {
                walk.expect(what, &[RefKind::Object, RefKind::Pool], "attachment")?;
                walk.expect(to, &[RefKind::Object, RefKind::Pool], "attachment host")
                    .map(drop)
            }
            Verb::InstallReplacement {
                rule: ReplacementRule::Damage { prevention },
                ..
            } => {
                if let Some(to) = &prevention.to {
                    walk.damage_to(to)?;
                }
                match &prevention.by {
                    Some(PreventionSources::One { object }) => walk
                        .expect(object, &[RefKind::Object], "prevented damage source")
                        .map(drop),
                    Some(PreventionSources::Matching { .. }) | None => Ok(()),
                }
            }
            Verb::InstallRule { rule, .. } => match rule {
                InstallableRule::Player(PlayerRestriction { player, action }) => {
                    if !action.admitted() {
                        return unaudited(match action {
                            PlayerAction::Activate { .. } => "player_restriction:activate:sources",
                            _ => "player_restriction:cast:spell_filter",
                        });
                    }
                    walk.player(player)
                }
                InstallableRule::PlayerKeywords { player, .. }
                | InstallableRule::MaximumHandSize { player, .. } => walk.player(player),
                InstallableRule::DamageCantBePrevented { .. } => Ok(()),
                InstallableRule::Activation(ActivationProhibition { affects, .. }) => walk
                    .expect(affects, &[RefKind::Object], "activation-banned permanent")
                    .map(drop),
                InstallableRule::UntapSkip { affects, .. } => walk.set(affects),
                InstallableRule::SpellRule(rule) => walk.player(&rule.caster),
            },
            Verb::RestrictCombat {
                affects,
                restriction: CombatRequirement::AttackPlayer { player },
                ..
            } => {
                walk.expect(player, &[RefKind::Player], "required defender")?;
                let CombatProhibitionScope::Target { target } = affects else {
                    return unaudited("required defender needs named attackers");
                };
                walk.set(target)
            }
            Verb::RestrictCombat {
                affects,
                restriction: CombatRequirement::CantAttackPlayer { player, .. },
                ..
            } => {
                walk.expect(player, &[RefKind::Player], "protected defender")?;
                let CombatProhibitionScope::Target { target } = affects else {
                    return unaudited("protected defender needs named attackers");
                };
                walk.set(target)
            }
            Verb::RestrictCombat { affects, .. } => match affects {
                CombatProhibitionScope::Target {
                    target: SetExpr::One { object },
                } => walk
                    .expect(object, &[RefKind::Object], "restricted creature")
                    .map(drop),
                CombatProhibitionScope::Target {
                    target: set @ SetExpr::Targets { .. },
                } => walk.set(set),
                CombatProhibitionScope::Target { .. } => unaudited("restricted creature set"),
                // Its filter binds only "you" (`audit_combat_prohibition`).
                CombatProhibitionScope::Matching { .. } => Ok(()),
            },
            Verb::Continuous { what, changes, .. } => {
                // CR 109.2b: a change can name a spell or permanent; the
                // audit admits which changes may reach the stack.
                if let SetExpr::One {
                    object: object @ Ref::Target { .. },
                } = what
                {
                    walk.expect(
                        object,
                        &[
                            RefKind::Object,
                            RefKind::StackObject,
                            RefKind::StackOrBattlefield,
                        ],
                        "object",
                    )?;
                } else if matches!(Shape::of(changes), Shape::Setter | Shape::Grant) {
                    walk.continuous_recipient(what)?;
                } else {
                    walk.set(what)?;
                }
                if changes.is_empty() {
                    return kind("empty continuous effect");
                }
                // CR 707.2, 613.2a: a copy effect makes one object a copy of
                // one permanent, and no other change shares its effect.
                if changes.iter().any(|c| matches!(c, Change::Copy { .. })) {
                    let (SetExpr::One { object }, [_]) = (what, changes.as_slice()) else {
                        return kind("copy effect shape");
                    };
                    walk.expect(object, &[RefKind::Object], "copy recipient")?;
                }
                // CR 608.2b: a missing input to one characteristic
                // cannot suppress other changes to a different recipient.
                if walk
                    .required_target
                    .is_some_and(|slot| !walk.out.target_slots.contains(&slot))
                {
                    return unaudited("optional target read only by a continuous change");
                }
                for change in changes {
                    walk.resolving_change(what, change)?;
                }
                Ok(())
            }
            _ => foreign(verb),
        }
    }

    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        _evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError> {
        match verb {
            Verb::Continuous {
                what,
                changes,
                until,
            } => return walk.audit_continuous(what, changes, until),
            Verb::RestrictCombat {
                affects,
                restriction,
                until,
            } => walk.audit_combat_prohibition(affects, *restriction, until),
            Verb::InstallRule { rule, until } => walk.audit_installed_rule(rule, until),
            Verb::InstallReplacement { rule, until } => match rule {
                ReplacementRule::Damage { prevention } => {
                    walk.audit_resolved_prevention(prevention, until)
                }
                ReplacementRule::Destruction { what } if *until == Until::EndOfTurn => {
                    walk.audit_regenerate(what)
                }
                ReplacementRule::Destruction { .. } => {
                    unaudited("destruction replacement duration")
                }
                ReplacementRule::Destroyed { .. } => {
                    unaudited("installed static destruction replacement")
                }
                ReplacementRule::Move { .. } => walk.audit_resolved_move(rule, until).map(drop),
            },
            Verb::Attach { what, to } => {
                // CR 400.7, 608.2b, 701.3: each operand independently
                // denotes one permanent, possibly absent at resolution.
                for reference in [what, to] {
                    match reference {
                        Ref::Source
                            if walk.env.context != Context::Spell
                                && walk.env.source_zone == FunctioningZone::Battlefield => {}
                        Ref::Target { slot } if walk.permanent_target(*slot)? => {}
                        Ref::EventObject { role }
                            if walk.scan
                                || walk.env.event.is_some_and(|event| {
                                    event.supplies_battlefield_object(*role)
                                }) => {}
                        Ref::BoundVar { id } if walk.attachment_choices.contains(id) => {}
                        _ => return unaudited("attachment needs a single battlefield object"),
                    }
                }
                Ok(())
            }
            _ => foreign(verb),
        }?;
        Ok(Tiers::EXECUTES)
    }

    fn nested(&self, walk: &Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Continuous {
                what:
                    SetExpr::Pool {
                        pool: Ref::BoundVar { .. },
                    },
                ..
            } => Ok(()),
            // CR 611.2c: one restriction for each chosen object, which it
            // saves, so its origin needs no binding.
            Verb::RestrictCombat {
                affects:
                    CombatProhibitionScope::Target {
                        target:
                            SetExpr::Pool {
                                pool: Ref::BoundVar { .. },
                            },
                    },
                ..
            } if !walk.iterated => Ok(()),
            // CR 701.3a: an attachment completes as it is performed.
            Verb::Attach { .. } => Ok(()),
            Verb::Continuous { .. }
            | Verb::RestrictCombat { .. }
            | Verb::InstallReplacement { .. }
            | Verb::InstallRule { .. } => {
                walk.nested_durable(verb, true)?;
                match verb {
                    // CR 115.1d: the direct executor retains announced slot
                    // order in the effect capture. The nested executor
                    // normalizes a set.
                    Verb::Continuous {
                        what: SetExpr::Targets { slots },
                        ..
                    } if slots.len() > 1 => {
                        unaudited("multiple continuous target slots need a direct instruction")
                    }
                    // CR 608.2h: a settled step amount is already fixed.
                    Verb::Continuous { changes, .. }
                        if matches!(changes.as_slice(), [Change::PowerToughness { power, toughness }]
                            if [power, toughness].iter().all(|delta| delta.as_fixed().is_some()
                                || matches!(delta, Amount::Var { of: Ref::StepResult { role: StepRole::Amount, .. } }))) =>
                    {
                        Ok(())
                    }
                    Verb::Continuous { changes, .. }
                        if !changes.iter().all(Change::fixed_amounts) =>
                    {
                        unaudited("nested continuous effect needs fixed amounts")
                    }
                    _ => Ok(()),
                }
            }
            _ => nested_default(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::InstallReplacement {
                rule: ReplacementRule::Destruction { .. },
                ..
            } => {
                out.insert(Capability::RegenerationShieldV1);
            }
            Verb::InstallReplacement {
                rule: ReplacementRule::Destroyed { .. },
                ..
            } => {
                out.insert(Capability::StaticDestructionReplacementV1);
            }
            Verb::InstallReplacement {
                rule: ReplacementRule::Move { .. },
                ..
            } => {
                out.insert(Capability::ResolvedMoveReplacementV1);
            }
            Verb::InstallReplacement {
                rule: ReplacementRule::Damage { prevention },
                ..
            } => prevention_capabilities(prevention, out),
            Verb::Continuous {
                what,
                changes,
                until,
            } => capabilities(what, changes, until, out),
            Verb::RestrictCombat { .. } => {
                out.insert(Capability::TemporaryCombatProhibitionV1);
            }
            // Each installed rule shares its static form's readers and
            // capability.
            Verb::InstallRule { rule, .. } => {
                out.insert(match rule {
                    InstallableRule::Player(_) => Capability::PlayerRestrictionV1,
                    InstallableRule::PlayerKeywords { .. } => Capability::PlayerKeywordsV1,
                    InstallableRule::MaximumHandSize { .. } => Capability::RuleStaticsV1,
                    InstallableRule::DamageCantBePrevented { .. } => {
                        Capability::UnpreventableDamageV1
                    }
                    InstallableRule::Activation(_) => Capability::ActivationProhibitionV1,
                    InstallableRule::SpellRule(_) | InstallableRule::UntapSkip { .. } => {
                        Capability::RuleStaticsV1
                    }
                });
            }
            // CR 701.3a: attaching can use a target or a host chosen during
            // resolution.
            Verb::Attach { .. } => {
                out.insert(Capability::AttachmentsV1);
            }
            _ => foreign(verb),
        }
    }
}

impl Walk<'_, '_> {
    /// CR 301.5c, 608.2d: the printed decision selects an Equipment.
    /// Only that Equipment's controller chooses among multiplied hosts.
    pub(super) fn attachment_choice(
        &mut self,
        var: u32,
        chooser: &PlayerExpr,
        from: &SetExpr,
        what: Ref,
        to: Ref,
    ) -> Result<(), KirError> {
        if to == (Ref::BoundVar { id: var }) {
            self.expect(&what, &[RefKind::Object, RefKind::Pool], "attachment")?;
            if !self.scan
                && (!matches!(
                    from,
                    SetExpr::LiveResult {
                        zone: ResultZone::Battlefield,
                        ..
                    }
                ) || *chooser != (PlayerExpr::ControllerOf { object: what })
                    || !(what == Ref::Source
                        || matches!(what, Ref::BoundVar { id } if self.attachment_choices.contains(&id))))
            {
                return unaudited("live host choice requires its Equipment controller");
            }
        } else {
            self.control_player(chooser, true)?;
            if !self.scan
                && (!chooser.is_you()
                    || !matches!(from,
                SetExpr::Matching { zone: ZoneExpr::Battlefield, filter }
                    if filter.0.iter().any(|atom| matches!(atom, Atom::Subtype { subtype } if subtype == "Equipment"))))
            {
                return unaudited("attachment choice requires battlefield Equipment");
            }
        }
        Ok(())
    }

    /// The operands of one change of a resolving continuous effect.
    fn resolving_change(&mut self, what: &SetExpr, change: &Change) -> Result<(), KirError> {
        match change {
            Change::PowerToughness { power, toughness } => {
                for (delta, axis) in [(power, Stat::Power), (toughness, Stat::Toughness)] {
                    if !delta.is_recipient_signed_stat(axis) {
                        self.amount(delta)?;
                    }
                }
                Ok(())
            }
            Change::SetPowerToughness { power, toughness } => {
                if power.is_none() && toughness.is_none() {
                    return kind("empty base power/toughness change");
                }
                for amount in [power, toughness].into_iter().flatten() {
                    self.amount(amount)?;
                }
                Ok(())
            }
            // CR 113.10–11, 613.1f: a grant, removal or prohibition names at least one ability.
            Change::AddKeywords { keywords }
            | Change::RemoveKeywords { keywords }
            | Change::ForbidKeywords { keywords } => {
                if keywords.is_empty() {
                    return kind("empty keyword change");
                }
                // CR 702.147a: changing the marker alone would leave
                // the recipient's attack triggers unchanged.
                if keywords.contains(&KeywordAbility::Decayed) {
                    return unaudited("unpaired decayed keyword change");
                }
                if matches!(change, Change::AddKeywords { .. })
                    && keywords.iter().any(|k| k.is_color_protection())
                {
                    return kind("colour protection outside its change");
                }
                Ok(())
            }
            Change::QualityProtection { qualities } => {
                if !Pred::valid_protection(qualities) {
                    return kind("protection qualities");
                }
                Ok(())
            }
            // CR 702.16a: distinct colours, at least one.
            Change::ColorProtection {
                colors: ColorsValue::Listed { colors },
            } => {
                if !colors_within(colors, 1, 5) {
                    return kind("colour protection colours");
                }
                Ok(())
            }
            // CR 608.2d, 105.4: a colour an enclosing decided choice named.
            Change::ColorProtection {
                colors: ColorsValue::Chosen { var },
            } => {
                self.bound_reads.insert(*var);
                if self.bound_kind(*var) != Some(RefKind::ChosenColors) {
                    return scope("chosen colors outside their choice");
                }
                Ok(())
            }
            Change::ColorProtection {
                colors: ColorsValue::SourceChosen {} | ColorsValue::OutsideCommanderIdentity {},
            } => scope("dynamic static colors outside a static"),
            Change::Colors {
                colors: ColorsValue::Listed { .. },
                ..
            }
            | Change::AllCreatureTypes
            | Change::SwitchPowerToughness => Ok(()),
            // CR 608.2d: colors an enclosing decided choice named.
            Change::Colors {
                colors: ColorsValue::Chosen { var },
                ..
            } => {
                self.bound_reads.insert(*var);
                if self.bound_kind(*var) != Some(RefKind::ChosenColors) {
                    return scope("chosen colors outside their choice");
                }
                Ok(())
            }
            // CR 607.2d: a source's entry choice is read only by its
            // static (`kir::statics`).
            Change::Colors {
                colors: ColorsValue::SourceChosen {} | ColorsValue::OutsideCommanderIdentity {},
                ..
            } => scope("dynamic static colors outside a static"),
            Change::AddTypes { kinds } => {
                if kinds.is_empty() {
                    return kind("empty type change");
                }
                Ok(())
            }
            Change::Subtypes {
                family: SubtypeFamily::Creature,
                ..
            } => Ok(()),
            // CR 108.3, 611.2c: each member's owner; audited with the verb.
            Change::Controller {
                player:
                    PlayerExpr::OwnerOf {
                        object: Ref::Recipient,
                    },
            } => Ok(()),
            Change::Controller { player } => self.player(player),
            Change::Copy { of, exceptions } => {
                // CR 608.2b, 707.2: both executors read the original as an
                // announced target or the source, and nothing else.
                if !matches!(of, Ref::Target { .. } | Ref::Source) {
                    return unaudited("copied permanent reference");
                }
                self.expect(of, &[RefKind::Object], "copied permanent")?;
                if self.scan {
                    return Ok(());
                }
                for exception in exceptions {
                    match exception {
                        // CR 707.9a, 602.1: "this ability" names a printed
                        // activated ability resolving from its source's
                        // values; a granted, triggered, delayed or
                        // reflexive one is refused.
                        CopyException::ThisAbility {} => {
                            if self.env.context != Context::Activated
                                || self.env.granted
                                || self.nested_trigger
                            {
                                return kind(
                                    "copy exception: this ability outside a printed activated ability",
                                );
                            }
                        }
                        // CR 707.9b: a changed characteristic joins the
                        // copy's copiable values, as an entry copy's does.
                        _ if exception.valid_change() => {}
                        _ => return kind("copy exception: invalid characteristic change"),
                    }
                }
                Ok(())
            }
            Change::RemoveAllAbilities { .. } => Ok(()),
            // CR 205.1a, 305.7: resolving type replacement is not admitted.
            Change::AddSupertype { .. }
            | Change::SetCardTypes { .. }
            | Change::RemoveCardTypes { .. }
            | Change::Subtypes {
                family: SubtypeFamily::Land,
                ..
            } => kind("resolving type replacement"),
            // CR 113.10a, 611.2c: a resolving grant gives the captured
            // recipients the quoted ability, checked as a static's grant is
            // (`kir::statics`). Its recipients are fixed, so no filter
            // re-reads them; it has no saved mana row.
            Change::GrantAbility { ability }
                if matches!(
                    what,
                    SetExpr::LiveResult {
                        zone: ResultZone::Exile,
                        ..
                    }
                ) =>
            {
                match ability {
                    GrantedAbility::Triggered(a)
                        if super::super::statics::held_trigger_supported(
                            a,
                            FunctioningZone::Exile,
                        ) =>
                    {
                        Ok(())
                    }
                    _ => kind("exiled card ability grant"),
                }
            }
            Change::GrantAbility {
                ability: GrantedAbility::Activated(a),
            } if super::super::statics::granted_activated_supported(&Scope::Source, a) => Ok(()),
            Change::GrantAbility {
                ability: GrantedAbility::Triggered(a),
            } if super::super::statics::granted_triggered_supported(None, a) => Ok(()),
            Change::GrantAbility { .. } | Change::AbilitiesOf { .. } => {
                kind("resolving ability grant")
            }
        }
    }

    fn audit_resolved_move(
        &self,
        rule: &ReplacementRule,
        until: &Until,
    ) -> Result<MoveSubject<u32, u32>, KirError> {
        if !self.scan && (self.env.context != Context::Spell || *until != Until::EndOfTurn) {
            return unaudited("resolving move replacement context or duration");
        }
        let Some(subject) = rule.battlefield_exile_subject() else {
            return unaudited("resolving move replacement scope or destination");
        };
        if self.scan {
            return Ok(subject);
        }
        if let MoveSubject::Captured { objects: step, .. } = &subject
            && !matches!(self.steps.get(*step as usize), Some(Some(producer))
                if producer.signature.is_some_and(|s| s.verb == EvaluatedVerb::Damage))
        {
            return unaudited("move replacement requires a damage result");
        }
        let slot = match subject {
            MoveSubject::Target { target } => target,
            MoveSubject::Matching { ref filter } | MoveSubject::Captured { ref filter, .. } => {
                return if super::super::statics::declaration_pred_valid(filter)
                    && !names_object(filter)
                {
                    Ok(subject)
                } else {
                    unaudited("move replacement filter")
                };
            }
        };
        let [target] = self.env.targets else {
            return unaudited("resolving move replacement needs one permanent target");
        };
        if target.slot != slot
            || target.announcement.optional
            || !matches!(
                target.domain,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            )
        {
            return unaudited("resolving move replacement needs one required permanent target");
        }
        Ok(subject)
    }
}

impl Walk<'_, '_> {
    /// CR 400.7, 611.2c: capture the incarnation named by the trigger.
    /// Every alternative must supply a battlefield object in that role.
    fn audit_continuous_event_object(&self, role: EventObjectRole) -> Result<Tiers, KirError> {
        if matches!(
            role,
            EventObjectRole::Entered
                | EventObjectRole::Attacked
                | EventObjectRole::CombatCounterpart
                | EventObjectRole::AbilitySource
                | EventObjectRole::Damaged
                | EventObjectRole::TurnedFaceUp
        ) && self
            .env
            .event
            .is_some_and(|event| event.supplies_battlefield_object(role))
        {
            Ok(Tiers::EXECUTES)
        } else {
            unaudited("continuous event object zone")
        }
    }

    /// CR 611.2a-c, 613: one resolving continuous effect. Each
    /// [`ContinuousKind`] keeps its own recipient rule and lasts as
    /// [`ContinuousKind::admits_until`] says:
    /// - control (layer 2) alone;
    /// - a signed power/toughness change (7c) or switch (7d) alone;
    /// - a keyword grant (6) alone;
    /// - otherwise a characteristic setter over layers 4-7b.
    fn audit_continuous(
        &self,
        what: &SetExpr,
        changes: &[Change],
        until: &Until,
    ) -> Result<Tiers, KirError> {
        self.audit_continuous_source(what)?;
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
            pool: Ref::BoundVar { id },
        } = what
        {
            if self.counted_pool == Some(*id)
                && !self.graveyard_pools.contains(id)
                && matches!(changes, [change] if matches!(change, Change::QualityProtection { .. }) || change.grants_keywords() && crate::supported_temporary_keywords(&change.possible_keywords()))
                && *until == Until::EndOfTurn
            {
                return Ok(Tiers::EXECUTES);
            }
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
            Shape::Switch => self.audit_switch(what).map(|()| Tiers::EXECUTES),
            Shape::Grant => {
                if let Until::AsLongAs { cond } = until {
                    self.audit_grant_bound(cond, what)?;
                }
                self.audit_temporary_grant(what, changes)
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
        check_cond(
            CondSite::Duration {
                recipient,
                single: single_recipient(objects),
            },
            cond,
        )
    }

    /// CR 611.2b: a keyword grant's bound reads the source, the effect's
    /// controller or its one captured recipient ([`single_recipient`]). A
    /// bound reading any other recipient set is refused by name.
    fn audit_grant_bound(&self, cond: &Cond, what: &SetExpr) -> Result<(), KirError> {
        const WHAT: &str = "keyword grant duration";
        if self.env.context == Context::Spell {
            return unaudited(WHAT);
        }
        let site = CondSite::Duration {
            recipient: None,
            single: single_recipient(what),
        };
        match check_cond(site, cond) {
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
        let site = CondSite::Duration {
            recipient: None,
            single: false,
        };
        check_cond(site, cond).or_else(|_| unaudited(WHAT))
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
            // CR 108.3: each battlefield member's owner ("each player gains
            // control of all creatures they own").
            && !(matches!(controller, PlayerExpr::OwnerOf { object: Ref::Recipient })
                && matches!(what, SetExpr::Matching { zone: ZoneExpr::Battlefield, .. })
                && *until == Until::Indefinite)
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
    /// stats, except an ability's own source or an announced Vehicle that
    /// becomes an artifact creature with its printed stats (CR 208.3, 301.7b).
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
        if let [Change::Copy { of, .. }] = changes {
            if *of == Ref::Source && *what != SetExpr::source() {
                return unaudited(
                    "copy of the source onto another object needs its last known copiable values (CR 608.2h, 707.2)",
                );
            }
            return self.audit_continuous_objects(what);
        }
        let ability_source = matches!(self.env.context, Context::Activated | Context::Triggered)
            && *what == SetExpr::source();
        let (creature_target, vehicle_target) = match what {
            SetExpr::One {
                object: Ref::Target { slot },
            } => (self.creature_target(*slot)?, self.vehicle_target(*slot)?),
            _ => (false, false),
        };
        self.characteristic_values(
            changes,
            until,
            creature_target,
            ability_source || vehicle_target,
        )?;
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
        if matches!(
            what,
            SetExpr::LiveResult {
                zone: ResultZone::Battlefield,
                ..
            }
        ) {
            return Ok(());
        }
        self.audit_continuous_objects(what)
    }

    /// CR 611.2e: fixed characteristics applied with a creature card's
    /// entry. The move checks the slot. No change reads a second object.
    pub(super) fn entry_changes(
        &mut self,
        what: &SetExpr,
        changes: &[Change],
    ) -> Result<(), KirError> {
        for (i, change) in changes.iter().enumerate() {
            let fixed = match change {
                Change::Subtypes {
                    family: SubtypeFamily::Creature,
                    ..
                }
                | Change::Colors {
                    colors: ColorsValue::Listed { .. },
                    ..
                } => true,
                Change::AddKeywords { keywords } => {
                    !keywords.contains(&crate::KeywordAbility::Haste)
                }
                Change::QualityProtection { .. }
                | Change::ColorProtection {
                    colors: ColorsValue::Listed { .. },
                } => true,
                Change::SetPowerToughness { power, toughness } => [power, toughness]
                    .into_iter()
                    .flatten()
                    .all(|v| v.as_fixed().is_some()),
                _ => false,
            };
            if !fixed
                || changes[..i]
                    .iter()
                    .any(|prior| same_change_kind(prior, change))
            {
                return unaudited("unsupported or repeated entry characteristic");
            }
            self.resolving_change(what, change)?;
        }
        self.characteristic_values(changes, &Until::Indefinite, true, false)
    }

    fn characteristic_values(
        &self,
        changes: &[Change],
        until: &Until,
        creature_target: bool,
        printed_stats: bool,
    ) -> Result<(), KirError> {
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
                        || (listed.is_empty() && *op == ChangeOp::Set && *until == Until::EndOfTurn)
                }
                Change::AllCreatureTypes => true,
                // CR 105.4: distinct colors, never colorless; a chosen set
                // is checked as it is named (`ChosenValue::within`).
                Change::Colors { colors, .. } => match colors {
                    ColorsValue::Listed { colors } => colors_within(colors, 0, 5),
                    ColorsValue::Chosen { .. } => true,
                    // A source's entry choice is read only by a static.
                    ColorsValue::SourceChosen {} | ColorsValue::OutsideCommanderIdentity {} => {
                        false
                    }
                },
                Change::QualityProtection { .. } => {
                    grants = true;
                    true
                }
                change if change.grants_keywords() => {
                    grants = true;
                    crate::supported_temporary_keywords(&change.possible_keywords())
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
                // CR 613.1f: a quoted grant beside the setter's other parts,
                // admitted as the resolving grant check admits it.
                Change::GrantAbility { ability } => {
                    grants = true;
                    match ability {
                        GrantedAbility::Activated(a) => {
                            super::super::statics::granted_activated_supported(&Scope::Source, a)
                        }
                        GrantedAbility::Triggered(a) => {
                            super::super::statics::granted_triggered_supported(None, a)
                        }
                        GrantedAbility::Mana(_) => false,
                    }
                }
                // CR 113.10–11, 613.1f: remove all abilities or remove or forbid named keywords.
                Change::RemoveKeywords { .. }
                | Change::ForbidKeywords { .. }
                | Change::RemoveAllAbilities {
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
        let crew =
            printed_stats && animation == Some(true) && subtypes.is_none() && base.is_none();
        if (subtypes.is_some() && animation.is_none() && !creature_target)
            || (animation.is_some() && !both_stats && !crew)
            // One effect's grants and its ability loss apply together in
            // layer 6 (CR 613.6); no admitted card has both.
            || (removes && grants)
        {
            return unaudited("characteristic setter values or duration");
        }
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
    /// source's host, a trigger's permanent or a checked board set.
    /// The keyword's own rules govern its operation (CR 702).
    fn audit_temporary_grant(&self, what: &SetExpr, changes: &[Change]) -> Result<Tiers, KirError> {
        let granted = changes.iter().take_while(|c| c.grants_unquoted()).count();
        let quotes = &changes[granted..];
        let keywords: Vec<KeywordAbility> = changes[..granted]
            .iter()
            .flat_map(Change::possible_keywords)
            .collect();
        // CR 113.6, 611.2c, 702.62a: only abilities functioning in
        // exile and markers read there can affect a live exiled result.
        if matches!(
            what,
            SetExpr::LiveResult {
                zone: ResultZone::Exile,
                ..
            }
        ) {
            if changes
                .iter()
                .any(|c| matches!(c, Change::QualityProtection { .. }))
            {
                return unaudited("exiled card protection");
            }
            return match keywords.as_slice() {
                [] | [KeywordAbility::Suspend] => Ok(Tiers::EXECUTES),
                _ => unaudited("exiled card keywords"),
            };
        }
        // An empty list is a grant of quoted abilities alone.
        if !keywords.is_empty() && !crate::supported_temporary_keywords(&keywords) {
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
            // CR 702.122b: quoted abilities remain restricted to the
            // permanent whose ability was paid for.
            SetExpr::One {
                object: Ref::EventObject { role },
            } if quotes.is_empty() || *role == EventObjectRole::AbilitySource => {
                self.audit_continuous_event_object(*role)
            }
            // CR 608.2b: each announced permanent still legal as the effect
            // begins ("each gain double strike").
            SetExpr::Targets { slots } => {
                self.battlefield_target_set(slots).map(|()| Tiers::EXECUTES)
            }
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => {
                self.resolving_board_filter(filter, false, &[])?;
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
                .and_then(|p| p.signature)
                .is_some_and(|s| {
                    s.verb == EvaluatedVerb::Continuous
                        || self.player_group.is_some() && s.verb == EvaluatedVerb::CreateTokens
                }) =>
            {
                Ok(Tiers::EXECUTES)
            }
            SetExpr::LiveResult {
                zone: ResultZone::Battlefield,
                ..
            } => Ok(Tiers::EXECUTES),
            // CR 400.7h, 400.7a: the spells an earlier resolution cast of
            // this sequence put onto the stack, and the permanents each
            // becomes.
            SetExpr::LiveResult {
                zone: ResultZone::Stack,
                ..
            } => Ok(Tiers::EXECUTES),
            _ => unaudited("keyword grant targets"),
        }
    }

    fn audit_continuous_objects(&self, what: &SetExpr) -> Result<(), KirError> {
        self.audit_continuous_source(what)?;
        match what {
            SetExpr::One {
                object: Ref::Source,
            } => Ok(()),
            // CR 400.7, 611.2c: every trigger alternative must name a
            // battlefield incarnation. Resolution captures it only if still live.
            SetExpr::One {
                object: Ref::EventObject { role },
            } if self.scan
                || self
                    .env
                    .event
                    .is_some_and(|event| event.supplies_battlefield_object(*role)) =>
            {
                Ok(())
            }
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
            } => self.resolving_board_filter(filter, false, &self.bound),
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
    fn audit_resolved_prevention(
        &self,
        prevention: &ResolvedPrevention,
        until: &Until,
    ) -> Result<(), KirError> {
        if *until != Until::EndOfTurn {
            return unaudited("prevention duration");
        }
        if matches!(prevention.to, Some(DamageTo::Attacked { .. })) {
            return unaudited("attacked prevention recipient");
        }
        // CR 615.5: the follow-up may put counters on the shield's one
        // announced recipient permanent.
        if let Some(body) = &prevention.after {
            let recipient = match &prevention.to {
                Some(DamageTo::Ref {
                    who: Ref::Target { slot },
                }) if matches!(
                    self.domain(*slot)?,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                ) =>
                {
                    vec![Ref::EventObject {
                        role: EventObjectRole::Damaged,
                    }]
                }
                _ => vec![],
            };
            if !prevention_follow_up_valid(body, &Ref::controller(self.env.context), &recipient) {
                return unaudited("prevention follow-up");
            }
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

    fn audit_combat_prohibition(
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
            (
                CombatProhibitionScope::Target {
                    target:
                        SetExpr::Pool {
                            pool:
                                Ref::StepResult {
                                    step,
                                    role: StepRole::Objects,
                                },
                        },
                },
                R::AttackPlayer {
                    player: Ref::BoundVar { id },
                },
            ) if self.player_group == Some(id)
                && *until == Until::EndOfTurn
                && self
                    .step_projection(*step, StepRole::Objects)?
                    .signature
                    .is_some_and(|s| s.verb == EvaluatedVerb::CreateTokens) =>
            {
                Ok(())
            }
            // CR 508.1c, 608.2c-d, 611.2b: "each of those permanents
            // can't attack you for as long as it has a counter on it": each
            // permanent an enclosing choice chose, restricted alone, and
            // always from the effect's own controller (CR 109.5). Whether
            // it is a creature is read as attackers are declared.
            (CombatProhibitionScope::Target { target }, R::CantAttackPlayer { player, .. })
                if self.chosen_permanents(target)
                    && matches!(until, Until::AsLongAs { .. })
                    && player == Ref::controller(self.env.context) =>
            {
                Ok(())
            }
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
            (
                CombatProhibitionScope::Matching { filter },
                R::CantAttack
                | R::CantBlock
                | R::CantAttackOrBlock
                | R::CantBeBlocked
                | R::AttackEachCombat
                | R::AttackAsThoughNoDefender,
            ) if !filter.0.is_empty()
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
    fn audit_installed_rule(&self, rule: &InstallableRule, until: &Until) -> Result<(), KirError> {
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
            InstallableRule::PlayerKeywords { keywords, .. } => {
                use crate::KeywordAbility::*;
                if keywords.is_empty()
                    || !keywords.windows(2).all(|pair| pair[0] < pair[1])
                    || !keywords
                        .iter()
                        .all(|k| matches!(k, Hexproof | Shroud | ProtectionFromEverything))
                {
                    return unaudited("installed player keywords");
                }
                Ok(())
            }
            InstallableRule::MaximumHandSize { change, .. } => {
                if matches!(change, HandSizeChange::Set { size } if size.is_negative()) {
                    return unaudited("negative maximum hand size");
                }
                Ok(())
            }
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
            // CR 400.7, 502.3: announced permanents, or the battlefield
            // object the trigger event names.
            InstallableRule::UntapSkip {
                affects: SetExpr::Targets { slots },
                next: true,
            } => self.battlefield_target_set(slots),
            InstallableRule::UntapSkip {
                affects:
                    SetExpr::One {
                        object: Ref::Target { slot },
                    },
                ..
            } if self.permanent_target(*slot)? => Ok(()),
            InstallableRule::UntapSkip {
                affects:
                    SetExpr::One {
                        object: Ref::EventObject { role },
                    },
                ..
            } if self
                .env
                .event
                .is_some_and(|event| event.supplies_battlefield_object(*role)) =>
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
                SetExpr::One {
                    object: Ref::EventObject { role },
                } => self.audit_continuous_event_object(*role),
                SetExpr::One {
                    object: Ref::Target { slot },
                } => match self.permanent_target(*slot)? {
                    true => Ok(Tiers::ALL),
                    false => unaudited("pump target domain"),
                },
                SetExpr::EventMembers {
                    role: EventObjectRole::Attacked,
                } => Ok(Tiers::EXECUTES),
                // CR 608.2b: each announced permanent still legal as the
                // effect begins ("they each get").
                SetExpr::Targets { slots } => {
                    for slot in slots {
                        if !self.permanent_target(*slot)? {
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
                    self.resolving_board_filter(filter, false, &[])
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
                } => self.permanent_target(*slot)?,
                // CR 107.3a, 611.2c: a board-wide set reads the announced
                // X as the effect begins, like a resolution count.
                SetExpr::Matching { .. } => return self.counted_pump_recipient(what),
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
            Amount::Distinct { .. } if x.counts_graveyard_types() => {}
            Amount::Var {
                of:
                    Ref::StepResult {
                        role: StepRole::Amount,
                        ..
                    },
            } => {}
            _ => self.audit_verb_amount(x)?,
        }
        self.counted_pump_recipient(what)
    }

    /// CR 611.2c, 613.4d: a P/T switch captures the exact source of an
    /// ability or its announced permanents.
    fn audit_switch(&self, what: &SetExpr) -> Result<(), KirError> {
        let slots = match what {
            SetExpr::One {
                object: Ref::Source,
            } if self.env.context != Context::Spell => return Ok(()),
            SetExpr::One {
                object: Ref::Target { slot },
            } => std::slice::from_ref(slot),
            SetExpr::Targets { slots } => slots,
            _ => return unaudited("power and toughness switch recipient"),
        };
        for slot in slots {
            if !self.permanent_target(*slot)? {
                return unaudited("power and toughness switch recipient");
            }
        }
        Ok(())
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
            SetExpr::One {
                object: Ref::EventObject { role },
            } => self.audit_continuous_event_object(*role),
            SetExpr::One {
                object: Ref::Target { slot },
            } if self.permanent_target(*slot)? => Ok(Tiers::EXECUTES),
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self
                .resolving_board_filter(filter, false, &[])
                .map(|()| Tiers::EXECUTES),
            _ => unaudited("counted pump recipient"),
        }
    }
}

/// How the checker groups a resolving effect's changes (CR 613.1).
enum Shape<'a> {
    Control(&'a PlayerExpr),
    Pump(&'a Amount, &'a Amount),
    /// CR 613.4d: [`ContinuousKind::Pump`]'s operand-free member.
    Switch,
    Grant,
    Setter,
}

impl<'a> Shape<'a> {
    /// The operands of [`ContinuousKind::of`], whose duration rule the
    /// caller has already applied.
    fn of(changes: &'a [Change]) -> Self {
        match changes {
            [Change::Controller { player }] => Self::Control(player),
            [Change::PowerToughness { power, toughness }] => Self::Pump(power, toughness),
            [Change::SwitchPowerToughness] => Self::Switch,
            _ if ContinuousKind::grants(changes) => Self::Grant,
            _ => Self::Setter,
        }
    }
}

fn same_change_kind(a: &Change, b: &Change) -> bool {
    if let (Change::GrantAbility { .. }, Change::GrantAbility { .. }) = (a, b) {
        return a == b;
    }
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
fn capabilities(what: &SetExpr, changes: &[Change], until: &Until, out: &mut BTreeSet<Capability>) {
    for change in changes {
        match change {
            Change::QualityProtection { .. } => {
                out.insert(Capability::QualityProtectionV1);
            }
            change if change.grants_keywords() => {
                grant_capabilities(&change.possible_keywords(), out)
            }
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
        (Shape::Pump(..) | Shape::Grant, _) if *until != Until::EndOfTurn => {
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
            Shape::Grant,
            SetExpr::One {
                object: Ref::Source,
            },
        ) => {
            out.insert(Capability::ActivatedSourceKeywordGrantV1);
        }
        (Shape::Setter | Shape::Switch, _) => {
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
            KeywordAbility::Shroud
                | KeywordAbility::Fear
                | KeywordAbility::Intimidate
                | KeywordAbility::Suspend
        ) {
            out.extend(crate::intrinsic_keyword_capability(*keyword));
        }
    }
}

/// CR 615.1, 615.7: an all-damage prevention or a damage-budget shield.
fn prevention_capabilities(prevention: &ResolvedPrevention, out: &mut BTreeSet<Capability>) {
    out.insert(match prevention.shield {
        PreventionShield::All => Capability::DamagePreventionV1,
        PreventionShield::Next { .. } => Capability::DamageBudgetPreventionV1,
    });
}

/// CR 611.2c, 400.7a: an effect that captures at most one recipient: one
/// announced target, or the one spell a single resolution cast put onto the
/// stack (and the permanent it becomes).
fn single_recipient(what: &SetExpr) -> bool {
    matches!(
        what,
        SetExpr::One {
            object: Ref::Target { .. }
        } | SetExpr::LiveResult {
            zone: ResultZone::Stack,
            ..
        }
    )
}
