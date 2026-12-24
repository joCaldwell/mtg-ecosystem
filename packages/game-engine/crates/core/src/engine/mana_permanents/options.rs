//! CR 605.3a, 106.6, 734.1: a mana source's abilities as one payment offer
//! describes them, read from each ability's costs, production and steps.
use super::*;
use crate::engine::effects::display::mana_key;
use crate::engine::payments::ManaUse;
use crate::engine::triggers::{
    mana_origin,
    witness::{TapEffects, tap_effects},
};
use mtg_contracts::kir::{Cond, PlayerCounterKind};
use mtg_contracts::mana_spend::ManaUnitRule;
use mtg_view::{ManaEffect, ManaOption, ManaSteps};

/// Most outputs one option lists; past it the color is asked as the ability
/// resolves.
const MAX_OUTPUTS: usize = 16;

/// Most combinations of applied damage rules one offer compares at a time.
const MAX_DAMAGE_ORDERS: usize = 64;

impl RulesTxn {
    /// The abilities `player` may pick on `source`, in the source's pick
    /// order: the `ManaAbility` pick, or the intrinsic color pick.
    #[inline]
    pub(in crate::engine) fn mana_option_identities(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
        mana_option_identities(self, player, source)
    }

    /// CR 605.3a: the `ManaAbility` pick's choices, grants in offer order.
    #[inline]
    pub(in crate::engine) fn ordered_mana_choices(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
        ordered_mana_choices(self, player, source)
    }

    /// Each option `PayAnswer::Activate.option` may name on `source`; empty
    /// when the abilities can't be read. `paying` is the purchase paid and the
    /// marks it tells apart (`payments::asked_marks`).
    #[inline]
    pub(in crate::engine) fn mana_options(
        &self,
        player: PlayerId,
        source: ObjectId,
        paying: Option<(&ManaUse, SourceMarks)>,
    ) -> Vec<ManaOption> {
        mana_options(self, player, source, paying)
    }

    #[inline]
    pub(super) fn mana_option(
        &self,
        player: PlayerId,
        source: ObjectId,
        identity: ManaAbilityIdentity<ObjectId, crate::EffectKey>,
        paying: Option<(&ManaUse, SourceMarks)>,
    ) -> Result<ManaOption, String> {
        mana_option(self, player, source, identity, paying)
    }

    /// Whether the mana ability `identity` of `source` adds no mana now.
    #[inline]
    pub(in crate::engine) fn adds_no_mana(
        &self,
        player: PlayerId,
        source: ObjectId,
        identity: &ManaAbilityIdentity<ObjectId, crate::EffectKey>,
    ) -> Result<bool, String> {
        adds_no_mana(self, player, source, identity)
    }

    /// The mana each choice adds, in the order its question lists them; none
    /// when they are too many or too large to list.
    #[inline]
    fn mana_outputs(
        &self,
        player: PlayerId,
        source: ObjectId,
        ability: &ManaAbility,
    ) -> Result<Vec<Vec<Color>>, String> {
        mana_outputs(self, player, source, ability)
    }
}

fn mana_option_identities(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
    if !txn.is_permanent_mana(source)? {
        return Ok(txn
            .intrinsic_choice_colors(player, source)?
            .into_iter()
            .map(|color| ManaAbilityIdentity::Intrinsic { color })
            .collect());
    }
    if txn.mana_ability_selection(source)? {
        txn.ordered_mana_choices(player, source)
    } else {
        Ok(vec![txn.only_mana_slot(source)?.identity()])
    }
}
fn ordered_mana_choices(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
) -> Result<Vec<ManaAbilityIdentity<ObjectId, crate::EffectKey>>, String> {
    let mut choices = txn.mixed_mana_choices(player, source)?;
    ability_layers::order_grant_offers(txn, &mut choices, |ability| match ability {
        ManaAbilityIdentity::Granted { grant } => {
            let grantor = grant.grantor();
            Some((
                *grant,
                grantor.and_then(|g| txn.object_handle_id(player, *g).ok()),
            ))
        }
        ManaAbilityIdentity::Intrinsic { .. } | ManaAbilityIdentity::Printed { .. } => None,
    });
    Ok(choices)
}
fn mana_options(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    paying: Option<(&ManaUse, SourceMarks)>,
) -> Vec<ManaOption> {
    let Ok(identities) = txn.mana_option_identities(player, source) else {
        return vec![];
    };
    identities
        .into_iter()
        .map(|identity| txn.mana_option(player, source, identity, paying))
        .collect::<Result<_, _>>()
        .unwrap_or_default()
}
fn mana_option(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    identity: ManaAbilityIdentity<ObjectId, crate::EffectKey>,
    paying: Option<(&ManaUse, SourceMarks)>,
) -> Result<ManaOption, String> {
    let (use_on, asked) = paying.map_or((None, SourceMarks::NONE), |(use_on, asked)| {
        (Some(use_on), asked)
    });
    let from = match asked.is_empty() {
        true => SourceMarks::NONE,
        false => txn.source_marks(source)?.among(asked),
    };
    let slot = match identity {
        ManaAbilityIdentity::Intrinsic { color } => {
            let outputs = vec![vec![color]];
            let tap = tap_effects(txn, player, source, &outputs)?;
            let hurt = damage_effect(txn, player, tap.hits)?;
            return Ok(ManaOption {
                kinds: match from.is_empty() {
                    true => Default::default(),
                    false => mana_keys(txn, source, None, from, &outputs)?,
                },
                marks: from.iter().collect(),
                outputs,
                restricted: false,
                rule: String::new(),
                eligible: false,
                cost: None,
                hybrid: vec![],
                effects: hurt.into_iter().collect(),
                reversible: !tap.keeps,
                taps: true,
                left: None,
                then: ManaSteps::None,
            });
        }
        ManaAbilityIdentity::Printed { index } => ManaSlot::Printed(index),
        ManaAbilityIdentity::Granted { grant } => ManaSlot::Granted(grant),
    };
    let ability = txn.mana_ability_at(source, slot)?;
    let mut effects = vec![];
    let costs = &ability.costs;
    if let Some(life) = costs.life() {
        effects.push(ManaEffect::Life {
            amount: Some(life.clone()),
        });
    }
    let sacrificed = costs.has_source_object_cost(ChosenCostAction::Sacrifice);
    if sacrificed {
        effects.push(ManaEffect::Sacrifice { source: true });
    }
    let chosen = costs.chosen().map(|cost| cost.action);
    match chosen {
        Some(ChosenCostAction::Tap) => effects.push(ManaEffect::TapOther),
        Some(ChosenCostAction::Sacrifice) => effects.push(ManaEffect::Sacrifice { source: false }),
        Some(ChosenCostAction::Exile { .. }) => effects.push(ManaEffect::Exile { source: false }),
        Some(ChosenCostAction::ReturnToHand) => {
            effects.push(ManaEffect::ReturnToHand { source: false });
        }
        Some(ChosenCostAction::Discard) => effects.push(ManaEffect::Discard),
        Some(ChosenCostAction::Reveal) => effects.push(ManaEffect::Other),
        None => {}
    }
    for term in &costs.0 {
        let CostTerm::Object {
            cost: ObjectCost::Source { action },
        } = term
        else {
            continue;
        };
        match action {
            ChosenCostAction::Sacrifice => {}
            ChosenCostAction::Exile { .. } => effects.push(ManaEffect::Exile { source: true }),
            ChosenCostAction::ReturnToHand => {
                effects.push(ManaEffect::ReturnToHand { source: true });
            }
            ChosenCostAction::Discard | ChosenCostAction::Reveal | ChosenCostAction::Tap => {
                effects.push(ManaEffect::Other);
            }
        }
    }
    if matches!(ability.limit, Some(Limit::Once {})) {
        effects.push(ManaEffect::LastUse);
    }
    // A cost beyond tapping, mana, hybrid mana, life, energy, sacrifice and a fixed
    // number of the source's counters is a further choice or resource. Each
    // term `moves_no_counter` refuses is named or `Other`, which keeps
    // `tap_stable`'s counter arm sound for Auto.
    let removes_fixed = |term: &CostTerm| matches!(term, CostTerm::RemoveSourceCounters { cost } if cost.amount.fixed().is_some());
    if costs.0.iter().any(removes_fixed) {
        effects.push(ManaEffect::RemoveCounters);
    }
    if let Some(amount) = costs.energy().cloned() {
        effects.push(ManaEffect::Energy { amount });
    }
    if costs.0.iter().any(|term| match term {
        CostTerm::RemoveSourceCounters { .. } => !removes_fixed(term),
        CostTerm::RemovePlayerCounters { counter, .. } => *counter != PlayerCounterKind::Energy,
        CostTerm::PlaceCounters { .. }
        | CostTerm::RemoveChosenCounters { .. }
        | CostTerm::Loyalty { .. } => true,
        CostTerm::Mana { .. }
        | CostTerm::TapSource
        | CostTerm::PayLife { .. }
        | CostTerm::Object { .. } => false,
    }) {
        effects.push(ManaEffect::Other);
    }
    let mut hits = vec![];
    let (then, steps) = step_effects_if(ability.instructions(), &|cond| {
        holds_once_paid(txn, source, &ability, cond)
    });
    for step in steps {
        match step {
            ManaEffect::Damage { amount } => hits.push((source, amount)),
            effect => effects.push(effect),
        }
    }
    let outputs = txn.mana_outputs(player, source, &ability)?;
    let tap = match costs.taps_source() {
        true => tap_effects(txn, player, source, &outputs)?,
        false => TapEffects::default(),
    };
    hits.extend(tap.hits);
    effects.extend(damage_effect(txn, player, hits)?);
    effects.dedup();
    let eligible = spend_eligible(txn, source, &ability, use_on)?;
    Ok(ManaOption {
        kinds: match &ability.spend_restriction {
            Some(rule) if eligible => mana_keys(txn, source, Some(rule), from, &outputs)?,
            None if !from.is_empty() => mana_keys(txn, source, None, from, &outputs)?,
            _ => Default::default(),
        },
        marks: from.iter().collect(),
        outputs,
        restricted: ability.spend_restriction.is_some(),
        rule: match &ability.spend_restriction {
            Some(rule) => {
                effects::display::mana_rule_label(&bound_spend_rule(txn, source, rule)?, player)
            }
            None => String::new(),
        },
        eligible,
        cost: txn.mana_ability_quote(player, source, &ability)?,
        hybrid: ability.hybrid_mana.clone(),
        // CR 734.1: what `keeps_payment` keeps whole.
        reversible: cost_reverses(&ability)
            && ability.then.is_none()
            && !tap.keeps
            && chosen != Some(ChosenCostAction::Sacrifice)
            && !(sacrificed && !txn.current(source)?.merged.is_empty()),
        taps: ability.taps_source(),
        left: if ability.taps_source() {
            txn.mana_uses_left(source, slot, &ability)
        } else if costs.moves_source() || steps_move_source(&ability) {
            Some(1)
        } else {
            chosen_cost::uses_staying(txn, source, slot, &ability, false)
                .and_then(|n| u32::try_from(n).ok())
        },
        then,
        effects,
    })
}
fn adds_no_mana(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    identity: &ManaAbilityIdentity<ObjectId, crate::EffectKey>,
) -> Result<bool, String> {
    let slot = match *identity {
        ManaAbilityIdentity::Intrinsic { .. } => return Ok(false),
        ManaAbilityIdentity::Printed { index } => ManaSlot::Printed(index),
        ManaAbilityIdentity::Granted { grant } => ManaSlot::Granted(grant),
    };
    let ability = txn.mana_ability_at(source, slot)?;
    let outputs = txn.mana_outputs(player, source, &ability)?;
    Ok(matches!(outputs.as_slice(), [only] if only.is_empty()))
}

/// CR 602.2h, 608.2c: whether a step's condition on its source's counters holds
/// once the ability's cost has removed some. `None` for any other condition,
/// and when the count isn't known yet.
fn holds_once_paid(
    txn: &RulesTxn,
    source: ObjectId,
    ability: &ManaAbility,
    condition: &Cond,
) -> Option<bool> {
    let Cond::Compare {
        left:
            Amount::CountersOn {
                object: Ref::Source,
                counter: Some(kind),
            },
        cmp,
        right: Amount::Fixed { value },
    } = condition
    else {
        return None;
    };
    if steps_place_counters(ability) {
        return None;
    }
    let mut left = txn.current(source).ok()?.counter_count(kind);
    for term in &ability.costs.0 {
        match term {
            CostTerm::RemoveSourceCounters { cost } if cost.kind == *kind => {
                left.subtract(cost.amount.fixed()?);
            }
            CostTerm::PlaceCounters { .. } | CostTerm::RemoveChosenCounters { .. } => return None,
            _ => {}
        }
    }
    Some(crate::engine::condition::compare(&left, *cmp, value))
}
fn mana_outputs(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    ability: &ManaAbility,
) -> Result<Vec<Vec<Color>>, String> {
    // The count of counters to remove is announced with the activation.
    if ability.production.paid_output().is_some() {
        return Ok(vec![]);
    }
    let reader = ManaReader::of(player, Some(source));
    let made = txn.mana_made(reader, &ability.production)?;
    Ok(made.outputs(MAX_OUTPUTS).unwrap_or_default())
}

/// By color, the key the pool will show for the mana `source` makes, marked
/// `from` and bound by `rule` (CR 106.6, 603.7e).
fn mana_keys(
    txn: &RulesTxn,
    source: ObjectId,
    rule: Option<&ManaUnitRule>,
    from: SourceMarks,
    outputs: &[Vec<Color>],
) -> Result<BTreeMap<Color, String>, String> {
    let colors: BTreeSet<Color> = outputs.iter().flatten().copied().collect();
    if colors.is_empty() {
        return Ok(BTreeMap::new());
    }
    let bound = rule.map(|rule| bound_spend_rule(txn, source, rule));
    let bound = (bound.transpose()?).map(|rule| Arc::new(rule.bind_origin(mana_origin(source))));
    let mut kind = ManaKind {
        rule: bound,
        from,
        ..ManaKind::plain(Color::C)
    };
    Ok((colors.into_iter())
        .map(|color| {
            kind.color = color;
            (color, mana_key(&kind))
        })
        .collect())
}

/// The one effect for all of `hits` on `player`, each by its own source. No
/// amount when a hit has none.
pub(in crate::engine) fn damage_effect(
    txn: &RulesTxn,
    player: PlayerId,
    hits: Vec<(ObjectId, Option<Quantity>)>,
) -> Result<Option<ManaEffect>, String> {
    if hits.is_empty() {
        return Ok(None);
    }
    let mut sum = Quantity::zero();
    for (source, amount) in hits {
        let dealt = amount.map(|amount| dealt_amount(txn, player, source, amount));
        let Some(dealt) = dealt.transpose()?.flatten() else {
            return Ok(Some(ManaEffect::Damage { amount: None }));
        };
        sum.add(&dealt);
    }
    Ok(Some(ManaEffect::Damage { amount: Some(sum) }))
}

/// CR 614.1a, 615.1: what a hit's `amount` becomes under the live static
/// damage rules. `None` when their order matters (CR 616.1), when one may
/// move the damage, or past `MAX_DAMAGE_ORDERS`. Installed prevention isn't
/// counted, so the amount may be too high but never too low.
fn dealt_amount(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    amount: Quantity,
) -> Result<Option<Quantity>, String> {
    let keys = txn.static_damage_keys()?;
    if keys.is_empty() {
        return Ok(Some(amount));
    }
    let kind = DamageKind::Noncombat;
    let mut hit = resolve::mana_step_damage(txn, player, source, amount, vec![])?;
    // CR 113.8: a trigger may be another player's.
    hit.controller = txn.current(source)?.controller;
    let unpreventable = txn.damage_unpreventable(kind, &hit)?;
    let mut dealt = None;
    // The rules applied so far, in any order, and an amount they leave.
    let mut states = BTreeSet::from([(BTreeSet::new(), hit.amount.clone())]);
    while !states.is_empty() {
        let mut next = BTreeSet::new();
        for (applied, amount) in states {
            hit.amount = amount;
            let mut settled = true;
            for key in keys.iter().filter(|key| !applied.contains(*key)) {
                let EffectKey::StaticAbility { source, ability } = *key else {
                    continue;
                };
                if hit.amount <= Quantity::zero() {
                    break;
                }
                let Some((after, prevented, moved)) =
                    txn.static_damage_application(kind, &hit, source, ability)?
                else {
                    continue;
                };
                if moved.is_some() {
                    return Ok(None);
                }
                if unpreventable && prevented > Quantity::zero() {
                    continue;
                }
                settled = false;
                let mut applied = applied.clone();
                applied.insert(*key);
                next.insert((applied, after));
            }
            if settled && *dealt.get_or_insert_with(|| hit.amount.clone()) != hit.amount {
                return Ok(None);
            }
        }
        if next.len() > MAX_DAMAGE_ORDERS {
            return Ok(None);
        }
        states = next;
    }
    Ok(dealt)
}

/// Whether `use_on` may spend the restricted mana `ability` adds (CR 106.6);
/// the mana carries the source's chosen creature type (CR 607.2d).
fn spend_eligible(
    txn: &RulesTxn,
    source: ObjectId,
    ability: &ManaAbility,
    use_on: Option<&ManaUse>,
) -> Result<bool, String> {
    let (Some(rule), Some(use_on)) = (&ability.spend_restriction, use_on) else {
        return Ok(false);
    };
    Ok(use_on.permits(&bound_spend_rule(txn, source, rule)?))
}

/// CR 607.2d: bind a prospective unit just as production will bind it.
pub(in crate::engine) fn bound_spend_rule(
    txn: &RulesTxn,
    source: ObjectId,
    rule: &ManaUnitRule,
) -> Result<ManaUnitRule, String> {
    let kind = match txn.current(source)?.entry_selection {
        Some(EntrySelection::CreatureType { kind }) => Some(kind),
        _ => None,
    };
    Ok(rule.clone().bind_creature_type(kind))
}
