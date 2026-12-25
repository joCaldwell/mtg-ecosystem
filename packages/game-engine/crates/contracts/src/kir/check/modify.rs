//! Resolving modifications: continuous effects, combat restrictions,
//! installed replacements and rules, and attachments (CR 611.2c, 613,
//! 614, 701.3).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `continuous`: continuous characteristic, type, control, copy and keyword changes.
//! - `pump`: P/T pumps, base-stat reads, and P/T switches.
//! - `replacements`: installed replacement and damage-prevention effects.
//! - `rules`: installed combat restrictions and game-rule effects.
use super::*;

mod continuous;
mod pump;
mod replacements;
mod rules;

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
                walk.battlefield_recipient(what)?;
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
                        SpellRuleGift::Cost(CostChange {
                            for_each: Some(by), ..
                        }) => walk.amount(by),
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
                        target:
                            set @ (SetExpr::Targets { .. }
                            | SetExpr::Pool { .. }
                            | SetExpr::Past {
                                of: Past::Step { .. },
                                ..
                            }),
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
                    walk.battlefield_recipient(what)?;
                }
                if changes.is_empty() {
                    return kind("empty continuous effect");
                }
                // CR 707.2, 613.2a: a copy effect makes permanents copies of
                // one permanent, and no other change shares its effect.
                if changes.iter().any(|c| matches!(c, Change::Copy { .. })) {
                    if changes.len() != 1 {
                        return kind("copy effect shape");
                    }
                    if let SetExpr::One { object } = what {
                        walk.expect(object, &[RefKind::Object], "copy recipient")?;
                    }
                }
                // CR 608.2b: a missing input to one characteristic
                // cannot suppress other changes to a different recipient.
                if walk
                    .required_target
                    .is_some_and(|target| !walk.out.target_uses.contains(&target))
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
                SetExpr::Targets { slots }
                    if slots
                        .iter()
                        .map(|&slot| Some(walk.env.targets.get(slot as usize)?.number.fixed()?.1))
                        .sum::<Option<u32>>()
                        == Some(2) =>
                {
                    walk.battlefield_target_set(slots)
                }
                SetExpr::Union { parts }
                    if let [
                        SetExpr::One {
                            object: Ref::Source,
                        },
                        SetExpr::One {
                            object: Ref::Target { slot, .. },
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
                walk.attachment_end(to)?;
                match what {
                    SetExpr::One { object } => walk.attachment_end(object),
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    } if filter.only_attachments() => walk.reads(&ZoneExpr::Battlefield, filter),
                    _ if walk.chosen_permanents(what) || walk.earlier_permanents(what) => Ok(()),
                    _ => unaudited("attachment needs battlefield attachments"),
                }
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
                walk.nested_durable(verb)?;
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
            }) => continuous::capabilities(what, changes, until, out),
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
    /// CR 400.7, 608.2b, 701.3: one permanent, possibly absent at
    /// resolution, as an attachment or its host.
    fn attachment_end(&self, object: &Ref) -> Result<(), KirError> {
        match object {
            Ref::Source
                if self.env.context != Context::Spell
                    && self.env.source_zone == FunctioningZone::Battlefield =>
            {
                Ok(())
            }
            // CR 201.5a, 303.4: "attach [the granting Aura]".
            Ref::Grantor if self.env.granted => Ok(()),
            Ref::Target { slot, .. } if self.permanent_target(*slot)? => Ok(()),
            Ref::EventObject { role }
                if self.scan
                    || (self.env.event)
                        .is_some_and(|event| event.supplies_battlefield_object(*role)) =>
            {
                Ok(())
            }
            Ref::BoundVar { id } if self.attachment_choices.contains(id) => Ok(()),
            _ if self.chosen_permanent(object) => Ok(()),
            _ => unaudited("attachment needs a single battlefield object"),
        }
    }

    /// CR 301.5c, 303.4d, 608.2d: the printed decision selects an Equipment
    /// or a host. Only the attachment's controller chooses among multiplied
    /// hosts.
    pub(super) fn attachment_choice(
        &mut self,
        var: u32,
        chooser: &PlayerExpr,
        from: &SetExpr,
        what: &SetExpr,
        to: Ref,
    ) -> Result<(), KirError> {
        if to == (Ref::BoundVar { id: var }) {
            self.battlefield_recipient(what)?;
            let printed = matches!(
                from,
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                }
            );
            if printed {
                self.control_player(chooser, true)?;
            }
            let object = match what {
                SetExpr::One { object } | SetExpr::Pool { pool: object } => Some(*object),
                _ => None,
            };
            if !self.scan
                && !(printed && chooser.is_you())
                && (!self.earlier_permanents(from)
                    || object.is_none_or(|object| *chooser != PlayerExpr::ControllerOf { object }))
            {
                return unaudited("live host choice requires its attachment's controller");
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
                | EventObjectRole::Host
                | EventObjectRole::Subject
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

    /// CR 611.2b: an "as long as" bound, read ([`Asker::lasting`]) with
    /// the source, the effect's controller and, if each saved effect has at
    /// most one, its recipient (`single`). A spell's source is never on the
    /// battlefield, so its bound can't read one.
    pub(super) fn audit_as_long_as(&self, cond: &Cond, single: bool) -> Result<(), KirError> {
        let source = self.env.context != Context::Spell;
        Asker::lasting(source, single).check(cond)
    }

    /// CR 611.2b: a play permission's bound reads only the source or the
    /// effect's controller ("for as long as you control [this]"). A bound
    /// that reads the permitted card or any other object is refused by name:
    /// its card stops being the same object when it leaves exile (CR 400.7).
    pub(super) fn audit_play_permission_bound(&self, cond: &Cond) -> Result<(), KirError> {
        (self.audit_as_long_as(cond, false)).or_else(|_| unaudited("play permission bound"))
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
            out.extend(keyword.facts().capability);
        }
    }
}
