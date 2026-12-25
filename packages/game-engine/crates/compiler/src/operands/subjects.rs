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

/// The filter fields one trigger row reads (CR 205.2b, 601.2i). A filter
/// printing any other field is outside the row.
#[derive(Clone, Copy)]
pub(crate) enum Shape {
    /// An event object: required types, control, "other", nontoken,
    /// excluded subtypes and one fixed property comparison.
    Event,
    /// An attacker: types, control, excluded types and nested type terms.
    Attacker,
}

impl Shape {
    pub(crate) fn holds(self, filter: &ast::ObjectFilter) -> bool {
        let allowed: &[&str] = match self {
            Self::Event => &[
                "properties",
                "other",
                "types",
                "control",
                "non_token",
                "non_subtypes",
            ],
            Self::Attacker => &["types", "non_types", "all_of", "any_of", "control"],
        };
        present_fields(filter)
            .iter()
            .all(|field| allowed.contains(field))
            && match self {
                Self::Event => {
                    filter.types.is_some()
                        && filter.properties.as_deref().is_none_or(|properties| {
                            matches!(properties, [property]
                                if fixed_count(&property.comparison.value).is_some())
                        })
                }
                Self::Attacker => nested_type_terms(filter),
            }
    }
}

/// Every `allOf` and `anyOf` child prints only type and color terms.
fn nested_type_terms(filter: &ast::ObjectFilter) -> bool {
    filter
        .all_of
        .iter()
        .chain(&filter.any_of)
        .flatten()
        .all(type_terms_only)
}

/// A filter of class, type, subtype and color terms only, nested to any
/// depth (CR 205.2b).
fn type_terms_only(filter: &ast::ObjectFilter) -> bool {
    const TERMS: [&str; 7] = [
        "subtypes",
        "colors",
        "cls",
        "types",
        "non_types",
        "all_of",
        "any_of",
    ];
    present_fields(filter)
        .iter()
        .all(|field| TERMS.contains(field))
        && nested_type_terms(filter)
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
    /// The subject `what` names, when its filter prints only `shape`'s
    /// fields.
    pub(crate) fn of(what: &'a ast::ObjectRef, shape: Shape) -> Option<Self> {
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
                let count = fixed_count(&one.count)?;
                shape
                    .holds(&one.filter)
                    .then_some(Self::Filter(&one.filter, count))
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
