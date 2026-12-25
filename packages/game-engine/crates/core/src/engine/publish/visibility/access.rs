//! Visibility predicates, library-top looks and identity disclosure rules.
use super::*;

impl RulesTxn {
    // CR 401.5: privately record the current tops before announcing an action.
    #[inline]
    pub(in crate::engine) fn look_tops(
        &self,
        prior: Option<(PlayerId, ObjectId)>,
    ) -> Result<Vec<(PlayerId, ObjectId)>, String> {
        recorded_look_tops(self, prior)
    }

    /// CR 401.5: the live look-at-top grants, held at an announcement's
    /// recorded tops.
    #[inline]
    pub(in crate::engine) fn visible_tops(
        &self,
        viewer: PlayerId,
    ) -> Result<Vec<ObjectId>, String> {
        visible_tops_for(self, viewer)
    }

    #[inline]
    pub(in crate::engine) fn valid_look_tops(
        &self,
        saved: &[(PlayerId, ObjectId)],
        prior: Option<(PlayerId, ObjectId)>,
        mana: &[ManaActivationReceipt],
    ) -> Result<bool, String> {
        valid_look_tops(self, saved, prior, mana)
    }

    // CR 400.2, 401.2, 402.3: library and other hand cards need a disclosure.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(in crate::engine) fn visible_to(&self, viewer: PlayerId, object: &Object) -> bool {
        visible_to(self, viewer, object)
    }

    #[inline]
    pub(in crate::engine) fn object_identity_visible(
        &self,
        viewer: PlayerId,
        object: &Object,
    ) -> bool {
        object_identity_visible(self, viewer, object)
    }

    /// CR 708.5, 731.2e: whether `viewer` may look at the face-down card of
    /// the permanent `object`, covered by another or not.
    #[inline]
    pub(in crate::engine) fn component_visible(&self, viewer: PlayerId, object: &Object) -> bool {
        component_visible(self, viewer, object)
    }
}

pub(super) type LibraryTop = (PlayerId, ObjectId, LookAudience);

fn recorded_look_tops(
    txn: &RulesTxn,
    prior: Option<(PlayerId, ObjectId)>,
) -> Result<Vec<(PlayerId, ObjectId)>, String> {
    Ok(look_tops(txn, prior)?
        .into_iter()
        .map(|(owner, id, _)| (owner, id))
        .collect())
}

/// CR 401.5, 611.3a: read live grants. A public grant includes a private
/// look at that same top, regardless of which grant was installed first.
fn look_tops(
    txn: &RulesTxn,
    prior: Option<(PlayerId, ObjectId)>,
) -> Result<Vec<LibraryTop>, String> {
    use mtg_contracts::kir::{StaticEffect, StaticRule};
    fn grant(effect: &StaticEffect) -> Option<(&mtg_contracts::kir::PlayerExpr, LookAudience)> {
        match effect {
            StaticEffect::Rule {
                rule: StaticRule::LookPermission { player, audience },
                condition: None,
            } => Some((player, *audience)),
            _ => None,
        }
    }
    if !txn
        .indexed_battlefield_statics(None)
        .any(|(_, _, effect)| grant(effect).is_some())
    {
        return Ok(vec![]);
    }
    let mut owners = BTreeMap::new();
    let players = txn.live_players();
    for (source, effect) in txn.battlefield_statics(None)? {
        let Some((player, audience)) = grant(effect) else {
            continue;
        };
        for &owner in &players {
            if txn.static_player(player, txn.seats(source), owner) {
                let visible = owners.entry(owner).or_insert(audience);
                if audience == LookAudience::AllPlayers {
                    *visible = audience;
                }
            }
        }
    }
    Ok(owners
        .into_iter()
        .filter_map(|(owner, audience)| {
            Some((owner, announcement_top(txn, owner, prior)?, audience))
        })
        .collect())
}

fn announcement_top(
    txn: &RulesTxn,
    player: PlayerId,
    prior: Option<(PlayerId, ObjectId)>,
) -> Option<ObjectId> {
    prior
        .filter(|(owner, _)| *owner == player)
        .map(|(_, id)| id)
        .or_else(|| {
            txn.top_library_card(player)
                .and_then(|card| txn.object_id(card))
        })
}

fn valid_look_tops(
    txn: &RulesTxn,
    saved: &[(PlayerId, ObjectId)],
    prior: Option<(PlayerId, ObjectId)>,
    mana: &[ManaActivationReceipt],
) -> Result<bool, String> {
    // A mana cost can sacrifice the look source or a permanent suppressing
    // it. The journal authenticates the original grant in that case. Its
    // saved boundary must still be the exact pre-announcement top. CR 800.4a:
    // a player who left can have taken the source or the library along.
    let left = |player: PlayerId| !txn.is_live(player);
    if mana
        .iter()
        .any(|r| r.sacrificed || r.chosen_sacrifice.is_some())
        || txn.seating().all().any(left)
    {
        return Ok(saved.windows(2).all(|w| w[0].0 < w[1].0)
            && saved
                .iter()
                .all(|&(p, id)| left(p) || announcement_top(txn, p, prior) == Some(id)));
    }
    Ok(saved == txn.look_tops(prior)?)
}

pub(super) fn visible_tops(txn: &RulesTxn) -> Result<Vec<LibraryTop>, String> {
    if matches!(txn.state.rules.frame, Frame::Finished { .. }) {
        return Ok(vec![]);
    }
    let mut tops = look_tops(txn, None)?;
    if !tops.is_empty() {
        // A body can run while a spell is announced or paid for.
        let (frame, frames) = txn.state.rules.base_level();
        let frame = mana_permanents::mana_root(frames, frame)?;
        let recorded = match frame {
            Frame::Paying { payment } => payment.action().map(|action| &action.look_tops),
            _ => frame.announcement().map(|cast| &cast.look_tops),
        };
        if let Some(recorded) = recorded {
            tops.retain(|&(owner, id, _)| recorded.contains(&(owner, id)));
        }
    }
    Ok(tops)
}

pub(super) fn tops_for(tops: &[LibraryTop], viewer: PlayerId) -> impl Iterator<Item = ObjectId> {
    tops.iter().filter_map(move |&(owner, id, audience)| {
        (owner == viewer || audience == LookAudience::AllPlayers).then_some(id)
    })
}

fn visible_tops_for(txn: &RulesTxn, viewer: PlayerId) -> Result<Vec<ObjectId>, String> {
    Ok(tops_for(&visible_tops(txn)?, viewer).collect())
}

fn visible_to(txn: &RulesTxn, viewer: PlayerId, object: &Object) -> bool {
    if match object.zone {
        Zone::Hand { owner } => owner == viewer,
        Zone::Library { .. } => false,
        _ => true,
    } {
        return true;
    }
    // CR602.2a/701.20a: the validated hand-source announcement reveals
    // this incarnation until its ability leaves the stack, including the
    // unpaid mana window. A successor or another hand card never inherits
    // this authority. Cancellation ends current visibility; the existing
    // public observation journal preserves legitimately announced identity.
    if txn.state.rules.stack.iter().any(|entry| {
        entry.source == Some(object.id)
            && (entry.source_facts.as_ref()).is_some_and(|fact| fact.zone == object.zone)
            && matches!(object.zone, Zone::Hand { owner } if owner == entry.controller)
            && matches!(&entry.kind, StackKind::Activated { ability: ActivatedAbilityIdentity::Printed { index }, .. }
                    if txn.card_definition(object.id.card).is_ok_and(|d| d.activated.get(*index as usize).is_some_and(|a| a.functioning_zone == FunctioningZone::Hand)))
    }) {
        return true;
    }
    if txn.cost_revealed(object.id) {
        return true;
    }
    // CR 701.22a, 701.23a, 701.25a: only the player searching, scrying
    // or surveiling sees the library cards of their own choice, while it
    // waits; no position or other card is published.
    if let Zone::Library { owner } = object.zone
        && ((owner == viewer && txn.library_choice_visible(viewer, object.id))
            || (txn.top_library_card(owner) == Some(object.id.card)
                && visible_tops(txn)
                    .is_ok_and(|tops| tops_for(&tops, viewer).any(|id| id == object.id))))
    {
        return true;
    }
    // CR 701.20a, 701.20e: a card revealed to every player, or one a
    // player alone looks at, while the inspection's body is performed.
    if txn.inspection_visible(viewer, object.id) {
        return true;
    }
    // CR 614.1c: the entering card whose entry payment its controller
    // decides, wherever it enters from.
    if txn.battlefield_entry_visible(viewer, object.id) {
        return true;
    }
    false
}

fn object_identity_visible(txn: &RulesTxn, viewer: PlayerId, object: &Object) -> bool {
    // CR 406.3: only its lookers may look at a card exiled face down.
    if let Some(face_down) = &object.exiled_face_down {
        return txn.is_live(viewer) && face_down.may_look(viewer);
    }
    // CR 708.5, 708.9: only the controller may look at a face-down spell
    // or permanent during the game. All face-down cards are revealed at its end.
    // CR 701.40b: a manifested permanent turned face up for its mana cost
    // is shown to every player as it is paid, nested mana abilities included.
    object.face_down.is_none() || component_visible(txn, viewer, object)
}
/// CR 708.5, 731.2e: whether a public zone has a face-down card, alone or
/// covered in a merged permanent, that `viewer` may not look at.
pub(in crate::engine::publish) fn any_face_down_unseen(txn: &RulesTxn, viewer: PlayerId) -> bool {
    txn.state.rules.objects.values().any(|object| {
        matches!(object.zone, Zone::Battlefield | Zone::Stack | Zone::Exile)
            && (!object_identity_visible(txn, viewer, object)
                || object.merged.iter().any(|part| object.hides(*part))
                    && !component_visible(txn, viewer, object))
    })
}
fn component_visible(txn: &RulesTxn, viewer: PlayerId, object: &Object) -> bool {
    (viewer == object.controller && txn.is_live(viewer))
        || matches!(txn.state.rules.frame, Frame::Finished { .. })
        || face_down::turning_face_up(&txn.state.rules) == Some(object.id)
}
