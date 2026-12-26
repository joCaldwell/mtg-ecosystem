//! Funding codes certify what the choosing player can establish from the
//! published pool and fixed-color intrinsic lands (CR 106, 302.6, 305.6).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::{
    Act, CardKind, CastRole, CastZone, Catalog, Color, KeywordAbility, Quantity, basic_land_color,
};
use mtg_view::*;
use std::collections::BTreeMap;

/// The pool is a lower bound. Ambiguous sources keep a failed payment unknown:
/// mana with a rule depends on the payment, printed mana can have costs or
/// riders, and tokens need not have catalog rows.
#[doc(hidden)]
pub fn intrinsic_supply(
    catalog: &Catalog,
    view: &PermittedView,
) -> (BTreeMap<Color, Quantity>, bool) {
    let Some(payer) = view.players.iter().find(|p| p.player == view.viewer) else {
        return (BTreeMap::new(), false);
    };
    let (ruled, free): (Vec<_>, Vec<_>) =
        (payer.mana.iter().cloned()).partition(|mana| mana.rule.is_some());
    let mut pool = ManaPool(free).available();
    let mut complete = ruled.is_empty();
    for object in view
        .objects
        .iter()
        .filter(|o| o.controller == view.viewer && o.zone == Zone::Battlefield && !o.phased_out)
    {
        if object.token.is_some()
            || !object.granted_abilities.is_empty()
            || catalog
                .definition_by_oracle_id(&object.oracle_id)
                .is_none_or(|d| !d.mana_abilities.is_empty())
        {
            complete = false;
        }
        let Some(ch) = object.characteristics.as_ref() else {
            complete = false;
            continue;
        };
        if object.tapped
            || !ch.has_type(CardKind::Land)
            || ch.has_type(CardKind::Creature)
                && !object.attack_ready
                && !object.has_keyword_ability(KeywordAbility::Haste)
        {
            continue;
        }
        let mut colors = ch.subtypes.iter().filter_map(|s| basic_land_color(s));
        if let Some(color) = colors.next() {
            if colors.next().is_some() {
                complete = false;
            } else {
                pool.entry(color).or_default().add(&1.into());
            }
        }
    }
    (pool, complete)
}
pub(super) fn funding(
    c: &crate::catalog::ObservationCatalog,
    o: &Observation,
    d: &Decision<Viewer>,
) -> Vec<u8> {
    let v = &o.view;
    let battlefield_reducer = std::cell::OnceCell::new();
    let supply = std::cell::OnceCell::new();
    d.candidates
        .iter()
        .map(|candidate| {
            let Candidate::Action { action } = candidate else {
                return 2;
            };
            let h = match action {
                Action::Cast { card } | Action::CastBackFace { card } => card,
                Action::ActivateAbility {
                    object,
                    ability:
                        ActivatedAbilityIdentity::Printed { .. }
                        | ActivatedAbilityIdentity::Gained { .. },
                } => object,
                // CR 113.10a: a granted ability's grantor is priced by the
                // exact rules decision.
                Action::ActivateAbility { .. } => return 2,
                // The exact rules decision prices a face-down or fused cast
                // and the special actions (CR 116.2b, 702.37a, e, 702.102c,
                // 702.143a).
                Action::CastFaceDown { .. }
                | Action::CastFused { .. }
                | Action::TurnFaceUp { .. }
                | Action::ExileFromHand { .. }
                | Action::UnlockDoor { .. } => return 2,
                _ => return 1,
            };
            let Some(obj) = v.objects.iter().find(|obj| &obj.handle == h) else {
                return 2;
            };
            // CR 707.2, 707.9a, 113.7a: an activated ability is read from
            // the values that define it: a copy's copied card, or the card a
            // gained ability is printed on, as that printed ability.
            let (oracle_id, printed) = match action {
                // CR 702.140e: the exact decision prices a merged
                // permanent's ability, which its index alone doesn't place.
                Action::ActivateAbility { .. } if !obj.merged.is_empty() => return 2,
                Action::ActivateAbility {
                    ability: ActivatedAbilityIdentity::Printed { index },
                    ..
                } => (
                    obj.copied_oracle_id.as_deref().unwrap_or(&obj.oracle_id),
                    *index,
                ),
                Action::ActivateAbility {
                    ability: ActivatedAbilityIdentity::Gained { index },
                    ..
                } => match obj.gained_abilities.get(*index as usize) {
                    Some(gained) if gained.face.is_front() => {
                        match gained.location {
                            mtg_view::GainedAbilityLocation::Activated { index } => {
                                (gained.oracle_id.as_str(), index)
                            }
                            // The exact decision prices a quoted activation.
                            mtg_view::GainedAbilityLocation::Exception { .. } => return 2,
                            mtg_view::GainedAbilityLocation::Triggered { .. } => return 2,
                        }
                    }
                    _ => return 2,
                },
                _ => (obj.oracle_id.as_str(), 0),
            };
            let Some(def) = c.definition_by_oracle_id(oracle_id) else {
                return 2;
            };
            // Alternate-face costs are handled by the exact rules decision.
            // This advisory filter has no review for modal double-faced cards.
            if def.back_face.is_some() {
                return 2;
            }
            // CR 118.9, 702.74a: a hand or command-zone cast may announce
            // the printed alternative cost instead of the mana cost.
            let mut alternative = None;
            let (cost, hybrid) = match action {
                Action::Cast { .. } => {
                    if c.reduces_cost(&obj.oracle_id)
                        || *battlefield_reducer.get_or_init(|| c.has_visible_reducer(v))
                    {
                        return 2;
                    }
                    // CR 118.9: a graveyard cast can replace the mana cost.
                    let mut cost = def
                        .opening(CastZone::Graveyard)
                        .filter(|(_, option)| {
                            matches!(obj.zone, Zone::Graveyard { .. })
                                && option.role == CastRole::Instead
                        })
                        .map_or_else(
                            || def.characteristics.mana_cost.clone(),
                            |(_, option)| option.cost().base_mana(),
                        );
                    if matches!(obj.zone, Zone::Command { .. })
                        && let Some(commander) = v
                            .commanders
                            .iter()
                            .find(|r| r.history.owner == v.viewer && r.oracle_id == obj.oracle_id)
                    {
                        cost.generic.add(&commander.next_tax);
                    }
                    if let Some((_, printed)) = def.alternative()
                        && matches!(obj.zone, Zone::Hand { .. } | Zone::Command { .. })
                        && let Some(mana) = printed.cost().mana_only()
                    {
                        let mut alt = mana.clone();
                        alt.generic.add(&cost.generic);
                        alt.generic.subtract(&def.characteristics.mana_cost.generic);
                        alternative = Some(alt);
                    }
                    (cost, def.characteristics.hybrid_mana.as_slice())
                }
                Action::ActivateAbility { .. } => {
                    let Some(a) = def.activated.get(printed as usize) else {
                        return 2;
                    };
                    let (cost, terms) = (a.cost(), &a.cost().terms);
                    let singleton = terms.len() + usize::from(cost.mana.is_some()) == 1;
                    if terms.things().is_none()
                        && !cost.tap_life_sacrifice()
                        && ((!singleton && terms.taps_source())
                            || (terms.source_act(Act::Sacrifice)
                                && (!singleton
                                    || def.characteristics.kind
                                        != mtg_contracts::CardKind::Creature)))
                    {
                        return 2;
                    }
                    let Some(mana) = cost.base().filter(|_| !terms.source_act(Act::Exile)) else {
                        return 1;
                    };
                    // CR 107.4e-f: a hybrid announcement is not a fixed cost;
                    // an X of 0 is the cheapest announcement.
                    (mana.clone(), cost.hybrid())
                }
                _ => unreachable!(),
            };
            let (pool, complete) = supply.get_or_init(|| intrinsic_supply(c, v));
            let pays_fixed = mtg_contracts::mana_spend::spend(&cost, pool).is_some()
                || alternative
                    .as_ref()
                    .is_some_and(|alt| mtg_contracts::mana_spend::spend(alt, pool).is_some());
            match (pays_fixed, hybrid.is_empty(), *complete) {
                (true, true, _) => 1,
                (false, _, true) => 0,
                _ => 2,
            }
        })
        .collect()
}
