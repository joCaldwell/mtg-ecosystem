//! Resolving modifications: continuous effects, combat restrictions,
//! installed replacements and rules, and attachments (CR 611.2c, 613,
//! 614, 701.3).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::lasting::{Holder, Holders, Lasts, vehicles};
use super::*;

pub(super) struct Modify;

impl VerbDesc for Modify {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::InstallReplacement { replacement, until } => {
                if matches!(replacement.event, ReplacedEvent::Move { .. }) {
                    walk.audit_resolved_move(replacement, until)?;
                }
                walk.replaced_names(&replacement.named())?;
                (replacement.event.players())
                    .filter(|player| !matches!(player, PlayerExpr::Is { .. }))
                    .try_for_each(|player| walk.player(player))
            }
            Verb::ExchangeControl { what } => walk.set(what),
            Verb::Attach { what, to } => {
                walk.expect(what, &[RefKind::Object, RefKind::Pool], "attachment")?;
                walk.expect(to, &[RefKind::Object, RefKind::Pool], "attachment host")
                    .map(drop)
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
                InstallableRule::CantBeReplaced { event } => walk.replaced_names(&event.named()),
                InstallableRule::Activation(ActivationProhibition { affects, .. }) => walk
                    .expect(affects, &[RefKind::Object], "activation-banned permanent")
                    .map(drop),
                InstallableRule::UntapSkip { affects, .. } => walk.set(affects),
                InstallableRule::SpellRule(rule) => {
                    walk.player(&rule.caster)?;
                    match &rule.gives {
                        SpellRuleGift::Cost {
                            multiplier: Some(by),
                            ..
                        } => walk.amount(by),
                        _ => Ok(()),
                    }
                }
            },
            Verb::SetCombatRules { affects, rules, .. } => {
                rules
                    .iter()
                    .flat_map(CombatRule::players)
                    .try_for_each(|player| walk.player(player.all_but().0))?;
                rules
                    .iter()
                    .filter_map(CombatRule::multiplier)
                    .try_for_each(|by| walk.amount(by))?;
                for object in rules.iter().filter_map(CombatRule::object) {
                    walk.expect(object, &[RefKind::Object], "other creature")?;
                }
                match affects {
                    CombatScope::Target {
                        target: SetExpr::One { object },
                    } => walk
                        .expect(object, &[RefKind::Object], "restricted creature")
                        .map(drop),
                    CombatScope::Target {
                        target: set @ (SetExpr::Targets { .. } | SetExpr::Pool { .. }),
                    } => walk.set(set),
                    CombatScope::Target { .. } => unaudited("restricted creature set"),
                    // Its filter binds only "you" (`audit_combat_rules`).
                    CombatScope::Matching { of, except, .. } => {
                        of.iter().try_for_each(|player| walk.player(player))?;
                        except.iter().try_for_each(|object| {
                            walk.expect(object, &[RefKind::Object], "excepted creature")
                                .map(drop)
                        })
                    }
                }
            }
            Verb::Continuous(Lasting {
                hold: Fixed { what, .. },
                changes,
            }) => {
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
                } else if changes.iter().any(Change::moves_or_modifies) {
                    walk.set(what)?;
                } else {
                    walk.continuous_recipient(what)?;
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
                    walk.resolving_change(change)?;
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
            Verb::Continuous(Lasting {
                hold: Fixed { what, until },
                changes,
            }) => return walk.audit_continuous(what, changes, until),
            Verb::SetCombatRules {
                affects,
                rules,
                until,
            } => walk.audit_combat_rules(affects, rules, until),
            Verb::InstallRule { rule, until } => walk.audit_installed_rule(rule, until),
            Verb::InstallReplacement { replacement, until } => {
                return walk.audit_installed_replacement(replacement, until);
            }
            // CR 701.12a: exactly two permanents, both announced or one of
            // them the source.
            Verb::ExchangeControl { what } => match what {
                SetExpr::Targets { slots } if slots.len() == 2 => {
                    walk.battlefield_target_set(slots)
                }
                SetExpr::Union { parts }
                    if let [
                        SetExpr::One {
                            object: Ref::Source,
                        },
                        SetExpr::One {
                            object: Ref::Target { slot },
                        },
                    ] = parts.as_slice()
                        && walk.env.context != Context::Spell
                        && walk.env.source_zone == FunctioningZone::Battlefield =>
                {
                    walk.battlefield_target_set(std::slice::from_ref(slot))
                }
                _ => unaudited("an exchange of control needs two permanents"),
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
            Verb::Continuous(Lasting {
                hold:
                    Fixed {
                        what:
                            SetExpr::Pool {
                                pool: Ref::BoundVar { .. },
                            },
                        ..
                    },
                ..
            }) => Ok(()),
            // CR 611.2c: one restriction for each chosen object, which it
            // saves, so its origin needs no binding.
            Verb::SetCombatRules {
                affects:
                    CombatScope::Target {
                        target:
                            SetExpr::Pool {
                                pool: Ref::BoundVar { .. },
                            },
                    },
                ..
            } if !walk.iterated => Ok(()),
            // CR 701.3a: an attachment completes as it is performed.
            Verb::Attach { .. } => Ok(()),
            Verb::Continuous(_)
            | Verb::SetCombatRules { .. }
            | Verb::InstallReplacement { .. }
            | Verb::InstallRule { .. } => {
                walk.nested_durable(verb, true)?;
                match verb {
                    // CR 115.1d: the direct executor retains announced slot
                    // order in the effect capture. The nested executor
                    // normalizes a set.
                    Verb::Continuous(Lasting {
                        hold:
                            Fixed {
                                what: SetExpr::Targets { slots },
                                ..
                            },
                        ..
                    }) if slots.len() > 1 => {
                        unaudited("multiple continuous target slots need a direct instruction")
                    }
                    // CR 608.2h: an amount is read as the nested step begins.
                    // Only the direct executor saves an announced X or reads
                    // each member's own stat.
                    Verb::Continuous(Lasting { changes, .. })
                        if changes.iter().any(|change| {
                            (change.amounts().into_iter()).any(|amount| {
                                let (_, magnitude) = amount.sign_split();
                                bound_reads_announced_x(magnitude)
                                    || matches!(magnitude, Amount::SignedStatOf { .. })
                            })
                        }) =>
                    {
                        unaudited("nested continuous effect reads X or a member's stat")
                    }
                    _ => Ok(()),
                }
            }
            _ => nested_default(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::InstallReplacement { replacement, .. } => {
                out.insert(match (&replacement.event, &replacement.uses) {
                    (ReplacedEvent::Destroy { .. }, _) => Capability::RegenerationShieldV1,
                    (ReplacedEvent::Move { .. }, _) => Capability::ResolvedMoveReplacementV1,
                    // CR 615.7: a damage-budget shield.
                    (_, ReplacementUses::Amount { .. }) => Capability::DamageBudgetPreventionV1,
                    (ReplacedEvent::Damage(_), _) => match &replacement.change {
                        EventChange::Amount { .. } => Capability::StaticDamageReplacementV1,
                        _ => Capability::DamagePreventionV1,
                    },
                    _ => Capability::QuantityReplacementV1,
                });
                if let Some(body) = &replacement.then {
                    out.extend(node_capabilities(body));
                }
            }
            Verb::Continuous(Lasting {
                hold: Fixed { what, until },
                changes,
            }) => capabilities(what, changes, until, out),
            Verb::SetCombatRules { .. } => {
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
                    InstallableRule::CantBeReplaced { .. } => Capability::RegenerationShieldV1,
                    InstallableRule::SpellRule(_) | InstallableRule::UntapSkip { .. } => {
                        Capability::RuleStaticsV1
                    }
                });
            }
            // CR 701.3a: attaching can use a target or a host chosen during
            // resolution.
            Verb::ExchangeControl { .. } => {
                out.insert(Capability::ResolvedControlV1);
            }
            Verb::Attach { .. } => {
                out.insert(Capability::AttachmentsV1);
            }
            _ => foreign(verb),
        }
    }
}

impl Walk<'_, '_> {
    /// What a replacement record or a ban names as its instruction resolves.
    fn replaced_names(&mut self, named: &[Ref]) -> Result<(), KirError> {
        for object in named {
            self.expect(
                object,
                &[
                    RefKind::Object,
                    RefKind::Player,
                    RefKind::Entity,
                    RefKind::Pool,
                ],
                "replaced event operand",
            )?;
        }
        Ok(())
    }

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

    /// The operands of one change of a resolving continuous effect; its
    /// values are read by [`Change::admitted`].
    fn resolving_change(&mut self, change: &Change) -> Result<(), KirError> {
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
                for amount in [power, toughness].into_iter().flatten() {
                    self.amount(amount)?;
                }
                Ok(())
            }
            // CR 105.4, 608.2d: colors an enclosing decided choice named.
            Change::ColorProtection {
                colors: ColorsValue::Chosen { var },
            }
            | Change::Colors {
                colors: ColorsValue::Chosen { var },
                ..
            } => {
                self.bound_reads.insert(*var);
                if self.bound_kind(*var) != Some(RefKind::ChosenColors) {
                    return scope("chosen colors outside their choice");
                }
                Ok(())
            }
            // CR 205.3d, 608.2d: a type of the family it joins, named by
            // the decided choice around the effect.
            Change::Subtypes {
                family,
                subtypes: SubtypesValue::Chosen { var },
                ..
            } => {
                self.bound_reads.insert(*var);
                let kind = match family {
                    SubtypeFamily::Creature => ValueKind::CreatureType,
                    SubtypeFamily::Land => ValueKind::BasicLandType,
                    SubtypeFamily::Artifact => return scope("chosen artifact type"),
                };
                if self.value_choice != Some((*var, Some(kind))) {
                    return scope("chosen subtype outside its choice");
                }
                Ok(())
            }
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
            _ => Ok(()),
        }
    }

    /// CR 611.2a, 614.1, 615.1: the replacement effects an instruction may
    /// create.
    fn audit_installed_replacement(
        &self,
        replacement: &Replacement,
        until: &Until,
    ) -> Result<Tiers, KirError> {
        if replacement.optional {
            return unaudited("optional installed replacement");
        }
        match (&replacement.event, &replacement.change, &replacement.uses) {
            (ReplacedEvent::Damage(event), ..) => {
                return self.audit_installed_damage(replacement, event, until);
            }
            (ReplacedEvent::Move { .. }, ..) => self.audit_resolved_move(replacement, until),
            (
                ReplacedEvent::Destroy {
                    object,
                    regeneration: true,
                },
                EventChange::Nothing,
                ReplacementUses::Next,
            ) if replacement.regenerates_only() => {
                if *until != Until::EndOfTurn {
                    return unaudited("destruction replacement duration");
                }
                match object.named() {
                    Some((what, [])) if *object == Scope::one(*what) => self.audit_regenerate(what),
                    // CR 608.2h, 611.2c: every permanent the filter matches
                    // as the instruction is performed.
                    None => match object {
                        Scope::Matching {
                            filter,
                            member: None,
                            zone: ZoneExpr::Battlefield,
                        } => self.resolving_board_filter(filter, true, &[]),
                        _ => unaudited("regeneration recipient"),
                    },
                    _ => unaudited("regeneration recipient"),
                }
            }
            _ => return self.audit_installed_count(replacement, until),
        }
        .map(|()| Tiers::ALL)
    }

    /// CR 614.1a, 614.6: "if you would gain life this turn, [that much]
    /// changes instead", or the instructions that happen instead of the next
    /// such event (CR 614.11).
    fn audit_installed_count(
        &self,
        replacement: &Replacement,
        until: &Until,
    ) -> Result<Tiers, KirError> {
        let Replacement {
            event,
            change,
            then,
            uses,
            ..
        } = replacement;
        let watched = match event {
            // One mana ability can settle before anyone could be asked.
            ReplacedEvent::ProduceMana => false,
            // CR 111.2: the effect's controller creates the tokens it counts.
            ReplacedEvent::CreateTokens { .. } => matches!(
                change,
                EventChange::Tokens {
                    change: TokenChange::Multiply { .. }
                }
            ),
            ReplacedEvent::PutCounters { on, .. } => match &on.permanents {
                None => on.players.is_some(),
                Some(scope) => self.installed_scope(scope, false, |rest| {
                    super::super::statics::declaration_pred_valid(rest)
                })?,
            },
            _ => true,
        };
        let used = match uses {
            ReplacementUses::Each => true,
            ReplacementUses::Next => matches!(event, ReplacedEvent::DrawCard { .. }),
            ReplacementUses::Amount { .. } => false,
        };
        if !watched
            || !used
            || !until.admits(&Lasts::Replacement(replacement))
            || then.is_some() && *change != EventChange::Nothing
            || !super::super::statics::counted_change(event, change).map_err(KirError::Unaudited)?
        {
            return unaudited("installed replacement");
        }
        for player in event.players() {
            if !self.replaced_player(player)? {
                return unaudited("installed replacement player");
            }
        }
        self.audit_body(replacement)
    }

    /// CR 608.2h, 611.2c: whose events an installed effect watches: "you",
    /// your opponents, everyone's, or those of a player it names as it is
    /// created.
    fn replaced_player(&self, player: &PlayerExpr) -> Result<bool, KirError> {
        Ok(match player {
            PlayerExpr::EachPlayer => true,
            PlayerExpr::Is {
                who: Ref::Target { slot },
            } => matches!(
                self.domain(*slot)?,
                TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer
            ),
            PlayerExpr::Is {
                who: Ref::EventPlayer { .. },
            } => true,
            player => {
                let context = self.env.context;
                *player == PlayerExpr::you(context) || *player == PlayerExpr::opponents(context)
            }
        })
    }

    /// CR 614.6, 615.5, 615.12: the instructions that happen instead, or
    /// after what is left of the event.
    fn audit_body(&self, replacement: &Replacement) -> Result<Tiers, KirError> {
        let Some(body) = &replacement.then else {
            return Ok(Tiers::ALL);
        };
        crate::kir::tiers::validate_body(replacement, self.env.source_zone)
            .map_err(KirError::Unaudited)?;
        let event = replacement.body_event();
        let env = Env {
            context: Context::Triggered,
            source_zone: self.env.source_zone,
            targets: &[],
            event: event.as_ref(),
            in_combat: false,
            cast_options: &[],
            given: None,
            linked_type: false,
            aura: false,
            granted: false,
            announced_x: false,
            divided: false,
            single_cost_object: false,
            exiles_graveyard_source: false,
            chosen_counter_removal: false,
        };
        Ok(check(body, &env)?.tiers)
    }

    /// CR 614.1a, 702.84a: objects that would move this turn are exiled
    /// instead; or one that is named, for as long as it stays there.
    fn audit_resolved_move(
        &self,
        replacement: &Replacement,
        until: &Until,
    ) -> Result<(), KirError> {
        let Some((subject, from, to, cause)) = replacement.exiled_instead() else {
            return unaudited("resolving move replacement scope or destination");
        };
        let named = subject.named();
        if !until.admits(&Lasts::Replacement(replacement)) {
            return unaudited("resolving move replacement duration");
        }
        if self.scan {
            return Ok(());
        }
        let you = PlayerExpr::static_controller();
        if let Some(cause) = cause {
            return match (cause, from, to, subject.filter()) {
                (MoveCause::NotCast, None, Some(ZoneExpr::Battlefield), Some(filter))
                    if named.is_none() && super::super::statics::uncast_entrant(&filter) =>
                {
                    Ok(())
                }
                _ => unaudited("resolving move replacement cause"),
            };
        }
        match (from, to) {
            (Some(ZoneExpr::Battlefield), None | Some(ZoneExpr::Graveyards)) => {}
            // CR 400.6: "from anywhere" reads the card where it is.
            (None, Some(graveyard))
                if (*graveyard == ZoneExpr::Graveyards
                    || matches!(graveyard, ZoneExpr::Graveyard { of } if *of == you))
                    && named.is_none()
                    && subject
                        .filter()
                        .is_some_and(|filter| super::super::statics::move_subject(&filter)) =>
            {
                return Ok(());
            }
            _ => return unaudited("resolving move replacement zones"),
        }
        match named {
            Some((
                Ref::StepResult {
                    step,
                    role: StepRole::Objects,
                },
                rest,
            )) => self.audit_moved_result(*step, &Pred(rest.to_vec())),
            Some((what, [])) if self.damage_object(what, true)? => Ok(()),
            Some(_) => unaudited("resolving move replacement needs one permanent"),
            None => audit_plain_facts(&subject.filter().expect("a matching scope")),
        }
    }

    /// CR 608.2c: what an earlier step of this sequence dealt damage to
    /// ("dealt damage this way") or put onto the battlefield ("it").
    fn audit_moved_result(&self, step: u32, rest: &Pred) -> Result<(), KirError> {
        let dealt = |producer: &StepProducer| {
            (producer.signature).is_some_and(|s| s.verb == EvaluatedVerb::Damage)
        };
        match self.steps.get(step as usize) {
            Some(Some(producer))
                if dealt(producer) || producer.result_zone == Some(ResultZone::Battlefield) =>
            {
                audit_plain_facts(rest)
            }
            _ => unaudited("a moved result needs damage or an entry"),
        }
    }
}

/// What a lasting effect reads of an object as its event would happen.
fn audit_plain_facts(facts: &Pred) -> Result<(), KirError> {
    if super::super::statics::declaration_pred_valid(facts) && !names_object(facts) {
        Ok(())
    } else {
        unaudited("replaced object filter")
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
                | EventObjectRole::Transformed
                | EventObjectRole::Spared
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

    /// CR 611.2a-c, 613: one resolving continuous effect. [`Until::admits`]
    /// says how long it can last and [`Change::admitted`] which changes it
    /// can have; each change then keeps its own rule for whom it reaches.
    fn audit_continuous(
        &self,
        what: &SetExpr,
        changes: &[Change],
        until: &Until,
    ) -> Result<Tiers, KirError> {
        self.audit_continuous_source(what)?;
        if repeated(changes) {
            return unaudited("repeated continuous change");
        }
        if !until.admits(&Lasts::Changes { what, changes }) {
            return unaudited(match changes {
                [Change::Controller { .. }] => "gain control duration",
                [Change::PowerToughness { .. } | Change::SwitchPowerToughness] => "pump duration",
                _ if changes.iter().all(Change::grants) => "keyword grant duration",
                _ => "characteristic setter values or duration",
            });
        }
        // CR 500.5a, 511.2: an effect "until end of combat" ends as its
        // combat phase ends. It is made only where the program runs inside
        // a combat phase, so it ends as that combat phase ends.
        if *until == Until::EndOfCombat && !self.env.in_combat {
            return unaudited("end of combat outside a combat phase");
        }
        let grants = changes.iter().all(Change::grants);
        if let Until::AsLongAs { cond } = until {
            self.audit_as_long_as(cond, self.single_recipient(what))?;
        }
        let bound = matches!(
            what,
            SetExpr::Pool {
                pool: Ref::BoundVar { .. }
            }
        );
        let to = self.captured(what, bound)?;
        if let Some(change) = changes.iter().find(|c| !c.admitted(changes, &to)) {
            return refused(change, grants, to.holder);
        }
        // CR 608.2c, 701.47a: each member of a bound pool (Amass's Army)
        // gains creature subtypes for as long as it remains.
        if bound {
            return match changes {
                [
                    Change::Subtypes {
                        op: ChangeOp::Add,
                        family: SubtypeFamily::Creature,
                        ..
                    },
                ] => Ok(Tiers::EXECUTES),
                [change]
                    if change.grants_unquoted()
                        && self.counted_permanents(what)
                        && *until == Until::EndOfTurn =>
                {
                    Ok(Tiers::EXECUTES)
                }
                _ => unaudited("bound characteristic setter type or duration"),
            };
        }
        if grants {
            return self.audit_temporary_grant(what, changes);
        }
        let mut tiers = Tiers::ALL;
        for change in changes {
            tiers = tiers.meet(match change {
                Change::Controller { player } => {
                    self.audit_gain_control(what, player, until)?;
                    Tiers::EXECUTES
                }
                // CR 611.2a, 800.4m: a pump that outlives its turn is
                // reviewed for execution only.
                Change::PowerToughness { power, toughness } => {
                    let tiers = self.audit_pump(what, power, toughness)?;
                    match until {
                        Until::EndOfTurn => tiers,
                        _ => tiers.meet(Tiers::EXECUTES),
                    }
                }
                Change::SwitchPowerToughness => {
                    self.audit_switch(what)?;
                    Tiers::EXECUTES
                }
                change => {
                    self.audit_characteristic(what, change, until)?;
                    Tiers::EXECUTES
                }
            });
        }
        Ok(tiers)
    }

    /// What a resolving effect captures, as [`Change::admitted`] asks
    /// about it.
    fn captured(&self, what: &SetExpr, bound: bool) -> Result<Holders<'_>, KirError> {
        let holder = match what {
            SetExpr::LiveResult {
                zone: ResultZone::Exile,
                ..
            } => Holder::Exiled,
            _ if self.spell_target(what)? => Holder::Spell,
            _ => Holder::Captured,
        };
        let (creature, vehicle) = match what {
            SetExpr::One {
                object: Ref::Target { slot },
            } => (self.creature_target(*slot)?, self.vehicle_target(*slot)?),
            SetExpr::Matching { filter, .. } => (false, vehicles(filter)),
            _ => (bound, false),
        };
        // CR 208.3, 301.7b: an ability's own source, or an announced
        // Vehicle, becomes an artifact creature with its printed stats.
        let own = matches!(self.env.context, Context::Activated | Context::Triggered)
            && match what {
                SetExpr::One {
                    object: Ref::Source,
                } => true,
                SetExpr::One {
                    object: Ref::EventObject { role },
                } => {
                    *role == EventObjectRole::Entered
                        && (self.env.event).is_some_and(|e| *e == EventPattern::self_enters())
                }
                _ => false,
            };
        Ok(Holders {
            creature,
            printed_stats: own || vehicle,
            ..Holders::resolved(holder)
        })
    }

    /// CR 611.2b: an "as long as" bound, read at [`CondSite::Duration`] with
    /// the source, the effect's controller and, if each saved effect has at
    /// most one, its recipient (`single`). A spell's source is never on the
    /// battlefield, so its bound can't read one.
    pub(super) fn audit_as_long_as(&self, cond: &Cond, single: bool) -> Result<(), KirError> {
        let source = self.env.context != Context::Spell;
        check_cond(CondSite::Duration { source, single }, cond)
    }

    /// CR 611.2b: a play permission's bound reads only the source or the
    /// effect's controller ("for as long as you control [this]"). A bound
    /// that reads the permitted card or any other object is refused by name:
    /// its card stops being the same object when it leaves exile (CR 400.7).
    pub(super) fn audit_play_permission_bound(&self, cond: &Cond) -> Result<(), KirError> {
        (self.audit_as_long_as(cond, false)).or_else(|_| unaudited("play permission bound"))
    }

    /// CR 611.2c, 400.7a: an effect that captures at most one recipient: one
    /// named object, the one spell a single resolution cast put onto the
    /// stack (and the permanent it becomes), or what a step that acts on one
    /// object put onto the battlefield.
    fn single_recipient(&self, what: &SetExpr) -> bool {
        let one = |step: u32| {
            let producer = self.steps.get(step as usize).and_then(Option::as_ref);
            producer.is_some_and(|p| p.single_object)
        };
        match what {
            SetExpr::One { .. } => true,
            SetExpr::LiveResult { zone, step, .. } => *zone == ResultZone::Stack || one(*step),
            _ => false,
        }
    }

    fn audit_gain_control(
        &self,
        what: &SetExpr,
        controller: &PlayerExpr,
        until: &Until,
    ) -> Result<(), KirError> {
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
            // CR 608.2h: one player the event or an object names, as it is
            // or as it last existed.
            && !(Self::evaluated_singleton(controller)
                && !matches!(controller, PlayerExpr::Is { who: Ref::Target { .. } | Ref::BoundVar { .. } })
                && self.audit_evaluated_player(controller).is_ok())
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

    /// CR 611.2c-d, 613.1d-f, 613.4b: the recipients of a change to
    /// characteristics other than a signed power/toughness change.
    fn audit_characteristic(
        &self,
        what: &SetExpr,
        change: &Change,
        until: &Until,
    ) -> Result<(), KirError> {
        match change {
            // CR 707.2, 613.2a: a copy effect's shape is checked with its verb.
            Change::Copy { of, .. } if *of == Ref::Source && *what != SetExpr::source() => {
                return unaudited(
                    "copy of the source onto another object needs its last known copiable values (CR 608.2h, 707.2)",
                );
            }
            Change::SetPowerToughness { power, toughness } => {
                for value in power.iter().chain(toughness) {
                    self.audit_base_stat(value)?;
                }
            }
            _ => {}
        }
        if self.spell_target(what)? {
            // CR 611.2c, 400.7a: a colour set on a spell lasts while it is on
            // the stack and carries to the permanent it becomes; a later
            // zone change ends it (CR 400.7).
            return match until {
                Until::AsLongAs { .. } => unaudited("characteristic setter on a spell"),
                _ => Ok(()),
            };
        }
        match what {
            SetExpr::LiveResult {
                zone: ResultZone::Battlefield,
                ..
            } => Ok(()),
            _ => self.audit_continuous_objects(what),
        }
    }

    /// CR 611.2e: fixed characteristics applied with a creature card's
    /// entry. The move checks the slot. No change reads a second object.
    pub(super) fn entry_changes(&mut self, changes: &[Change]) -> Result<(), KirError> {
        let to = Holders {
            creature: true,
            ..Holders::resolved(Holder::Entering)
        };
        if repeated(changes) || !changes.iter().all(|c| c.admitted(changes, &to)) {
            return unaudited("unsupported or repeated entry characteristic");
        }
        changes.iter().try_for_each(|c| self.resolving_change(c))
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
    /// [`Until::admits`] says, on the
    /// source of an ability that functions on the battlefield (the
    /// incarnation it names, CR 400.7), one announced permanent, the
    /// source's host, a trigger's permanent or a checked board set.
    /// The keyword's own rules govern its operation (CR 702).
    fn audit_temporary_grant(&self, what: &SetExpr, changes: &[Change]) -> Result<Tiers, KirError> {
        // CR 113.6, 611.2c, 702.62a: a live exiled result.
        if matches!(
            what,
            SetExpr::LiveResult {
                zone: ResultZone::Exile,
                ..
            }
        ) {
            return Ok(Tiers::EXECUTES);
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
            } if !changes.iter().any(Change::grants_ability)
                || *role == EventObjectRole::AbilitySource =>
            {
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

    /// CR 609.7, 614.9, 615.1, 615.7, 615.8: "prevent all [combat] damage
    /// that would be dealt this turn" by, to or involving some sources and
    /// recipients, the next such damage or the next N of it, or "all damage
    /// that would be dealt to those is dealt to this instead". Matching
    /// sources and recipients are read when the damage would be dealt;
    /// those it names keep the incarnation they had as it was created.
    fn audit_installed_damage(
        &self,
        replacement: &Replacement,
        event: &DamageEvent,
        until: &Until,
    ) -> Result<Tiers, KirError> {
        let shape = || KirError::Unaudited("installed damage replacement".into());
        if !until.admits(&Lasts::Replacement(replacement)) {
            return unaudited("installed damage replacement duration");
        }
        if let Until::AsLongAs { cond } = until {
            self.audit_as_long_as(cond, false)?;
        }
        let has_body = replacement.then.is_some();
        let one_source = event.by.as_ref().is_some_and(|by| by.named().is_some());
        let shaped = match &replacement.change {
            EventChange::Prevent {
                amount: PreventionAmount::All,
            } => {
                (has_body || !event.each_source && !event.each_recipient)
                    && match &replacement.uses {
                        ReplacementUses::Each => true,
                        // CR 615.8: "the next time" that one source would.
                        ReplacementUses::Next => one_source,
                        ReplacementUses::Amount { amount } => *amount > Quantity::zero(),
                    }
            }
            EventChange::Redirect { to } => {
                !has_body
                    && !event.each_source
                    && !event.each_recipient
                    && event.to.is_some()
                    && match &replacement.uses {
                        ReplacementUses::Each => true,
                        ReplacementUses::Next => one_source,
                        ReplacementUses::Amount { .. } => false,
                    }
                    && match to {
                        Ref::Controller { .. } | Ref::AttachedTo => true,
                        to => self.damage_object(to, true)?,
                    }
            }
            EventChange::Amount { change } => {
                !has_body
                    && !event.each_source
                    && !event.each_recipient
                    && replacement.uses == ReplacementUses::Each
                    && !matches!(change, crate::QuantityModification::Subtract { .. })
                    && change.validate().is_ok()
            }
            _ => false,
        };
        if !shaped {
            return Err(shape());
        }
        if let Some(by) = &event.by
            && !self.installed_damage_scope(by, false)?
        {
            return Err(shape());
        }
        if let Some(who) = &event.involving
            && (event.by.is_some()
                || event.to.is_some()
                || !self.installed_damage_scope(who, false)?)
        {
            return Err(shape());
        }
        if let Some(to) = &event.to {
            // CR 115.4: one announced player or permanent is both halves.
            let announced = to.announced().filter(|_| to.players.is_some());
            let players = match &to.players {
                None => true,
                Some(player) => announced.is_some() || self.replaced_player(player)?,
            };
            let permanents = match &to.permanents {
                None => to.players.is_some(),
                Some(scope) => self.installed_damage_scope(scope, announced.is_some())?,
            };
            if !players || !permanents {
                return Err(shape());
            }
        }
        self.audit_body(replacement)
    }

    /// One object an installed damage effect names (CR 608.2h, 609.7a):
    /// this permanent or its host, an announced permanent, the permanent
    /// the event names or the source chosen as the effect was created.
    /// `entity` also takes "any target".
    fn damage_object(&self, what: &Ref, entity: bool) -> Result<bool, KirError> {
        Ok(match what {
            Ref::Source => {
                self.env.context != Context::Spell
                    && self.env.source_zone == FunctioningZone::Battlefield
            }
            Ref::AttachedTo | Ref::BoundVar { .. } => true,
            Ref::Target { slot } => match self.domain(*slot)? {
                TargetDomain::BattlefieldPermanent
                | TargetDomain::ControlledBattlefieldPermanent => true,
                TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker => entity,
                _ => false,
            },
            Ref::EventObject { role } => {
                self.audit_continuous_event_object(*role)?;
                true
            }
            _ => false,
        })
    }

    fn installed_damage_scope(&self, scope: &Scope, entity: bool) -> Result<bool, KirError> {
        self.installed_scope(scope, entity, damage_source_pred_valid)
    }

    /// CR 608.2h: the permanents an installed effect watches: one it names,
    /// those of a player it names, and what `readable` says about them.
    fn installed_scope(
        &self,
        scope: &Scope,
        entity: bool,
        readable: impl Fn(&Pred) -> bool,
    ) -> Result<bool, KirError> {
        let Scope::Matching {
            filter,
            member: None,
            zone: ZoneExpr::Battlefield,
        } = scope
        else {
            return Ok(false);
        };
        let rest = match scope.named() {
            Some((what, rest)) => {
                if !self.damage_object(what, entity)? {
                    return Ok(false);
                }
                Pred(rest.to_vec())
            }
            None => filter.clone(),
        };
        for who in scope.controllers() {
            if !self.replaced_player(&PlayerExpr::Is { who: *who })? {
                return Ok(false);
            }
        }
        let rest = rest.without_named_controllers();
        Ok(readable(&rest) && !names_object(&rest))
    }

    fn audit_combat_rules(
        &self,
        affects: &CombatScope<SetExpr>,
        rules: &[CombatRule],
        until: &Until,
    ) -> Result<(), KirError> {
        if !until.admits(&Lasts::Combat(affects.hold())) {
            return unaudited("combat prohibition duration");
        }
        // Each permanent a rule names is saved in an effect of its own.
        if let Until::AsLongAs { cond } = until {
            self.audit_as_long_as(cond, true)?;
        }
        // CR 109.5, 608.2h: one player or everyone but them, read as the
        // instruction is performed. A resolved effect has no source, so no
        // filter reads one, and a price is multiplied only by the X fixed as
        // the instruction is performed.
        let bound = |player: &PlayerExpr| !player.all_but().0.is_group();
        let mut named = vec![];
        for object in rules.iter().filter_map(CombatRule::object) {
            if self.combat_object_readable(object)? {
                named.push(object);
            }
        }
        // CR 509.1a: no creature blocks itself.
        let own = match affects {
            CombatScope::Target {
                target: SetExpr::One { object },
            } => Some(object),
            _ => None,
        };
        let named = |object: &Ref| named.contains(&object) && own != Some(object);
        let valid = |rule: &CombatRule| {
            rule.valid(
                bound,
                named,
                |filter| !names_object(filter),
                Amount::is_announced_x,
            ) && !rule.optional()
                && (!rule.together() || affects.whole_declaration())
        };
        if !rules.is_empty()
            && rules.iter().all(valid)
            && self.combat_scope_readable(affects, until)?
        {
            Ok(())
        } else {
            unaudited("combat prohibition recipient or action")
        }
    }

    /// Whether the kernel reads `object` as the permanent a combat rule
    /// affects or names (CR 611.2c). Whether it is a creature is read as it
    /// would attack or block (CR 508.1a, 509.1a), so any permanent does:
    /// one announced with any printed qualifier, rechecked as resolution
    /// starts (CR 608.2b); the ability's own source or its host (CR 301.5f,
    /// 303.4m); or the permanent the trigger's event names (CR 603.2).
    fn combat_object_readable(&self, object: &Ref) -> Result<bool, KirError> {
        Ok(match object {
            Ref::Target { slot } => self.permanent_target(*slot)?,
            Ref::Source | Ref::AttachedTo => true,
            Ref::EventObject { role } => self.audit_continuous_event_object(*role).is_ok(),
            _ => false,
        })
    }

    /// Whether the kernel reads whom combat rules affect as they are set.
    fn combat_scope_readable(
        &self,
        affects: &CombatScope<SetExpr>,
        until: &Until,
    ) -> Result<bool, KirError> {
        let target = match affects {
            // CR 611.2c, 109.5: a class read at each declaration, its "you"
            // the saved controller; its filter names no source object.
            CombatScope::Matching { filter, of, except } => {
                return Ok(!filter.0.is_empty()
                    && super::super::statics::declaration_pred_valid(filter)
                    && !names_object(filter)
                    && of.as_ref().is_none_or(|player| !player.is_group())
                    && except
                        .as_ref()
                        .map_or(Ok(true), |object| self.combat_object_readable(object))?);
            }
            CombatScope::Target { target } => target,
        };
        Ok(match target {
            // CR 508.1d, 608.2c: the tokens this instruction created.
            SetExpr::Pool {
                pool:
                    Ref::StepResult {
                        step,
                        role: StepRole::Objects,
                    },
            } => {
                self.player_group.is_some()
                    && *until == Until::EndOfTurn
                    && self
                        .step_projection(*step, StepRole::Objects)?
                        .signature
                        .is_some_and(|s| s.verb == EvaluatedVerb::CreateTokens)
            }
            // CR 601.2c, 608.2b, 611.2c: every legal member of an announced
            // group or a variable occurrence's sole slot, each affected
            // alone as its one-target form.
            SetExpr::Targets { slots } if slots.len() >= 2 || slots == &[0] => {
                for slot in slots {
                    let one = CombatScope::Target {
                        target: SetExpr::target(*slot),
                    };
                    if !self.combat_scope_readable(&one, until)? {
                        return Ok(false);
                    }
                }
                true
            }
            SetExpr::One { object } => self.combat_object_readable(object)?,
            // CR 608.2c, 509.1b: each permanent an earlier step acted on.
            target if self.counted_permanents(target) => true,
            // CR 508.1c, 608.2c-d, 611.2b: each permanent an enclosing
            // choice chose, affected alone. Whether it is a creature is read
            // as attackers are declared.
            target => self.chosen_permanents(target) && matches!(until, Until::AsLongAs { .. }),
        })
    }

    /// CR 611.2a-c: each installed rule lasts as
    /// [`Until::admits`] says. An unpreventable-damage rule
    /// names no source or recipient (CR 615.12). An activation ban names one
    /// announced permanent and forbids all its activated abilities (detain,
    /// CR 701.35a); no resolving producer forbids only nonmana abilities.
    /// An installed spell grant names one caster, read as it is installed,
    /// and neither a spell filter nor an ordinal: the turn's casts before it
    /// was installed are not its to count. An untap skip names battlefield
    /// permanents, each skipped alone.
    fn audit_installed_rule(&self, rule: &InstallableRule, until: &Until) -> Result<(), KirError> {
        if !until.admits(&Lasts::Rule(rule)) {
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
                        each_source: false,
                        each_recipient: false,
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
            // CR 400.7, 502.3: announced permanents, the snapshot an
            // earlier step acted on (CR 608.2c), or the battlefield object
            // the trigger event names.
            InstallableRule::UntapSkip {
                affects: affects @ (SetExpr::Targets { .. } | SetExpr::Pool { .. }),
                ..
            } => {
                if let Until::AsLongAs { cond } = until {
                    self.audit_as_long_as(cond, false)?;
                }
                match affects {
                    SetExpr::Targets { slots } => self.battlefield_target_set(slots),
                    pool if self.counted_permanents(pool) => Ok(()),
                    _ => unaudited("installed untap skip scope"),
                }
            }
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
            // CR 502.3, 611.2a: the ability's own source.
            InstallableRule::UntapSkip {
                affects: SetExpr::One {
                    object: Ref::Source,
                },
                next: true,
                ..
            } => Ok(()),
            InstallableRule::UntapSkip { .. } => unaudited("installed untap skip scope"),
            // CR 701.19c: "can't be regenerated" binds the permanents named.
            InstallableRule::CantBeReplaced {
                event:
                    ReplacedEvent::Destroy {
                        object,
                        regeneration: true,
                    },
            } => match object.named() {
                Some((
                    Ref::StepResult {
                        step,
                        role: StepRole::Objects,
                    },
                    rest,
                )) => self.audit_moved_result(*step, &Pred(rest.to_vec())),
                Some((what, [])) => self.audit_regenerate(what),
                _ => unaudited("installed replacement ban scope"),
            },
            InstallableRule::CantBeReplaced { .. } => unaudited("installed replacement ban event"),
        }
    }

    /// CR 208.3a, 611.2c, 613.4c, 514.2: a signed P/T change captures the
    /// printed permanent recipients for as long as
    /// [`Until::admits`] says. Layer 7 applies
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
        self.audit_size_read(x)?;
        self.counted_pump_recipient(what)
    }

    /// CR 608.2h: a value a change to power or toughness reads once, as the
    /// effect begins.
    fn audit_size_read(&self, value: &Amount) -> Result<(), KirError> {
        match value {
            Amount::StatOf {
                object: Ref::Source,
                ..
            } if self.env.context != Context::Spell => Ok(()),
            Amount::StatOf {
                object: Ref::Target { slot },
                ..
            } if self.target_has_facts(*slot) => Ok(()),
            Amount::Distinct { .. } if value.counts_graveyard_types() => Ok(()),
            Amount::Var {
                of:
                    Ref::StepResult {
                        role: StepRole::Amount,
                        ..
                    },
            } => Ok(()),
            _ => self.audit_verb_amount(value),
        }
    }

    /// CR 107.1b, 107.3, 613.4b: a base stat is fixed, the announced X, one
    /// value read as the effect begins or a sum of those, sign kept.
    fn audit_base_stat(&self, value: &Amount) -> Result<(), KirError> {
        match value {
            Amount::Fixed { .. } => Ok(()),
            value if value.is_announced_x() => Ok(()),
            Amount::Sum { terms } => terms.iter().try_for_each(|t| self.audit_base_stat(t)),
            value => self.audit_size_read(value),
        }
    }

    /// CR 611.2c, 613.4d: a P/T switch captures the exact source of an
    /// ability, an event's permanent, its announced permanents or a board
    /// set.
    fn audit_switch(&self, what: &SetExpr) -> Result<(), KirError> {
        let slots = match what {
            SetExpr::One {
                object: Ref::Source,
            } if self.env.context != Context::Spell => return Ok(()),
            SetExpr::One {
                object: Ref::EventObject { .. },
            }
            | SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            } => return self.audit_continuous_objects(what),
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

/// Whether two changes of one effect are of one kind; quoted abilities,
/// supertypes and families of subtypes may differ.
fn repeated(changes: &[Change]) -> bool {
    let same = |a: &Change, b: &Change| match (a, b) {
        (Change::GrantAbility { .. }, Change::GrantAbility { .. }) => a == b,
        (Change::Subtypes { family: a, .. }, Change::Subtypes { family: b, .. }) => a == b,
        (Change::AddSupertype { .. }, Change::AddSupertype { .. })
        | (Change::RemoveSupertype { .. }, Change::RemoveSupertype { .. }) => a == b,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    };
    (changes.iter().enumerate()).any(|(i, c)| changes[..i].iter().any(|d| same(c, d)))
}

/// Why [`Change::admitted`] refused a change of a resolving effect.
fn refused<T>(change: &Change, grants: bool, holder: Holder) -> Result<T, KirError> {
    match change {
        Change::GrantAbility { .. } | Change::AbilitiesOf { .. } => kind("resolving ability grant"),
        Change::AddSupertype { .. }
        | Change::RemoveSupertype { .. }
        | Change::SetCardTypes { .. }
        | Change::RemoveCardTypes { .. }
        | Change::Subtypes {
            family: SubtypeFamily::Land,
            ..
        } => kind("resolving type replacement"),
        _ => unaudited(match holder {
            Holder::Exiled => "exiled card keywords",
            Holder::Spell => "characteristic setter on a spell",
            _ if grants => "keyword grant targets",
            _ => "characteristic setter values or duration",
        }),
    }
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
            // CR 113.10a: the surfaces a static's grants name.
            Change::GrantAbility {
                ability: GrantedAbility::Activated(_),
            } => {
                out.insert(Capability::GrantedActivatedAbilitiesV1);
            }
            Change::GrantAbility {
                ability: GrantedAbility::Mana(_),
            } => {
                out.insert(Capability::GrantedManaAbilitiesV1);
            }
            Change::GrantAbility {
                ability: GrantedAbility::Keywords(held),
            } => grant_capabilities(&held.keywords, out),
            _ => {}
        }
    }
    // CR 611.2a-b: what outlives its turn, or reads a value as it begins,
    // names the lasting resolved-characteristics surface.
    let turn = *until == Until::EndOfTurn;
    let grants = changes.iter().all(Change::grants);
    out.extend(changes.iter().filter_map(|change| match change {
        Change::Controller { .. } => Some(Capability::ResolvedControlV1),
        Change::PowerToughness { .. } if turn && change.fixed_amounts() => match what {
            SetExpr::One {
                object: Ref::Target { .. } | Ref::EventObject { .. } | Ref::AttachedTo,
            }
            | SetExpr::Targets { .. } => Some(Capability::TemporaryPowerToughnessV1),
            SetExpr::Matching { .. } => Some(Capability::BoardWipesV1),
            _ => None,
        },
        _ if grants && turn => {
            (*what == SetExpr::source()).then_some(Capability::ActivatedSourceKeywordGrantV1)
        }
        _ => Some(Capability::ResolvedCharacteristicsV1),
    }));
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
