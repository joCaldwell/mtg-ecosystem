//! Cached static-ability summary, predicate-read classifiers, static source indexing, and fast-path checks.

use crate::engine::{
    CardId, Definition, FunctioningZone, ResolvedChange, ResolvedEffect, ResolvedEffectKind,
    RulesTxn, StaticEffect, Zone, deeds, state,
};
use mtg_contracts::kir::{
    Change, ChangeOp, Deed, GrantedAbility, Lasting, Layer, Needs, Open, PermitHolder, Rule, Scope,
    SubtypeFamily, Whom, ZoneExpr,
};

/// CR 113.6b, 702.99a: public sources outside the battlefield.
pub(in crate::engine) fn public_zone(zone: Zone) -> Option<FunctioningZone> {
    match zone {
        Zone::Graveyard { .. } => Some(FunctioningZone::Graveyard),
        Zone::Exile => Some(FunctioningZone::Exile),
        _ => None,
    }
}
pub(in crate::engine) fn public_static(definition: &Definition, zone: FunctioningZone) -> bool {
    definition.static_abilities.iter().any(|a| {
        a.functioning_zone == zone
            && matches!(
                a.effect,
                StaticEffect::Rule { .. } | StaticEffect::Continuous(_)
            )
    })
}

/// CR 613.7a. An inactive grant still needs its arrival time.
pub(in crate::engine) fn public_grantor(definition: &Definition, zone: Zone) -> bool {
    definition.static_abilities.iter().any(|a| {
        Some(a.functioning_zone) == public_zone(zone)
            && matches!(a.effect, StaticEffect::Continuous(_))
    })
}

pub(super) fn any_static_change(
    txn: &RulesTxn,
    sources: Option<&[CardId]>,
    pred: impl Fn(&Change) -> bool,
) -> bool {
    txn.own_statics(sources, true)
        .filter_map(|held| held.lasting())
        .any(|lasting| lasting.changes.iter().any(&pred))
}
pub(super) fn static_summary(txn: &RulesTxn) -> &state::StaticSummary {
    txn.state
        .rules
        .static_summary_cache()
        .get_or_init(|| compute_static_summary(txn))
}

pub(in crate::engine) fn is_self_pt_only_continuous(affects: &Scope, changes: &[Change]) -> bool {
    matches!(affects, Scope::Source)
        && !changes.is_empty()
        && changes.iter().all(|change| {
            matches!(
                change,
                Change::PowerToughness { .. }
                    | Change::MultiplyPowerToughness { .. }
                    | Change::SetPowerToughness { .. }
                    | Change::SwitchPowerToughness
            )
        })
}

/// Records what a rule that shows on its creatures' published rows reads.
fn mark_core_rule(s: &mut state::StaticSummary, affects: &Scope, conditional: bool) {
    s.board_dependent_core_statics |= conditional;
    if let Some(filter) = affects.filter() {
        mark_reads(s, filter.needs());
    }
}

fn mark_reads(s: &mut state::StaticSummary, needs: Needs) {
    s.combat_dependent_core_statics |= needs.combat;
    s.reads_pt |= needs.stats;
    s.board_dependent_core_statics |= needs.board;
}

fn record_static_effect(s: &mut state::StaticSummary, effect: &StaticEffect) {
    match effect {
        StaticEffect::Continuous(
            lasting @ Lasting {
                hold:
                    Open {
                        scope: affects,
                        condition,
                    },
                changes,
            },
        ) => {
            s.waiting |= super::held::waits(lasting);
            if affects.zone().is_some_and(|zone| !zone.is_battlefield()) {
                s.zoned_continuous = true;
            }
            let self_pt_only = is_self_pt_only_continuous(affects, changes);
            if condition.is_some() && !self_pt_only {
                s.board_dependent_core_statics = true;
            }
            if let Some(filter) = affects.filter() {
                mark_reads(s, filter.needs());
            }
            for change in changes {
                match change.layer() {
                    Layer::Control => {
                        s.layer_control = true;
                        s.board_dependent_core_statics = true;
                    }
                    Layer::Type => s.layer_type = true,
                    Layer::Color => s.layer_color = true,
                    Layer::Ability => s.layer_ability = true,
                    Layer::PowerToughnessSet => s.layer_pt_set = true,
                    Layer::PowerToughnessModify => s.layer_pt_mod = true,
                    Layer::Copy | Layer::Text => s.board_dependent_core_statics = true,
                }
                match change {
                    Change::Subtypes {
                        op: ChangeOp::Set,
                        family: SubtypeFamily::Land,
                        ..
                    } => s.land_type_setters = true,
                    Change::RemoveAllAbilities => s.ability_removers = true,
                    Change::GrantAbility { ability } => record_given(s, ability),
                    // CR 113.10a: only activated abilities can be borrowed.
                    Change::AbilitiesOf { .. } => {
                        s.gives_activated = true;
                        s.board_dependent_core_statics = true;
                    }
                    Change::PowerToughness { power, toughness }
                        if !self_pt_only
                            && (power.as_fixed().is_none() || toughness.as_fixed().is_none()) =>
                    {
                        s.board_dependent_core_statics = true;
                    }
                    Change::SetPowerToughness { power, toughness }
                        if !self_pt_only
                            && (power.as_ref().is_some_and(|a| a.as_fixed().is_none())
                                || toughness.as_ref().is_some_and(|a| a.as_fixed().is_none())) =>
                    {
                        s.board_dependent_core_statics = true;
                    }
                    _ => {}
                }
            }
        }
        StaticEffect::DefinePowerToughness { .. } => {}
        StaticEffect::Rule { rule, condition } => match rule {
            Rule::Combat { affects, rules } => {
                s.combat_rules = true;
                // A published row shows outright bans alone.
                if let Some(scope) = affects.scope()
                    && rules.iter().any(|rule| rule.banned().is_some())
                {
                    mark_core_rule(s, scope, condition.is_some());
                }
            }
            Rule::Mark { affects, .. } => {
                s.marks = true;
                mark_core_rule(s, affects, condition.is_some());
            }
            Rule::Cant {
                who: Whom::Things { things },
                deed,
            } => {
                s.things_cant = true;
                // A published row shows these bans alone.
                if let (Deed::Activate { .. }, Some(scope)) = (deed, things.scope()) {
                    mark_core_rule(s, scope, condition.is_some());
                }
            }
            Rule::Cant { .. } => {
                s.players_cant = true;
                if condition.is_some() {
                    s.board_dependent_core_statics = true;
                }
            }
            Rule::Off {
                what: mtg_contracts::kir::GameRule::LegendRule { .. },
            } => s.legend_rule_off = true,
            Rule::MaximumHandSize { .. } => s.hand_sizes = true,
            Rule::PlayerKeywords { .. } => s.player_keywords = true,
            Rule::SpellAbility(_) => s.spell_ability = true,
            Rule::AdditionalLandPlays { .. } => s.additional_land_plays = true,
            Rule::Skip { .. } => s.skips = true,
            Rule::UnspentMana { .. } => s.unspent_mana = true,
            Rule::SpendMana { .. } => s.spend_as = true,
            Rule::CostChange {
                of: mtg_contracts::kir::Priced::Abilities { .. },
                ..
            } => s.activation_costs = true,
            Rule::Permit(permit) => match permit.live_zone() {
                Some(ZoneExpr::Graveyard { of }) if of.is_you() => {
                    s.opened.graveyards = true;
                    s.opened.others_graveyards |= permit.who != PermitHolder::Is(of.clone());
                }
                Some(ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. }) => {
                    s.opened.graveyards = true;
                    s.opened.others_graveyards = true;
                }
                Some(ZoneExpr::Library { .. }) => s.opened.libraries = true,
                Some(ZoneExpr::Exile) => s.opened.exile = true,
                // A card's own is read where the card is.
                _ => {}
            },
            Rule::Replacement { replacement } => {
                s.replaced_events |= deeds::act_bit(replacement.event.act());
            }
            _ => {}
        },
        _ => {}
    }
}

/// CR 113.10a: index quotes from both statics and resolved changes. A
/// granted static may in turn give another kind of ability.
fn record_given(s: &mut state::StaticSummary, ability: &GrantedAbility) {
    match ability {
        GrantedAbility::Triggered(given) => {
            s.gives_triggers = true;
            s.given_acts |= deeds::watched_acts(given);
        }
        GrantedAbility::Activated(_) | GrantedAbility::Mana(_) => s.gives_activated = true,
        GrantedAbility::Static(given) => {
            s.gives_statics = true;
            s.board_dependent_core_statics = true;
            record_static_effect(s, &given.effect);
        }
    }
}

fn compute_static_summary(txn: &RulesTxn) -> state::StaticSummary {
    let mut s = state::StaticSummary::default();
    let (mut unresolved, mut bestowed, mut reconfigured) = (false, false, false);

    for id in txn.static_source_index() {
        let Some(source) = txn.state.rules.objects.get(id) else {
            continue;
        };
        let (zone, definition) = if source.present_on_battlefield() {
            match txn.copiable_definition(source.id) {
                Ok(def) => (FunctioningZone::Battlefield, def),
                Err(_) => {
                    unresolved = true;
                    continue;
                }
            }
        } else if let Some(zone) = public_zone(source.zone)
            && source.exiled_face_down.is_none()
        {
            match txn.physical_definition(*id) {
                Ok(def) => (zone, def),
                Err(_) => {
                    unresolved = true;
                    continue;
                }
            }
        } else {
            continue;
        };
        bestowed |= source.bestowed;
        reconfigured |= source.reconfigured;
        for ability in &definition.static_abilities {
            if ability.functioning_zone == zone
                || matches!(ability.effect, StaticEffect::DefinePowerToughness { .. })
            {
                record_static_effect(&mut s, &ability.effect);
            }
        }
    }
    for emblem in &txn.state.rules.emblems {
        match txn.emblem_abilities(emblem) {
            Ok((_, statics)) => {
                for ability in statics {
                    record_static_effect(&mut s, &ability.effect);
                }
            }
            Err(_) => unresolved = true,
        }
    }
    for effect in &txn.state.rules.effects {
        let ResolvedEffectKind::Continuous { changes, .. } = &effect.kind else {
            continue;
        };
        let steps = changes.iter().filter_map(|change| match change {
            ResolvedChange::GrantAbility { step } => Some(*step as usize),
            _ => None,
        });
        for step in steps {
            match effect
                .origin
                .face_key()
                .and_then(|key| txn.face_definition(key).ok())
            {
                Some(face) => {
                    let quotes = (face.grant_steps().get(step).copied())
                        .into_iter()
                        .flat_map(|(_, verb)| mtg_contracts::step_grants(verb));
                    let mut found = false;
                    for quote in quotes {
                        found = true;
                        record_given(&mut s, quote);
                    }
                    unresolved |= !found;
                }
                None => unresolved = true,
            }
        }
    }
    s.unresolved = unresolved;
    s.bestowed = bestowed;
    s.reconfigured = reconfigured;
    s
}

pub(super) fn land_type_setters(txn: &RulesTxn, sources: Option<&[CardId]>) -> bool {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    // CR 611.2c: a resolved effect sets land types as a static does.
    let resolved = |effect: &ResolvedEffect| match &effect.kind {
        ResolvedEffectKind::Continuous { changes, .. } => (changes.iter())
            .filter_map(ResolvedChange::type_change)
            .any(sets_land_type),
        _ => false,
    };
    if txn.state.rules.effects.iter().any(resolved) {
        return true;
    }
    if !summary.unresolved {
        return summary.land_type_setters;
    }
    txn.any_static_change(sources, sets_land_type)
}

/// CR 305.7: a change that sets a basic land type.
fn sets_land_type(change: &Change) -> bool {
    matches!(
        change,
        Change::Subtypes {
            op: ChangeOp::Set,
            family: SubtypeFamily::Land,
            ..
        }
    )
}
pub(super) fn ability_removers(txn: &RulesTxn, sources: Option<&[CardId]>) -> bool {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    if !summary.unresolved {
        return summary.ability_removers;
    }
    txn.any_static_change(sources, |c| matches!(c, Change::RemoveAllAbilities))
}
