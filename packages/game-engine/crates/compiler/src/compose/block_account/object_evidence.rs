use super::{AbilityPaths, ast};
use ast::{Cost, Effect, ObjectRef, Trigger};

#[derive(Clone, Copy)]
pub(super) enum Reference<'a> {
    Source,
    Object(&'a ObjectRef),
    EntryObject,
    Recipient,
}

pub(super) fn reference<'a>(paths: &AbilityPaths<'a>, path: &str) -> Option<Reference<'a>> {
    use ast::AbilityNode;
    match paths.node(path)? {
        AbilityNode::Object(ObjectRef::This(_) | ObjectRef::SelfObject(_))
        | AbilityNode::CastRestrictionObject(_)
        | AbilityNode::PregameChoiceObject(_)
        | AbilityNode::PaymentRestrictionObject(_)
        | AbilityNode::UnanimousChoiceSource(_) => Some(Reference::Source),
        AbilityNode::Object(object) => Some(Reference::Object(object)),
        AbilityNode::EntryObject(_) => Some(Reference::EntryObject),
        AbilityNode::AbilityRecipient(_) | AbilityNode::CastKeywordRecipient(_) => {
            Some(Reference::Recipient)
        }
        _ => None,
    }
}

pub(super) fn evaluated(what: &ObjectRef) -> bool {
    matches!(
        what,
        ObjectRef::All(_)
            | ObjectRef::CardExtractionGroup(_)
            | ObjectRef::Commander(_)
            | ObjectRef::Each(_)
            | ObjectRef::Filter(_)
            | ObjectRef::FromPool(_)
            | ObjectRef::LibraryCards(_)
            | ObjectRef::ZoneCards(_)
    )
}

pub(super) fn selects_sacrifice(cost: Option<&Cost>, effect: Option<&Effect>) -> bool {
    match (cost, effect) {
        (Some(Cost::Sacrifice(cost)), _) => evaluated(&cost.what),
        (_, Some(Effect::Sacrifice(effect))) => evaluated(&effect.what),
        _ => false,
    }
}

fn is_source(what: &ObjectRef) -> bool {
    matches!(what, ObjectRef::This(_) | ObjectRef::SelfObject(_))
}

fn discards_source(what: &ast::CostDiscardWhat) -> bool {
    matches!(what, ast::CostDiscardWhat::ObjectRef(what) if is_source(what))
}

pub(super) fn cost_moves_source(cost: &Cost) -> bool {
    match cost {
        Cost::Sacrifice(cost) => is_source(&cost.what),
        Cost::Exile(cost) => is_source(&cost.what),
        Cost::MoveZone(cost) => is_source(&cost.what),
        Cost::Discard(cost) => discards_source(&cost.what),
        _ => false,
    }
}

fn effect_moves_source(effect: &Effect) -> bool {
    match effect {
        Effect::Destroy(effect) => is_source(&effect.what),
        Effect::Exile(effect) => is_source(&effect.what),
        Effect::MoveZone(effect) => is_source(&effect.what),
        Effect::ReturnToHand(effect) => is_source(&effect.what),
        Effect::Sacrifice(effect) => is_source(&effect.what),
        Effect::Discard(effect) => discards_source(&effect.what),
        Effect::Variant37(effect) => {
            effect.effect == ast::EffectVariant37Effect::PhaseOut && is_source(&effect.what)
        }
        _ => false,
    }
}

pub(super) fn departure(trigger: &Trigger) -> bool {
    let what = match trigger {
        Trigger::AnyOf(trigger) => return trigger.events.iter().any(departure),
        Trigger::Dies(trigger) => &trigger.what,
        Trigger::Leaves(trigger) => &trigger.what,
        Trigger::LeavesZone(trigger) => &trigger.what,
        Trigger::PutIntoGraveyard(trigger) => &trigger.what,
        Trigger::PutIntoZone(trigger) => &trigger.what,
        _ => return false,
    };
    is_source(what)
}

/// The root trigger describes the event. Only instructions, costs (when
/// `costs`) and other triggers move the source during resolution. A quoted
/// ability's "this" is its holder (CR 113.10), so its moves are its own.
pub(super) fn moves_source(paths: &AbilityPaths<'_>, costs: bool) -> bool {
    paths.nodes().any(|(path, node)| {
        if path == "/trigger" || path.starts_with("/trigger/") || path.contains("/abilities/") {
            return false;
        }
        match node {
            ast::AbilityNode::Cost(cost) => costs && cost_moves_source(cost),
            ast::AbilityNode::Effect(effect) => effect_moves_source(effect),
            ast::AbilityNode::Trigger(trigger) => departure(trigger),
            _ => false,
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Produced {
    Objects,
    Battlefield,
    RevealedPrefix,
}

/// CR 400.7, 608.2c: a later pronoun can name what the step moved, made or
/// looked at. A public library-prefix reveal produces cards in place
/// (CR 701.20a–b, e).
pub(super) fn produced(effect: &Effect) -> Option<Produced> {
    match effect {
        Effect::MoveZone(effect) if effect.to.zone == ast::Zone::Battlefield => {
            Some(Produced::Battlefield)
        }
        Effect::Reveal(effect) if matches!(effect.what.as_ref(), ObjectRef::LibraryCards(_)) => {
            Some(Produced::RevealedPrefix)
        }
        Effect::CopyCard(_)
        | Effect::CreateToken(_)
        | Effect::Draw(_)
        | Effect::Exile(_)
        | Effect::LookAt(_)
        | Effect::Mill(_)
        | Effect::MoveZone(_)
        | Effect::ScanLibrary(_) => Some(Produced::Objects),
        _ => None,
    }
}

/// Instructions that move the objects they name into a library, a hidden
/// zone (CR 400.2, 608.2h).
pub(super) fn hides(effect: &Effect) -> bool {
    match effect {
        Effect::ShuffleIntoLibrary(_) => true,
        Effect::MoveZone(effect) => effect.to.zone == ast::Zone::Library,
        _ => false,
    }
}

/// Instructions whose printed text names the objects they introduce, so a
/// later pronoun may mean them: "create a ... token" (CR 111.1), "mill N
/// cards" (CR 701.17a). A keyword action that prints no noun for its
/// objects introduces none a pronoun can name, since only its reminder
/// text describes them (CR 207.2a): scry and surveil (CR 701.22a,
/// 701.25a), investigate (CR 701.16a), populate (CR 701.36a) and recruit
/// (CR 701.70a).
pub(super) fn introduces(effect: &Effect) -> bool {
    matches!(effect, Effect::CreateToken(_) | Effect::Mill(_))
}

/// A zone change or phasing out leaves an earlier name without a proved
/// object for the next instruction (CR 400.7, 702.26b, d).
pub(super) fn blocks_prior_object(effect: &Effect) -> bool {
    match effect {
        Effect::Discard(_)
        | Effect::Exile(_)
        | Effect::MoveZone(_)
        | Effect::ReturnToHand(_)
        | Effect::Sacrifice(_)
        | Effect::ShuffleIntoLibrary(_) => true,
        Effect::Variant37(effect) => effect.effect == ast::EffectVariant37Effect::PhaseOut,
        _ => false,
    }
}
