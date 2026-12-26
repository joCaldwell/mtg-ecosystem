//! Viewer-permitted object, oracle, and effect-source naming and duration helpers.
use crate::engine::{CopiableView, ObjectId, PlayerId, PlayerStatus, RulesTxn, Zone};
use mtg_contracts::kir::{Ref, Until};
use mtg_view::{VisibleDuration, VisibleEffectSource, beginning_step_label};

pub(super) fn ref_name(r: &Ref, source: &str, recipient: Option<&str>) -> Option<String> {
    match r {
        Ref::Source => Some(source.to_owned()),
        Ref::Target { slot: 0, .. } | Ref::Recipient => recipient.map(str::to_owned),
        _ => None,
    }
}

/// Display name of an object for a specific viewer (matches `live-faces.ts` `faceOf`).
pub(in crate::engine) fn viewer_object_name(
    txn: &RulesTxn,
    viewer: PlayerId,
    object_id: ObjectId,
) -> Option<String> {
    let object = txn.current(object_id).ok()?;
    if !txn.visible_to(viewer, object) {
        return None;
    }
    if object.face_down.is_some() || object.exiled_face_down.is_some() {
        return Some(if object.zone == Zone::Exile {
            "Face-down card".into()
        } else {
            "Face-down".into()
        });
    }
    let identified = txn.object_identity_visible(viewer, object);
    if !identified {
        return Some("Unidentified card".into());
    }
    if let Some(token) = txn
        .state
        .rules
        .tokens
        .get(&object.top().card)
        .filter(|t| t.is_token(object))
    {
        let copied = txn.object_copied_oracle_id(object).ok()?;
        if copied.is_none() {
            return Some(token.generated_definition().ok()?.name.clone());
        }
    }
    // CR 709.5, 707.2: a Room, or a copy of one, has its open doors' names.
    if object.zone == Zone::Battlefield {
        let values = txn.copiable_values(CopiableView::Live(object.id)).ok()?;
        if let Some(lock) = values.lock() {
            let doors = lock.names(values.definition);
            return Some(if doors.is_empty() {
                "Locked Room".into()
            } else {
                doors.join(" // ")
            });
        }
    }
    let physical = txn.physical_definition(object.top().card).ok()?;
    let copied = txn.object_copied_oracle_id(object).ok()?;
    let card_def = copied
        .as_deref()
        .and_then(|oid| txn.prepared.catalog.definition_by_oracle_id(oid))
        .unwrap_or(physical);
    let faces = txn.visible_faces(object).ok().flatten();
    let active = faces.as_ref().map(|f| match f.active_face {
        Some(mtg_view::ViewCardFace::Back) => f.back_name.as_str(),
        _ => f.front_name.as_str(),
    });
    let published_names = txn.object_names(object).unwrap_or_default();
    let card_faces: Vec<&str> = std::iter::once(card_def.name.as_str())
        .chain(card_def.back_face.as_deref().map(|b| b.name.as_str()))
        .collect();
    let face_name = if let Some(active_name) = active {
        card_faces.iter().copied().find(|&f| f == active_name)
    } else if card_faces.len() == 1 {
        Some(card_faces[0])
    } else {
        let mut matching = card_faces
            .iter()
            .copied()
            .filter(|f| published_names.contains(f));
        match (matching.next(), matching.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    };
    let Some(face_name) = face_name else {
        return Some(
            active
                .map(str::to_owned)
                .or_else(|| {
                    txn.state
                        .rules
                        .tokens
                        .get(&object.top().card)
                        .filter(|t| t.is_token(object))
                        .and_then(|t| t.generated_definition().ok().map(|d| d.name.clone()))
                })
                .unwrap_or_else(|| "Unidentified card".into()),
        );
    };
    if let Some(f) = faces
        && card_faces.len() >= 2
        && f.layout == mtg_view::ViewFaceLayout::Split
        && (f.active_face == Some(mtg_view::ViewCardFace::Fused)
            || (f.active_face.is_none() && object.zone != Zone::Stack))
    {
        return Some(card_faces.join(" // "));
    }
    Some(face_name.to_owned())
}

/// Display name of an oracle ID (matches `names.oracle(oracleId)` in `live-play.ts`).
pub(super) fn oracle_display_name(txn: &RulesTxn, oracle_id: &str) -> Option<String> {
    if oracle_id.is_empty() {
        return None;
    }
    let def = txn.prepared.catalog.definition_by_oracle_id(oracle_id)?;
    Some(match &def.back_face {
        Some(back) => format!("{} // {}", def.name, back.name),
        None => def.name.clone(),
    })
}

/// Display name of an effect's source (matches `names.source(origin).name` in `live-play.ts`).
pub(in crate::engine) fn effect_source_name<O>(
    txn: &RulesTxn,
    viewer: PlayerId,
    source_obj: Option<ObjectId>,
    origin: Option<&VisibleEffectSource<O>>,
) -> String {
    let token = origin.and_then(|origin| origin.source_name.clone());
    // CR 113.7a: the source's own card before the one that lent its ability.
    let oracle_id = match origin {
        Some(origin) if token.is_none() => {
            (origin.source_oracle_id.as_deref()).unwrap_or(&origin.oracle_id)
        }
        _ => "",
    };
    if let Some(obj_id) = source_obj
        && let Ok(object) = txn.current(obj_id)
        && txn.visible_to(viewer, object)
    {
        let same_card = if oracle_id.is_empty() {
            true
        } else {
            let copied = txn.object_copied_oracle_id(object).ok().flatten();
            let physical_oid = txn
                .state
                .rules
                .cards
                .get(&object.top().card)
                .map(|c| c.oracle_id.as_str())
                .unwrap_or("");
            let is_named_apart = copied.as_deref().is_some_and(|c| c != oracle_id)
                || (copied.is_none() && physical_oid != oracle_id);
            !is_named_apart
        };
        if same_card && let Some(name) = viewer_object_name(txn, viewer, obj_id) {
            return name;
        }
    }
    token
        .or_else(|| oracle_display_name(txn, oracle_id))
        .unwrap_or_else(|| "Unidentified card".into())
}

pub(super) fn object_hidden(txn: &RulesTxn, viewer: PlayerId, object_id: ObjectId) -> bool {
    let Ok(object) = txn.current(object_id) else {
        return true;
    };
    if !txn.visible_to(viewer, object)
        || object.face_down.is_some()
        || object.exiled_face_down.is_some()
    {
        return true;
    }
    !txn.object_identity_visible(viewer, object)
        || txn
            .state
            .rules
            .tokens
            .get(&object.top().card)
            .is_some_and(|t| t.is_token(object))
}

pub(super) fn live_players(txn: &RulesTxn) -> Vec<PlayerId> {
    txn.state
        .rules
        .players
        .iter()
        .enumerate()
        .filter(|(_, p)| p.status == PlayerStatus::Live)
        .map(|(i, _)| PlayerId(i as u8))
        .collect()
}

pub(super) fn every_player(players: &[PlayerId], live: &[PlayerId]) -> bool {
    !live.is_empty() && live.iter().all(|p| players.contains(p))
}

/// CR 611.2a, 603.7b: the end of what `player` made in turn `turn`, when a
/// point in the turn order ends it.
pub(super) fn plain_duration(
    until: &Until,
    turn: u64,
    player: PlayerId,
) -> Option<VisibleDuration> {
    Some(match until {
        Until::EndOfTurn => VisibleDuration::EndOfTurn { turn },
        Until::EndOfCombat => VisibleDuration::EndOfCombat { turn },
        Until::ControllerNextTurn => VisibleDuration::UntilTurnOf { player },
        Until::EndOfControllerNextTurn => VisibleDuration::ThroughTurnOf { player, turn },
        Until::ControllerNextStep { step } => VisibleDuration::UntilStepOf {
            player,
            step: beginning_step_label(*step),
        },
        Until::AsLongAs { .. }
        | Until::DuringNextTurn
        | Until::NextLinkedExile
        | Until::Indefinite => return None,
    })
}
