//! Installed combat restrictions and game-rule effects.
use crate::kir::check::{EvaluatedVerb, KirError, Walk, names_object, unaudited};
use crate::kir::lasting::Lasts;
use crate::kir::{
    ActivationBan, ActivationProhibition, Amount, CombatRule, CombatScope, DamageEvent,
    HandSizeChange, InstallableRule, Past, PlayerExpr, Pred, Ref, ReplacedEvent, SetExpr, StepRole,
    Until,
};

impl Walk<'_, '_> {
    pub(super) fn audit_combat_rules(
        &self,
        affects: &CombatScope<SetExpr>,
        rules: &[CombatRule],
        until: &Until,
    ) -> Result<(), KirError> {
        if !until.admits(&Lasts::Combat(affects.hold())) {
            return unaudited("combat prohibition duration");
        }
        // CR 511.2: as for a change, it is made only inside a combat phase.
        if *until == Until::EndOfCombat && !self.env.in_combat {
            return unaudited("end of combat outside a combat phase");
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
            Ref::Target { slot, .. } => self.permanent_target(*slot)?,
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
                // CR 608.2h: an answer is read as the rules are set.
                let rest = filter.without_answers();
                return Ok(!filter.0.is_empty()
                    && crate::kir::statics::declaration_pred_valid(&rest)
                    && !names_object(&rest)
                    && of.as_ref().is_none_or(|player| !player.is_group())
                    && except
                        .as_ref()
                        .map_or(Ok(true), |object| self.combat_object_readable(object))?);
            }
            CombatScope::Target { target } => target,
        };
        Ok(match target {
            // CR 508.1d, 608.2c: the tokens this instruction created.
            SetExpr::Past {
                of: Past::Step { id },
                reached: None,
                ..
            } if self.kept_projection(*id, StepRole::Objects)?.verb()
                == Some(EvaluatedVerb::CreateTokens) =>
            {
                self.player_group.is_some() && *until == Until::EndOfTurn
            }
            // CR 601.2c, 608.2b, 611.2c: every legal member of the announced
            // groups, each affected alone as its one-target form.
            SetExpr::Targets { slots } => {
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
    pub(super) fn audit_installed_rule(
        &self,
        rule: &InstallableRule,
        until: &Until,
    ) -> Result<(), KirError> {
        if !until.admits(&Lasts::Rule(rule)) {
            return unaudited("installed rule duration");
        }
        match rule {
            InstallableRule::Activation(ActivationProhibition {
                affects: Ref::Target { slot, .. },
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
                affects:
                    affects @ (SetExpr::Targets { .. }
                    | SetExpr::Pool { .. }
                    | SetExpr::Past {
                        of: Past::Step { .. },
                        ..
                    }),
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
                        object: Ref::Target { slot, .. },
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
                    Ref::Past {
                        of: Past::Step { id },
                        role: StepRole::Objects,
                        ..
                    },
                    rest,
                )) => self.audit_moved_result(*id, &Pred(rest.to_vec())),
                Some((what, [])) => self.audit_regenerate(what),
                _ => unaudited("installed replacement ban scope"),
            },
            InstallableRule::CantBeReplaced { .. } => unaudited("installed replacement ban event"),
        }
    }
}
