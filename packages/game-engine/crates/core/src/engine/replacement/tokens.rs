//! CR 111.1, 614.1a, 614.5, 614.6, 616.1: token-creation replacements settle
//! the rows of one simultaneous creation before any identity is allocated.
//! Each row is a creator, source, token spec, count and entry state. A
//! multiplier scales the matching rows, a substitute gives them its first
//! recipe and appends a like row for each other one (keeping their count and
//! entry state, CR 614.6), and an augment appends one row of its recipe,
//! entering untapped, not attacking and without counters. Each instance
//! applies once (CR 614.5) and eligibility is recomputed after each (CR
//! 616.1f). The creator orders instances whose results differ by order
//! (CR 616.1).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{Atom, TokenAugmentCount, TokenChange};

/// One settled creation row: the proposal it replaces, or `None` for a row a
/// replacement added, with the event to apply and its lineage.
/// `replaced_by`: the values whose replacement recipe the row now has
/// (CR 614.6), if any.
pub(in crate::engine) struct TokenRow {
    pub(in crate::engine) proposal: Option<usize>,
    pub(in crate::engine) event: ProposedEvent,
    pub(in crate::engine) replaced_by: Option<copiable_identity::ValuesKey>,
    pub(in crate::engine) application: QuantityApplication,
}

struct TokenRule<'a> {
    live: ActiveReplacement<'a>,
    tokens: &'a [Atom],
    change: &'a TokenChange,
}

#[derive(Clone)]
struct Row {
    proposal: Option<usize>,
    controller: PlayerId,
    source: Option<ObjectId>,
    spec: TokenCreationSpec,
    original: Quantity,
    count: Quantity,
    tapped: bool,
    attacking: Option<EntryAttack>,
    counters: Vec<CounterAmount>,
    attached: Option<ObjectId>,
    replaced_by: Option<copiable_identity::ValuesKey>,
}

fn live_token_rules(txn: &RulesTxn) -> Result<Vec<TokenRule<'_>>, String> {
    active_replacements(txn, &[ReplacedKind::CreateTokens])?
        .into_iter()
        .map(
            |live| match (&live.replacement.event, &live.replacement.change) {
                (ReplacedEvent::CreateTokens { tokens, .. }, EventChange::Tokens { change }) => {
                    Ok(TokenRule {
                        live,
                        tokens,
                        change,
                    })
                }
                _ => Err("a token replacement changes its tokens".into()),
            },
        )
        .collect()
}

/// The live token replacement instances, which a saved order may name.
pub(super) fn live_token_keys(txn: &RulesTxn) -> Result<Vec<ReplacementKey>, String> {
    Ok(live_token_rules(txn)?
        .into_iter()
        .map(|rule| rule.live.key)
        .collect())
}

/// CR 707.2, 708.2a, 111.4: whether a proposed token's copiable values have
/// every listed type and subtype. A copy reads its original's copiable
/// values with the recipe's exceptions; a face-down original's are the
/// face-down values. No hidden card is read (CR 406.3a).
fn spec_matches(txn: &RulesTxn, spec: &TokenCreationSpec, tokens: &[Atom]) -> Result<bool, String> {
    if tokens.is_empty() {
        return Ok(true);
    }
    let characteristics = match spec {
        TokenCreationSpec::Recipe { token } => token.characteristics(),
        TokenCreationSpec::Copy {
            original,
            exceptions,
        } => {
            let mut view = txn.token_copy_view(*original)?;
            copiable_identity::change_definition(&mut view.definition, exceptions);
            let face = if view.face_down.is_some() {
                CardFace::Front
            } else {
                view.face
            };
            view.definition
                .face(face)
                .ok_or("token copy has no selected face")?
                .characteristics
                .clone()
        }
    };
    let facts = crate::query::CharacteristicsFacts(&characteristics);
    Ok(tokens
        .iter()
        .all(|atom| crate::query::matches_atom(&facts, PlayerId(0).into(), atom).is_yes()))
}

fn recipe_spec(recipe: &TokenRecipe) -> TokenCreationSpec {
    TokenCreationSpec::Recipe {
        token: Box::new(recipe.clone()),
    }
}

/// CR 616.1: whether applying `a` then `b` gives what `b` then `a` gives.
/// Multipliers commute; a multiplier and a substitute commute when the
/// multiplier matches each of a substituted row's new recipes as it matched
/// the row; two instances of one replacement commute, being alike. Any other
/// pair is ordered by the creator.
fn commute(
    txn: &RulesTxn,
    rows: &[&Row],
    a: &TokenRule<'_>,
    b: &TokenRule<'_>,
) -> Result<bool, String> {
    if a.change == b.change && a.tokens == b.tokens {
        return Ok(true);
    }
    let (multiplier, recipes, substituted) = match (a.change, b.change) {
        (TokenChange::Multiply { .. }, TokenChange::Multiply { .. }) => return Ok(true),
        (TokenChange::Multiply { .. }, TokenChange::Substitute { recipes }) => (a, recipes, b),
        (TokenChange::Substitute { recipes }, TokenChange::Multiply { .. }) => (b, recipes, a),
        _ => return Ok(false),
    };
    if multiplier.tokens.is_empty() {
        return Ok(true);
    }
    for row in rows {
        if !spec_matches(txn, &row.spec, substituted.tokens)? {
            continue;
        }
        let before = spec_matches(txn, &row.spec, multiplier.tokens)?;
        for recipe in recipes {
            if spec_matches(txn, &recipe_spec(recipe), multiplier.tokens)? != before {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// CR 614.5, 614.16, 616.1: settle one simultaneous creation, one
/// replacement sequence per creator. The original rows come first, in
/// proposal order, then every added row.
pub(in crate::engine) fn token_quantities(
    txn: &RulesTxn,
    events: &[ProposedEvent],
) -> Result<Vec<TokenRow>, RuleError> {
    let mut rows = Vec::with_capacity(events.len());
    for (index, event) in events.iter().enumerate() {
        let ProposedEvent::CreateTokens {
            controller,
            source,
            count,
            spec,
            tapped,
            attacking,
            counters,
            attached,
        } = event
        else {
            return Err("mixed token creation group".into());
        };
        let original = Quantity::from(i64::from(*count));
        rows.push(Row {
            proposal: Some(index),
            controller: *controller,
            source: *source,
            spec: spec.clone(),
            count: original.clone(),
            original,
            tapped: *tapped,
            attacking: *attacking,
            counters: counters.clone(),
            attached: *attached,
            replaced_by: None,
        });
    }
    let rules = live_token_rules(txn)?;
    let mut creators: Vec<PlayerId> = rows.iter().map(|row| row.controller).collect();
    creators.sort();
    creators.dedup();
    let mut lineage = BTreeMap::<PlayerId, Vec<ReplacementKey>>::new();
    for creator in creators {
        let applied = settle_creator(txn, &rules, &mut rows, creator)?;
        lineage.insert(creator, applied);
    }
    rows.into_iter()
        .map(|row| {
            let count = row.count.to_u32().ok_or("token quantity out of range")?;
            Ok(TokenRow {
                proposal: row.proposal,
                replaced_by: row.replaced_by,
                application: QuantityApplication {
                    holder: None,
                    player: None,
                    counter: None,
                    original: row.original,
                    amount: row.count,
                    applied: lineage.get(&row.controller).cloned().unwrap_or_default(),
                },
                event: ProposedEvent::CreateTokens {
                    controller: row.controller,
                    source: row.source,
                    count,
                    spec: row.spec,
                    tapped: row.tapped,
                    attacking: row.attacking,
                    counters: row.counters,
                    attached: row.attached,
                },
            })
        })
        .collect()
}

/// Apply every eligible instance to `creator`'s rows once, in the order
/// the creator chooses when they don't commute; returns the applied keys.
fn settle_creator(
    txn: &RulesTxn,
    rules: &[TokenRule<'_>],
    rows: &mut Vec<Row>,
    creator: PlayerId,
) -> Result<Vec<ReplacementKey>, RuleError> {
    let lineage = body::lineage(txn);
    let mut applied: Vec<ReplacementKey> = vec![];
    loop {
        // CR 111.1: every creation is an effect's, so an effect-only clause
        // (CR 614.16) always applies.
        let mut eligible = vec![];
        for rule in rules {
            let key = &rule.live.key;
            if rule.live.reader.you() != creator || applied.contains(key) || lineage.contains(key) {
                continue;
            }
            for row in rows.iter().filter(|row| row.controller == creator) {
                if spec_matches(txn, &row.spec, rule.tokens)? {
                    eligible.push(rule);
                    break;
                }
            }
        }
        let own: Vec<&Row> = rows
            .iter()
            .filter(|row| row.controller == creator)
            .collect();
        let chosen = next_replacement(
            eligible,
            &applied,
            |rule| rule.live.key,
            |eligible| {
                let mut commuting = true;
                for (i, a) in eligible.iter().enumerate() {
                    for b in &eligible[i + 1..] {
                        commuting &= commute(txn, &own, a, b)?;
                    }
                }
                if commuting {
                    return Ok(0);
                }
                let request = OrderRequest {
                    chooser: creator,
                    holder: TargetEntity::Player { player: creator },
                    shown: None,
                    choice: ReplacementChoice::Order {
                        detail: QuantityOrder::Tokens,
                        applied: lineage.iter().chain(&applied).copied().collect(),
                        offered: eligible.iter().map(|rule| rule.live.key).collect(),
                        optional: false,
                    },
                };
                let ReplacementAnswer::Order { key } = txn.replacement_answer(request)? else {
                    return Err("expected a replacement order answer".into());
                };
                eligible
                    .iter()
                    .position(|rule| Some(rule.live.key) == key)
                    .ok_or_else(|| "replacement answer outside its offer".into())
            },
        )?;
        let Some(chosen) = chosen else {
            return Ok(applied);
        };
        let mut matching = vec![];
        for (index, row) in rows.iter().enumerate() {
            if row.controller == creator && spec_matches(txn, &row.spec, chosen.tokens)? {
                matching.push(index);
            }
        }
        let key = chosen.live.key;
        // CR 614.6: whose instructions the new tokens' recipe comes from.
        let printed = || match (applied_replacement(txn, &key)?, key.as_static()) {
            (_, Some((source, ability))) => Ok(Some(txn.static_origin(source, ability)?.0)),
            (Some(applied), None) => Ok(applied.values),
            (None, None) => Err(String::from("a token replacement is an effect")),
        };
        match chosen.change {
            TokenChange::Multiply { factor } => {
                for &index in &matching {
                    rows[index].count.multiply(factor);
                }
            }
            TokenChange::Substitute { recipes } => {
                let replaced_by = printed()?;
                let (first, others) = recipes.split_first().ok_or("no substitute recipe")?;
                for &index in &matching {
                    rows[index].spec = recipe_spec(first);
                    rows[index].attached = None;
                    rows[index].replaced_by = replaced_by;
                    for recipe in others {
                        rows.push(Row {
                            proposal: None,
                            spec: recipe_spec(recipe),
                            ..rows[index].clone()
                        });
                    }
                }
            }
            TokenChange::Augment { recipe, count } => {
                let first = *matching.first().ok_or("augment without a matching row")?;
                let count = match count {
                    TokenAugmentCount::Fixed { amount } => amount.clone(),
                    TokenAugmentCount::ThatMany => {
                        let mut total = Quantity::zero();
                        for &index in &matching {
                            total.add(&rows[index].count);
                        }
                        total
                    }
                };
                // CR 614.6: the added tokens are created as the replacement
                // describes them; the original instruction's entry state
                // describes only the tokens it creates.
                rows.push(Row {
                    proposal: None,
                    controller: creator,
                    source: rows[first].source,
                    spec: recipe_spec(recipe),
                    original: count.clone(),
                    count,
                    tapped: false,
                    attacking: None,
                    counters: vec![],
                    attached: None,
                    replaced_by: printed()?,
                });
            }
        }
        applied.push(key);
    }
}
