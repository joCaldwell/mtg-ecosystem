//! What keeps a player with priority from casting cards and activating abilities.
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{identified_candidate_object, sources};
use crate::engine::{
    Action, Candidate, Decision, DecisionSource, DecisionSourceKind, EffectKey, ObjectHandle,
    ObjectId, PlayerId, RulesTxn, StackId, Viewer, Zone, casting, copiable_identity::Gained,
};
use mtg_contracts::kir::{ActivationBan, PlayerAction};
use mtg_contracts::{ActivatedAbility, CardFace, CastZone, Characteristics, FunctioningZone};
use mtg_view::StoppedCasts;

/// A card the viewer could cast from where it is, and each spell it could be cast as.
struct Held<'a> {
    handle: ObjectHandle,
    ways: Vec<Way<'a>>,
}

/// CR 601.3e: the names and values of a spell a card could be cast as.
type Way<'a> = (Vec<&'a str>, Characteristics);

/// CR 101.2, 205.4e, 601.3, 602.5, 702.61a: one row for each rule that forbids
/// `viewer` to cast a card they hold or could cast from where it is, or to
/// activate an ability of theirs, whatever else keeps them from it. A card
/// `decision` still offers to cast is in none.
pub(super) fn rows(
    txn: &RulesTxn,
    viewer: PlayerId,
    decision: &Decision<Viewer>,
) -> Result<Vec<StoppedCasts>, String> {
    let held = held(txn, viewer, decision)?;
    let mut rows = vec![];
    let restrictor = txn.stack_restrictor()?;
    let bans = txn.player_bans(viewer)?;
    let sources = match restrictor.is_some() || !bans.is_empty() || txn.may_ban_objects() {
        true => ability_sources(txn, viewer)?,
        false => vec![],
    };
    if let Some(entry) = restrictor {
        rows.push(StoppedCasts {
            cards: held.iter().map(|card| card.handle.clone()).collect(),
            abilities: sources.iter().map(|(handle, _)| handle.clone()).collect(),
            permanents: false,
            by: txn.stack_description(viewer, entry),
            text: "Split second: only mana abilities can be used".into(),
        });
    }
    let casts = |action: &PlayerAction| matches!(action, PlayerAction::Cast { .. });
    for (effect, action) in &bans {
        let made = maker(txn, effect);
        let same = || (bans.iter()).filter(|(other, _)| maker(txn, other) == made);
        // One text that forbids both is one row.
        if !casts(action) && same().any(|(_, other)| casts(other)) {
            continue;
        }
        let mut abilities = vec![];
        for (handle, id) in &sources {
            for (_, ban) in same() {
                if txn.forbids_activation(ban, *id)? && !abilities.contains(handle) {
                    abilities.push(handle.clone());
                }
            }
        }
        rows.push(made_by(
            source(txn, viewer, effect),
            stopped(&held, |(names, spell)| {
                txn.forbids_cast(viewer, action, names, spell)
            })?,
            abilities,
        ));
    }
    // CR 602.5: the rules about the permanents themselves.
    let mut banned: Vec<(EffectKey, Vec<ObjectHandle>)> = vec![];
    let mana = match txn.may_ban_objects() {
        true => mana_sources(txn, viewer, &sources)?,
        false => vec![],
    };
    let only_mana = mana.iter().map(|source| (source, true));
    for ((handle, id), only_mana) in sources.iter().map(|s| (s, false)).chain(only_mana) {
        for (effect, ban) in txn.object_activation_bans(*id)? {
            if only_mana && ban != ActivationBan::All {
                continue;
            }
            let made = maker(txn, &effect);
            match (banned.iter_mut()).find(|(other, _)| maker(txn, other) == made) {
                Some((_, abilities)) if abilities.contains(handle) => {}
                Some((_, abilities)) => abilities.push(handle.clone()),
                None => banned.push((effect, vec![handle.clone()])),
            }
        }
    }
    for (effect, mut abilities) in banned {
        abilities.sort();
        rows.push(StoppedCasts {
            permanents: true,
            ..made_by(source(txn, viewer, &effect), vec![], abilities)
        });
    }
    rows.push(StoppedCasts {
        cards: stopped(&held, |(_, spell)| txn.lacks_legend(viewer, spell))?,
        abilities: vec![],
        permanents: false,
        by: None,
        text: "Needs a legendary creature or planeswalker you control".into(),
    });
    rows.retain(|row| !row.abilities.is_empty() || !row.cards.is_empty());
    Ok(rows)
}

/// The row of the rule `by` makes, in its words.
fn made_by(
    by: Option<DecisionSource>,
    cards: Vec<ObjectHandle>,
    abilities: Vec<ObjectHandle>,
) -> StoppedCasts {
    StoppedCasts {
        cards,
        abilities,
        permanents: false,
        text: by
            .as_ref()
            .map_or_else(|| "An effect forbids this".into(), |by| by.text.clone()),
        by,
    }
}

/// The viewer's permanents, and their cards in hand and graveyard, with an
/// activated ability there that isn't a mana ability (CR 113.6, 605.1a), in
/// handle order.
fn ability_sources(
    txn: &RulesTxn,
    viewer: PlayerId,
) -> Result<Vec<(ObjectHandle, ObjectId)>, String> {
    let mut sources = vec![];
    for object in txn.state.rules.objects.values() {
        let zone = match object.zone {
            Zone::Battlefield if object.controller == viewer && object.phased_out.is_none() => {
                FunctioningZone::Battlefield
            }
            Zone::Hand { owner } if owner == viewer => FunctioningZone::Hand,
            Zone::Graveyard { owner } if owner == viewer => FunctioningZone::Graveyard,
            _ => continue,
        };
        let id = object.id;
        let there = |ability: &ActivatedAbility| ability.functioning_zone == zone;
        let mut has = (txn.copiable_definition(id)?.activated.iter()).any(there);
        for key in txn.gained_abilities(object).iter() {
            has |= matches!(key.resolve(txn)?, Gained::Activated(ability) if there(ability));
        }
        if zone == FunctioningZone::Battlefield {
            has = has && !txn.printed_abilities_lost(id)?
                || !txn.granted_activated_abilities(id)?.is_empty();
        }
        if has && identified_candidate_object(txn, viewer, id).is_some() {
            sources.push((txn.handle_for(viewer, id)?, id));
        }
    }
    // The map's order is internal.
    sources.sort();
    Ok(sources)
}

/// The viewer's other permanents, with only mana abilities.
fn mana_sources(
    txn: &RulesTxn,
    viewer: PlayerId,
    listed: &[(ObjectHandle, ObjectId)],
) -> Result<Vec<(ObjectHandle, ObjectId)>, String> {
    let mut sources = vec![];
    for object in txn.state.rules.objects.values() {
        let id = object.id;
        if object.zone == Zone::Battlefield
            && object.controller == viewer
            && object.phased_out.is_none()
            && !listed.iter().any(|(_, other)| *other == id)
            // CR 305.6: a land's types give it mana abilities too.
            && (!txn.current_mana_abilities(id)?.is_empty()
                || !txn.intrinsic_mana_colors(id)?.is_empty())
        {
            sources.push((txn.handle_for(viewer, id)?, id));
        }
    }
    sources.sort();
    Ok(sources)
}

/// The cards `forbids` leaves no way to cast.
fn stopped(
    held: &[Held<'_>],
    forbids: impl Fn(&Way<'_>) -> Result<bool, String>,
) -> Result<Vec<ObjectHandle>, String> {
    let mut cards = vec![];
    'cards: for card in held {
        for way in &card.ways {
            if !forbids(way)? {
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

/// The viewer's own nonland cards in hand and command zone, and the cards a
/// permission or their own text lets them cast from another zone, that
/// `decision` doesn't offer to cast, in handle order.
fn held<'a>(
    txn: &'a RulesTxn,
    viewer: PlayerId,
    decision: &Decision<Viewer>,
) -> Result<Vec<Held<'a>>, String> {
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
        let owned = match object.zone {
            Zone::Hand { owner } | Zone::Command { owner } | Zone::Graveyard { owner } => {
                owner == viewer
            }
            Zone::Exile => true,
            _ => false,
        };
        if !owned || identified_candidate_object(txn, viewer, object.id).is_none() {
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
fn ways<'a>(txn: &'a RulesTxn, player: PlayerId, id: ObjectId) -> Result<Vec<Way<'a>>, String> {
    let object = txn.current(id)?;
    let root = txn.card_definition(id.card)?;
    let faces = (root.faces().map(|face| (face, false)))
        .chain((root.face_down.is_some()).then_some((CardFace::Front, true)));
    let mut ways = vec![];
    // CR 702.146a: the zone that opens a back face, where one does.
    let back = (root.transformed_cast()).map(|(_, option)| &option.opens[..]);
    let own = matches!(object.zone, Zone::Hand { .. } | Zone::Command { .. });
    let graveyard = matches!(object.zone, Zone::Graveyard { .. });
    for (face, face_down) in faces {
        let opened = match (face, back) {
            (CardFace::Back, Some([_, ..])) => {
                graveyard && back.is_some_and(|zones| zones.contains(&CastZone::Graveyard))
            }
            _ if own => true,
            // CR 601.3b: its own keyword opens the graveyard, or a permission
            // the zone.
            _ => {
                !face_down
                    && (graveyard
                        && (root.face(face))
                            .is_some_and(|f| f.opening(CastZone::Graveyard).is_some())
                        || !casting::cast_permissions(txn, player, object, face)?.is_empty())
            }
        };
        if !opened {
            continue;
        }
        let definition = casting::proposal_definition(txn, ObjectId { face, ..id }, face_down)?;
        let printed = &definition.characteristics;
        if printed.has_type(mtg_contracts::CardKind::Land) {
            continue;
        }
        let values = casting::proposal_values(txn, object, face, face_down, player, printed)?;
        let names = casting::proposed_names(txn, object, face, face_down)?;
        ways.push((names, values.into_owned()));
    }
    Ok(ways)
}
