//! Continuous effect change wording, marks, and unmet keyword reporting.
use crate::engine::effects::{EffectKey, ResolvedChange, ResolvedEffectKind};
use crate::engine::{ObjectHandle, ObjectId, PlayerId, RulesTxn, Zone, attachments};
use mtg_contracts::kir::nouns::{self, capital};
use mtg_contracts::kir::{Change, ChangeOp, Pred, SubtypeFamily};
use mtg_contracts::{Color, Keyword, Quantity};
use mtg_view::{EffectMark, EffectMarkIcon, EffectMarkTone, VisibleUnmet, keyword_name};

use super::becomes::changes_text;
use super::names::{effect_source_name, viewer_object_name};
use super::phrases::{controls, granted_keywords, list, player_name, protection_text, signed};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChangeDir {
    Up,
    Down,
    Control,
    Other,
}

fn change_direction(change: &ResolvedChange) -> ChangeDir {
    match change {
        ResolvedChange::PowerToughness { deltas } => {
            let mut only: Option<ChangeDir> = None;
            for d in deltas {
                let zero = Quantity::zero();
                let mut sum = d.power.clone();
                sum.add(&d.toughness);
                let dir = if d.power >= zero && d.toughness >= zero && sum > zero {
                    ChangeDir::Up
                } else if d.power <= zero && d.toughness <= zero && sum < zero {
                    ChangeDir::Down
                } else {
                    ChangeDir::Other
                };
                match only {
                    None => only = Some(dir),
                    Some(prev) if prev == dir => {}
                    Some(_) => return ChangeDir::Other,
                }
            }
            only.unwrap_or(ChangeDir::Other)
        }
        ResolvedChange::Protection { .. } | ResolvedChange::GrantAbility { .. } => ChangeDir::Up,
        ResolvedChange::AddKeywords { keywords } => {
            if keywords.is_empty() {
                ChangeDir::Other
            } else {
                ChangeDir::Up
            }
        }
        ResolvedChange::RemoveKeywords { .. }
        | ResolvedChange::ForbidKeywords { .. }
        | ResolvedChange::RemoveAllAbilities => ChangeDir::Down,
        ResolvedChange::Controller { .. }
        | ResolvedChange::Owners
        | ResolvedChange::Exchange { .. } => ChangeDir::Control,
        _ => ChangeDir::Other,
    }
}

pub(super) fn continuous_mark(changes: &[ResolvedChange]) -> EffectMark {
    let mut only: Option<ChangeDir> = None;
    for ch in changes {
        let d = change_direction(ch);
        match only {
            None => only = Some(d),
            Some(prev) if prev == d => {}
            Some(_) => return EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Neutral),
        }
    }
    match only {
        Some(ChangeDir::Up) => EffectMark::new(EffectMarkIcon::Up, EffectMarkTone::Good),
        Some(ChangeDir::Down) => EffectMark::new(EffectMarkIcon::Down, EffectMarkTone::Bad),
        Some(ChangeDir::Control) => EffectMark::new(EffectMarkIcon::Link, EffectMarkTone::Accent),
        _ => EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Neutral),
    }
}

/// What a choice between continuous effects offers as one option.
pub(in crate::engine) fn option_text(
    viewer: PlayerId,
    changes: &[ResolvedChange],
) -> Option<String> {
    changes_text(viewer, changes, false, &[], |_, _| None)
}

/// The words for the colors a change sets or adds.
pub(super) fn color_words(op: ChangeOp, colors: &[Color]) -> Option<Vec<String>> {
    match colors {
        [] | [Color::C] => (op == ChangeOp::Set).then(|| vec![Color::C.word().into()]),
        colors if colors.contains(&Color::C) => None,
        colors => Some(colors.iter().map(|&c| c.word().into()).collect()),
    }
}

pub(super) fn change_text(
    change: &ResolvedChange,
    viewer: PlayerId,
    all: &[ResolvedChange],
    plural: bool,
    target_names: &[Option<String>],
) -> Option<String> {
    let verb = |one: &'static str, many: &'static str| if plural { many } else { one };
    let has = verb("has", "have");
    match change {
        ResolvedChange::PowerToughness { deltas } => {
            let pairs: Vec<String> = deltas
                .iter()
                .map(|d| format!("{}/{}", signed(&d.power), signed(&d.toughness)))
                .collect();
            if let Some(first) = pairs.first()
                && pairs.iter().all(|p| p == first)
            {
                return Some(first.clone());
            }
            let shown: Vec<String> = target_names
                .iter()
                .zip(&pairs)
                .filter_map(|(name, pair)| name.as_ref().map(|n| format!("{n} {pair}")))
                .collect();
            (!shown.is_empty()).then(|| shown.join(", "))
        }
        ResolvedChange::SetPowerToughness { power, toughness } => match (power, toughness) {
            (Some(p), Some(t)) => Some(format!("{has} base power and toughness {p}/{t}")),
            (Some(p), None) => Some(format!("{has} base power {p}")),
            (None, Some(t)) => Some(format!("{has} base toughness {t}")),
            (None, None) => None,
        },
        ResolvedChange::SwitchPowerToughness => Some("power and toughness switched".into()),
        ResolvedChange::Protection { qualities } => Some(format!(
            "{} {}",
            verb("gains", "gain"),
            protection_text(qualities)
        )),
        ResolvedChange::AddKeywords { keywords } => (!keywords.is_empty()).then(|| {
            format!(
                "{} {}",
                verb("gains", "gain"),
                list(&granted_keywords(keywords))
            )
        }),
        ResolvedChange::RemoveKeywords { keywords } => (!keywords.is_empty()).then(|| {
            let words: Vec<String> = keywords.iter().copied().map(keyword_name).collect();
            format!("{} {}", verb("loses", "lose"), list(&words))
        }),
        ResolvedChange::ForbidKeywords { keywords } => (!keywords.is_empty()).then(|| {
            let words: Vec<String> = keywords.iter().copied().map(keyword_name).collect();
            format!("can\u{2019}t have {}", nouns::alternatives(&words))
        }),
        ResolvedChange::GrantAbility { .. } => {
            Some(format!("{} an ability", verb("gains", "gain")))
        }
        ResolvedChange::RemoveAllAbilities => {
            let other = (all.iter().skip_while(|c| *c != change)).any(|c| {
                matches!(
                    c,
                    ResolvedChange::AddKeywords { .. }
                        | ResolvedChange::Protection { .. }
                        | ResolvedChange::GrantAbility { .. }
                )
            });
            Some(format!(
                "{} all {}abilities",
                verb("loses", "lose"),
                if other { "other " } else { "" }
            ))
        }
        ResolvedChange::Colors { op, colors } => {
            let does = match op {
                ChangeOp::Add => verb("is also", "are also"),
                ChangeOp::Set => verb("becomes", "become"),
            };
            Some(format!("{does} {}", list(&color_words(*op, colors)?)))
        }
        ResolvedChange::Types { types } => type_text(types, plural),
        ResolvedChange::Controller { player } => Some(if *player == viewer {
            "under your control".into()
        } else {
            format!("controlled by {}", player_name(viewer, *player))
        }),
        // CR 701.12b: the viewer's new card first, then by seat.
        ResolvedChange::Exchange { controllers } => {
            let mut given: Vec<(PlayerId, &String)> = (controllers.iter().zip(target_names))
                .filter_map(|(&player, name)| Some((player, name.as_ref()?)))
                .collect();
            given.sort_by_key(|(player, _)| (*player != viewer, player.0));
            let shown: Vec<String> = (given.iter())
                .map(|(player, name)| format!("{} {name}", controls(viewer, *player)))
                .collect();
            (!shown.is_empty()).then(|| shown.join(", "))
        }
        ResolvedChange::Owners => {
            Some(verb("under its owner's control", "under their owners' control").into())
        }
    }
}

/// What a layer-4 change outside the phrase for what a card becomes does.
fn type_text(change: &Change, plural: bool) -> Option<String> {
    let verb = |singular: &'static str, many: &'static str| if plural { many } else { singular };
    match change {
        Change::AddSupertype { supertype } => {
            Some(format!("{} {}", verb("is", "are"), supertype.word()))
        }
        Change::RemoveSupertype { supertype } => Some(format!(
            "{} {}",
            verb("isn\u{2019}t", "aren\u{2019}t"),
            supertype.word()
        )),
        Change::RemoveCardTypes { kinds } => {
            let words: Vec<String> = kinds.iter().map(|&k| nouns::kind_word(k).into()).collect();
            (!words.is_empty()).then(|| format!("no longer {}", list(&words)))
        }
        Change::Subtypes {
            op: ChangeOp::Set,
            family: SubtypeFamily::Creature,
            subtypes,
        } => (subtypes.listed()?.is_empty())
            .then(|| format!("{} all creature types", verb("loses", "lose"))),
        Change::AllCreatureTypes => Some(format!("{} all creature types", verb("has", "have"))),
        _ => None,
    }
}

/// Port of `unmetKeywords` in `live-effects.ts`.
pub(super) fn compute_unmet_keywords<O: Clone + PartialEq>(
    txn: &RulesTxn,
    viewer: PlayerId,
    changes: &[ResolvedChange],
    live_members: &[(ObjectId, O)],
) -> Result<(Option<String>, Vec<VisibleUnmet<O>>), String> {
    let mut given: Vec<Keyword> = changes
        .iter()
        .flat_map(|c| match c {
            ResolvedChange::AddKeywords { keywords } => keywords.as_slice(),
            _ => &[],
        })
        .cloned()
        .collect();
    let qualities: Vec<&Pred> = changes
        .iter()
        .flat_map(|c| match c {
            ResolvedChange::Protection { qualities } => qualities
                .iter()
                .filter(|q| {
                    if let Some(k) = mtg_contracts::kir::ProtectionFrom::keyword(q) {
                        given.push(k.into());
                        false
                    } else {
                        true
                    }
                })
                .collect(),
            _ => vec![],
        })
        .collect();
    if given.is_empty() && qualities.is_empty() {
        return Ok((None, vec![]));
    }
    // Preserve insertion order of distinct `text` keys (matching JS Map).
    let mut says: Vec<(String, Vec<(ObjectId, O)>)> = Vec::new();
    let mut push_say = |text: String, pair: (ObjectId, O)| {
        if let Some((_, list)) = says.iter_mut().find(|(t, _)| *t == text) {
            list.push(pair);
        } else {
            says.push((text, vec![pair]));
        }
    };

    if !given.is_empty() {
        for (oid, handle) in live_members {
            let Ok(obj) = txn.current(*oid) else { continue };
            if obj.zone != Zone::Battlefield || obj.phased_out.is_some() {
                continue;
            }
            let held = attachments::current_abilities::<Keyword>(txn, *oid, None)?;
            let missing: Vec<Keyword> = given
                .iter()
                .filter(|kw| !held.keywords.contains(kw))
                .cloned()
                .collect();
            if missing.is_empty() {
                continue;
            }
            let mut causes: Vec<String> = Vec::new();
            for other in &txn.state.rules.effects {
                if let ResolvedEffectKind::Continuous {
                    targets,
                    changes: other_changes,
                    ..
                } = &other.kind
                    && targets.contains(oid)
                    && other_changes.iter().any(|c| {
                        matches!(c, ResolvedChange::ForbidKeywords { keywords } if missing.iter().all(|kw| keywords.iter().any(|k| kw.name.counts_as(*k))))
                    })
                {
                    let other_src = txn
                        .effect_origin_view::<ObjectHandle>(viewer, &EffectKey::Resolved { id: other.id })
                        .ok();
                    let name = effect_source_name(
                        txn,
                        viewer,
                        other.origin.source.filter(|&s|txn.current(s).is_ok()),
                        other_src.as_ref(),
                    );
                    if !causes.contains(&name) {
                        causes.push(name);
                    }
                }
            }
            let cause_suffix = if causes.is_empty() {
                String::new()
            } else {
                format!(" ({})", list(&causes))
            };
            let text = format!(
                "no {} now{cause_suffix}",
                nouns::alternatives(&granted_keywords(&missing))
            );
            push_say(text, (*oid, handle.clone()));
        }
    }

    if !qualities.is_empty() {
        for (oid, handle) in live_members {
            let Ok(obj) = txn.current(*oid) else { continue };
            if obj.zone != Zone::Battlefield || obj.phased_out.is_some() || obj.face_down.is_some()
            {
                continue;
            }
            let held = attachments::current_abilities::<Keyword>(txn, *oid, None)?;
            let missing: Vec<Pred> = qualities
                .iter()
                .filter(|q| !held.qualities.contains(q))
                .map(|q| (*q).clone())
                .collect();
            if missing.is_empty() {
                continue;
            }
            let text = format!("no {} now", protection_text(&missing));
            push_say(text, (*oid, handle.clone()));
        }
    }

    if says.is_empty() {
        return Ok((None, vec![]));
    }

    let lines: Vec<String> = says
        .iter()
        .map(|(text, on)| {
            if on.len() == live_members.len() {
                capital(text)
            } else if on.len() == 1 {
                format!(
                    "{}: {text}",
                    viewer_object_name(txn, viewer, on[0].0).unwrap_or_default()
                )
            } else {
                format!("{} permanents: {text}", on.len())
            }
        })
        .collect();

    let mut unmet_on = Vec::new();
    for (oid, handle) in live_members {
        let own_texts: Vec<&str> = says
            .iter()
            .filter(|(_, on)| on.iter().any(|(id, _)| id == oid))
            .map(|(t, _)| t.as_str())
            .collect();
        if !own_texts.is_empty() {
            unmet_on.push(VisibleUnmet {
                object: handle.clone(),
                text: capital(&own_texts.join("; ")),
            });
        }
    }

    Ok((Some(lines.join("; ")), unmet_on))
}
