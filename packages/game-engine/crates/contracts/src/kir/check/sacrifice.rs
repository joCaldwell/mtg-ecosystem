//! Sacrifice capabilities (CR 701.21).
use super::*;

/// CR 701.21a: a designated permanent ("sacrifice it") uses the exact-object
/// surface. Other sacrifices are made by the checked player operand.
pub(super) fn capabilities(player: &PlayerExpr, filter: &Pred, out: &mut BTreeSet<Capability>) {
    if matches!(filter.0.as_slice(), [Atom::Is { .. }]) {
        out.insert(Capability::SacrificeSourceV1);
        return;
    }
    out.insert(match player {
        player if player.is_group() => Capability::SacrificeV1,
        PlayerExpr::Is {
            who: Ref::Controller { .. },
        } => Capability::SacrificeV1,
        PlayerExpr::Is {
            who: Ref::Target { .. },
        } => Capability::TargetPlayerSacrificeCreatureV1,
        _ => Capability::EventPlayerSacrificeV1,
    });
}
