use super::*;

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
                (predicate_in_layer(p, layer) || layer == Layer::Type && layer4_scope(p))
                    && choice_predicate_linked(p, d)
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
