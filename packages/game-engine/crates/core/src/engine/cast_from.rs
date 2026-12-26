//! CR 734.1: a reversed cast returns its card as it was. Moving a card out of
//! exile or a graveyard drops its row and all that names it there, so the
//! cast keeps them until it can no longer be reversed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use linked_returns::LinkRow;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CastFrom {
    object: Object,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    links: Vec<LinkRow>,
    /// CR 903.9a: its owner could still put this commander into the command
    /// zone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    commander_return: bool,
}

/// Every other zone's row holds only the card's identity.
fn kept(zone: Zone) -> bool {
    matches!(zone, Zone::Exile | Zone::Graveyard { .. })
}

impl CastFrom {
    /// `card` as its cast begins, before it moves to the stack.
    pub(super) fn capture(txn: &RulesTxn, card: ObjectId) -> Result<Option<Box<Self>>, String> {
        let object = txn.current(card)?;
        Ok(kept(object.zone).then(|| {
            Box::new(Self {
                object: object.clone(),
                links: linked_returns::links_to(txn, card),
                commander_return: txn.state.rules.commander_returns.contains(&card),
            })
        }))
    }

    /// Everything but the card's place in a graveyard (`Casting::pile_slot`).
    pub(super) fn restore(self, txn: &mut RulesTxn) -> Result<(), String> {
        let id = self.object.id;
        let rules = txn.rules_mut();
        rules.objects.insert(id.card, self.object);
        last_known::forget_undone(rules, id);
        if self.commander_return {
            rules.commander_returns.insert(id);
        }
        linked_returns::relink(txn, self.links);
        // CR 734.1: a target cast from a public zone returns as the very
        // same object. Keep the aliases the targeting spell or ability issued.
        let rules = &txn.state.rules;
        let handles = rules
            .stack
            .iter()
            .chain(rules.detached.values())
            .flat_map(|entry| entry.targets.iter())
            .find_map(|pick| match &pick.target {
                AnnouncedTarget::Object { object, handles } if *object == id => Some(handles),
                _ => None,
            });
        if let Some(handles) = handles {
            let issued = txn
                .seating()
                .seats(|seat| handles.get(usize::from(seat.0)).cloned());
            txn.restore_issued_object_handles(id, &issued)?;
        }
        Ok(())
    }
}

/// Whether `cast`, announced as `top`, keeps exactly the card it would restore.
pub(super) fn valid(
    txn: &RulesTxn,
    cast: &Casting,
    top: &StackInstance,
) -> Result<bool, RuleError> {
    let Some(before) = &cast.before else {
        return Ok(!top.cast_zone().is_some_and(kept));
    };
    let CastFrom {
        object,
        links,
        commander_return,
    } = &**before;
    state::validate::validate_object_row(txn, object)?;
    state::validate::validate_card_row(txn, object)?;
    attachments::validate_row_times(txn, object)?;
    tokens::validate_row_counters(txn, object)?;
    Ok(kept(object.zone)
        && object.id == cast.original_object
        && Some(object.zone) == top.cast_zone()
        && object.phased_out.is_none()
        && (links.is_empty() || object.zone == Zone::Exile)
        && linked_returns::valid_links_to(txn, links, object.id)
        && (!commander_return || (txn.state.rules.commanders.history(object.id.card)).is_some()))
}
