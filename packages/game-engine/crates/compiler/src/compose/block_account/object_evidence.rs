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

/// The event whose one selected object "the sacrificed creature", "the
/// exiled card", "the revealed card", "the discarded card" or "the creature
/// tapped this way" names (CR 701.21a, 118.8, 701.20a, 701.9a). An
/// instruction's discard selects only when its player chooses the card
/// (CR 701.9b) and it is not optional, repeated or done for each of a group;
/// the lowering reads it, or a cost's, only when one object was acted on.
pub(super) fn selected_event(
    cost: Option<&Cost>,
    effect: Option<&Effect>,
) -> Option<ast::ObjectRelationEventResultEvent> {
    use ast::ObjectRelationEventResultEvent as Event;
    match (cost, effect) {
        (Some(Cost::Sacrifice(cost)), _) => evaluated(&cost.what).then_some(Event::Sacrifice),
        (Some(Cost::Exile(cost)), _) => evaluated(&cost.what).then_some(Event::Exile),
        (Some(Cost::Reveal(cost)), _) => evaluated(&cost.what).then_some(Event::Reveal),
        (Some(Cost::TapObjects(cost)), _) => evaluated(&cost.what).then_some(Event::Tap),
        (Some(Cost::Return(cost)), _) => evaluated(&cost.what).then_some(Event::Return),
        (_, Some(Effect::Sacrifice(effect))) => evaluated(&effect.what).then_some(Event::Sacrifice),
        (Some(Cost::Discard(cost)), _) => {
            chosen_discard(&cost.what, None).then_some(Event::Discard)
        }
        (_, Some(Effect::Discard(effect)))
            if effect.optional.is_none()
                && effect.for_each.is_none()
                && effect.for_each_beyond.is_none()
                && effect.for_each_vote.is_none() =>
        {
            chosen_discard(&effect.what, effect.random).then_some(Event::Discard)
        }
        _ => None,
    }
}

/// The event a printed "the [event]ed card" or "[event]ed this way" names an
/// instruction's objects by (CR 406.2, 608.2c, 701.8a, 701.9a, 701.17a,
/// 701.21a, 701.26a).
pub(super) fn performed(effect: &Effect) -> Option<ast::ObjectRelationEventResultEvent> {
    use ast::ObjectRelationEventResultEvent as Event;
    Some(match effect {
        Effect::Exile(_) => Event::Exile,
        Effect::ScanLibrary(scan) if scan.operation == ast::EffectScanLibraryOperation::Exile => {
            Event::Exile
        }
        Effect::MoveZone(effect) => match effect.to.zone {
            ast::Zone::Exile => Event::Exile,
            ast::Zone::Hand | ast::Zone::Battlefield => Event::Return,
            _ => return None,
        },
        Effect::ReturnToHand(_) => Event::Return,
        Effect::Sacrifice(_) => Event::Sacrifice,
        Effect::Discard(_) => Event::Discard,
        Effect::Mill(_) => Event::Mill,
        Effect::Destroy(_) => Event::Destroy,
        _ => return None,
    })
}

fn chosen_discard(what: &ast::CostDiscardWhat, random: Option<bool>) -> bool {
    random != Some(true) && matches!(what, ast::CostDiscardWhat::ObjectRef(what) if evaluated(what))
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

/// CR 603.6e, 603.10a: the trigger is the enchanted permanent dying or
/// leaving the battlefield, which an Aura's own trigger looks back on.
pub(super) fn host_departure(trigger: &Trigger) -> bool {
    let what = match trigger {
        Trigger::Dies(trigger) => &trigger.what,
        Trigger::Leaves(trigger) => &trigger.what,
        _ => return false,
    };
    matches!(
        &**what,
        ast::ObjectRef::Variant29(host) if host.r#ref == ast::ObjectRefVariant29Ref::Enchanted
    )
}

pub(super) fn departure(trigger: &Trigger) -> bool {
    let what = match trigger {
        Trigger::AnyOf(trigger) => return trigger.events.iter().any(departure),
        Trigger::Dies(trigger) => &trigger.what,
        Trigger::Leaves(trigger) => &trigger.what,
        Trigger::LeavesZone(trigger) => &trigger.what,
        // CR 113.6k: put there from anywhere, the source is the card in the
        // graveyard.
        Trigger::PutIntoGraveyard(trigger)
            if matches!(
                *trigger.from,
                ast::TriggerPutIntoGraveyardFrom::Zone(ast::Zone::Battlefield)
            ) =>
        {
            &trigger.what
        }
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
    /// Cards the step names where they are, moving nothing.
    InPlace,
}

/// CR 400.7, 608.2c: a later pronoun can name what the step moved, made or
/// looked at. A revealed or looked-at library prefix, a revealed hand and a
/// choice among a hand's cards produce cards in place (CR 701.20a–b, e, 608.2d).
pub(super) fn produced(effect: &Effect) -> Option<Produced> {
    match effect {
        Effect::MoveZone(effect) if effect.to.zone == ast::Zone::Battlefield => {
            Some(Produced::Battlefield)
        }
        Effect::Reveal(effect) if matches!(effect.what.as_ref(), ObjectRef::LibraryCards(_)) => {
            Some(Produced::InPlace)
        }
        Effect::LookAt(effect)
            if matches!(effect.what.as_ref(), ast::EffectLookAtWhat::LookTop(_)) =>
        {
            Some(Produced::InPlace)
        }
        // CR 402.3, 701.20a, e: a revealed or looked-at hand stays where it
        // is; a later "from it" chooses among its cards, and "that card"
        // names the chosen ones (CR 608.2d).
        effect if inspects_hand(effect) => Some(Produced::InPlace),
        // CR 701.40a, 701.62a: a manifested card is a new face-down creature.
        Effect::Variant27(_) | Effect::ManifestDread(_) => Some(Produced::Battlefield),
        // CR 608.2c: "those tokens" are what every pass of a loop made.
        Effect::ForEach(each) => match each.effects.as_slice() {
            [sentence] => match sentence.steps.as_slice() {
                [step] => produced(step).filter(|made| *made != Produced::InPlace),
                _ => None,
            },
            _ => None,
        },
        Effect::ChooseObject(effect)
            if matches!(
                effect.what.as_ref(),
                ast::AmountCounterCountOn::ObjectRef(_)
            ) =>
        {
            Some(Produced::InPlace)
        }
        Effect::Airbend(_)
        | Effect::CopyCard(_)
        | Effect::CreateToken(_)
        | Effect::Draw(_)
        | Effect::Exile(_)
        | Effect::ExileUntil(_)
        | Effect::LookAt(_)
        | Effect::Mill(_)
        | Effect::MoveZone(_)
        | Effect::ScanLibrary(_) => Some(Produced::Objects),
        _ => None,
    }
}

/// "[Player] reveals their hand" or "look at [player]'s hand": every card
/// of one hand (CR 402.3, 701.20a, e).
pub(super) fn inspects_hand(effect: &Effect) -> bool {
    match effect {
        Effect::Reveal(reveal) => reveals_hand(&reveal.what),
        Effect::LookAt(look) => matches!(
            look.what.as_ref(),
            ast::EffectLookAtWhat::ObjectRef(object)
                if matches!(object.as_ref(), ObjectRef::ZoneCards(cards)
                    if cards.zone == ast::ObjectRefZoneCardsZone::Hand)
        ),
        _ => false,
    }
}

/// "[Player] reveals their hand": every card of one hand.
fn reveals_hand(what: &ObjectRef) -> bool {
    let ObjectRef::All(all) = what else {
        return false;
    };
    all.filter.zone.as_deref().is_some_and(|zone| {
        zone.zone == ast::Zone::Hand && zone.position.is_none() && zone.depth.is_none()
    })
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

/// Instructions whose cards no operand of theirs names, so a later "that
/// card" may mean one ("draw a card", "look at the top card", "mill two
/// cards", "reveal cards until you reveal a land card").
pub(super) fn finds(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::Draw(_) | Effect::LookAt(_) | Effect::Mill(_) | Effect::ScanLibrary(_)
    )
}

/// A zone change or phasing out leaves an earlier name without a proved
/// object for the next instruction (CR 400.7, 702.26b, d).
pub(super) fn blocks_prior_object(effect: &Effect) -> bool {
    match effect {
        Effect::Airbend(_)
        | Effect::Discard(_)
        | Effect::Exile(_)
        | Effect::MoveZone(_)
        | Effect::ReturnToHand(_)
        | Effect::Sacrifice(_)
        | Effect::ShuffleIntoLibrary(_) => true,
        Effect::Variant37(effect) => effect.effect == ast::EffectVariant37Effect::PhaseOut,
        _ => false,
    }
}
