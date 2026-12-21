//! CR 400.7: the object a move proposes, shared by its preview and commit.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn move_draft(
    prior: &RulesTxn,
    previous: &Object,
    owner: PlayerId,
    destination: Zone,
    (intended, face_down_cast): (Option<(PlayerId, CardFace)>, bool),
    modifiers: &battlefield_entry::EntryModifiers,
) -> Result<Object, String> {
    // CR 712.6a,e, 712.8–11: use the chosen face on cast or land play,
    // retain it on spell resolution, and otherwise use the front. CR 709.5:
    // a Room permanent is its whole card, whichever half was cast.
    let face = match destination {
        Zone::Battlefield if prior.physical_definition(previous.id.card)?.room.is_some() => {
            CardFace::Front
        }
        Zone::Battlefield if previous.zone == Zone::Stack => previous.id.face,
        Zone::Battlefield | Zone::Stack => intended.map_or(CardFace::Front, |(_, face)| face),
        _ => CardFace::Front,
    };
    // CR 702.37c, 708.3–4, 708.9: only a face-down cast, a face-down
    // permanent spell resolving or a manifest (CR 701.40a) enters face down.
    let face_down = match destination {
        Zone::Stack => face_down_cast.then_some(FaceDown::Cast),
        Zone::Battlefield if previous.zone == Zone::Stack => previous.face_down,
        Zone::Battlefield => modifiers.manifested.then_some(FaceDown::Manifested),
        _ => None,
    };
    // CR 400.7: both preview and commit use the same successor incarnation.
    let successor = ObjectId {
        face,
        incarnation: previous
            .id
            .incarnation
            .checked_add(1)
            .ok_or("incarnation resource limit")?,
        ..previous.id
    };
    let controller = match destination {
        Zone::Battlefield => intended.map_or(previous.controller, |(player, _)| player),
        Zone::Stack => intended.map_or(owner, |(player, _)| player),
        _ => owner,
    };
    let mut draft = prior.new_zone_object(
        successor,
        controller,
        destination,
        face_down,
        (destination == Zone::Battlefield).then(|| prior.state.rules.timestamps.next()),
        modifiers,
    );
    // CR 702.109a: an alternative cost can grant haste before entry
    // characteristics are read.
    if destination == Zone::Battlefield
        && let Some(spell) = modifiers.resolving_spell
    {
        draft.entry_haste = prior
            .paid_permanent_completion(prior.entry(spell)?)?
            .is_some_and(|completion| completion.grant_haste);
    }
    Ok(draft)
}
