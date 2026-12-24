//! Cached static-ability summary, predicate-read classifiers, static source indexing, and fast-path checks.

use super::{StaticKey, StaticSource};
use crate::engine::{
    CardId, Definition, FunctioningZone, Object, ResolvedChange, ResolvedEffect,
    ResolvedEffectKind, RulesTxn, StaticEffect, Zone, state,
};
use mtg_contracts::kir::{
    Change, ChangeOp, GrantedAbility, Lasting, Layer, Open, Scope, StaticRule, SubtypeFamily,
};

/// CR 113.6b, 613.7a: the printed grant needs a timestamp even when
/// its remaining condition is false. Other graveyard rules do not.
pub(in crate::engine) fn graveyard_grantor(definition: &Definition) -> bool {
    definition.static_abilities.iter().any(|a| {
        a.functioning_zone == FunctioningZone::Graveyard
            && matches!(a.effect, StaticEffect::Continuous(_))
    })
}

pub(super) fn indexed_statics<'a>(
    txn: &'a RulesTxn,
    sources: Option<&'a [CardId]>,
    include_graveyard: bool,
) -> impl Iterator<Item = (&'a Object, StaticKey, &'a StaticEffect)> + 'a {
    let sources = sources.unwrap_or_else(|| txn.static_source_index());
    sources
        .iter()
        .filter_map(move |id| {
            let source = txn.state.rules.objects.get(id)?;
            let (zone, definition) = if source.present_on_battlefield() {
                (
                    FunctioningZone::Battlefield,
                    txn.copiable_definition(source.id).ok()?,
                )
            } else if include_graveyard && matches!(source.zone, Zone::Graveyard { .. }) {
                (
                    FunctioningZone::Graveyard,
                    txn.physical_definition(*id).ok()?,
                )
            } else {
                return None;
            };
            Some((source, zone, definition))
        })
        .flat_map(move |(source, zone, definition)| {
            definition
                .static_abilities
                .iter()
                .enumerate()
                .filter(move |(_, a)| a.functioning_zone == zone)
                .map(move |(index, a)| {
                    (
                        source,
                        StaticKey {
                            source: StaticSource::Object(source.id),
                            index: index as u32,
                        },
                        &a.effect,
                    )
                })
        })
}
pub(super) fn any_static_change(
    txn: &RulesTxn,
    sources: Option<&[CardId]>,
    pred: impl Fn(&Change) -> bool,
) -> bool {
    let changes = |e: &StaticEffect| matches!(e, StaticEffect::Continuous(Lasting { changes, .. }) if changes.iter().any(&pred));
    // An unreadable emblem may change anything; its reader reports it.
    txn.indexed_statics(sources, true)
        .any(|(_, _, e)| changes(e))
        || txn
            .emblem_statics()
            .map_or(true, |statics| statics.iter().any(|(_, _, e)| changes(e)))
}
pub(super) fn static_summary(txn: &RulesTxn) -> state::StaticSummary {
    *txn.state
        .rules
        .static_summary_cache()
        .get_or_init(|| compute_static_summary(txn))
}

fn pred_reads_combat(pred: &mtg_contracts::kir::Pred) -> bool {
    use mtg_contracts::kir::Atom;
    pred.0.iter().any(|atom| match atom {
        Atom::Attacking { .. } | Atom::Unblocked | Atom::Blocking => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(pred_reads_combat),
        _ => false,
    })
}

pub(in crate::engine) fn pred_reads_pt(pred: &mtg_contracts::kir::Pred) -> bool {
    use mtg_contracts::kir::Atom;
    pred.0.iter().any(|atom| match atom {
        Atom::Power { .. }
        | Atom::Toughness { .. }
        | Atom::SharesValue { .. }
        | Atom::History { .. } => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(pred_reads_pt),
        _ => false,
    })
}

fn player_expr_reads_board(expr: &mtg_contracts::kir::PlayerExpr) -> bool {
    use mtg_contracts::kir::{ControllerRole, PlayerExpr, Ref};
    match expr {
        PlayerExpr::EachPlayer
        | PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        }
        | PlayerExpr::Is {
            who:
                Ref::Controller {
                    role: ControllerRole::StaticController,
                },
        }
        | PlayerExpr::ControllerOf {
            object: Ref::Source,
        }
        | PlayerExpr::OwnerOf {
            object: Ref::Source,
        } => false,
        PlayerExpr::OpponentsOf { player } => player_expr_reads_board(player),
        PlayerExpr::Union { members } => members.iter().any(player_expr_reads_board),
        _ => true,
    }
}

pub(in crate::engine) fn pred_reads_board(pred: &mtg_contracts::kir::Pred) -> bool {
    use mtg_contracts::kir::{Atom, Ref};
    pred.0.iter().any(|atom| match atom {
        Atom::FaceUp | Atom::FaceDown | Atom::SharesValue { .. } | Atom::History { .. } => true,
        Atom::Power { value, .. }
        | Atom::Toughness { value, .. }
        | Atom::ManaValue { value, .. } => value.as_fixed().is_none(),
        Atom::ControlledBy { player } | Atom::OwnedBy { player } | Atom::CommanderOf { player } => {
            player_expr_reads_board(player)
        }
        Atom::Attacking {
            defender: Some(test),
        } => test.filter_reads_board(),
        Atom::Is { object } | Atom::IsNot { object } => {
            !matches!(object, Ref::Source | Ref::AttachedTo)
        }
        Atom::AttachedTo { host } => !matches!(host, Ref::Source | Ref::AttachedTo),
        Atom::AnyOf { alternatives } => alternatives.iter().any(pred_reads_board),
        _ => false,
    })
}

pub(in crate::engine) fn is_self_pt_only_continuous(affects: &Scope, changes: &[Change]) -> bool {
    matches!(affects, Scope::Source)
        && !changes.is_empty()
        && changes.iter().all(|change| {
            matches!(
                change,
                Change::PowerToughness { .. }
                    | Change::SetPowerToughness { .. }
                    | Change::SwitchPowerToughness
            )
        })
}

/// Records what a rule that shows on its creatures' published rows reads.
fn mark_core_rule(s: &mut state::StaticSummary, affects: &Scope, conditional: bool) {
    s.board_dependent_core_statics |= conditional;
    if let Some(filter) = affects.filter() {
        s.combat_dependent_core_statics |= pred_reads_combat(&filter);
        s.reads_pt |= pred_reads_pt(&filter);
        s.board_dependent_core_statics |= pred_reads_board(&filter);
    }
}

fn record_static_effect(s: &mut state::StaticSummary, effect: &StaticEffect) {
    match effect {
        StaticEffect::Continuous(Lasting {
            hold: Open {
                scope: affects,
                condition,
            },
            changes,
        }) => {
            if affects.zone().is_some_and(|zone| !zone.is_battlefield()) {
                s.zoned_continuous = true;
            }
            let self_pt_only = is_self_pt_only_continuous(affects, changes);
            if condition.is_some() && !self_pt_only {
                s.board_dependent_core_statics = true;
            }
            if let Some(filter) = affects.filter() {
                if pred_reads_combat(&filter) {
                    s.combat_dependent_core_statics = true;
                }
                if pred_reads_pt(&filter) {
                    s.reads_pt = true;
                }
                if pred_reads_board(&filter) {
                    s.board_dependent_core_statics = true;
                }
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
                    Change::GrantAbility { ability } => {
                        s.grant_ability = true;
                        if let GrantedAbility::Static(given) = ability {
                            let held = given.held_keywords().is_some();
                            s.board_dependent_core_statics |= held;
                            s.grants_entry |= !held;
                        }
                    }
                    // CR 607.2a: read from the cards linked to the source.
                    Change::AbilitiesOf { .. } => {
                        s.grant_ability = true;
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
            StaticRule::Combat { affects, rules } => {
                s.combat_rules = true;
                // A published row shows outright bans alone.
                if rules.iter().any(|rule| rule.banned().is_some()) {
                    mark_core_rule(s, affects, condition.is_some());
                }
            }
            StaticRule::Designate { affects, .. } => {
                s.designates = true;
                mark_core_rule(s, affects, condition.is_some());
            }
            StaticRule::ActivationProhibition(ban) => {
                s.activation_prohibitions = true;
                mark_core_rule(s, &ban.affects, condition.is_some());
            }
            StaticRule::PlayerRestriction(_) => {
                s.player_restrictions = true;
                if condition.is_some() {
                    s.board_dependent_core_statics = true;
                }
            }
            StaticRule::PlayerKeywords { .. } => s.player_keywords = true,
            StaticRule::SpellAbility(_) => s.spell_ability = true,
            StaticRule::AdditionalLandPlays { .. } => s.additional_land_plays = true,
            StaticRule::Skip { .. } => s.skips = true,
            StaticRule::UnspentMana { .. } => s.unspent_mana = true,
            StaticRule::SpendMana { .. } => s.spend_as = true,
            StaticRule::CantTurnOver { .. } => s.holds_faces = true,
            StaticRule::ActivationCost { .. } => s.activation_costs = true,
            StaticRule::PlayPermission { .. } => s.play_permissions = true,
            StaticRule::Replacement { replacement } => {
                s.replaced_events |= 1 << replacement.event.kind() as u16;
            }
            _ => {}
        },
        _ => {}
    }
}

fn compute_static_summary(txn: &RulesTxn) -> state::StaticSummary {
    let mut s = state::StaticSummary::default();
    let (mut unresolved, mut bestowed) = (false, false);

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
        } else if matches!(source.zone, Zone::Graveyard { .. }) {
            match txn.physical_definition(*id) {
                Ok(def) => (FunctioningZone::Graveyard, def),
                Err(_) => {
                    unresolved = true;
                    continue;
                }
            }
        } else {
            continue;
        };
        bestowed |= source.bestowed;
        for ability in &definition.static_abilities {
            if ability.functioning_zone == zone
                || matches!(ability.effect, StaticEffect::DefinePowerToughness { .. })
            {
                record_static_effect(&mut s, &ability.effect);
            }
        }
    }
    if !txn.state.rules.emblems.is_empty() {
        match txn.emblem_statics() {
            Ok(emblems) => {
                for (_, _, effect) in emblems {
                    if !matches!(
                        effect,
                        StaticEffect::Rule { .. }
                            | StaticEffect::Continuous(Lasting {
                                hold: Open {
                                    scope: Scope::Matching {
                                        zone: mtg_contracts::kir::ZoneExpr::Battlefield,
                                        ..
                                    },
                                    condition: None
                                },
                                ..
                            })
                    ) {
                        unresolved = true;
                    }
                    record_static_effect(&mut s, effect);
                }
            }
            Err(_) => {
                unresolved = true;
            }
        }
    }
    s.unresolved = unresolved;
    s.bestowed = bestowed;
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
