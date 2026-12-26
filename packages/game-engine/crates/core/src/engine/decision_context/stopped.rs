//! What keeps a player with priority from casting cards and activating abilities.
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{identified_candidate_object, sources};
use crate::engine::{
    Action, Candidate, CardId, Decision, DecisionSource, DecisionSourceKind, EffectKey, Object,
    ObjectHandle, ObjectId, PlayerId, RulesTxn, StackId, Viewer, Zone, casting,
    copiable_identity::Gained,
};
use mtg_contracts::kir::Deed;
use mtg_contracts::{ActivatedAbility, CardFace, CastZone, Characteristics, FunctioningZone};
use mtg_view::{StoppedCasts, VisibleActivationBan};

/// The text of a rule its source has no line for.
const UNWORDED: &str = "An effect forbids this";

/// A card the viewer could cast from where it is, and each spell it could be cast as.
struct Held<'a> {
    handle: ObjectHandle,
    zone: Zone,
    ways: Vec<Way<'a>>,
}

/// CR 601.3e: the names and values of a spell a card could be cast as.
type Way<'a> = (Vec<&'a str>, Characteristics);

/// CR 101.2, 205.4e, 601.3, 602.5, 702.61a: one row for each rule that forbids
/// `viewer` to cast a card they hold or could cast from where it is, or to
/// activate an ability of theirs, whatever else keeps them from it. A card
/// `decision` still offers to cast is in none. A rule about the permanents
/// themselves is only on them (`VisibleObject::activation_bans`).
pub(super) fn rows(
    txn: &RulesTxn,
    viewer: PlayerId,
    decision: &Decision<Viewer>,
) -> Result<Vec<StoppedCasts>, String> {
    let held = held(txn, viewer, decision)?;
    let mut rows = vec![];
    let restrictor = txn.stack_restrictor()?;
    let bans = txn.player_bans(viewer, None)?;
    let sources = match restrictor.is_some() || !bans.is_empty() {
        true => ability_sources(txn, viewer)?,
        false => vec![],
    };
    if let Some(entry) = restrictor {
        rows.push(StoppedCasts {
            cards: held.iter().map(|card| card.handle.clone()).collect(),
            abilities: sources.iter().map(|(handle, _)| handle.clone()).collect(),
            by: txn.stack_description(viewer, entry),
            text: "Split second: only mana abilities can be used".into(),
        });
    }
    let casts = |action: &Deed| matches!(action, Deed::Cast { .. });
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
                if !abilities.contains(handle) && txn.forbids_activation(ban, *id, None)?.is_some()
                {
                    abilities.push(handle.clone());
                }
            }
        }
        rows.push(made_by(
            source(txn, viewer, effect),
            stopped(&held, |zone, (names, spell)| {
                txn.forbids_cast((viewer, zone), action, names, spell)
            })?,
            abilities,
        ));
    }
    rows.push(StoppedCasts {
        cards: stopped(&held, |_, (_, spell)| txn.lacks_legend(viewer, spell))?,
        abilities: vec![],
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
        text: by
            .as_ref()
            .map_or_else(|| UNWORDED.into(), |by| by.text.clone()),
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
        if has_activated(txn, object, zone)?
            && identified_candidate_object(txn, viewer, id).is_some()
        {
            sources.push((txn.handle_for(viewer, id)?, id));
        }
    }
    // The map's order is internal.
    sources.sort();
    Ok(sources)
}

/// CR 113.6, 605.1a: whether `object` has an activated ability that functions
/// in `zone` and isn't a mana ability.
fn has_activated(txn: &RulesTxn, object: &Object, zone: FunctioningZone) -> Result<bool, String> {
    let id = object.id;
    let there = |ability: &ActivatedAbility| ability.functioning_zone == zone;
    let mut has = (txn.copiable_definition(id)?.activated.iter()).any(there);
    for key in txn.gained_abilities(object).iter() {
        has |= matches!(key.resolve(txn)?, Gained::Activated(ability) if there(ability));
    }
    if zone == FunctioningZone::Battlefield {
        has &= !txn.printed_abilities_lost(id)?;
    }
    has |= (txn.granted_activated_abilities(id)?.iter()).any(|(_, ability)| there(ability));
    Ok(has)
}

/// CR 602.5, 101.2: each rule that forbids activating an ability the permanent
/// `id` has, for the one player who can activate it: the rules about it and
/// those about its controller. Published per object, so it holds only while
/// no ability of a battlefield permanent can be activated by another player
/// (CR 602.2): the compiler rejects an activation `permission` ("any player
/// may activate"), and every activation check requires the controller.
/// Admitting that permission first publishes these per activator. An object
/// off the battlefield has none.
pub(super) fn activation_bans(
    txn: &RulesTxn,
    id: ObjectId,
    statics: Option<&[CardId]>,
) -> Result<Vec<VisibleActivationBan>, String> {
    let Ok(object) = txn.current(id) else {
        return Ok(vec![]);
    };
    if !object.present_on_battlefield() {
        return Ok(vec![]);
    }
    let mut bans = txn.object_activation_bans(id, statics)?;
    for (effect, action) in txn.player_bans(object.controller, statics)? {
        if let Some(ban) = txn.forbids_activation(&action, id, statics)? {
            bans.push((effect, ban));
        }
    }
    if bans.is_empty() {
        return Ok(vec![]);
    }
    let nonmana = has_activated(txn, object, FunctioningZone::Battlefield)?;
    // CR 305.6: a land's types give it mana abilities too.
    let mana =
        !txn.current_mana_abilities(id)?.is_empty() || !txn.intrinsic_mana_colors(id)?.is_empty();
    let mut rows: Vec<VisibleActivationBan> = vec![];
    for (effect, abilities) in bans {
        if !nonmana && !(mana && abilities.covers(true)) {
            continue;
        }
        let name = maker_name(txn, &effect)?;
        let text = sources::effect_line(txn, &effect).unwrap_or_else(|| UNWORDED.into());
        match (rows.iter_mut()).find(|row| row.name == name && row.text == text) {
            Some(row) => row.abilities = row.abilities.max(abilities),
            None => rows.push(VisibleActivationBan {
                name,
                text,
                abilities,
            }),
        }
    }
    Ok(rows)
}

/// CR 113.7a, 708.2: the name of the source of the rule `effect` makes; none
/// while it is face down.
fn maker_name(txn: &RulesTxn, effect: &EffectKey) -> Result<Option<String>, String> {
    Ok(match effect {
        EffectKey::StaticAbility { ability } => match ability.source.object() {
            Some(source) => {
                let names = txn.object_names(txn.current(source)?)?;
                names.first().map(|name| (*name).to_owned())
            }
            None => None,
        },
        EffectKey::Resolved { id } => {
            let (effect, _) = txn.effect_row(*id).ok_or("missing ban effect")?;
            let origin = &effect.origin;
            if origin.source.is_none_or(|s| txn.is_face_down(s)) {
                return Ok(None);
            }
            let key = origin
                .own_key
                .or(origin.source_key.face())
                .ok_or("missing ban source")?;
            Some(txn.face_definition(key)?.name.clone())
        }
        _ => None,
    })
}

/// The cards `forbids` leaves no way to cast.
fn stopped(
    held: &[Held<'_>],
    forbids: impl Fn(Zone, &Way<'_>) -> Result<bool, String>,
) -> Result<Vec<ObjectHandle>, String> {
    let mut cards = vec![];
    'cards: for card in held {
        for way in &card.ways {
            if !forbids(card.zone, way)? {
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
        EffectKey::StaticAbility { ability } => Some((ability.source.object()?, None)),
        EffectKey::Resolved { id } => {
            let effect = txn.state.rules.effects.iter().find(|e| e.id == *id)?;
            let origin = &effect.origin;
            Some((origin.source?, Some((origin.stack_id, origin.source_block))))
        }
        _ => None,
    }
}

/// What the rule `effect` makes comes from, by its own words where the card
/// has a line for them.
fn source(txn: &RulesTxn, viewer: PlayerId, effect: &EffectKey) -> Option<DecisionSource> {
    sources::effect_candidate_source(txn, viewer, effect).or_else(|| match effect {
        EffectKey::StaticAbility { ability } => {
            let source = ability.source.object()?;
            txn.described_source(viewer, source, DecisionSourceKind::Effect, None)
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
                    | Action::CastFaceDown { card, .. }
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
            held.push(Held {
                handle,
                zone: object.zone,
                ways,
            });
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
