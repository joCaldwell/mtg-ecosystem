//! Rank linked entry and resolution choices from the chooser's deck and permitted board.
use super::definition;
use mtg_contracts::{
    CardKind, Catalog, Characteristics, Color, Definition,
    kir::{Atom, Change, Scope, StaticEffect, ValueKind},
};
use mtg_core::{
    Candidate, Decision, PermittedView, PlayerTargetEntity, Reason, Slot, Viewer, Zone, query,
};
use std::cmp::Reverse;

/// Whether `atom` compares with the answer to a choice of `what`.
fn reads(atom: &Atom, choice: ValueKind) -> bool {
    matches!(atom, Atom::Chosen { what, .. } if *what == choice)
}

/// CR 607.2d, 613.4c: only the linked choice feeds this fixed stat reduction.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn harmful_filter<'a>(source: &'a Definition, choice: ValueKind) -> Option<&'a [Atom]> {
    source.static_abilities.iter().find_map(|ability| {
        let StaticEffect::Continuous(mtg_contracts::kir::Lasting {
            hold:
                mtg_contracts::kir::Open {
                    scope: affects @ Scope::Matching { filter, .. },
                    condition: None,
                },
            changes,
        }) = &ability.effect
        else {
            return None;
        };
        // CR 301.5, 303.4: an attachment's host is one chosen permanent,
        // not a board the linked choice weakens.
        if affects.attachment().is_some()
            || filter
                .0
                .iter()
                .any(|atom| matches!(atom, Atom::AttachedTo { .. }))
        {
            return None;
        }
        let [Change::PowerToughness { power, toughness }] = changes.as_slice() else {
            return None;
        };
        let (power, toughness) = (power.as_fixed()?, toughness.as_fixed()?);
        (power <= &0.into()
            && toughness <= &0.into()
            && (power.is_negative() || toughness.is_negative())
            && filter.0.iter().any(|atom| reads(atom, choice)))
        .then_some(filter.0.as_slice())
    })
}

pub(super) fn pick<'a>(
    catalog: &Catalog,
    view: &PermittedView,
    decision: &Decision<Viewer>,
    slot: &Slot,
    own_deck: impl Iterator<Item = &'a str>,
) -> Option<u32> {
    let allowed = || {
        slot.allowed
            .iter()
            .copied()
            .filter_map(|index| Some((index, decision.candidate(index).ok()?)))
    };
    let choice = match allowed().next()?.1 {
        Candidate::Color { .. } => ValueKind::Colors,
        Candidate::CreatureType { .. } => ValueKind::CreatureType,
        _ => return None,
    };
    let subject = match &decision.reason {
        Reason::Replacement {
            affected: Some(PlayerTargetEntity::Object { object }),
        } => Some(object),
        Reason::Replacement { .. }
        | Reason::ChooseValue {
            kind: mtg_core::ChooseValueKind::CreatureType | mtg_core::ChooseValueKind::Colors,
        } => None,
        _ => return None,
    };
    let filter = subject.and_then(|subject| {
        let object = view.objects.iter().find(|o| &o.handle == subject)?;
        let printed = definition(catalog, object.values_oracle_id()).ok()?;
        let printed = match object.faces.as_ref().and_then(|f| f.active_face) {
            Some(face) => printed.face(face.into())?,
            None => printed,
        };
        harmful_filter(printed, choice)
    });
    let opponents: Vec<_> = filter
        .into_iter()
        .flat_map(|filter| {
            view.objects.iter().filter_map(move |o| {
                if o.zone != Zone::Battlefield || o.phased_out || o.controller == view.viewer {
                    return None;
                }
                let facts = query::in_view(view, o);
                let affected = filter
                    .iter()
                    .filter(|atom| !reads(atom, choice))
                    .all(|atom| query::matches_atom(&facts, view.viewer.into(), atom).is_yes());
                o.characteristics.as_ref().filter(|_| affected)
            })
        })
        .collect();
    let deck: Vec<_> = own_deck
        .filter_map(|id| definition(catalog, id).ok())
        .map(Definition::card_characteristics)
        .collect();
    // A resolving type count can use the current board to break deck ties,
    // including when a view-only caller has no original roster.
    let controlled_creatures: Vec<_> = view
        .objects
        .iter()
        .filter(|object| {
            matches!(
                decision.reason,
                Reason::ChooseValue {
                    kind: mtg_core::ChooseValueKind::CreatureType
                }
            ) && object.zone == Zone::Battlefield
                && object.controller == view.viewer
                && !object.phased_out
        })
        .filter_map(|object| object.characteristics.as_ref())
        .collect();
    let rank = |hits, own: usize| {
        // A missing source or unclassified effect defaults to the deck's
        // most common value. For a known shrink, prioritize opposing hits
        // and then the least represented value in the chooser's deck.
        (
            hits,
            if filter.is_some() {
                usize::MAX - own
            } else {
                own
            },
        )
    };
    match choice {
        ValueKind::CreatureType => allowed()
            .filter_map(|(index, candidate)| {
                let Candidate::CreatureType { kind } = candidate else {
                    return None;
                };
                let name = kind.as_str();
                let matches =
                    |c: &Characteristics| c.has_type(CardKind::Creature) && c.has_subtype(name);
                let matches_vis = |c: &mtg_core::VisibleCharacteristics| {
                    c.has_type(CardKind::Creature) && c.has_subtype(name)
                };
                let hits = opponents.iter().filter(|c| matches_vis(c)).count();
                let own = deck.iter().filter(|c| matches(c)).count();
                let controlled = controlled_creatures
                    .iter()
                    .filter(|c| matches_vis(c))
                    .count();
                Some((rank(hits, own), controlled, Reverse(name), index))
            })
            .max()
            .map(|(_, _, _, index)| index),
        ValueKind::Colors => {
            let commander_colors = view
                .commanders
                .iter()
                .filter(|c| c.history.owner == view.viewer)
                .flat_map(|c| c.history.color_identity.iter().copied());
            let identity = Characteristics::devotion_color_mask(commander_colors);
            allowed()
                .filter_map(|(index, candidate)| {
                    let Candidate::Color { color } = candidate else {
                        return None;
                    };
                    if *color == Color::C {
                        return None;
                    }
                    let mask = Characteristics::devotion_color_mask([*color]);
                    let hits = opponents
                        .iter()
                        .filter(|c| c.colors.contains(color))
                        .count();
                    let pips: usize = deck.iter().map(|c| c.devotion_symbols(&[*color])).sum();
                    // Commander's identity breaks pip ties, including when a
                    // view-only caller has no deck roster.
                    let in_identity = identity & mask != 0;
                    let prefer_identity = in_identity != filter.is_some();
                    Some((rank(hits, pips), prefer_identity, Reverse(*color), index))
                })
                .max()
                .map(|(_, _, _, index)| index)
        }
        _ => unreachable!("only linked color and creature-type choices are ranked"),
    }
}
