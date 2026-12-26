use super::*;

/// CR 301.5, 303.4: "equipped/enchanted [noun]", the object this Equipment
/// or Aura is attached to, of the printed card type or land type ("permanent" names
/// none, CR 110.1). A card type with no "card" or zone names a permanent
/// (CR 109.2), so the host is always on the battlefield and "is put into a
/// graveyard" is exactly its death. The words can name whatever the source
/// is attached to (CR 301.5f, 303.4m); this accepts only the word matching
/// what the source attaches as, and rejects the rest.
pub(crate) fn attached_host(
    card: &crate::compose::Card<'_>,
    host: &ast::ObjectRefVariant29,
) -> Result<Pred, Failure> {
    if !card.attaches_as(host.r#ref) {
        return Err(unsupported("trigger.what", "host_without_attachment"));
    }
    let mut pred = Pred(vec![Atom::Is {
        object: Ref::AttachedTo,
    }]);
    if host.noun != "permanent" {
        // CR 205.3i: "enchanted Forest" names a land type, archived in
        // lower case.
        pred.0.push(match kir::land_subtype_named(&host.noun) {
            Some(subtype) => Atom::Subtype {
                subtype: subtype.to_owned(),
            },
            None => Atom::Type {
                kind: card_kind(&host.noun, "trigger.what.host")?,
            },
        });
    }
    Ok(pred)
}
