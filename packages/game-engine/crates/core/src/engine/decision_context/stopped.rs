//! What keeps a player with priority from casting the cards they hold.
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{identified_candidate_object, sources};
use crate::engine::{
    Action, Candidate, Decision, DecisionSource, DecisionSourceKind, EffectKey, ObjectHandle,
    ObjectId, PlayerId, RulesTxn, StackId, Viewer, Zone, casting,
};
use mtg_contracts::kir::PlayerAction;
use mtg_contracts::{CardFace, Characteristics};
use mtg_view::StoppedCasts;

/// A card the viewer holds, and each spell it could be cast as.
struct Held {
    handle: ObjectHandle,
    ways: Vec<Characteristics>,
}

/// CR 101.2, 205.4e, 601.3, 702.61a: one row for each rule that forbids
/// `viewer` to cast a card in their hand or command zone, whatever else keeps
/// it from being cast. A card `decision` still offers to cast is in none.
pub(super) fn rows(
    txn: &RulesTxn,
    viewer: PlayerId,
    decision: &Decision<Viewer>,
) -> Result<Vec<StoppedCasts>, String> {
    let held = held(txn, viewer, decision)?;
    let mut rows = vec![];
    if let Some(entry) = txn.stack_restrictor()? {
        rows.push(StoppedCasts {
            cards: held.iter().map(|card| card.handle.clone()).collect(),
            abilities: true,
            by: txn.stack_description(viewer, entry),
            text: "Split second: only mana abilities can be used".into(),
        });
    }
    let bans = txn.player_bans(viewer)?;
    for (effect, action) in &bans {
        if !matches!(action, PlayerAction::Cast { .. }) {
            continue;
        }
        let by = source(txn, viewer, effect);
        rows.push(StoppedCasts {
            cards: stopped(&held, |spell| txn.forbids_cast(viewer, action, spell))?,
            abilities: bans.iter().any(|(other, action)| {
                matches!(action, PlayerAction::Activate { sources: None, .. })
                    && maker(txn, other) == maker(txn, effect)
            }),
            text: by.as_ref().map_or_else(
                || "An effect forbids casting this".into(),
                |by| by.text.clone(),
            ),
            by,
        });
    }
    rows.push(StoppedCasts {
        cards: stopped(&held, |spell| txn.lacks_legend(viewer, spell))?,
        abilities: false,
        by: None,
        text: "Needs a legendary creature or planeswalker you control".into(),
    });
    rows.retain(|row| row.abilities || !row.cards.is_empty());
    Ok(rows)
}

/// The cards `forbids` leaves no way to cast.
fn stopped(
    held: &[Held],
    forbids: impl Fn(&Characteristics) -> Result<bool, String>,
) -> Result<Vec<ObjectHandle>, String> {
    let mut cards = vec![];
    'cards: for card in held {
        for spell in &card.ways {
            if !forbids(spell)? {
                continue 'cards;
            }
        }
        cards.push(card.handle.clone());
    }
    Ok(cards)
}

/// CR 611.2, 611.3: the object whose text makes the rule `effect`, and for a
/// resolved one which part of the text: one sentence can make several.
fn maker(txn: &RulesTxn, effect: &EffectKey) -> Option<(ObjectId, Option<(StackId, u32)>)> {
    match effect {
        EffectKey::StaticAbility { source, .. } => Some((*source, None)),
        EffectKey::Resolved { id } => {
            let effect = txn.state.rules.effects.iter().find(|e| e.id == *id)?;
            let origin = &effect.origin;
            Some((origin.source, Some((origin.stack_id, origin.source_block))))
        }
        _ => None,
    }
}

/// What the rule `effect` makes comes from, by its own words where the card
/// has a line for them.
fn source(txn: &RulesTxn, viewer: PlayerId, effect: &EffectKey) -> Option<DecisionSource> {
    sources::effect_candidate_source(txn, viewer, effect).or_else(|| match effect {
        EffectKey::StaticAbility { source, .. } => {
            txn.described_source(viewer, *source, DecisionSourceKind::Effect, None)
        }
        _ => txn.effect_decision_context(viewer, effect)?.source,
    })
}

/// The viewer's own nonland cards in hand and command zone that `decision`
/// doesn't offer to cast, in handle order.
fn held(
    txn: &RulesTxn,
    viewer: PlayerId,
    decision: &Decision<Viewer>,
) -> Result<Vec<Held>, String> {
    let offered = |handle: &ObjectHandle| {
        decision.candidates.iter().any(|candidate| {
            matches!(candidate, Candidate::Action {
                action: Action::Cast { card }
                    | Action::CastBackFace { card }
                    | Action::CastFused { card }
                    | Action::CastFaceDown { card }
                    | Action::CastGranted { card, .. },
            } if card == handle)
        })
    };
    let mut held = vec![];
    for object in txn.state.rules.objects.values() {
        if !matches!(object.zone, Zone::Hand { owner } | Zone::Command { owner } if owner == viewer)
            || identified_candidate_object(txn, viewer, object.id).is_none()
        {
            continue;
        }
        let handle = txn.handle_for(viewer, object.id)?;
        let ways = ways(txn, viewer, object.id)?;
        if !ways.is_empty() && !offered(&handle) {
            held.push(Held { handle, ways });
        }
    }
    // The map's order is internal.
    held.sort_by(|a, b| a.handle.cmp(&b.handle));
    Ok(held)
}

/// CR 601.3e, 708.4: the values of each spell `id` could be cast as.
fn ways(txn: &RulesTxn, player: PlayerId, id: ObjectId) -> Result<Vec<Characteristics>, String> {
    let object = txn.current(id)?;
    let root = txn.card_definition(id.card)?;
    let faces = (root.faces().map(|face| (face, false)))
        .chain((root.face_down.is_some()).then_some((CardFace::Front, true)));
    let mut ways = vec![];
    // CR 702.146a: a back face only another zone opens isn't cast from here.
    let elsewhere = (root.transformed_cast()).is_some_and(|(_, option)| !option.opens.is_empty());
    for (face, face_down) in faces {
        if elsewhere && face == CardFace::Back {
            continue;
        }
        let definition = casting::proposal_definition(txn, ObjectId { face, ..id }, face_down)?;
        let printed = &definition.characteristics;
        if printed.has_type(mtg_contracts::CardKind::Land) {
            continue;
        }
        let values = casting::proposal_values(txn, object, face, face_down, player, printed)?;
        ways.push(values.into_owned());
    }
    Ok(ways)
}
