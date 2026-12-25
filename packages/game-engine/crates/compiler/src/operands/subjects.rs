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
    // The executable tier admits an Equipment only as its sole subtype
    // (contracts `tiers/executes.rs`); a multi-subtype source waits there.
    if !card.attaches_as(host.r#ref) {
        if card.attaches_among_others(host.r#ref) {
            return Err(unsupported("trigger.what", "host_with_other_subtypes"));
        }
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

/// CR 508.3a: the attacking creature an attack event names: this creature
/// or a typed creature by its controller's relation to "you".
pub(crate) fn lower_attack_subject(
    card: &crate::compose::Card<'_>,
    what: &Subject<'_>,
) -> Result<Pred, Failure> {
    match *what {
        Subject::Source => Ok(Pred::source()),
        Subject::Host(host) => attached_host(card, host),
        Subject::Filter(filter, 1) => describe(
            filter,
            Thing::Permanent,
            &mut Printed::of(Context::Triggered),
        ),
        _ => Err(unsupported(
            "trigger.what",
            "unsupported complete attacker subject/cardinality",
        )),
    }
}

/// The object one typed trigger row reads: the object an Equipment or
/// Aura is attached to (CR 301.5, 303.4), the source the account names
/// (CR 201.5, 700.7), or one filter with a fixed count.
#[derive(Clone, Copy)]
pub(crate) enum Subject<'a> {
    Host(&'a ast::ObjectRefVariant29),
    Source,
    Filter(&'a ast::ObjectFilter, u32),
}

impl<'a> Subject<'a> {
    /// The subject `what` names.
    pub(crate) fn of(what: &'a ast::ObjectRef) -> Option<Self> {
        match what {
            ast::ObjectRef::This(_) => {
                crate::references::names_source(what).then_some(Self::Source)
            }
            ast::ObjectRef::Variant29(host) => Some(Self::Host(host)),
            ast::ObjectRef::Filter(one)
                if one.up_to.is_none()
                    && one.group_constraints.is_none()
                    && one.random.is_none() =>
            {
                Some(Self::Filter(&one.filter, fixed_count(&one.count)?))
            }
            _ => None,
        }
    }
}

pub(crate) fn is_other_creature(subject: &Subject<'_>) -> bool {
    matches!(subject, Subject::Filter(filter, 1) if filter.properties.is_none()
        && filter.other == Some(true)
        && strings(&filter.types) == ["creature"]
        && filter.control.is_none()
        && filter.non_token != Some(true)
        && strings(&filter.non_subtypes).is_empty())
}
