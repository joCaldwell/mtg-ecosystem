use super::*;

/// A rule read at an action: its host is bound and its filter is admitted
/// with the source's choice linked (CR 614.12).
pub(super) fn action_scope_valid(scope: &Scope, d: &crate::Definition) -> bool {
    scope_read(scope, d, Acting::Permanent)
}

pub(super) fn scope_read(scope: &Scope, d: &crate::Definition, at: Acting) -> bool {
    host_bound(scope, d)
        && scope
            .filter()
            .is_none_or(|p| at.reads(&p) && answers_linked(&p, d))
}

pub(super) fn declaration_scope_valid(
    scope: &Scope,
    d: &crate::Definition,
    kind: CardKind,
) -> bool {
    host_bound(scope, d)
        && scope.filter().is_none_or(|p| {
            player_scope(p, d, |p| Acting::Permanent.reads(p) && answers_linked(p, d))
        })
        && match scope {
            Scope::Source => kind == CardKind::Creature,
            // CR 508.1a, 509.1a: declarations already require a creature.
            // A restriction can name a bare subtype such as "Survivors", or
            // the "enchanted permanent", creature or not.
            Scope::Matching { .. } => {
                scope.attachment().is_some_and(<[_]>::is_empty)
                    || scope.filter().is_some_and(|f| f.creature_filter(true))
            }
        }
}

/// CR 301.5, 303.4: only an Aura or an Equipment is attached to an object,
/// so only one, or a card cast as one, names its host. The host is whatever the source is attached
/// to; the compiler matches "enchanted" or "equipped" to the subtype.
pub(super) fn host_bound(scope: &Scope, d: &crate::Definition) -> bool {
    scope.attachment().is_none() || d.attaches()
}

/// CR 613.6: whether `scope` can be told at `moment`, for a card whose own
/// entry choice it may name (CR 607.2d).
pub(super) fn scope_told(scope: &Scope, d: &crate::Definition, moment: Moment) -> bool {
    scope_answered(
        scope,
        d,
        Site {
            links: Links::of(d),
            ..Site::permanents(moment)
        },
    )
}

pub(super) fn scope_answered(scope: &Scope, d: &crate::Definition, site: Site) -> bool {
    let site = match scope {
        Scope::Matching { zone, .. } => site.within(zone),
        Scope::Source => site,
    };
    host_bound(scope, d)
        && scope
            .filter()
            .is_none_or(|p| player_scope(p, d, |p| site.answers(p)))
}

/// CR 303.4m: an object-only Aura or Equipment cannot supply this player.
pub(in crate::kir) fn enchants_player(d: &crate::Definition) -> bool {
    d.characteristics.is_aura()
        && d.spell.as_ref().is_some_and(|spell| {
            spell
                .targets
                .first()
                .is_some_and(|target| target.is_player())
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
