use super::*;

/// CR 509.1b, 601.2f, 613.11: a static rule read at an action (a
/// declaration, a cast, an activation) reads the object as it is then, so
/// its filters may test keywords, fixed power, toughness or mana value,
/// names, counters and the source's choice. They bind no other object than
/// the source.
pub(crate) fn declaration_pred_valid(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::ClassLevel { .. } | Atom::FaceUp | Atom::FaceDown => false,
        atom if atom.unreadable_attack() => false,
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::ManaCostX {}
        | Atom::Color { .. }
        | Atom::NotColor { .. }
        | Atom::Designated { .. }
        | Atom::Tapped
        | Atom::Untapped
        | Atom::Attacking { .. }
        | Atom::Unblocked
        | Atom::Blocking
        | Atom::Token
        | Atom::NotToken
        | Atom::Keyword { .. }
        | Atom::NotKeyword { .. }
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::SourceChosenColor {}
        | Atom::SourceChosenCreatureType {} => true,
        Atom::AnyType { kinds } => !kinds.is_empty(),
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
        // CR 903.3: commander designation belongs to the card.
        Atom::ControlledBy { player } | Atom::OwnedBy { player } | Atom::CommanderOf { player } => {
            player_is_bound(player)
        }
        Atom::Power { value, .. }
        | Atom::Toughness { value, .. }
        | Atom::ManaValue { value, .. } => value.as_fixed().is_some(),
        // CR 122.1: the count of a named counter kind, or of every counter.
        Atom::Counters { counter, value, .. } => counter_test_valid(counter.as_ref(), value),
        Atom::IsNot { object } => *object == Ref::Source,
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(declaration_pred_valid)
        }
        Atom::Is { .. }
        | Atom::Equipped
        | Atom::Modified
        | Atom::ChosenValue { .. }
        | Atom::SharesValue { .. }
        | Atom::AttachedTo { .. }
        | Atom::History { .. } => false,
    })
}

/// A rule read at an action: its host is bound and its filter is admitted
/// with the source's choice linked (CR 614.12).
pub(super) fn action_scope_valid(scope: &Scope, d: &crate::Definition) -> bool {
    host_bound(scope, d)
        && scope
            .filter()
            .is_none_or(|p| declaration_pred_valid(&p) && choice_predicate_linked(&p, d))
}

pub(super) fn declaration_scope_valid(
    scope: &Scope,
    d: &crate::Definition,
    kind: CardKind,
) -> bool {
    host_bound(scope, d)
        && scope.filter().is_none_or(|p| {
            player_scope(p, d, |p| {
                declaration_pred_valid(p) && choice_predicate_linked(p, d)
            })
        })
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
            player_scope(p, d, |p| {
                layered_predicate(p, layer, Some(d)) || layer == Layer::Type && layer4_scope(p)
            })
        })
}

/// CR 303.4m: an object-only Aura or Equipment cannot supply this player.
pub(in crate::kir) fn enchants_player(d: &crate::Definition) -> bool {
    d.characteristics.has_supported_aura_subtypes()
        && d.spell.as_ref().is_some_and(|spell| {
            spell
                .targets
                .first()
                .is_some_and(|target| target.domain == crate::TargetDomain::AnyPlayer)
        })
}

/// Only a direct controller conjunct reads the holder's player host.
fn player_scope(
    mut pred: Cow<'_, Pred>,
    d: &crate::Definition,
    valid: impl FnOnce(&Pred) -> bool,
) -> bool {
    if let Some(i) = pred.0.iter().position(|a| {
        matches!(
            a,
            Atom::ControlledBy {
                player: PlayerExpr::Is {
                    who: Ref::AttachedPlayer
                }
            }
        )
    }) {
        if !enchants_player(d) {
            return false;
        }
        pred.to_mut().0.remove(i);
    }
    valid(&pred)
}
