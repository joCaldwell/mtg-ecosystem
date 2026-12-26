//! CR 611.2a-c: what a rule a step installs may name ([`Rule::admits`] has
//! which rules, and for how long).
use crate::FunctioningZone;
use crate::kir::check::{EvaluatedVerb, KirError, RefKind, Walk, names_object, unaudited};
use crate::kir::{
    Acting, Amount, CombatRule, Context, CostChange, GameRule, Past, PlayerExpr, Pred, Ref,
    ReplacedEvent, Rule, SetExpr, SpellRuleGift, StepRole, Subject, Until,
};

impl Walk<'_, '_> {
    /// Every name the rule reads is in scope and of its kind.
    pub(super) fn rule_names(&mut self, rule: &Rule) -> Result<(), KirError> {
        if let Some(player) = rule.player() {
            self.player(player)?;
        }
        match rule.subject() {
            Some(Subject::Held {
                what: SetExpr::One { object },
            }) => {
                self.expect(object, &[RefKind::Object], "permanent a rule names")?;
            }
            Some(Subject::Held { what }) => self.set(what)?,
            // Its filter names no object ([`Self::live_readable`]).
            Some(Subject::Live {
                except: Some(object),
                ..
            }) => {
                self.expect(object, &[RefKind::Object], "excepted permanent")?;
            }
            Some(Subject::Live { except: None, .. }) | None => {}
        }
        match rule {
            Rule::PlayerKeywords {
                protection: Some(crate::kir::ProtectionFrom::ChosenColors(of)),
                ..
            } => self
                .expect(
                    of,
                    &[RefKind::Value(crate::kir::ValueKind::Colors)],
                    "chosen colors",
                )
                .map(drop),
            Rule::Combat { rules, .. } => {
                for rule in rules {
                    (rule.players()).try_for_each(|player| self.player(player.all_but().0))?;
                    (rule.multiplier().into_iter()).try_for_each(|by| self.amount(by))?;
                    if let Some(object) = rule.object() {
                        self.expect(object, &[RefKind::Object], "other creature")?;
                    }
                }
                Ok(())
            }
            Rule::SpellAbility(spell) => match &spell.gives {
                SpellRuleGift::Cost(CostChange {
                    for_each: Some(by), ..
                }) => self.amount(by),
                _ => Ok(()),
            },
            Rule::Off {
                what: GameRule::Replacement { event },
            } => self.replaced_names(&event.named()),
            _ => Ok(()),
        }
    }

    pub(super) fn audit_rule(&self, rule: &Rule, until: &Until) -> Result<(), KirError> {
        if !rule.admits(until) {
            return unaudited("installed rule duration");
        }
        // CR 511.2: as for a change, it is made only inside a combat phase.
        if *until == Until::EndOfCombat && !self.env.in_combat {
            return unaudited("end of combat outside a combat phase");
        }
        // Each permanent a rule names is saved in an effect of its own.
        if let Until::AsLongAs { cond } = until {
            self.audit_as_long_as(cond, true)?;
        }
        let whom = match rule.subject() {
            Some(Subject::Held { what }) => self.held_readable(what)?,
            Some(Subject::Live { scope, of, except }) => {
                let of = of.as_ref().is_none_or(|player| !player.is_group());
                of && live_readable(scope.filter().as_deref())
                    && (except.as_ref())
                        .map_or(Ok(true), |object| self.permanent_readable(object))?
            }
            None => true,
        };
        if !whom {
            return unaudited("installed rule subject");
        }
        match rule {
            Rule::Combat { affects, rules } => self.audit_combat_rules(affects, rules),
            // CR 701.19c: "can't be regenerated" binds the permanents named.
            Rule::Off {
                what:
                    GameRule::Replacement {
                        event: ReplacedEvent::Destroy { object, .. },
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
            Rule::SpellAbility(spell) if !matches!(spell.caster, PlayerExpr::Is { .. }) => {
                unaudited("installed spell rule scope")
            }
            _ => Ok(()),
        }
    }

    fn audit_combat_rules(&self, affects: &Subject, rules: &[CombatRule]) -> Result<(), KirError> {
        // CR 109.5, 608.2h: one player or everyone but them, read as the
        // instruction is performed. A resolved effect has no source, so no
        // filter reads one, and a price is multiplied only by the X fixed as
        // the instruction is performed.
        let bound = |player: &PlayerExpr| !player.all_but().0.is_group();
        let mut named = vec![];
        for object in rules.iter().filter_map(CombatRule::object) {
            if self.permanent_readable(object)? {
                named.push(object);
            }
        }
        // CR 509.1a: no creature blocks itself.
        let own = match affects {
            Subject::Held {
                what: SetExpr::One { object },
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
        match !rules.is_empty() && rules.iter().all(valid) {
            true => Ok(()),
            false => unaudited("combat prohibition action"),
        }
    }

    /// Whether the engine reads `object` as a permanent a rule names (CR
    /// 611.2c), read as it would do what the rule says, so whether it is a
    /// creature is no question here (CR 508.1a, 509.1a): one announced with
    /// any printed qualifier, rechecked as resolution starts (CR 608.2b);
    /// the ability's own source or its host (CR 301.5f, 303.4m); or the
    /// permanent the trigger's event names (CR 603.2).
    fn permanent_readable(&self, object: &Ref) -> Result<bool, KirError> {
        Ok(match object {
            Ref::Target { slot, .. } => self.permanent_target(*slot)?,
            Ref::Source | Ref::AttachedTo => {
                self.env.context != Context::Spell
                    && self.env.source_zone == FunctioningZone::Battlefield
            }
            Ref::EventObject { role } => {
                (self.env.event).is_some_and(|event| event.supplies_battlefield_object(*role))
            }
            _ => false,
        })
    }

    /// Whether the engine reads the permanents a step names, each held by an
    /// effect of its own.
    fn held_readable(&self, what: &SetExpr) -> Result<bool, KirError> {
        Ok(match what {
            // CR 601.2c, 608.2b, 611.2c: every legal member of the announced
            // groups.
            SetExpr::Targets { slots } => self.battlefield_target_set(slots).is_ok(),
            SetExpr::One { object } => self.permanent_readable(object)?,
            // CR 508.1d, 608.2c: the tokens this instruction created.
            SetExpr::Past {
                of: Past::Step { id },
                reached: None,
                ..
            } if self.kept_projection(*id, StepRole::Objects)?.verb()
                == Some(EvaluatedVerb::CreateTokens) =>
            {
                true
            }
            // CR 608.2c-d: the permanents an earlier step acted on, or an
            // enclosing choice chose.
            what => self.counted_permanents(what) || self.chosen_permanents(what),
        })
    }
}

/// CR 109.5, 611.2c: a class read live, its "you" the saved controller. A
/// resolved effect has no source for its filter to name.
fn live_readable(filter: Option<&Pred>) -> bool {
    filter.is_some_and(|filter| {
        // CR 608.2h: an answer is read as the rule is made.
        let rest = filter.without_answers();
        !filter.0.is_empty() && Acting::Permanent.reads(&rest) && !names_object(&rest)
    })
}
