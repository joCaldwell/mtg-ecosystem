//! Rust-owned display formatting for effects, protection qualities and
//! restricted mana buckets (replaces TS IR interpretation in `live-effects.ts`
//! and `live-mana.ts` with byte-identical output).
//!
//! Children: `becomes` (type-change phrases), `changes` (continuous changes and unmet keywords),
//! `combat` (combat rule text), `mana` (restricted mana chips), `names` (viewer object/source
//! naming), `phrases` (noun and English phrase helpers), `resolved` (resolved effect kind arms),
//! `rules` (replacements, conditions, player actions, delayed triggers).
use super::*;
use mtg_contracts::kir::{
    ActivationBan, CombatAct, CombatObstacle, CombatOther, CombatRule, CombatSays, CombatScope,
    DamageAssignment, EventPattern, ReplacedEvent, SubtypeFamily, Waits,
};
use mtg_view::{
    EffectMark, EffectMarkIcon, EffectMarkTone, VisibleEffect, VisibleEffectKind,
    VisibleEffectSource, VisibleTarget,
};

mod becomes;
mod changes;
mod combat;
mod mana;
mod names;
mod phrases;
mod resolved;
mod rules;

pub(in crate::engine) use changes::option_text;
#[allow(unused_imports)]
use changes::{change_text, color_words};
pub(in crate::engine) use mana::{format_mana, mana_key, mana_rule_label};
pub(in crate::engine) use names::{effect_source_name, viewer_object_name};
use names::{live_players, plain_duration};
pub(in crate::engine) use phrases::{NounBase, capital, from_top, noun_phrase, quality_phrase};
#[allow(unused_imports)]
use phrases::{
    article, damage_kind_prefix, fallback, kind_word, list, player_inside, player_name,
    plural_kind, possessive,
};
use resolved::{
    ResolvedBody, ResolvedCtx, combat_effect, continuous_effect, copy_effect, max_hand_size_effect,
    play_permission_effect, player_keywords_effect, player_restriction_effect, replacement_effect,
    spell_rule_effect,
};
use rules::delayed_event_text;
pub(in crate::engine) use rules::{affected_players, format_condition};

/// Build the flat display `VisibleEffect` for a waiting delayed trigger.
pub(in crate::engine) fn build_delayed_effect<H, O>(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: H,
    controller: PlayerId,
    source_obj: Option<ObjectId>,
    source_handle: Option<O>,
    oracle_id: Option<String>,
    text: Option<String>,
    event: (&EventPattern, &Waits),
    turn: u64,
    members: &[(ObjectId, O)],
) -> VisibleEffect<H, O>
where
    O: Clone,
{
    let cards: Vec<O> = members.iter().map(|(_, h)| h.clone()).collect();
    let all_bf = members
        .iter()
        .all(|(id, _)| txn.current(*id).is_ok_and(|o| o.zone == Zone::Battlefield));
    let noun = if all_bf { "permanents" } else { "cards" };
    let affects = if members.len() == 1 {
        viewer_object_name(txn, viewer, members[0].0)
    } else if !members.is_empty() {
        Some(format!("{} {noun}", members.len()))
    } else {
        None
    };
    let origin = VisibleEffectSource {
        source: source_handle.map(|h| VisibleTarget {
            legal: None,
            announced: h.clone(),
            current: Some(h),
        }),
        oracle_id: oracle_id.unwrap_or_default(),
        source_oracle_id: None,
        source_name: None,
        controller,
    };
    let _ = source_obj;
    VisibleEffect {
        handle,
        kind: VisibleEffectKind::DelayedTrigger,
        origin,
        duration: (event.1.until.as_ref())
            .and_then(|until| plain_duration(until, turn, controller))
            .unwrap_or(VisibleDuration::Indefinite {}),
        text: text.unwrap_or_else(|| delayed_event_text(event, viewer, controller)),
        affects,
        cards,
        players: vec![],
        table: false,
        mark: EffectMark::new(EffectMarkIcon::More, EffectMarkTone::Neutral),
        unmet: None,
        unmet_on: vec![],
        player_rule: None,
        additional_land_plays: None,
        removes_all_abilities: false,
        tap_unstable_ban: false,
        while_tapped: false,
    }
}

fn resolved_duration(
    effect: &ResolvedEffect,
    viewer: PlayerId,
    source_name: &str,
    recipient_name: Option<&str>,
    pending: bool,
) -> VisibleDuration {
    let turn = effect.duration.turn;
    let player = effect.origin.controller;
    let until = &effect.duration.until;
    plain_duration(until, turn, player).unwrap_or_else(|| match until {
        Until::AsLongAs { cond } => VisibleDuration::AsLongAs {
            condition: format_condition(cond, viewer, player, source_name, recipient_name),
            pending,
        },
        Until::DuringNextTurn => match effect.next_turn_of() {
            Some(player) => VisibleDuration::DuringNextTurnOf { player, pending },
            None => VisibleDuration::Indefinite {},
        },
        _ => VisibleDuration::Indefinite {},
    })
}

/// Build the flat display `VisibleEffect` for a resolved effect.
#[allow(clippy::too_many_arguments)]
pub(in crate::engine) fn build_resolved_effect<H, O>(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: H,
    origin: VisibleEffectSource<O>,
    source_obj: Option<ObjectId>,
    effect: &ResolvedEffect,
    pending: bool,
    target_view: &impl Fn(ObjectId) -> Result<(Option<ObjectId>, O), String>,
    set_views: &impl Fn(&[ObjectId]) -> Result<Vec<(usize, Option<ObjectId>, O)>, String>,
) -> Result<VisibleEffect<H, O>, String>
where
    O: Clone + PartialEq,
{
    let controller = effect.origin.controller;
    let source_name = effect_source_name(txn, viewer, source_obj, Some(&origin));
    let recipient_obj: Option<ObjectId> = match &effect.kind {
        ResolvedEffectKind::Replacement {
            replacement, bound, ..
        } if !matches!(replacement.event, ReplacedEvent::Damage(_)) => {
            match bound.objects().as_slice() {
                [target] => Some(*target),
                _ => None,
            }
        }
        ResolvedEffectKind::CantBeReplaced { bound, .. } => match bound.objects().as_slice() {
            [target] => Some(*target),
            _ => None,
        },
        ResolvedEffectKind::ActivationProhibition { target, .. }
        | ResolvedEffectKind::UntapSkip { target, .. } => Some(*target),
        ResolvedEffectKind::Combat {
            affects: CombatScope::Target { target },
            ..
        } => Some(*target),
        _ => None,
    };
    let recipient_name = recipient_obj.and_then(|id| viewer_object_name(txn, viewer, id));
    let duration = resolved_duration(
        effect,
        viewer,
        &source_name,
        recipient_name.as_deref(),
        pending,
    );
    let once_duration = matches!(
        duration,
        VisibleDuration::EndOfTurn { .. }
            | VisibleDuration::EndOfCombat { .. }
            | VisibleDuration::DuringNextTurnOf { pending: false, .. }
    ) || matches!(
        duration,
        VisibleDuration::ThroughTurnOf { player, turn }
            if txn.state.rules.active == Some(player) && turn < txn.state.rules.turn.number
    );

    let live = live_players(txn);
    let ctx = ResolvedCtx {
        txn,
        viewer,
        controller,
        source_name: &source_name,
        effect,
        origin: &origin,
        live: &live,
        pending,
        once_duration,
    };
    let mut out = ResolvedBody::new();

    match &effect.kind {
        ResolvedEffectKind::Replacement {
            replacement,
            bound,
            remaining,
        } => replacement_effect(
            &ctx,
            &mut out,
            replacement,
            bound,
            remaining,
            target_view,
            set_views,
        )?,
        ResolvedEffectKind::ActivationProhibition { target, abilities } => {
            out.mark = EffectMark::new(EffectMarkIcon::Lock, EffectMarkTone::Bad);
            out.text = match abilities {
                ActivationBan::All => "Activated abilities can\u{2019}t be activated".into(),
                ActivationBan::NonMana => {
                    "Non-mana activated abilities can\u{2019}t be activated".into()
                }
            };
            (out.cards, out.affects) = ctx.one_target(*target, target_view)?;
        }
        ResolvedEffectKind::CantBeReplaced { event, bound } => {
            out.mark = EffectMark::new(EffectMarkIcon::Lock, EffectMarkTone::Bad);
            out.text = match event {
                ReplacedEvent::Destroy {
                    regeneration: true, ..
                } => "Can\u{2019}t be regenerated".into(),
                _ => fallback("Restriction", &source_name),
            };
            for (_, current, handle) in set_views(&bound.objects())? {
                out.cards.extend(current.map(|_| handle));
            }
            out.affects = recipient_name.clone();
        }
        ResolvedEffectKind::UntapSkip { target, next, of } => {
            if *next {
                out.kind = VisibleEffectKind::UntapSkipNext;
            }
            out.mark = EffectMark::new(EffectMarkIcon::Lock, EffectMarkTone::Bad);
            let step = if *next {
                "next untap step"
            } else {
                "untap step"
            };
            let whose = match of {
                Some(player) => possessive(viewer, *player),
                None => "its controller\u{2019}s".into(),
            };
            out.text = format!("Doesn\u{2019}t untap during {whose} {step}");
            (out.cards, out.affects) = ctx.one_target(*target, target_view)?;
        }
        ResolvedEffectKind::Copy { targets, values } => {
            copy_effect(&ctx, &mut out, targets, values, target_view, set_views)?;
        }
        ResolvedEffectKind::Combat {
            affects: scope,
            rules,
        } => {
            combat_effect(&ctx, &mut out, scope, rules, target_view)?;
        }
        ResolvedEffectKind::Continuous {
            targets, changes, ..
        } => {
            continuous_effect(&ctx, &mut out, targets, changes, set_views)?;
        }
        ResolvedEffectKind::AdditionalLandPlays { count } => {
            out.kind = VisibleEffectKind::AdditionalLandPlays;
            out.additional_land_plays = Some(count.clone());
            out.mark = EffectMark::new(EffectMarkIcon::Plus, EffectMarkTone::Good);
            let who = controller;
            let what = if *count == Quantity::from(1) {
                "an additional land".into()
            } else {
                format!("{count} additional lands")
            };
            out.text = format!("{} may play {what}", player_name(viewer, who));
            out.players = vec![who];
        }
        ResolvedEffectKind::PlayerKeywords {
            players: ps,
            keywords,
        } => player_keywords_effect(&ctx, &mut out, ps, keywords),
        ResolvedEffectKind::MaximumHandSize {
            players: ps,
            change,
        } => max_hand_size_effect(&ctx, &mut out, ps, change),
        ResolvedEffectKind::PlayerRestriction {
            players: ps,
            action,
        } => player_restriction_effect(&ctx, &mut out, ps, action),
        ResolvedEffectKind::DamageCantBePrevented { kind: dk } => {
            out.mark = EffectMark::new(EffectMarkIcon::Bolt, EffectMarkTone::Bad);
            out.text = capital(&format!(
                "{}damage can\u{2019}t be prevented",
                damage_kind_prefix(*dk)
            ));
            out.affects = Some("everyone".into());
            out.table = true;
        }
        ResolvedEffectKind::SpellRule {
            caster,
            spells,
            from,
            next,
            gives,
            ..
        } => spell_rule_effect(&ctx, &mut out, *caster, spells, *from, *next, gives),
        ResolvedEffectKind::PlayPermission {
            zone,
            objects,
            filter,
            action,
            spend,
            cost,
            holder,
        } => play_permission_effect(
            &ctx,
            &mut out,
            *zone,
            objects,
            filter.as_ref(),
            *action,
            *spend,
            cost.as_ref(),
            *holder,
            set_views,
        )?,
    }

    Ok(VisibleEffect {
        handle,
        kind: out.kind,
        origin,
        duration,
        text: out.text,
        affects: out.affects,
        cards: out.cards,
        players: out.players,
        table: out.table,
        mark: out.mark,
        unmet: out.unmet,
        unmet_on: out.unmet_on,
        player_rule: out.player_rule,
        additional_land_plays: out.additional_land_plays,
        removes_all_abilities: out.removes_all_abilities,
        tap_unstable_ban: out.tap_unstable_ban,
        while_tapped: matches!(&effect.duration.until, Until::AsLongAs { cond }
            if cond.requires_tapped_source()),
    })
}

pub(in crate::engine) fn granted_ability_meta(
    ability: crate::query::GrantedRef<'_>,
) -> Option<(mtg_view::GrantedAbilityKind, bool, bool)> {
    use crate::query::GrantedRef as G;
    Some(match ability {
        G::Mana(m) => (
            mtg_view::GrantedAbilityKind::Mana,
            crate::query::production::mana_reads_pt(m),
            false,
        ),
        G::Activated(_) => (mtg_view::GrantedAbilityKind::Activated, false, false),
        G::Triggered(t) => (
            mtg_view::GrantedAbilityKind::Triggered,
            false,
            crate::query::production::triggers_on_mana_tap(t, |_| Some(())).unwrap_or(true),
        ),
        // It is shown as the keywords it gives while its condition holds, or
        // by the name it came with.
        G::Static(_) => return None,
    })
}
