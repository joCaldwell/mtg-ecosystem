//! CR 712: which printed face of a card is up in each place, which one an
//! entry brings in, and when a permanent turns its other face up. The record
//! is `ObjectId.face` (the face it arrived with) and `Object.transforms`
//! (turns since), joined by `Object::face`.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use tokens::TokenTemplate;

/// How an entry asks for its face (`mtg_contracts::kir::EntryFace`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EnteringFace {
    #[default]
    Front,
    /// CR 712.11a: with its back face up.
    Transformed,
    /// CR 708.3: face down before it enters.
    Down(FaceDown),
}

impl EnteringFace {
    pub(super) fn down(self) -> Option<FaceDown> {
        match self {
            Self::Down(origin) => Some(origin),
            _ => None,
        }
    }
}

/// CR 712.6a, 712.8-712.11: the face `previous` has in `destination`.
/// `chosen` is the face a cast or land play named.
pub(super) fn arriving(
    prior: &RulesTxn,
    previous: &Object,
    destination: Zone,
    chosen: Option<CardFace>,
    entering: EnteringFace,
) -> Result<CardFace, String> {
    // CR 708.3: a permanent that enters face down shows no daybound.
    let down =
        entering.down().is_some() || (previous.zone == Zone::Stack && previous.face_down.is_some());
    let face = match destination {
        // CR 709.5: a Room permanent is its whole card, whichever half was cast.
        Zone::Battlefield if prior.physical_definition(previous.id.card)?.room.is_some() => {
            CardFace::Front
        }
        Zone::Battlefield if previous.zone == Zone::Stack => previous.id.face,
        Zone::Battlefield if entering == EnteringFace::Transformed => CardFace::Back,
        Zone::Battlefield | Zone::Stack => chosen.unwrap_or(CardFace::Front),
        _ => CardFace::Front,
    };
    let turned = destination == Zone::Battlefield
        && face.is_front()
        && !down
        && day_night::enters_turned(prior, previous.id.card)?;
    Ok(if turned { CardFace::Back } else { face })
}

/// CR 701.27d-e, 712.12: whether `face` of `card` can be up on a permanent.
fn stays_up(card: &Definition, face: CardFace) -> bool {
    card.face(face).is_some_and(|face| {
        !matches!(
            face.characteristics.kind,
            CardKind::Instant | CardKind::Sorcery
        )
    })
}

/// CR 712.11, 712.11a-b: `object`, a card outside the battlefield and the
/// stack, read with the face it enters with; none when it stays where it is.
pub(super) fn entrant(
    txn: &RulesTxn,
    object: ObjectId,
    entering: EnteringFace,
) -> Result<Option<ObjectId>, String> {
    let card = txn.physical_definition(object.card)?;
    let face = match entering {
        EnteringFace::Transformed if !card.transforms() => return Ok(None),
        EnteringFace::Transformed => CardFace::Back,
        EnteringFace::Front if day_night::enters_turned(txn, object.card)? => CardFace::Back,
        _ => CardFace::Front,
    };
    Ok(stays_up(card, face).then_some(ObjectId { face, ..object }))
}

/// CR 701.27: `object`'s turn count once it has turned over; none when it
/// can't, whatever a rule says of it (`held`).
pub(super) fn turned(txn: &RulesTxn, object: &Object) -> Result<Option<u32>, String> {
    let card = txn.physical_definition(object.id.card)?;
    let turns = object
        .transforms
        .checked_add(1)
        .ok_or("face change count limit")?;
    Ok((object.present_on_battlefield()
        && object.face_down.is_none()
        && card.transforms()
        && stays_up(card, state::face_after(object.id.face, turns)))
    .then_some(turns))
}

/// CR 101.2, 701.27a: whether an instruction can't turn `object` over. CR
/// 702.145b, e: only its own daybound or nightbound turns a permanent that
/// has it.
pub(super) fn held(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    Ok(day_night::bound(txn, object)?.is_some() || held_by_rule(txn, object)?)
}

/// Whether a static ability says that `object` can't transform.
pub(super) fn held_by_rule(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    use mtg_contracts::kir::StaticRule;
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.holds_faces {
        return Ok(false);
    }
    let rules = txn.static_declaration_rules_with_sources(None, |rule| {
        matches!(rule, StaticRule::CantTurnOver { .. })
    })?;
    for (source, rule) in rules {
        if let StaticRule::CantTurnOver { affects } = rule
            && txn.declaration_scope(affects, source, object)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the turns an object carries are ones it can have made.
pub(super) fn turns_admitted(txn: &RulesTxn, object: &Object) -> Result<bool, String> {
    let card = txn.physical_definition(object.id.card)?;
    Ok(object.transforms == 0
        || object.zone == Zone::Battlefield
            && object.exiled_face_down.is_none()
            && arrived_admitted(txn, object.id, true)?
            && card.transforms()
            && stays_up(card, object.face()))
}

/// Whether some game action gives `id`, a spell or (`permanent`) an object
/// of the battlefield, the face it arrived with: the one rule snapshot
/// validation reads for live rows and for a waiting ability's source. What else a row must show (its zone,
/// face-down exile, a permanent's kind) stays with them.
/// - Every card and token can enter front face up.
/// - CR 709.3, 712.8b, 716.3: a split card's chosen half, a modal
///   double-faced card's back face and an Adventure are chosen as the
///   card is cast or played.
/// - CR 702.102a: a split card with fuse cast fused (stack only).
/// - CR 702.146b, 712.8a: a transforming card cast transformed (its
///   disturb cost) is a spell, then a permanent, with its back face up.
/// - CR 712.11a: an effect can put a double-faced card onto the battlefield
///   transformed.
/// - CR 707.8a: a token copy of a double-faced permanent with its back
///   face up enters with its back face up.
pub(super) fn arrived_admitted(
    txn: &RulesTxn,
    id: ObjectId,
    permanent: bool,
) -> Result<bool, String> {
    if id.face == CardFace::Front {
        return Ok(true);
    }
    let root = txn.physical_definition(id.card)?;
    if id.face == CardFace::Fused {
        return Ok(root.fused.is_some());
    }
    Ok(
        (root.layout.selectable_back() && (!permanent || stays_up(root, CardFace::Back)))
            || root.transformed_cast().is_some()
            || (permanent && root.transforms() && stays_up(root, CardFace::Back))
            || token_admitted(txn, id),
    )
}

/// CR 707.8a: a token's part of `arrived_admitted`.
pub(super) fn token_admitted(txn: &RulesTxn, id: ObjectId) -> bool {
    id.face == CardFace::Front
        || txn.state.rules.tokens.get(&id.card).is_some_and(|token| {
            matches!(token.spec, TokenTemplate::TokenCopy { .. })
                && token
                    .definition
                    .as_ref()
                    .is_some_and(|d| d.transforms() || d.layout.prototype())
        })
}
