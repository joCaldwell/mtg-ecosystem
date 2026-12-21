//! Static source lowering (CR 604, 611.3, 613, 118.7 and 601.2f).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{
    ActivationBan, ActivationProhibition, Allowance, Change, CombatRequirement, Cond,
    GrantedAbility, HandSizeChange, HistoryZone, PlayerAction, PlayerRestriction, Scope,
    SpellAbilityGrant, SpellCostChange, StaticRule, UntapStepRule, ZoneExpr,
};

mod cda;
mod combat;
mod conditions;
pub(crate) use conditions::state_trigger_condition;
mod costs;
mod entry;
mod entry_copy;
pub(super) mod grants;
mod modify;
mod move_replacement;
mod permissions;
mod prevention;
mod prohibitions;
mod protection;
mod replacement;
mod scope;
mod spell_grants;
mod turn_steps;

pub(super) use cda::cda_value;
pub(crate) use cda::{characteristic_pt, every_creature_type_cda};
use cda::{count_set, every_creature_type};
use combat::{combat_rule, cost_contribution, declaration_limit, prohibition};
pub(crate) use combat::{declaration_cost, lacks_defender_to_attack, source_blocker_power};
use conditions::*;
pub(crate) use costs::activation_cost_change;
#[cfg(test)]
use costs::spell_targets;
use costs::{cost_amount, own_targets, spell_cost};
pub(crate) use entry::kicked_entry_counters;
use entry::{as_enters, enters_tapped, enters_with_counters, entry_payment_choice};
use entry_copy::entry_copy;
pub(crate) use entry_copy::{copy_change, token_copy_change};
use grants::{hand_size, keyword};
pub(super) use modify::bare_keyword_ability;
use modify::{bare_keyword, modify, negative};
use move_replacement::move_replacement;
pub(crate) use move_replacement::move_subject;
use permissions::{
    cast_permission, granted_graveyard_flashback, library_top_look, look_permission,
};
use prevention::*;
pub(super) use prohibitions::{activate_prohibition, cast_prohibition, restricted_action};
use prohibitions::{additional_triggers, game_prohibition, player_keywords, player_rule};
use protection::granted_keywords;
use replacement::*;
use scope::{
    and, class_alternatives, graveyard_zone, host_filter_fold, matching, player,
    qualified_condition, scope, static_filter, zoned_scope,
};
pub(crate) use spell_grants::*;
use turn_steps::*;

fn gap(code: &str) -> Failure {
    unsupported("static", format!("static:{code}"))
}

/// The printed ability a quoted grant adds to each recipient (CR 113.10a).
#[derive(Clone)]
pub(crate) enum QuotedAbility {
    Mana(ManaAbility),
    Activated(mtg_contracts::ActivatedAbility),
    Triggered(mtg_contracts::TriggeredAbility),
    /// Only an emblem's or a token's creation admits it (CR 114.4, 111.3).
    Static(Vec<StaticAbility>),
}

/// Lowers a granted keyword for the recipients of a scope.
type KeywordHook<'a> =
    &'a dyn Fn(&ast::GainedAbility, &Scope) -> Result<Option<GrantedAbility>, Failure>;

/// The block-level lowerers a static's leaves need. The shared static
/// dispatcher calls these hooks for leaves whose source semantics belong
/// to another lowerer; a new leaf (for example an entry choice) adds a hook
/// here rather than a branch in the composer.
pub(crate) struct StaticSite<'a> {
    /// Lowers the quoted ability at a grant leaf.
    pub quoted: &'a dyn Fn(&ast::Ability) -> Result<QuotedAbility, Failure>,
    /// Lowers a granted keyword that is a triggered or activated ability for the
    /// recipients of a scope, as its printed instance lowers (CR 113.10);
    /// `None` when the keyword is no such ability.
    pub keyword: KeywordHook<'a>,
    /// The printed block a granted keyword's program is labelled with.
    pub block: u32,
    /// Lowers the event an additional-triggers static names (CR 603.2d),
    /// through the one trigger-event lowering.
    pub cause: &'a dyn Fn(&ast::Trigger) -> Result<kir::EventPattern, Failure>,
}

fn ability(functioning_zone: FunctioningZone, effect: StaticEffect) -> StaticAbility {
    StaticAbility {
        functioning_zone,
        effect,
    }
}

fn rule(
    functioning_zone: FunctioningZone,
    rule: StaticRule,
    condition: Option<Cond>,
) -> StaticAbility {
    ability(functioning_zone, StaticEffect::Rule { rule, condition })
}

fn fixed_value(n: &ast::Amount) -> Result<i64, Failure> {
    match n {
        ast::Amount::Fixed(x) => Ok(x.value),
        _ => Err(gap(&format!("amount:{}", variant(n)))),
    }
}

fn fixed_nonnegative(n: &ast::Amount) -> Result<Quantity, Failure> {
    let n = fixed_value(n)?;
    if n < 0 {
        return Err(gap("amount:negative"));
    }
    Ok(n.into())
}

fn one(count: &ast::Amount) -> bool {
    matches!(count, ast::Amount::Fixed(n) if n.value == 1)
}

fn lower_conditional(
    effect: &ast::StaticEffect,
    x: &ast::StaticEffectConditional,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    use ast::StaticEffect as S;
    if matches!(&*x.effect, S::LinkedCreatureCharacteristics(_)) {
        return Err(gap("linked-creature-characteristics:last-exiled"));
    }
    if x.otherwise.is_some() {
        return Err(gap("conditional:otherwise"));
    }
    // CR 400.7d, 702.33e: a fixed entry placement may depend on
    // the entrant's linked caster declaration. Compound entry riders
    // still require their own entry operations.
    if matches!(&*x.condition, ast::Condition::Kicked(_)) {
        let counters = kicked_entry_counters(effect).ok_or_else(|| {
            if matches!(&*x.effect, S::EntersWithCounters(_)) {
                gap("conditional:kicked-entry")
            } else {
                gap("conditional:kicked-entry-rider")
            }
        })?;
        let kind = object_counter_kind(&counters.counter.r#type)
            .map_err(|_| gap("enters-with-counters:kind"))?;
        return Ok(vec![ability(
            FunctioningZone::Battlefield,
            StaticEffect::EntersWithCounters {
                affects: Scope::Source,
                kind,
                amount: Amount::Fixed {
                    value: fixed_nonnegative(&counters.count)?,
                },
                condition: Some(
                    kir::HistoryQuery::paid_cost(mtg_contracts::KICKER_COST)
                        .compare(kir::Cmp::AtLeast, 1.into()),
                ),
            },
        )]);
    }
    // A condition on the source itself is read as a guard
    // ([`source_counters`]).
    if let ast::Condition::IsFilter(is) = x.condition.as_ref()
        && !names_source_subject(&is.what)
    {
        return host_filter_fold(is, &x.effect, site);
    }
    if let S::Modify(modification) = &*x.effect
        && !crate::references::in_quoted()
    {
        let mut remaining = Vec::new();
        if take_graveyard_guard(&x.condition, &mut remaining) {
            let mut guard = None;
            for part in remaining {
                guard = and(guard, Some(condition(part)?));
            }
            let mut abilities = modify(modification, site)?;
            for ability in &mut abilities {
                let StaticEffect::Continuous { condition, .. } = &mut ability.effect else {
                    return Err(gap("conditional:graveyard-grant"));
                };
                ability.functioning_zone = FunctioningZone::Graveyard;
                *condition = and(condition.take(), guard.clone());
            }
            return Ok(abilities);
        }
    }
    // CR 601.2c, 601.2f: "[this spell] costs {N} less to cast if it
    // targets [a permanent]" waits on the spell's own targets.
    if let Some(wanted) = own_targets(&x.condition) {
        let wanted = wanted?;
        let mut abilities = lower_static(&x.effect, site)?;
        let [
            StaticAbility {
                effect:
                    StaticEffect::Rule {
                        rule:
                            StaticRule::SpellCost {
                                affects: Scope::Source,
                                change: SpellCostChange::Reduce { .. },
                                targets: targets @ None,
                                ..
                            },
                        condition: None,
                    },
                ..
            },
        ] = abilities.as_mut_slice()
        else {
            return Err(gap("cost-modification:targets"));
        };
        *targets = Some(wanted);
        return Ok(abilities);
    }
    let guard = condition(&x.condition)?;
    let mut abilities = lower_static(&x.effect, site)?;
    for a in &mut abilities {
        let condition = match &mut a.effect {
            // CR 613.8: a condition on a layer-4 creature-type change
            // would need dependency ordering.
            StaticEffect::Continuous { changes, .. }
                if changes.contains(&Change::AllCreatureTypes) =>
            {
                return Err(gap("modifier:all-creature-types:condition"));
            }
            // A cast grant is read as the spell becomes cast; its
            // checker admits no condition.
            StaticEffect::Rule {
                rule: StaticRule::SpellAbility(_),
                ..
            } => return Err(gap("spell-grant:condition")),
            StaticEffect::Continuous { condition, .. } | StaticEffect::Rule { condition, .. } => {
                condition
            }
            StaticEffect::EntersTapped {
                condition: Some(_), ..
            } => {
                return Err(gap("enters-tapped:nested-conditional"));
            }
            StaticEffect::EntersTapped {
                condition: None, ..
            } => {
                return Err(gap("enters-tapped:conditional"));
            }
            StaticEffect::PayLifeOrEnterTapped { .. }
            | StaticEffect::RevealOrEnterTapped { .. }
            | StaticEffect::ChooseOnEntry { .. }
            | StaticEffect::EnterAsCopy { .. } => {
                return Err(gap("entry-choice:conditional"));
            }
            StaticEffect::EntersWithCounters { .. }
            | StaticEffect::EntersWithAnnouncedXCounters { .. } => {
                return Err(gap("enters-with-counters:conditional"));
            }
            StaticEffect::EntersDesignated { .. } => {
                return Err(gap("enters-prepared:conditional"));
            }
            // CR 604.3a(5): a conditional value is not a CDA.
            StaticEffect::DefinePowerToughness { .. } => {
                return Err(gap("cda-pt:conditional"));
            }
        };
        *condition = and(condition.take(), Some(guard.clone()));
    }
    Ok(abilities)
}

pub(crate) fn lower_static(
    effect: &ast::StaticEffect,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    use FunctioningZone::{Battlefield, Stack};
    use ast::StaticEffect as S;
    let one = match effect {
        S::EntersTapped(x) => enters_tapped(x)?,
        S::Modify(x) => return modify(x, site),
        S::Conditional(x) => return lower_conditional(effect, x, site),
        S::Group(x) if !x.effects.is_empty() => {
            let mut abilities = Vec::new();
            for effect in &x.effects {
                abilities.extend(lower_static(effect, site)?);
            }
            return Ok(abilities);
        }
        S::Cant(x) => {
            let condition = qualified_condition(x.condition.as_deref(), x.condition_kind)?;
            if *x.action == ast::CantAction::BeCountered {
                let affects = scope(&x.what, true)?;
                let zone = if affects == Scope::Source {
                    Stack
                } else {
                    Battlefield
                };
                rule(zone, StaticRule::CantBeCountered { affects }, condition)
            } else {
                rule(
                    Battlefield,
                    StaticRule::Combat {
                        affects: scope(&x.what, false)?,
                        requirement: prohibition(&x.action)?,
                    },
                    condition,
                )
            }
        }
        S::CombatRule(x) => combat_rule(&x.what, &x.rule)?,
        S::AdditionalLandPlays(x) => {
            let allowance = match &*x.allowance.additional {
                ast::LandPlayAllowanceAdditional::Unlimited => Allowance::Unlimited,
                ast::LandPlayAllowanceAdditional::Amount(n) => Allowance::Additional {
                    count: fixed_nonnegative(n)?,
                },
            };
            rule(
                Battlefield,
                StaticRule::AdditionalLandPlays {
                    player: player(&x.allowance.who)?,
                    allowance,
                },
                None,
            )
        }
        S::PlayerRule(x) => player_rule(&x.rule)?,
        S::CostModification(x) => spell_cost(x)?,
        S::CastTiming(x) => {
            let x = &x.scope;
            if x.from.is_some() || x.not_from.is_some() || x.occurrence.is_some() {
                return Err(gap("cast-timing:qualifier"));
            }
            rule(
                Battlefield,
                StaticRule::CastAsThoughFlash {
                    affects: scope(&x.spells, true)?,
                    caster: x
                        .caster
                        .as_deref()
                        .map(player)
                        .transpose()?
                        .unwrap_or(PlayerExpr::EachPlayer),
                },
                None,
            )
        }
        S::LandwalkForBasicLandTypes(_) => return Err(gap("landwalk-for-basic-land-types")),
        S::KeywordActivationLimit(_) => return Err(gap("keyword-activation-limit")),
        S::Group(_) => return Err(gap("group")),
        S::AsCascade(_) => return Err(gap("as-cascade")),
        S::EntryCopy(x) => ability(Battlefield, entry_copy(x)?),
        S::SkipTime(x) => step_skip(x)?,
        S::LevelBand(_) => return Err(gap("level-band")),
        S::StationBand(_) => return Err(gap("station-band")),
        S::Replacement(x) => match &*x.replacement.event {
            ast::ReplacementEvent::CreateToken(event) => token_replacement(&x.replacement, event)?,
            ast::ReplacementEvent::PutCounters(_)
            | ast::ReplacementEvent::Draw(_)
            | ast::ReplacementEvent::Variant4(_) => quantity_replacement(&x.replacement)?,
            ast::ReplacementEvent::TapForMana(event) => mana_replacement(&x.replacement, event)?,
            ast::ReplacementEvent::MoveZone(event) => move_replacement(&x.replacement, event)?,
            ast::ReplacementEvent::Destroy(event) => {
                destruction_replacement(&x.replacement, event)?
            }
            _ => damage_replacement(&x.replacement)?,
        },
        S::SpellAdditionalCost(_) => return Err(gap("spell-additional-cost")),
        S::AsEnters(x) => as_enters(x)?,
        S::AsTurnedFaceUp(_) => return Err(gap("as-turned-face-up")),
        S::AsTransforms(_) => return Err(gap("as-transforms")),
        S::EntryChoice(x) => entry_payment_choice(x)?,
        S::PreventDamage(x) => static_prevention(&x.prevention)?,
        S::RedirectDamage(x) => static_redirect(&x.redirection)?,
        S::Prohibit(x) => game_prohibition(&x.prohibition)?,
        S::CastLimit(_) => return Err(gap("cast-limit")),
        S::LegendRuleExemption(_) => return Err(gap("legend-rule-exemption")),
        S::AdditionalTriggers(x) => additional_triggers(x, site)?,
        S::TriggerSuppression(_) => return Err(gap("trigger-suppression")),
        S::RetainDamageDuringCleanup(_) => return Err(gap("retain-damage-during-cleanup")),
        S::PlayPermission(x) => cast_permission(&x.permission)?,
        S::PlayPermissionChoice(_) => return Err(gap("play-permission-choice")),
        S::LookPermission(x) => look_permission(&x.permission)?,
        S::CastRestriction(_) => return Err(gap("cast-restriction")),
        S::TargetChoiceRequirement(_) => return Err(gap("target-choice-requirement")),
        S::ActivationAsThoughHaste(_) => return Err(gap("activation-as-though-haste")),
        S::LoyaltyActivationLimit(_) => return Err(gap("loyalty-activation-limit")),
        S::ActivationTiming(_) => return Err(gap("activation-timing")),
        S::TargetingAsThough(_) => return Err(gap("targeting-as-though")),
        S::ManaSpending(_) => return Err(gap("mana-spending")),
        S::PlayRevealed(x) => {
            if x.what == ast::StaticEffectPlayRevealedWhat::Hand {
                return Err(gap("play-revealed:hand"));
            }
            if !matches!(
                *x.who,
                ast::PlayerRef::You(_) | ast::PlayerRef::EachPlayer(_)
            ) {
                return Err(gap("play-revealed:player"));
            }
            library_top_look(player(&x.who)?, kir::LookAudience::AllPlayers)
        }
        S::RevealFirstDraw(_) => return Err(gap("reveal-first-draw")),
        // CR 903.3a, 113.6n: "[This card] can be your commander" modifies
        // deck construction and functions only before the game begins, so it
        // compiles to nothing in play; admission reads the printed line.
        S::CommanderEligibility(_) => return Ok(Vec::new()),
        S::CommanderPregameChoice(_) => return Err(gap("commander-pregame-choice")),
        S::BeginOnBattlefield(_) => return Err(gap("opening-hand:begin-on-battlefield")),
        S::Reveal(_) => return Err(gap("reveal")),
        S::PregameDeckReveal(_) => return Err(gap("pregame-deck-reveal")),
        S::DeckCopyLimit(_) => return Err(gap("deck-copy-limit")),
        S::OptionalUntap(_) => return Err(gap("optional-untap")),
        S::UntapDuringStep(x) => untap_step_join(x)?,
        S::UntapStepLimit(x) => untap_step_limit(x)?,
        S::CastSpellAbilities(x) => return cast_spell_abilities(x, site),
        S::AlternativeCost(_) => return Err(gap("alternative-cost")),
        S::DamageAsThough(_) => return Err(gap("damage-as-though")),
        S::AlternativeActivationCost(_) => return Err(gap("alternative-activation-cost")),
        S::PaymentRestriction(_) => return Err(gap("payment-restriction")),
        S::VariableConstraints(_) => return Err(gap("variable-constraints")),
        S::PlayerAbilities(x) => player_keywords(x)?,
        // CR 303.4, 613.1b: "You control enchanted …" is the Aura's
        // layer-2 effect; "you" is the Aura's controller.
        S::Control(x) => {
            if !matches!(&*x.who, ast::PlayerRef::You(_)) {
                return Err(gap("control:who"));
            }
            let affects = scope(&x.what, false)?;
            if !matches!(&*x.what, ast::ObjectRef::Variant29(host)
                if host.r#ref == ast::ObjectRefVariant29Ref::Enchanted)
            {
                return Err(gap("control:what"));
            }
            ability(
                Battlefield,
                StaticEffect::Continuous {
                    affects,
                    changes: vec![Change::Controller {
                        player: PlayerExpr::static_controller(),
                    }],
                    condition: None,
                },
            )
        }
        S::LinkedCreatureCharacteristics(_) => {
            return Err(gap("linked-creature-characteristics:last-exiled"));
        }
        S::CdaPt(_) => return Err(gap("cda-pt")),
        S::CdaColors(_) => return Err(gap("cda-colors")),
        S::CdaTypes(_) => return Err(gap("cda-types")),
        S::EntersUntapped(_) => return Err(gap("enters-untapped")),
        // CR 614.1c, 723.3a: every printing names its own source.
        S::EntersPrepared(x) if crate::references::names_source(&x.what) => ability(
            Battlefield,
            StaticEffect::EntersDesignated {
                designation: kir::ObjectDesignation::Prepared,
            },
        ),
        S::EntersPrepared(_) => return Err(gap("enters-prepared:what")),
        S::EntersUnderControl(_) => return Err(gap("enters-under-control")),
        S::EntersWithAbilities(_) => return Err(gap("enters-with-abilities")),
        S::UntapStepSuppression(x) => untap_step_skip(x)?,
        S::EntersWithCounters(x) => enters_with_counters(x)?,
        S::EntersWithCounterChoice(_) => return Err(gap("enters-with-counter-choice")),
        S::AttachmentLimit(_) => return Err(gap("attachment-limit")),
        S::PlayerCombatRule(x) => rule(FunctioningZone::Battlefield, declaration_limit(x)?, None),
        S::CrewContribution(x) => rule(
            Battlefield,
            StaticRule::CostContribution {
                contribution: cost_contribution(x)?,
            },
            None,
        ),
    };
    Ok(vec![one])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn j(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }

    fn merge(mut base: Value, extra: Value) -> Value {
        base.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        base
    }

    fn run_static(v: Value) -> Result<Vec<StaticAbility>, String> {
        let e = ast::decode_static_effect_value(v).unwrap();
        let site = StaticSite {
            quoted: &|_| panic!("quoted"),
            keyword: &|_, _| Ok(None),
            block: 0,
            cause: &|_| unreachable!(),
        };
        lower_static(&e, &site).map_err(|e| e.reason)
    }

    #[test]
    fn target_counts_prohibitions_and_spell_keyword_grants() {
        let tc = |ex: &str| {
            let v = merge(
                j(r#"{"amount":"target-count","of":{"ref":"this","noun":"spell"},"beyond":1}"#),
                j(ex),
            );
            let ast::Amount::TargetCount(c) = ast::decode_amount_value(v).unwrap() else {
                panic!()
            };
            c
        };
        let others = Scope::Matching {
            filter: Pred::default(),
            member: None,
            zone: kir::ZoneExpr::Battlefield,
        };
        assert!(
            spell_targets(&tc("{}"), &Scope::Source).unwrap() == Amount::SpellTargets { beyond: 1 }
        );
        for ex in [
            r#"{"matching":{"types":["creature"]}}"#,
            r#"{"beyond":-1}"#,
            r#"{"of":{"ref":"this","noun":"permanent"}}"#,
        ] {
            assert!(spell_targets(&tc(ex), &Scope::Source).is_err());
        }
        assert!(spell_targets(&tc("{}"), &others).is_err());
        let aff = tc(r#"{"of":{"ref":"affected-object"},"beyond":0}"#);
        assert!(
            spell_targets(&aff, &others).unwrap() == Amount::SpellTargets { beyond: 0 }
                && spell_targets(&aff, &Scope::Source).is_err()
        );

        let opp = format!(
            "{:?}",
            PlayerExpr::opponents_of(PlayerExpr::static_controller())
        );
        for row in [
            r#"{"prohibition":"cast","who":{"player":"each-opponent"},"what":{"ref":"each","filter":{"cls":"spell"}},"when":{"during":"turn","whose":{"player":"you"}}}|Cast { spells: Pred([]) }"#,
            r#"{"prohibition":"activate","who":{"player":"each-opponent"},"abilities":{"ref":"each","filter":{"cls":"ability","abilityKind":"activated","abilitySource":{"ref":"each","filter":{"types":["creature"]}}}},"when":{"during":"turn","whose":{"player":"you"}}}|Activate { abilities: All, sources: Some(Pred([Type { kind: Creature }])) }"#,
        ] {
            let (raw, needle) = row.split_once('|').unwrap();
            let d = format!(
                "{:?}",
                game_prohibition(&ast::decode_game_prohibition_str(raw).unwrap())
                    .unwrap()
                    .effect
            );
            assert!(d.contains(&opp) && d.contains("Active") && d.contains(needle));
        }

        let grant = |f: &str, k: &str| {
            run_static(
                json!({"static":"modify","what":{"ref":"each","filter":j(f)},"modifiers":[{"modifier":"abilities","abilities":[{"gained":"keyword","keyword":{"keyword":k}}]}]}),
            )
        };
        let inst = r#"{"cls":"spell","cast":{"by":{"player":"you"}},"allOf":[{"anyOf":[{"types":["instant"]},{"types":["sorcery"]}]}]}"#;
        let crea = r#"{"cls":"spell","cast":{"by":{"player":"you"}},"types":["creature"]}"#;
        let [p] = grant(inst, "storm").unwrap().try_into().unwrap();
        assert!(
            matches!(&p.effect, StaticEffect::Rule { rule: StaticRule::SpellAbility(g), condition: None } if g.admitted() && g.caster == PlayerExpr::static_controller())
        );
        assert!(grant(crea, "cascade").is_ok());
        for row in [
            "C|storm|static:grant:storm:permanent_spell",
            r#"{"cls":"spell","types":["creature"],"cast":{"by":{"player":"you"},"from":{"zone":"library","owner":"your"}}}|cascade|static:spell-grant:from"#,
            r#"{"cls":"spell","cast":{"by":{"player":"you"}},"commander":true}|cascade|static:spell-grant:spell-filter"#,
        ] {
            let p: Vec<_> = row.split('|').collect();
            assert!(
                grant(if p[0] == "C" { crea } else { p[0] }, p[1])
                    .unwrap_err()
                    .starts_with(p[2])
            );
        }
        assert!(run_static(json!({"static":"conditional","condition":{"condition":"your-turn"},"effect":{"static":"modify","what":{"ref":"each","filter":j(crea)},"modifiers":[{"modifier":"abilities","abilities":[{"gained":"keyword","keyword":{"keyword":"cascade"}}]}]}})).unwrap_err() == "static:spell-grant:condition");

        let ord = |ex: &str, k: &str| {
            let scope = merge(
                j(
                    r#"{"action":"cast","spells":{"ref":"each","filter":{"cls":"spell"}},"caster":{"player":"you"},"occurrence":{"ordinal":1,"period":"turn"}}"#,
                ),
                j(ex),
            );
            run_static(
                json!({"static":"cast-spell-abilities","scope":scope,"abilities":[{"gained":"keyword","keyword":{"keyword":k}}]}),
            )
        };
        let [s] = ord(r#"{"from":{"zone":"exile"}}"#, "cascade")
            .unwrap()
            .try_into()
            .unwrap();
        assert!(
            matches!(&s.effect, StaticEffect::Rule { rule: StaticRule::SpellAbility(g), condition: None } if g.admitted() && (g.nth, g.from, g.spells.is_empty()) == (Some(1), Some(HistoryZone::Exile), true))
        );
        for row in [
            "{}|storm|static:grant:storm:permanent_spell",
            r#"{"spells":{"ref":"each","filter":{"cls":"spell","types":["creature"]}}}|cascade|static:cast-spell-abilities:spells"#,
            r#"{"occurrence":{"ordinal":5,"period":"turn"}}|cascade|static:cast-spell-abilities:ordinal"#,
        ] {
            let p: Vec<_> = row.split('|').collect();
            assert!(ord(p[0], p[1]).unwrap_err() == p[2]);
        }
        assert!(run_static(j(r#"{"static":"cast-spell-abilities","scope":{"action":"cast","spells":{"ref":"each","filter":{"cls":"spell"}},"caster":{"player":"you"}},"abilities":[{"gained":"keyword","keyword":{"keyword":"cascade"}}]}"#)).unwrap_err() == "static:cast-spell-abilities:occurrence");
    }
}
