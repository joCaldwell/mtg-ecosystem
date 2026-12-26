//! Per-kind formatting arms for resolved effects.
use crate::engine::combat::DamageRecipient;
use crate::engine::effects::{ResolvedChange, ResolvedEffect, RuleBound};
use crate::engine::{
    CopiedValues, ObjectId, PlayerId, RulesTxn, TargetEntity, ability_layers, damage_rules,
    decision_context, replacement,
};
use mtg_contracts::kir::nouns::capital;
use mtg_contracts::kir::{
    Allowance, DamageEvent, Deed, EventChange, GameRule, HandSizeChange, ManaChange, Permit,
    PermitHolder, PlayAction, Pred, ReplacedEvent, Replacement, Rule, Scope, SetExpr, SpellCasts,
    SpellRule, SpellRuleGift, SpendAs, Subject, Until, Whom,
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
    cast_zone, controls, damage_kind_prefix, fallback, list, listed, noun_seen, own, player_inside,
    player_list, player_name, players_text, signed,
};
use super::rules::{
    affected_players, changed_amount, counted_event, destination_text, move_event,
    player_action_text, prevention_followup, thing_deed_text,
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
            let noun = |filter: &Pred| listed(filter, "permanent", ctx.viewer, ctx.controller);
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
                out.affects = listed(&filter, "permanent", ctx.viewer, ctx.controller);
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
    let described = |scope: &Scope, base: &'static str| match scope.named() {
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
                listed(&filter, base, ctx.viewer, ctx.controller)
            });
            let of = (scope.controllers().next()).and_then(|who| bound.player(who));
            let of = of.map_or(String::new(), |of| format!(" {}", controls(ctx.viewer, of)));
            Ok((vec![], noun.map(|noun| noun + &of)))
        }
    };
    let by = match &event.by {
        None => Some(String::new()),
        Some(by) => (described(by, "source")?.1).map(|by| format!(" dealt by {by}")),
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
                let (named, noun) = described(scope, "permanent")?;
                out.cards = named;
                on.extend(noun);
            }
        }
        (None, Some(scope)) => {
            let (named, noun) = described(scope, "permanent")?;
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
    if let Some((cmp, n)) = &event.incoming {
        use mtg_contracts::kir::Cmp;
        let test = match cmp {
            Cmp::AtLeast => "at least",
            Cmp::AtMost => "at most",
            Cmp::Exactly => "exactly",
        };
        of = format!("{test} {n} {of}");
    }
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
        use mtg_contracts::kir::{DestinationOfHit, HitRole};
        let to = match to {
            DestinationOfHit::Controller(HitRole::Source) => Some("the source’s controller".into()),
            DestinationOfHit::Controller(HitRole::Recipient) => {
                Some("the recipient’s controller".into())
            }
            DestinationOfHit::Object(_) => Some("the source".into()),
            DestinationOfHit::Bound(name) => match damage_rules::captured_recipient(name, bound) {
                Some(DamageRecipient::Player { player }) => Some(player_inside(ctx.viewer, player)),
                Some(DamageRecipient::Permanent { object }) => {
                    ctx.one_target(object, target_view)?.1
                }
                None => None,
            },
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
            None if let EventChange::Prevent {
                amount: mtg_contracts::kir::PreventionAmount::Half { round_up },
            } = change =>
            {
                format!(
                    "half (rounded {}) of the next",
                    if *round_up { "up" } else { "down" }
                )
            }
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

/// CR 611.2: what an instruction's rule says, by the record a static ability
/// uses.
pub(super) fn rule_effect<O>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    rule: &Rule,
    bound: &RuleBound,
    target_view: &impl Fn(ObjectId) -> Result<(Option<ObjectId>, O), String>,
    set_views: &impl Fn(&[ObjectId]) -> Result<Vec<(usize, Option<ObjectId>, O)>, String>,
) -> Result<(), String> {
    let players = &bound.players;
    match rule {
        Rule::Combat { affects, .. } => combat_effect(ctx, out, affects, bound, target_view)?,
        Rule::Cant {
            who: Whom::Players { .. },
            deed,
        } => player_restriction_effect(ctx, out, players, deed),
        Rule::Cant { deed, .. } => {
            if matches!(deed, Deed::UntapInStep { next: true, .. }) {
                out.kind = VisibleEffectKind::UntapSkipNext;
            }
            out.mark = EffectMark::new(EffectMarkIcon::Lock, EffectMarkTone::Bad);
            let class = bound.object.is_none();
            let seen = (ctx.viewer, ctx.controller);
            let says = thing_deed_text(deed, seen, players, class);
            if let Some(object) = bound.object {
                (out.cards, out.affects) = ctx.one_target(object, target_view)?;
            } else {
                out.table = true;
                out.affects = {
                    // Whose untap step it is, the text says.
                    let whose = !matches!(deed, Deed::UntapInStep { .. });
                    class_named(ctx, rule.subject(), whose.then_some(bound), "permanent")
                };
            }
            out.text = match (says, &out.affects) {
                (Some(says), _) if !class => capital(&says),
                (Some(says), Some(noun)) => format!("{} {says}", capital(noun)),
                _ => fallback("Rule", ctx.source_name),
            };
        }
        Rule::Off {
            what: GameRule::LegendRule { affects },
        } => {
            out.mark = EffectMark::new(EffectMarkIcon::Lock, EffectMarkTone::Good);
            out.table = true;
            out.affects = class_named(ctx, Some(affects), Some(bound), "permanent");
            out.text = "The legend rule doesn\u{2019}t apply".into();
        }
        Rule::Off {
            what: GameRule::Replacement { event },
        } => {
            out.mark = EffectMark::new(EffectMarkIcon::Lock, EffectMarkTone::Bad);
            out.text = match event {
                ReplacedEvent::Destroy {
                    regeneration: true, ..
                } => "Can\u{2019}t be regenerated".into(),
                _ => fallback("Restriction", ctx.source_name),
            };
            let objects = bound.objects();
            if let [object] = *objects {
                out.affects = viewer_object_name(ctx.txn, ctx.viewer, object);
            }
            for (_, current, handle) in set_views(&objects)? {
                out.cards.extend(current.map(|_| handle));
            }
        }
        Rule::Off {
            what: GameRule::Prevention { event },
        } => {
            out.mark = EffectMark::new(EffectMarkIcon::Bolt, EffectMarkTone::Bad);
            out.text = capital(&format!(
                "{}damage can\u{2019}t be prevented",
                damage_kind_prefix(event.kind)
            ));
            out.affects = Some("everyone".into());
            out.table = true;
        }
        Rule::AdditionalLandPlays {
            allowance: Allowance::Additional { count },
            ..
        } => {
            out.kind = VisibleEffectKind::AdditionalLandPlays;
            out.additional_land_plays = Some(count.clone());
            out.mark = EffectMark::new(EffectMarkIcon::Plus, EffectMarkTone::Good);
            let what = if *count == Quantity::from(1) {
                "an additional land".into()
            } else {
                format!("{count} additional lands")
            };
            out.text = players_text(ctx.viewer, players, &format!("may play {what}"));
            out.players = players.clone();
        }
        Rule::PlayerKeywords {
            keywords,
            protection,
            ..
        } => {
            let mut names = keywords.clone();
            if let Some(from) = protection {
                names.extend(from.clone().grant().possible_keywords());
            }
            player_keywords_effect(ctx, out, players, &names);
        }
        Rule::MaximumHandSize { change, .. } => max_hand_size_effect(ctx, out, players, change),
        Rule::SpellAbility(rule) => spell_rule_effect(ctx, out, rule, bound),
        // `Rule::admits` lets no instruction say the rest.
        _ => out.text = fallback("Rule", ctx.source_name),
    }
    Ok(())
}

/// The words for the class a rule speaks of, with whose they are when `bound`
/// says it.
fn class_named<O>(
    ctx: &ResolvedCtx<'_, O>,
    affects: Option<&Subject>,
    bound: Option<&RuleBound>,
    base: &'static str,
) -> Option<String> {
    let filter = (affects.and_then(Subject::scope))
        .and_then(Scope::filter)
        .unwrap_or_default();
    let noun = listed(&filter, base, ctx.viewer, ctx.controller)?;
    let other = match bound.and_then(|bound| bound.except) {
        Some(_) => "other ",
        None => "",
    };
    let theirs = match bound.and_then(|bound| bound.players.first()) {
        Some(player) if *player == ctx.viewer => " you control".into(),
        Some(player) => format!(" {} controls", player_name(ctx.viewer, *player)),
        None => String::new(),
    };
    Some(format!("{other}{noun}{theirs}"))
}

fn combat_effect<O>(
    ctx: &ResolvedCtx<'_, O>,
    out: &mut ResolvedBody<O>,
    affects: &Subject,
    bound: &RuleBound,
    target_view: &impl Fn(ObjectId) -> Result<(Option<ObjectId>, O), String>,
) -> Result<(), String> {
    let rules = &bound.combat;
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
    match (bound.object, affects.scope()) {
        (Some(object), _) => {
            out.text = said(false).map_or_else(unnamed, |said| capital(&said));
            (out.cards, out.affects) = ctx.one_target(object, target_view)?;
        }
        (None, _) => {
            out.table = true;
            out.affects = class_named(ctx, Some(affects), Some(bound), "creature");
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
        let face = ctx
            .txn
            .face_definition(ctx.effect.origin.face_key()?)
            .ok()?;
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
    action: &Deed,
) {
    out.kind = VisibleEffectKind::PlayerRule;
    out.mark = match action {
        Deed::Cast { .. } | Deed::PlayLand { .. } | Deed::Activate { .. } => {
            EffectMark::new(EffectMarkIcon::Ban, EffectMarkTone::Bad)
        }
        Deed::GainLife => EffectMark::new(EffectMarkIcon::Nolife, EffectMarkTone::Bad),
        Deed::WinGame => EffectMark::new(EffectMarkIcon::Close, EffectMarkTone::Bad),
        _ => EffectMark::new(EffectMarkIcon::Shield, EffectMarkTone::Good),
    };
    if let Deed::Activate {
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
    rule: &SpellRule,
    bound: &RuleBound,
) {
    let SpellRule {
        spells,
        from,
        casts,
        gives,
        ..
    } = rule;
    let next = *casts == SpellCasts::Next;
    out.mark = EffectMark::new(EffectMarkIcon::Plus, EffectMarkTone::Good);
    out.players = bound.players.clone();
    let who = player_list(ctx.viewer, &bound.players);
    out.affects = Some(who.clone());
    let yours = bound.players == [ctx.viewer];
    let casts = match bound.players.len() {
        _ if yours => "you cast".into(),
        1 => format!("{who} casts"),
        _ => format!("{who} cast"),
    };
    let caster = bound.players.first().copied().unwrap_or(ctx.controller);
    let zone = cast_zone(*from, caster, ctx.viewer);
    // The printed line that gives the ability, as the effect's own.
    let line = match gives {
        SpellRuleGift::Trigger { .. } if let Some(step) = bound.step => ctx.txn.granted_line(
            ability_layers::GrantKey::Effect {
                effect: ability_layers::GrantEffect::Resolved { id: ctx.effect.id },
                step,
                change: 0,
                inner: None,
            },
            ctx.effect.origin.face_key(),
            true,
        ),
        _ => None,
    };
    if let Some(line) = line {
        // CR 109.5: the line's "you" is its caster.
        out.text = if yours {
            line
        } else {
            format!("{who}: {line}")
        };
    } else {
        let noun = noun_seen(spells, "spell", ctx.viewer, ctx.controller);
        match noun.map(|noun| if next { noun.single() } else { noun.plural() }) {
            None => out.text = fallback("Rule", ctx.source_name),
            Some(noun) => {
                let one = |single: &str, many: &str| if next { single } else { many }.to_owned();
                let gift = match gives {
                    SpellRuleGift::CantBeCountered => "can't be countered".into(),
                    SpellRuleGift::TapPayment { keyword } => format!(
                        "{} {}",
                        one("has", "have"),
                        mtg_view::TapPayKind::from(*keyword).as_str()
                    ),
                    SpellRuleGift::Option(_) => {
                        format!("can be cast for another cost with {}", ctx.source_name)
                    }
                    SpellRuleGift::Follows { does } => match does.counters() {
                        [one] => format!(
                            "enters with {} additional {} counters",
                            one.amount
                                .as_fixed()
                                .map_or_else(String::new, ToString::to_string),
                            decision_context::counter_name(&one.counter)
                        ),
                        _ => format!("is changed by {}", ctx.source_name),
                    },
                    SpellRuleGift::Trigger { .. } => {
                        format!(
                            "{} an ability from {}",
                            one("gains", "gain"),
                            ctx.source_name
                        )
                    }
                    SpellRuleGift::AsThoughFlash { .. } => {
                        format!("can be cast as though {} flash", one("it had", "they had"))
                    }
                    SpellRuleGift::Cost(change) => {
                        let mana = change.by.mana();
                        let mana = match &bound.times {
                            Some(times) => mana.times(times).ok(),
                            None => Some(mana.clone()),
                        };
                        format!(
                            "{} {} {} to cast",
                            one("costs", "cost"),
                            mana.map(|mana| decision_context::mana_symbols(&mana))
                                .unwrap_or_default(),
                            match change.by {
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
            PlayAction::Cast => "spell",
            PlayAction::Play => "card",
        };
        listed(&permit.spell, base, ctx.viewer, ctx.controller)
            .map(|noun| format!("{subject} {noun} from {origin_str}"))
    } else {
        None
    };
    let paid = match permit.spend {
        Some(SpendAs::AnyColor) => ", spending mana as though it were any color",
        Some(SpendAs::AnyType) => ", spending mana of any type",
        None => "",
    };
    // CR 702.34a: a given keyword is more than a permission to cast.
    let keyword = (cost.as_ref()).and_then(|cost| Some(cost.keyword?.label(false).to_lowercase()));
    let perm_text = perm_text.map(|text| match &keyword {
        Some(keyword) => format!("{text} with {keyword}"),
        None => text,
    });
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
