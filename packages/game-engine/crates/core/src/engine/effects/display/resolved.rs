//! Per-kind formatting arms for resolved effects.
use crate::engine::combat::{DamageRecipient, LiveRule};
use crate::engine::effects::{EffectKey, ResolvedChange, ResolvedEffect, SpellGift};
use crate::engine::{
    CopiedValues, ObjectId, PlayerId, RulesTxn, TargetEntity, ability_layers, damage_rules,
    decision_context, replacement,
};
use mtg_contracts::kir::{
    CombatScope, DamageEvent, EventChange, HandSizeChange, HistoryZone, ManaChange, Permit,
    PermitHolder, PlayAction, PlayerAction, Pred, ReplacedEvent, Replacement, Scope, SetExpr,
    SpendAs, Until,
};
use mtg_contracts::{ClauseAt, KeywordAbility, Quantity};
use mtg_view::{
    EffectMark, EffectMarkIcon, EffectMarkTone, VisibleEffectKind, VisibleEffectSource,
    VisiblePlayerRule, VisibleUnmet, keyword_name,
};
use std::collections::BTreeSet;

use super::becomes::changes_text;
use super::changes::{compute_unmet_keywords, continuous_mark};
use super::combat::{combat_mark, combat_rules_text};
use super::names::{every_player, object_hidden, oracle_display_name, viewer_object_name};
use super::phrases::{
    NounBase, capital, cast_zone, controls, damage_kind_prefix, fallback, list, noun_phrase, own,
    player_inside, player_list, player_name, players_text, signed,
};
use super::rules::{
    affected_players, changed_amount, counted_event, destination_text, move_event,
    player_action_text, prevention_followup,
};

pub(super) struct ResolvedBody<O> {
    pub(super) kind: VisibleEffectKind,
    pub(super) text: String,
    pub(super) affects: Option<String>,
    pub(super) cards: Vec<O>,
    pub(super) players: Vec<PlayerId>,
    pub(super) table: bool,
    pub(super) mark: EffectMark,
    pub(super) unmet: Option<String>,
    pub(super) unmet_on: Vec<VisibleUnmet<O>>,
    pub(super) player_rule: Option<VisiblePlayerRule>,
    pub(super) additional_land_plays: Option<Quantity>,
    pub(super) removes_all_abilities: bool,
    pub(super) tap_unstable_ban: bool,
}

impl<O> ResolvedBody<O> {
    pub(super) fn new() -> Self {
        Self {
            kind: VisibleEffectKind::Other,
            text: String::new(),
            affects: None,
            cards: Vec::new(),
            players: Vec::new(),
            table: false,
            mark: EffectMark::new(EffectMarkIcon::More, EffectMarkTone::Neutral),
            unmet: None,
            unmet_on: Vec::new(),
            player_rule: None,
            additional_land_plays: None,
            removes_all_abilities: false,
            tap_unstable_ban: false,
        }
    }
}

pub(super) struct ResolvedCtx<'a, O> {
    pub(super) txn: &'a RulesTxn,
    pub(super) viewer: PlayerId,
    pub(super) controller: PlayerId,
    pub(super) source_name: &'a str,
    pub(super) effect: &'a ResolvedEffect,
    pub(super) origin: &'a VisibleEffectSource<O>,
    pub(super) live: &'a [PlayerId],
    pub(super) pending: bool,
    pub(super) once_duration: bool,
}

impl<O> ResolvedCtx<'_, O> {
    pub(super) fn one_target(
        &self,
        id: ObjectId,
        target_view: &impl Fn(ObjectId) -> Result<(Option<ObjectId>, O), String>,
    ) -> Result<(Vec<O>, Option<String>), String> {
        let (cur_id, h) = target_view(id)?;
        Ok(match cur_id {
            Some(oid) => (vec![h], viewer_object_name(self.txn, self.viewer, oid)),
            None => (vec![], None),
        })
    }
}

pub(super) fn replacement_effect<O>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    replacement: &Replacement,
    bound: &replacement::Bindings,
    remaining: &Option<Quantity>,
    target_view: &impl Fn(ObjectId) -> Result<(Option<ObjectId>, O), String>,
    set_views: &impl Fn(&[ObjectId]) -> Result<Vec<(usize, Option<ObjectId>, O)>, String>,
) -> Result<(), String> {
    match (&replacement.event, &replacement.change) {
        (
            ReplacedEvent::Destroy {
                regeneration: true, ..
            },
            _,
        ) => {
            out.mark = EffectMark::new(EffectMarkIcon::Shield, EffectMarkTone::Accent);
            out.text = "Regeneration shield".into();
            if let Some(target) = ctx.effect.kind.shields() {
                (out.cards, out.affects) = ctx.one_target(target, target_view)?;
            }
        }
        (
            ReplacedEvent::Move {
                object, from, to, ..
            },
            EventChange::Destination { to: instead, .. },
        ) => {
            out.mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Accent);
            out.text = move_event(from.as_ref(), to.as_ref())
                .zip(destination_text(instead, ctx.source_name))
                .map(|(when, dest)| format!("If it would {when}, {dest} instead"))
                .unwrap_or_else(|| fallback("Replacement", ctx.source_name));
            let noun = |filter: &Pred| {
                noun_phrase(
                    filter,
                    NounBase::Permanents,
                    Some(ctx.viewer),
                    ctx.controller,
                )
            };
            match bound.objects().as_slice() {
                [target] if object.named().is_some_and(|(_, rest)| rest.is_empty()) => {
                    let mut rows = set_views(std::slice::from_ref(target))?;
                    if let Some((_, Some(oid), h)) = rows.pop() {
                        out.cards = vec![h];
                        out.affects = viewer_object_name(ctx.txn, ctx.viewer, oid);
                    }
                }
                objects @ [_, ..] => {
                    let rows = set_views(objects)?;
                    out.cards = rows
                        .into_iter()
                        .filter_map(|(_, cur, h)| cur.map(|_| h))
                        .collect();
                    out.affects = object
                        .named()
                        .and_then(|(_, rest)| noun(&Pred(rest.to_vec())))
                        .map(|n| format!("{n} dealt damage this way"));
                }
                [] => {
                    out.affects = object.filter().and_then(|filter| noun(&filter));
                    out.table = true;
                }
            }
        }
        (
            ReplacedEvent::Damage(event),
            change @ (EventChange::Prevent { .. }
            | EventChange::Redirect { .. }
            | EventChange::Amount { .. }),
        ) => {
            damage_replacement_effect(
                ctx,
                out,
                replacement,
                event,
                change,
                bound,
                remaining,
                target_view,
            )?;
        }
        (event, change) => {
            out.mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Accent);
            out.text = counted_event(event, change, &replacement.uses)
                .unwrap_or_else(|| fallback("Replacement", ctx.source_name));
            if let Some(who) = event.players().next() {
                out.players = affected_players(ctx.txn, ctx.controller, bound, who);
                out.affects = Some(player_list(ctx.viewer, &out.players));
            }
            if let Some(filter) = event.scopes().first().and_then(|scope| scope.filter()) {
                out.affects = noun_phrase(
                    &filter,
                    NounBase::Permanents,
                    Some(ctx.viewer),
                    ctx.controller,
                );
                out.table = true;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn damage_replacement_effect<O>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    replacement: &Replacement,
    event: &DamageEvent,
    change: &EventChange,
    bound: &replacement::Bindings,
    remaining: &Option<Quantity>,
    target_view: &impl Fn(ObjectId) -> Result<(Option<ObjectId>, O), String>,
) -> Result<(), String> {
    // The one object `scope` names, or the noun for what it describes.
    let described = |scope: &Scope, base: NounBase| match scope.named() {
        Some((of, _)) => match bound.get(of) {
            Some(replacement::Bound::One {
                entity: TargetEntity::Object { object },
            }) => ctx.one_target(*object, target_view),
            Some(replacement::Bound::Objects { objects }) if !objects.is_empty() => {
                ctx.one_target(objects[0], target_view)
            }
            _ => Ok((vec![], None)),
        },
        None => {
            let noun = scope.filter().and_then(|filter| {
                let filter = filter.without_named_controllers();
                noun_phrase(&filter, base, Some(ctx.viewer), ctx.controller)
            });
            let of = (scope.controllers().next()).and_then(|who| bound.player(who));
            let of = of.map_or(String::new(), |of| format!(" {}", controls(ctx.viewer, of)));
            Ok((vec![], noun.map(|noun| noun + &of)))
        }
    };
    let by = match &event.by {
        None => Some(String::new()),
        Some(by) => (described(by, NounBase::Sources)?.1).map(|by| format!(" dealt by {by}")),
    };
    let mut on = vec![];
    match (&event.to, &event.involving) {
        (Some(to), _) => {
            if let Some(who) = &to.players
                && !(to.announced().is_some() && bound.recipient(who).is_none())
            {
                out.players = affected_players(ctx.txn, ctx.controller, bound, who);
                on.push(player_list(ctx.viewer, &out.players));
            }
            if let Some(scope) = &to.permanents {
                let (named, noun) = described(scope, NounBase::Permanents)?;
                out.cards = named;
                on.extend(noun);
            }
        }
        (None, Some(scope)) => {
            let (named, noun) = described(scope, NounBase::Permanents)?;
            out.cards = named;
            on.extend(noun);
        }
        (None, None) => {
            on.push("everyone".into());
            out.table = true;
        }
    }
    out.affects = (!on.is_empty()).then(|| on.join(" and "));
    let next = replacement.uses == mtg_contracts::kir::ReplacementUses::Next;
    let mut of = damage_kind_prefix(event.kind).to_string() + "damage";
    if event.involving.is_some() {
        of += " dealt to and dealt by it";
    }
    if let EventChange::Amount { change } = change {
        out.mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Accent);
        out.text = by.map_or_else(
            || fallback("Replacement", ctx.source_name),
            |by| capital(&format!("{of}{by} {}", changed_amount(change))),
        );
    } else if let EventChange::Redirect { to } = change {
        out.mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Accent);
        let to = match damage_rules::bound_destination(to, bound) {
            Some(DamageRecipient::Player { player }) => Some(player_inside(ctx.viewer, player)),
            Some(DamageRecipient::Permanent { object }) => ctx.one_target(object, target_view)?.1,
            None => None,
        };
        let the = if next { "the next " } else { "" };
        out.text = by.zip(to).map_or_else(
            || fallback("Redirection", ctx.source_name),
            |(by, to)| capital(&format!("{the}{of}{by} is dealt to {to} instead")),
        );
    } else {
        out.kind = VisibleEffectKind::PreventDamage;
        out.mark = EffectMark::new(EffectMarkIcon::Shield, EffectMarkTone::Good);
        let amount = match remaining {
            Some(left) => format!("the next {left}"),
            None if next => "the next".into(),
            None => "all".into(),
        };
        let then = replacement.then.as_deref();
        let after = prevention_followup(then, ctx.source_name, ctx.viewer, ctx.controller);
        out.text = by.map_or_else(
            || fallback("Prevention", ctx.source_name),
            |by| format!("Prevent {amount} {of}{by}{after}"),
        );
    }
    Ok(())
}

pub(super) fn copy_effect<O>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    targets: &[ObjectId],
    values: &CopiedValues,
    target_view: &impl Fn(ObjectId) -> Result<(Option<ObjectId>, O), String>,
    set_views: &impl Fn(&[ObjectId]) -> Result<Vec<(usize, Option<ObjectId>, O)>, String>,
) -> Result<(), String> {
    let target = targets.first().ok_or("copy effect on nothing")?;
    out.mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Neutral);
    let copied_oid = ctx.txn.copied_name(ctx.viewer, *target, values)?;
    let copied = copied_oid
        .as_deref()
        .and_then(|oid| oracle_display_name(ctx.txn, oid))
        .or_else(|| {
            let token = ctx.txn.copied_token_name(ctx.viewer, *target, values)?;
            Some(token.to_owned())
        });
    out.text = match copied {
        Some(name) => format!("Copy of {name}"),
        None => fallback("Copy", ctx.source_name),
    };
    if targets.len() == 1 {
        (out.cards, out.affects) = ctx.one_target(*target, target_view)?;
    } else {
        for (_, current, handle) in set_views(targets)? {
            out.cards.extend(current.map(|_| handle));
        }
        out.affects = Some(format!("{} permanents", out.cards.len()));
    }
    Ok(())
}

pub(super) fn combat_effect<O>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    scope: &CombatScope<ObjectId, PlayerId, ObjectId>,
    rules: &[LiveRule],
    target_view: &impl Fn(ObjectId) -> Result<(Option<ObjectId>, O), String>,
) -> Result<(), String> {
    out.mark = combat_mark(rules);
    let unnamed = || fallback("Combat restriction", ctx.source_name);
    let said = |plural| {
        combat_rules_text(
            ctx.txn,
            rules,
            plural,
            (ctx.viewer, ctx.controller),
            ctx.once_duration,
        )
    };
    match scope {
        CombatScope::Target { target } => {
            out.text = said(false).map_or_else(unnamed, |said| capital(&said));
            (out.cards, out.affects) = ctx.one_target(*target, target_view)?;
        }
        CombatScope::Matching { filter, of, except } => {
            out.table = true;
            out.affects = noun_phrase(
                filter,
                NounBase::Creatures,
                Some(ctx.viewer),
                ctx.controller,
            )
            .map(|noun| {
                let other = if except.is_some() { "other " } else { "" };
                let theirs = match of {
                    Some(player) if *player == ctx.viewer => " you control".into(),
                    Some(player) => {
                        format!(" {} controls", player_name(ctx.viewer, *player))
                    }
                    None => String::new(),
                };
                format!("{other}{noun}{theirs}")
            });
            out.text = match (&out.affects, said(true)) {
                (Some(noun), Some(said)) => format!("{} {said}", capital(noun)),
                _ => unnamed(),
            };
        }
    }
    Ok(())
}

pub(super) fn continuous_effect<O: Clone + PartialEq>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    targets: &[ObjectId],
    changes: &[ResolvedChange],
    set_views: &impl Fn(&[ObjectId]) -> Result<Vec<(usize, Option<ObjectId>, O)>, String>,
) -> Result<(), String> {
    out.kind = VisibleEffectKind::Continuous;
    out.removes_all_abilities = changes
        .iter()
        .any(|c| matches!(c, ResolvedChange::RemoveAllAbilities));
    let ordered = set_views(targets)?;
    // What a change gives each captured object, in the order shown.
    fn reordered<T: Clone, O>(
        each: &[T],
        ordered: &[(usize, Option<ObjectId>, O)],
    ) -> Result<Vec<T>, String> {
        (ordered.iter())
            .map(|(i, _, _)| Ok(each.get(*i).cloned().ok_or("missing member change")?))
            .collect()
    }
    let ordered_changes: Vec<ResolvedChange> = changes
        .iter()
        .map(|c| match c {
            ResolvedChange::PowerToughness { deltas } => Ok(ResolvedChange::PowerToughness {
                deltas: reordered(deltas, &ordered)?,
            }),
            ResolvedChange::Exchange { controllers } => Ok(ResolvedChange::Exchange {
                controllers: reordered(controllers, &ordered)?,
            }),
            other => Ok(other.clone()),
        })
        .collect::<Result<_, String>>()?;
    out.mark = continuous_mark(&ordered_changes);
    let live_members: Vec<(ObjectId, O)> = ordered
        .iter()
        .filter_map(|(_, cur, h)| cur.map(|id| (id, h.clone())))
        .collect();
    out.cards = live_members.iter().map(|(_, h)| h.clone()).collect();
    let target_names: Vec<Option<String>> = ordered
        .iter()
        .map(|(_, cur, _)| cur.and_then(|id| viewer_object_name(ctx.txn, ctx.viewer, id)))
        .collect();
    let plural = out.cards.len() > 1;
    // CR 113.10: the one quote the creating step printed, for a seat
    // that may know the source.
    let quote = |at: usize, change: &ResolvedChange| {
        let ResolvedChange::GrantAbility { step } = change else {
            return None;
        };
        if ctx.origin.oracle_id.is_empty() {
            return None;
        }
        let face = ctx.txn.face_definition(ctx.effect.origin.face_key()).ok()?;
        let line = face.source_labels.as_ref()?.clause(ClauseAt::Step {
            step: *step,
            change: u32::try_from(at).ok()?,
        })?;
        let gains = if plural { "gain" } else { "gains" };
        Some(format!("{gains} \u{201c}{line}\u{201d}"))
    };
    out.text = changes_text(ctx.viewer, &ordered_changes, plural, &target_names, quote)
        .unwrap_or_else(|| fallback("Effect", ctx.source_name));
    out.affects = if live_members.len() == 1 {
        viewer_object_name(ctx.txn, ctx.viewer, live_members[0].0)
    } else if !live_members.is_empty() {
        Some(format!("{} permanents", live_members.len()))
    } else {
        None
    };
    if !ctx.pending {
        (out.unmet, out.unmet_on) =
            compute_unmet_keywords(ctx.txn, ctx.viewer, &ordered_changes, &live_members)?;
    }
    Ok(())
}

pub(super) fn player_keywords_effect<O>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    ps: &[PlayerId],
    keywords: &[KeywordAbility],
) {
    out.kind = VisibleEffectKind::PlayerRule;
    out.mark = EffectMark::new(EffectMarkIcon::Shield, EffectMarkTone::Good);
    out.players = ps.to_vec();
    let have = if ps.len() == 1 && ps[0] != ctx.viewer {
        "has"
    } else {
        "have"
    };
    let words: Vec<String> = keywords.iter().copied().map(keyword_name).collect();
    let does = format!("{have} {}", list(&words));
    let every = every_player(ps, ctx.live);
    out.player_rule = Some(VisiblePlayerRule {
        does: does.clone(),
        every,
        solo_capital: false,
    });
    if every {
        out.text = format!("Players {does}");
        out.affects = Some("everyone".into());
        out.table = true;
    } else {
        out.text = players_text(ctx.viewer, ps, &does);
    }
}

pub(super) fn max_hand_size_effect<O>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    ps: &[PlayerId],
    change: &HandSizeChange,
) {
    out.kind = VisibleEffectKind::PlayerRule;
    out.mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Neutral);
    out.players = ps.to_vec();
    let have = if ps.len() == 1 && ps[0] != ctx.viewer {
        "has"
    } else {
        "have"
    };
    let does = match change {
        HandSizeChange::Unlimited => format!("{have} no maximum hand size"),
        HandSizeChange::Set { size } => format!("{have} a maximum hand size of {size}"),
        HandSizeChange::Adjust { delta } => {
            format!("{have} {} to maximum hand size", signed(delta))
        }
    };
    let every = every_player(ps, ctx.live);
    out.player_rule = Some(VisiblePlayerRule {
        does: does.clone(),
        every,
        solo_capital: false,
    });
    if every {
        out.text = format!("Players {does}");
        out.affects = Some("everyone".into());
        out.table = true;
    } else {
        out.text = players_text(ctx.viewer, ps, &does);
    }
}

pub(super) fn player_restriction_effect<O>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    ps: &[PlayerId],
    action: &PlayerAction,
) {
    out.kind = VisibleEffectKind::PlayerRule;
    out.mark = match action {
        PlayerAction::Cast { .. }
        | PlayerAction::PlayLand { .. }
        | PlayerAction::Activate { .. } => {
            EffectMark::new(EffectMarkIcon::Ban, EffectMarkTone::Bad)
        }
        PlayerAction::GainLife => EffectMark::new(EffectMarkIcon::Nolife, EffectMarkTone::Bad),
        PlayerAction::WinGame => EffectMark::new(EffectMarkIcon::Close, EffectMarkTone::Bad),
        PlayerAction::LoseLife | PlayerAction::LoseGame => {
            EffectMark::new(EffectMarkIcon::Shield, EffectMarkTone::Good)
        }
    };
    if let PlayerAction::Activate {
        sources: Some(filter),
        ..
    } = action
    {
        // Conservative: flag if not tap-stable even when counters move.
        out.tap_unstable_ban = !crate::query::production::tap_stable(filter, true);
    }
    out.players = ps.to_vec();
    let every = every_player(ps, ctx.live);
    match player_action_text(action, ctx.viewer, ctx.controller) {
        None => {
            out.text = fallback("Rule", ctx.source_name);
            out.affects = Some(player_list(ctx.viewer, ps));
        }
        Some(does) => {
            out.player_rule = Some(VisiblePlayerRule {
                does: does.clone(),
                every,
                solo_capital: true,
            });
            if every {
                out.text = format!("Players {does}");
                out.affects = Some("everyone".into());
                out.table = true;
            } else {
                out.text = capital(&does);
                out.affects = Some(player_list(ctx.viewer, ps));
            }
        }
    }
}

pub(super) fn spell_rule_effect<O>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    caster: PlayerId,
    spells: &Pred,
    from: Option<HistoryZone>,
    next: bool,
    gives: &SpellGift,
) {
    out.mark = EffectMark::new(EffectMarkIcon::Plus, EffectMarkTone::Good);
    out.players = vec![caster];
    out.affects = Some(player_name(ctx.viewer, caster));
    let casts = if caster == ctx.viewer {
        "you cast".into()
    } else {
        format!("{} casts", player_name(ctx.viewer, caster))
    };
    let zone = cast_zone(from, caster, ctx.viewer);
    // The printed line that gives the ability, as the effect's own.
    let line = match gives {
        &SpellGift::Trigger { step } => ctx.txn.granted_line(
            ability_layers::GrantKey::Effect {
                effect: EffectKey::Resolved { id: ctx.effect.id },
                step,
                change: 0,
            },
            Some(ctx.effect.origin.face_key()),
            true,
        ),
        _ => None,
    };
    if let Some(line) = line {
        // CR 109.5: the line's "you" is its caster.
        out.text = if caster == ctx.viewer {
            line
        } else {
            format!("{}: {line}", player_name(ctx.viewer, caster))
        };
    } else {
        let noun = |base| match noun_phrase(spells, base, Some(ctx.viewer), ctx.controller) {
            None if !spells.is_empty() => None,
            noun => Some(noun.unwrap_or_else(|| "spells".into())),
        };
        let base = if next {
            NounBase::Spell
        } else {
            NounBase::Spells
        };
        match noun(base) {
            None => out.text = fallback("Rule", ctx.source_name),
            Some(noun) => {
                let one = |single: &str, many: &str| if next { single } else { many }.to_owned();
                let gift = match gives {
                    SpellGift::CantBeCountered => "can't be countered".into(),
                    SpellGift::TapPayment { keyword } => format!(
                        "{} {}",
                        one("has", "have"),
                        mtg_view::TapPayKind::from(*keyword).as_str()
                    ),
                    SpellGift::Option { .. } => {
                        format!("can be cast for another cost with {}", ctx.source_name)
                    }
                    SpellGift::Follows { does } => match does.counters() {
                        [one] => format!(
                            "enters with {} additional {} counters",
                            one.amount
                                .as_fixed()
                                .map_or_else(String::new, ToString::to_string),
                            decision_context::counter_name(&one.counter)
                        ),
                        _ => format!("is changed by {}", ctx.source_name),
                    },
                    SpellGift::Trigger { .. } => {
                        format!(
                            "{} an ability from {}",
                            one("gains", "gain"),
                            ctx.source_name
                        )
                    }
                    SpellGift::AsThoughFlash => {
                        format!("can be cast as though {} flash", one("it had", "they had"))
                    }
                    SpellGift::Cost { change, times } => {
                        let mana = change.mana();
                        let mana = match times {
                            Some(times) => mana.times(times).ok(),
                            None => Some(mana.clone()),
                        };
                        format!(
                            "{} {} {} to cast",
                            one("costs", "cost"),
                            mana.map(|mana| decision_context::mana_symbols(&mana))
                                .unwrap_or_default(),
                            match change {
                                ManaChange::Reduce { .. } => "less",
                                ManaChange::Increase { .. } => "more",
                            }
                        )
                    }
                };
                let noun = if next {
                    format!("The next {noun}")
                } else {
                    capital(&noun)
                };
                out.text = format!("{noun} {casts}{zone} {gift}");
            }
        }
    }
}

pub(super) fn permit_effect<O: Clone>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    permit: &Permit,
    named: &[PlayerId],
    objects: &[ObjectId],
    set_views: &impl Fn(&[ObjectId]) -> Result<Vec<(usize, Option<ObjectId>, O)>, String>,
) -> Result<(), String> {
    let (action, cost) = (&permit.action, &permit.price);
    out.mark = EffectMark::new(EffectMarkIcon::Play, EffectMarkTone::Accent);
    let ordered = set_views(objects)?;
    let live_objs: Vec<(ObjectId, O)> = ordered
        .iter()
        .filter_map(|(_, cur, h)| cur.map(|id| (id, h.clone())))
        .collect();
    out.cards = live_objs.iter().map(|(_, h)| h.clone()).collect();
    out.players = match permit.who {
        PermitHolder::Is(_) => named.to_vec(),
        // CR 701.65a: each card's own owner.
        PermitHolder::Owner => (objects.iter())
            .filter_map(|id| {
                ctx.txn
                    .state
                    .rules
                    .cards
                    .get(&id.card)
                    .map(|card| card.owner)
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
    };
    let verb = match action {
        PlayAction::Play => "play",
        PlayAction::Cast => "cast",
    };
    let exile = !matches!(permit.cards, SetExpr::Matching { .. } | SetExpr::One { .. });
    let origin_str = match exile {
        true => "exile".into(),
        false => format!("{} graveyard", own(ctx.viewer, ctx.controller)),
    };
    let subject = match out.players[..] {
        [player] => format!("{} may {verb}", player_name(ctx.viewer, player)),
        _ if permit.who == PermitHolder::Owner => format!("Each owner may {verb}"),
        _ => format!("Each player may {verb}"),
    };
    let perm_text = if !objects.is_empty() {
        let n = live_objs.len();
        // CR 611.2a: with no stated end, it lasts as long as its cards stay.
        let lasts = match (exile, &ctx.effect.duration.until) {
            (true, Until::Indefinite) if n == 1 => " while it remains exiled",
            (true, Until::Indefinite) => " while they remain exiled",
            _ => "",
        };
        let said = if n == 0 {
            None
        } else {
            let seen: Option<Vec<String>> = if n <= 3 {
                live_objs
                    .iter()
                    .map(|(id, _)| {
                        if object_hidden(ctx.txn, ctx.viewer, *id) {
                            None
                        } else {
                            viewer_object_name(ctx.txn, ctx.viewer, *id)
                        }
                    })
                    .collect()
            } else {
                None
            };
            let unique = seen
                .as_ref()
                .is_some_and(|s| s.iter().collect::<BTreeSet<_>>().len() == s.len());
            if let Some(names) = seen.filter(|_| unique) {
                Some(format!("{subject} {} from {origin_str}", list(&names)))
            } else if exile {
                Some(format!(
                    "{subject} {}",
                    if n == 1 {
                        "an exiled card".into()
                    } else {
                        format!("{n} exiled cards")
                    }
                ))
            } else {
                Some(format!(
                    "{subject} {} from {origin_str}",
                    if n == 1 {
                        "a card".into()
                    } else {
                        format!("{n} cards")
                    }
                ))
            }
        };
        said.map(|said| said + lasts)
    } else if !permit.spell.is_empty() {
        let base = match action {
            PlayAction::Cast => NounBase::Spells,
            PlayAction::Play => NounBase::Cards,
        };
        noun_phrase(&permit.spell, base, Some(ctx.viewer), ctx.controller)
            .map(|noun| format!("{subject} {noun} from {origin_str}"))
    } else {
        None
    };
    let paid = match permit.spend {
        Some(SpendAs::AnyColor) => ", spending mana as though it were any color",
        Some(SpendAs::AnyType) => ", spending mana of any type",
        None => "",
    };
    // CR 702.34a: a granted flashback is more than a permission to cast.
    let flashback = cost.as_ref().is_some_and(|cost| cost.exiles());
    let perm_text = perm_text.map(|t| t + if flashback { " with flashback" } else { "" });
    let price =
        cost.as_ref().map_or_else(String::new, |cost| {
            match decision_context::price_words(cost) {
                words if words.is_empty() || cost.own_mana() => String::new(),
                words => format!(" for {words}"),
            }
        });
    out.text = perm_text.unwrap_or_else(|| fallback("Permission", ctx.source_name)) + &price + paid;
    Ok(())
}
