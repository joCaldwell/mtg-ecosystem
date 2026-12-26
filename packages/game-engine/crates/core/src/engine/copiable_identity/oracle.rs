//! Oracle ID and token-creator Oracle ID display resolution.
use crate::engine::{CardId, ObjectBefore, ObjectId, RulesTxn, tokens};

use super::{CopiableValues, CopiableView, ValuesKey};

impl RulesTxn {
    /// The Oracle ID of the printed card `key` names; a token's is what it
    /// saved as it was made (`copied_oracle_id`). Display only (CR 203.1).
    #[inline]
    pub(crate) fn key_oracle_id(&self, key: ValuesKey) -> Result<Option<String>, String> {
        key_oracle_id(self, key)
    }

    /// Whether `key` does not name `token` or a token created after it.
    #[inline]
    pub(crate) fn earlier_key(&self, key: ValuesKey, token: CardId) -> bool {
        earlier_key(self, key, token)
    }

    /// The printed card whose Related Card Objects list a recipe token
    /// (Scryfall `all_parts`): the card whose replacement recipe made it
    /// (CR 614.6), else the one whose program created it (its origin's key,
    /// CR 111.1, 113.7a), or, for a token made by a recipe token, that
    /// token's creator. A copy of a recipe token names its
    /// original's (CR 707.2). A key names face-up values only (CR 708.2), so
    /// a face-down creator names none. Display only (CR 203.1).
    #[inline]
    pub(crate) fn token_creator_oracle_id<'t>(
        &'t self,
        token: &'t tokens::TokenIdentity,
    ) -> Result<Option<String>, String> {
        token_creator_oracle_id(self, token)
    }

    /// The creator ([`RulesTxn::token_creator_oracle_id`]) of the token whose
    /// values `object` has, or last had in `kept` once it left (CR 608.2h);
    /// none for a card's values. Only for an object those values name.
    #[inline]
    pub(crate) fn source_creator_oracle_id(
        &self,
        object: ObjectId,
        kept: Option<&ObjectBefore>,
    ) -> Result<Option<String>, String> {
        source_creator_oracle_id(self, object, kept)
    }

    /// CR 707.2, 707.3, 708.2: the Oracle ID of the printed card a copy made
    /// from `values` shows, read from that one copiable-values read. Values
    /// from no card (face down) name none. Values from a token name what
    /// that token saved as it was made: a recipe token or a copy of a
    /// face-down original names none, so nothing unknown when a copy was
    /// made is learned later. Display only (CR 203.1).
    #[inline]
    pub(crate) fn copied_oracle_id(
        &self,
        values: &CopiableValues<'_, '_>,
    ) -> Result<Option<String>, String> {
        copied_oracle_id(self, values)
    }
}

fn copied_oracle_id(
    txn: &RulesTxn,
    values: &CopiableValues<'_, '_>,
) -> Result<Option<String>, String> {
    card_oracle_id(txn, values.card)
}

fn key_oracle_id(txn: &RulesTxn, key: ValuesKey) -> Result<Option<String>, String> {
    card_oracle_id(txn, Some(key.card))
}

fn token_creator_oracle_id<'t>(
    txn: &'t RulesTxn,
    mut token: &'t tokens::TokenIdentity,
) -> Result<Option<String>, String> {
    // Each step reads another token identity; a consistent state never
    // repeats one, so a longer walk is a corrupt state, not a creator.
    for _ in 0..=txn.state.rules.tokens.len() {
        let next = match &token.spec {
            tokens::TokenTemplate::Recipe(_) => {
                let key = if let Some(key) = token.replaced_by {
                    key
                } else {
                    let (Some(origin), Some(recipe)) =
                        (&token.origin, token.spec.creation_recipe())
                    else {
                        let board = txn.prepared.loaded_board();
                        let loaded = board.and_then(|board| board.token(token.source?.card));
                        return Ok(loaded.and_then(|loaded| loaded.maker.clone()));
                    };
                    // CR 113.10a: a granted ability's key is its grantor's,
                    // whose programs include the ones it grants; a program
                    // that does not hold the recipe names no creator.
                    if !tokens::creator_program_holds(txn, Some(origin), &mut |program| {
                        tokens::matches_origin_recipe(program, origin, &recipe)
                    })? {
                        return Ok(None);
                    }
                    let Some(key) = origin.key.face() else {
                        return Ok(None);
                    };
                    key
                };
                match txn.state.rules.tokens.get(&key.card) {
                    Some(maker) if maker.spec.copied_oracle_id().is_none() => maker,
                    _ => return key_oracle_id(txn, key),
                }
            }
            // CR 707.2, 707.3: a copy of values a recipe token had names
            // that token's creator, through any copy effect it had.
            tokens::TokenTemplate::TokenCopy {
                original,
                original_face_down: None,
                original_copy,
                copied_oracle_id: None,
            } => {
                let values = match original_copy {
                    None => original.card,
                    Some(copy) => match copy.top_card() {
                        Some(card) => card,
                        None => return Ok(None),
                    },
                };
                match txn.state.rules.tokens.get(&values) {
                    Some(prior) => prior,
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        token = next;
    }
    Err("token creator walk exceeds the token history".into())
}

fn earlier_key(txn: &RulesTxn, key: ValuesKey, token: CardId) -> bool {
    key.card < token || !txn.state.rules.tokens.contains_key(&key.card)
}

fn source_creator_oracle_id(
    txn: &RulesTxn,
    object: ObjectId,
    kept: Option<&ObjectBefore>,
) -> Result<Option<String>, String> {
    let view = match kept {
        _ if txn.current(object).is_ok() => CopiableView::Live(object),
        Some(facts) => facts.view(),
        None => return Ok(None),
    };
    let card = txn.copiable_values(view)?.card;
    match card.and_then(|card| txn.state.rules.tokens.get(&card)) {
        Some(token) => txn.token_creator_oracle_id(token),
        None => Ok(None),
    }
}

pub(super) fn card_oracle_id(
    txn: &RulesTxn,
    card: Option<CardId>,
) -> Result<Option<String>, String> {
    let Some(card) = card else {
        return Ok(None);
    };
    Ok(match txn.state.rules.tokens.get(&card) {
        Some(token) => token.spec.copied_oracle_id().map(str::to_owned),
        None => Some(
            txn.state
                .rules
                .cards
                .get(&card)
                .ok_or("copied card has no physical identity")?
                .oracle_id
                .clone(),
        ),
    })
}
