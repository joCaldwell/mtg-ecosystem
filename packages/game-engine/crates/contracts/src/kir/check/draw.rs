//! Draw capabilities (CR 121).
use super::*;

pub(super) fn capabilities(player: &PlayerExpr, amount: &Amount, out: &mut BTreeSet<Capability>) {
    if player.is_event_player() {
        out.insert(Capability::EventPlayerRecipientV1);
    }
    if amount.is_announced_x() {
        out.insert(Capability::AnnouncedXDrawV1);
    }
}
