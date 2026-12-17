use super::*;

pub(super) fn declaration_scope_valid(scope: &Scope, d: &crate::Definition, kind: CardKind) -> bool {
    action_scope_valid(scope, d)
        && match scope {
            Scope::Source => kind == CardKind::Creature,
            // CR 508.1a, 509.1a: declarations already require a creature.
            // A restriction can name a bare subtype such as "Survivors".
            Scope::Matching { .. } => scope.filter().is_some_and(|f| f.creature_filter(true)),
        }
}

/// CR 301.5, 303.4: only an Aura or an Equipment is attached to an object,
/// so only one names its host. The host is whatever the source is attached
/// to; the compiler matches "enchanted" or "equipped" to the subtype.
pub(super) fn host_bound(scope: &Scope, d: &crate::Definition) -> bool {
    scope.attachment().is_none()
        || d.characteristics
            .subtypes
            .iter()
            .any(|s| s == "Aura" || s == "Equipment")
}

pub(super) fn scope_valid(scope: &Scope, d: &crate::Definition, layer: Layer) -> bool {
    host_bound(scope, d)
        && scope.filter().is_none_or(|p| {
            (predicate_in_layer(&p, layer) || layer == Layer::Type && layer4_scope(&p))
                && choice_predicate_linked(&p, d)
        })
}
