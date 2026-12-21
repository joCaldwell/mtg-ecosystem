//! CR 731.3a-e, 903.9c: where each object a merged permanent was goes, and
//! in what order. The permanent's replacements are settled once.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::events::MoveContext;

pub(in crate::engine) struct MergedSettlement {
    /// What replaced the permanent's own move.
    pub redirect: Option<ZoneRedirect>,
    /// Each object it was and the zone that takes it, first on top.
    pub places: Vec<(ObjectId, Zone)>,
}

pub(in crate::engine) fn settle_merged(
    txn: &RulesTxn,
    permanent: &Object,
    original: Zone,
    context: MoveContext<'_>,
) -> Result<MergedSettlement, RuleError> {
    let owner = txn.state.rules.cards[&permanent.id.card].owner;
    let token = |id: &ObjectId| txn.state.rules.tokens.contains_key(&id.card);
    let zone_of = |redirect: &Option<ZoneRedirect>| {
        redirect
            .as_ref()
            .map_or(original, |redirect| redirect.destination)
    };
    let redirect = movement::settle_subject(txn, permanent, original, context, None)?;
    let whole = zone_of(&redirect);
    // CR 731.3e: what replaces only cards moves the cards of a permanent
    // that is a token, and nothing else of it.
    let cards = permanent.merged.iter().filter(|id| !token(id));
    let cards: Vec<_> = cards.copied().collect();
    let card_zone = if txn.is_token_card(permanent.components()) && !cards.is_empty() {
        let mut as_cards = permanent.clone();
        as_cards.merged = cards;
        zone_of(&movement::settle_subject(
            txn, &as_cards, original, context, None,
        )?)
    } else {
        whole
    };
    let mut places = Vec::with_capacity(permanent.merged.len());
    for id in &permanent.merged {
        let zone = if token(id) { whole } else { card_zone };
        // CR 903.9b-c: only the commander itself may go to the command zone.
        let command = matches!(zone, Zone::Hand { .. } | Zone::Library { .. })
            && txn.state.rules.commanders.history(id.card).is_some()
            && movement::commander_consent(txn, permanent, *id, (original, zone), context)?;
        places.push((
            *id,
            if command {
                Zone::Command { owner }
            } else {
                zone
            },
        ));
    }
    let mut ordered = Vec::with_capacity(places.len());
    while let Some(&(_, zone)) = places.first() {
        let (here, rest): (Vec<_>, Vec<_>) = places.into_iter().partition(|(_, z)| *z == zone);
        places = rest;
        // CR 111.7: a token ceases to exist there, so it takes no place.
        let (tokens, cards): (Vec<_>, Vec<_>) =
            here.into_iter().map(|(id, _)| id).partition(|id| token(id));
        let cards = arrange(txn, permanent, cards, zone, context)?;
        ordered.extend(cards.into_iter().chain(tokens).map(|id| (id, zone)));
    }
    Ok(MergedSettlement {
        redirect,
        places: ordered,
    })
}

/// CR 731.3a-b: the owner orders a graveyard's or library's new objects, the
/// exiling player exile's. A player who left orders nothing (CR 800.4a).
fn arrange(
    txn: &RulesTxn,
    permanent: &Object,
    cards: Vec<ObjectId>,
    zone: Zone,
    context: MoveContext<'_>,
) -> Result<Vec<ObjectId>, RuleError> {
    let chooser = match zone {
        Zone::Graveyard { owner } | Zone::Library { owner } => owner,
        Zone::Exile => context.player.unwrap_or(permanent.controller),
        _ => return Ok(cards),
    };
    if cards.len() < 2 || !txn.is_live(chooser) {
        return Ok(cards);
    }
    let request = OrderRequest {
        chooser,
        holder: TargetEntity::Object {
            object: permanent.id,
        },
        shown: txn
            .handle_for(chooser, permanent.id)
            .is_ok()
            .then_some(permanent.id),
        choice: ReplacementChoice::Arrange { cards, zone },
    };
    let ReplacementAnswer::Arrange { order } = txn.replacement_answer(request)? else {
        return Err("expected an order of a merged permanent's cards".into());
    };
    Ok(order)
}
