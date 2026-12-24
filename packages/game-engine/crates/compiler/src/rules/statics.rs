//! Static source lowering (CR 604, 611.3, 613, 118.7 and 601.2f).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{
    ActivationBan, ActivationProhibition, Allowance, Change, Cond, CostChange, GrantedAbility,
    HandSizeChange, HistoryZone, ManaChange, PlayerAction, PlayerRestriction, Priced, PricedAction,
    Scope, SpellAbilityGrant, StaticRule, UntapStepRule, ZoneExpr,
};

mod body;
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
mod numbers;
mod permissions;
mod prevention;
mod prohibitions;
mod protection;
mod replacement;
mod scope;
mod spell_grants;
mod turn_steps;

use body::*;
pub(super) use body::{plain_steps, with_body};
use cda::every_creature_type;
pub(crate) use cda::{characteristic_pt, define, defined_characteristic, every_creature_type_cda};
use combat::{against_defenders, combat_rule, cost_contribution, declaration_limit, prohibition};
pub(crate) use combat::{source_blocker_power, whole_declaration_cost};
use conditions::*;
pub(crate) use costs::activation_cost_change;
pub(super) use costs::{changed, cost_change, one_generic};
use costs::{cost_modification, own_targets};
use entry::{as_enters, enters_tapped, enters_with_counters, entry_payment_choice};
pub(crate) use entry::{kept_by_trigger, kept_domains, kicked_entry_counters};
use entry_copy::entry_copy;
pub(crate) use entry_copy::{copy_change, token_copy_change};
use grants::{hand_size, keyword};
pub(super) use modify::bare_keyword;
pub(super) use modify::bare_keyword_ability;
use modify::{modify, negative};
use move_replacement::{discard_replacement, move_replacement};
pub(crate) use move_replacement::{entry_gift, move_subject, uncast_entry};
use numbers::counted_set;
pub(super) use numbers::number;
use permissions::{
    cast_permission, exiled_instead, granted_graveyard_flashback, library_top_look,
    look_permission, play_or_cast,
};
use prevention::*;
pub(super) use prevention::{read_apart, source_filter};
pub(super) use prohibitions::{activate_prohibition, cast_prohibition, restricted_action};
use prohibitions::{
    additional_triggers, game_prohibition, player_keywords, player_rule, trigger_suppression,
};
use protection::granted_protection;
use replacement::*;
pub(super) use replacement::{Stated, stated_replacement};
use scope::{
    and, class_alternatives, graveyard_zone, host_filter_fold, matching, player,
    qualified_condition, same_host, scope, static_filter, zoned_scope,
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

/// CR 113.10a, 604.1: the one quoted static another object can have: a
/// keyword of its own, under a condition.
pub(crate) fn held_keywords(statics: Vec<StaticAbility>) -> Option<GrantedAbility> {
    match <[_; 1]>::try_from(statics) {
        Ok([ability]) if ability.held_keywords().is_some() => Some(GrantedAbility::Static(ability)),
        _ => None,
    }
}

/// Lowers a granted keyword for the recipients of a scope.
type KeywordHook<'a> = &'a dyn Fn(
    &ast::GainedAbility,
    &Scope,
) -> Result<Option<crate::compose::keywords::Recipe>, Failure>;

/// Lowers the sentences a static performs in place of a draw, given how
/// their instructions lower.
type SentencesHook<'a> = &'a dyn Fn(
    &[ast::Sentence],
    &dyn Fn(&[ast::Sentence]) -> Result<mtg_contracts::SpellProgram, Failure>,
) -> Result<mtg_contracts::SpellProgram, Failure>;

/// The block-level lowerers a static's leaves need. The shared static
/// dispatcher calls these hooks for leaves whose source semantics belong
/// to another lowerer; a new leaf (for example an entry choice) adds a hook
/// here rather than a branch in the composer.
pub(crate) struct StaticSite<'a> {
    /// Lowers the quoted ability at a grant leaf.
    pub quoted: &'a dyn Fn(&ast::Ability) -> Result<QuotedAbility, Failure>,
    /// What a granted keyword gives the recipients of a scope, as its printed
    /// instance has it (CR 113.10); `None` for any other grant.
    pub keyword: KeywordHook<'a>,
    /// The printed block a granted keyword's program is labelled with.
    pub block: u32,
    /// The binders of the block's own instructions.
    pub vars: &'a crate::compose::vars::VarIds,
    /// Lowers the event an additional-triggers static names (CR 603.2d),
    /// through the one trigger-event lowering.
    pub cause: &'a dyn Fn(&ast::Trigger) -> Result<kir::EventPattern, Failure>,
    /// Nests a replaced draw's sentences under their printed control.
    pub sentences: SentencesHook<'a>,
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
    // CR 611.3a: "Otherwise" is the same condition failing.
    if let Some(otherwise) = &x.otherwise {
        if let ast::Condition::IsFilter(is) = x.condition.as_ref()
            && !names_source_subject(&is.what)
        {
            let mut abilities = host_filter_fold(is, &x.effect, site, false)?;
            let failed = host_filter_fold(is, otherwise, site, true)?;
            abilities.extend(same_host(failed, &lower_static(&x.effect, site)?));
            return Ok(abilities);
        }
        let held = condition(&x.condition)?;
        let abilities = lower_static(&x.effect, site)?;
        let otherwise = same_host(lower_static(otherwise, site)?, &abilities);
        let failed = Cond::Not {
            condition: Box::new(held.clone()),
        };
        let mut abilities = guarded(abilities, &held)?;
        abilities.extend(guarded(otherwise, &failed)?);
        return Ok(abilities);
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
                    crate::compose::turn_facts::own_paid(CastKeyword::Kicker)
                        .compare(kir::Cmp::AtLeast, 1.into()),
                ),
                otherwise: None,
            },
        )]);
    }
    if let S::EntersWithCounters(counters) = &*x.effect
        && matches!(&*x.condition, ast::Condition::ManaSpentToCast(_))
    {
        return Ok(vec![enters_with_counters(
            (&**counters).into(),
            Some(&x.condition),
        )?]);
    }
    // A condition on the source itself is read as a guard
    // ([`source_counters`]).
    if let ast::Condition::IsFilter(is) = x.condition.as_ref()
        && !names_source_subject(&is.what)
    {
        return host_filter_fold(is, &x.effect, site, false);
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
                let StaticEffect::Continuous(kir::Lasting {
                    hold: kir::Open { condition, .. },
                    ..
                }) = &mut ability.effect
                else {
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
                            StaticRule::CostChange {
                                of:
                                    Priced::Spells {
                                        affects: Scope::Source,
                                        ..
                                    },
                                change:
                                    kir::CostChange {
                                        targets: targets @ None,
                                        ..
                                    },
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
    guarded(lower_static(&x.effect, site)?, &guard)
}

/// `abilities`, each applying only while `guard` holds.
fn guarded(mut abilities: Vec<StaticAbility>, guard: &Cond) -> Result<Vec<StaticAbility>, Failure> {
    for a in &mut abilities {
        let condition = match &mut a.effect {
            // CR 613.8: a condition on a layer-4 creature-type change
            // would need dependency ordering.
            StaticEffect::Continuous(kir::Lasting { changes, .. })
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
            StaticEffect::Continuous(kir::Lasting {
                hold: kir::Open { condition, .. },
                ..
            })
            | StaticEffect::Rule { condition, .. } => condition,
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
            | StaticEffect::GiveToEnter { .. }
            | StaticEffect::ChooseOnEntry { .. }
            | StaticEffect::EnterAsCopy { .. } => {
                return Err(gap("entry-choice:conditional"));
            }
            StaticEffect::EntersWithCounters { .. } => {
                return Err(gap("enters-with-counters:conditional"));
            }
            StaticEffect::EntersDesignated { .. } => {
                return Err(gap("enters-prepared:conditional"));
            }
            StaticEffect::DayOnEntry {} => return Err(gap("day_night:conditional")),
            // CR 604.3a(5): a conditional value is not a CDA.
            StaticEffect::DefinePowerToughness { .. } => {
                return Err(gap("cda-pt:conditional"));
            }
        };
        *condition = and(condition.take(), Some(guard.clone()));
    }
    Ok(abilities)
}

/// CR 613.6: the changes one sentence makes to the same objects under the
/// same condition are one effect, so what its first layer reaches keeps them
/// all. A change of control is admitted only as a static's sole change.
fn join(abilities: &mut Vec<StaticAbility>, mut ability: StaticAbility) {
    let controls = |changes: &[Change]| changes.iter().any(|c| c.layer() == kir::Layer::Control);
    if let StaticEffect::Continuous(part) = &mut ability.effect
        && !controls(&part.changes)
    {
        for earlier in &mut *abilities {
            if let StaticEffect::Continuous(whole) = &mut earlier.effect
                && earlier.functioning_zone == ability.functioning_zone
                && whole.hold == part.hold
                && !controls(&whole.changes)
            {
                whole.changes.append(&mut part.changes);
                return;
            }
        }
    }
    abilities.push(ability);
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
                if let S::Replacement(x) = effect
                    && let Some(folded) = exiled_instead(&x.replacement, &mut abilities)
                {
                    folded?;
                    continue;
                }
                for ability in lower_static(effect, site)? {
                    join(&mut abilities, ability);
                }
            }
            return Ok(abilities);
        }
        S::Cant(x) => {
            let condition = match qualified_condition(x.condition.as_deref(), x.condition_kind) {
                Err(refused) => {
                    return Ok(vec![rule(
                        Battlefield,
                        StaticRule::Combat {
                            affects: scope(&x.what, false)?,
                            rules: against_defenders(x).ok_or(refused)??,
                        },
                        None,
                    )]);
                }
                Ok(condition) => condition,
            };
            if *x.action == ast::CantAction::BeCountered {
                let affects = scope(&x.what, true)?;
                let zone = if affects == Scope::Source {
                    Stack
                } else {
                    Battlefield
                };
                rule(zone, StaticRule::CantBeCountered { affects }, condition)
            } else if *x.action == ast::CantAction::Transform {
                let affects = scope(&x.what, false)?;
                rule(Battlefield, StaticRule::CantTurnOver { affects }, condition)
            } else {
                rule(
                    Battlefield,
                    StaticRule::Combat {
                        affects: scope(&x.what, false)?,
                        rules: prohibition(&x.action)?,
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
        S::CostModification(x) => return cost_modification(x),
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
        S::EntryCopy(x) => ability(Battlefield, entry_copy(x, site)?),
        S::SkipTime(x) => step_skip(x)?,
        S::LevelBand(_) => return Err(gap("level-band")),
        S::StationBand(_) => return Err(gap("station-band")),
        S::Replacement(x) => match &*x.replacement.event {
            ast::ReplacementEvent::TapForMana(event) => mana_replacement(&x.replacement, event)?,
            ast::ReplacementEvent::MoveZone(event) => match entry_gift(&x.replacement) {
                Some((cost, optional)) => {
                    let cost = crate::compose::costs::chosen::lower(&cost)?;
                    ability(
                        Battlefield,
                        StaticEffect::GiveToEnter {
                            cost,
                            optional,
                            each: None,
                        },
                    )
                }
                None => move_replacement(&x.replacement, event, site)?,
            },
            ast::ReplacementEvent::Destroy(event) => {
                destruction_replacement(&x.replacement, event)?
            }
            ast::ReplacementEvent::Discard(event) => discard_replacement(&x.replacement, event)?,
            ast::ReplacementEvent::BeginTime(event) => extra_turn_skip(&x.replacement, event)?,
            ast::ReplacementEvent::LoseUnspentMana(event) => mana_kept_as(&x.replacement, event)?,
            _ => {
                let mut by = site;
                let replacement = stated_replacement(&x.replacement, &mut by)?;
                let condition = x.replacement.condition.as_deref().map(condition);
                rule(
                    Battlefield,
                    StaticRule::Replacement { replacement },
                    condition.transpose()?,
                )
            }
        },
        S::SpellAdditionalCost(_) => return Err(gap("spell-additional-cost")),
        S::AsEnters(x) => return as_enters(x),
        S::AsTurnedFaceUp(_) => return Err(gap("as-turned-face-up")),
        S::AsTransforms(_) => return Err(gap("as-transforms")),
        S::EntryChoice(x) => entry_payment_choice(x)?,
        S::PreventDamage(x) => static_prevention(&x.prevention, site)?,
        S::RedirectDamage(x) => static_redirect(&x.redirection)?,
        S::Prohibit(x) => game_prohibition(&x.prohibition)?,
        S::CastLimit(x) => prohibitions::cast_limit(&x.limit)?,
        S::LegendRuleExemption(_) => return Err(gap("legend-rule-exemption")),
        S::AdditionalTriggers(x) => additional_triggers(x, site)?,
        S::TriggerSuppression(x) => trigger_suppression(x, site)?,
        S::RetainDamageDuringCleanup(_) => return Err(gap("retain-damage-during-cleanup")),
        S::AlternativeCost(x) => return given_alternative(x),
        S::PlayPermission(x) => {
            return free_from_hand(&x.permission)
                .unwrap_or_else(|| cast_permission(&x.permission, site));
        }
        S::PlayPermissionChoice(x) => play_or_cast(x, site)?,
        S::LookPermission(x) => look_permission(&x.permission)?,
        S::CastRestriction(_) => return Err(gap("cast-restriction")),
        S::TargetChoiceRequirement(_) => return Err(gap("target-choice-requirement")),
        S::ActivationAsThoughHaste(_) => return Err(gap("activation-as-though-haste")),
        S::LoyaltyActivationLimit(_) => return Err(gap("loyalty-activation-limit")),
        S::ActivationTiming(_) => return Err(gap("activation-timing")),
        S::TargetingAsThough(_) => return Err(gap("targeting-as-though")),
        S::ManaSpending(x) => mana_spending(x)?,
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
        S::OptionalUntap(x) => optional_untap(x)?,
        S::UntapDuringStep(x) => untap_step_join(x)?,
        S::UntapStepLimit(x) => untap_step_limit(x)?,
        S::CastSpellAbilities(x) => return cast_spell_abilities(x, site),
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
                StaticEffect::Continuous(kir::Lasting {
                    hold: kir::Open {
                        scope: affects,
                        condition: None,
                    },
                    changes: vec![Change::Controller {
                        player: PlayerExpr::static_controller(),
                    }],
                }),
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
        S::EntersWithCounters(x) => enters_with_counters((&**x).into(), None)?,
        S::EntersWithCounterChoice(x) => return entry::counters_chosen(x),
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
