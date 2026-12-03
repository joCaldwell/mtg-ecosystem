//! Finite public-information planner for the v16 mana pool. No native state,
//! hidden hands, library order, receipts or query recovery data are consulted.
use super::*;
use mtg_contracts::kir::{Amount, Pred, Ref, SetExpr, ZoneExpr};
use mtg_contracts::{
    KeywordAbility, ManaAbility, ManaLandController, ManaProduction, ManaReplacementCondition,
    basic_land_color,
};
use mtg_core::{ManaAbilityIdentity, PermittedView, query};
use std::collections::BTreeSet;

/// CR 113.10a, 613.1f: each mana ability statics grant `o`, read from its
/// grantor's printed static: the view names each grant, not its text. A
/// grant whose grantor this catalog cannot read is not planned.
pub(super) fn granted_mana<'a>(
    catalog: &'a Catalog,
    view: &'a PermittedView,
    o: &'a mtg_core::VisibleObject,
) -> impl Iterator<Item = (&'a mtg_core::GrantedAbilityId, &'a ManaAbility)> + 'a {
    o.granted_abilities.iter().filter_map(move |granted| {
        let id = &granted.id;
        let grantor = view.objects.iter().find(|x| x.handle == id.grantor)?;
        let d = definition(catalog, &grantor.oracle_id).ok()?;
        let mtg_contracts::StaticEffect::Continuous { changes, .. } =
            &d.static_abilities.get(id.static_ability as usize)?.effect
        else {
            return None;
        };
        match changes.get(id.change as usize)? {
            mtg_contracts::kir::Change::GrantAbility {
                ability: mtg_contracts::kir::GrantedAbility::Mana(ability),
            } => Some((id, ability)),
            _ => None,
        }
    })
}

#[derive(Clone)]
pub(super) struct PlannedMana {
    pub source: ObjectHandle,
    pub color: Option<Color>,
    pub bundle: Option<Vec<Color>>,
    pub ability: Option<ManaAbilityIdentity>,
    pub tap_other: Option<ObjectHandle>,
    /// CR 107.4e, 605.3a: the announced alternative of each hybrid symbol
    /// of the ability's cost, in printed order.
    pub hybrid: Vec<mtg_contracts::HybridPayment>,
}
struct Source<'a> {
    object_index: usize,
    ability: ManaAbilityIdentity,
    handle: &'a ObjectHandle,
    land: bool,
    taps: bool,
    tap_other: Option<mtg_contracts::ChosenObjectCost>,
    amount: Quantity,
    production: ManaProduction,
    choose_bundle: bool,
    colors: Vec<Color>,
    cost: Option<ManaCost>,
    /// The hybrid announcement this source's `cost` assumes.
    hybrid: Vec<mtg_contracts::HybridPayment>,
    /// Pays life or performs a rider (damage, life gain): used last.
    harm: bool,
}
struct Planner<'a> {
    catalog: &'a Catalog,
    view: &'a PermittedView,
    reserved: &'a [&'a ObjectHandle],
    exclude: Option<&'a ObjectHandle>,
    sources: Vec<Source<'a>>,
    used: Vec<bool>,
    tapped: Vec<bool>,
    pool: BTreeMap<Color, Quantity>,
    scoped_mana: BTreeMap<Color, Quantity>,
    plan: Vec<PlannedMana>,
}
pub(super) fn repeated_amount(
    operand: &Amount,
    source: Option<&mtg_core::VisibleObject>,
    count: impl FnOnce(&ZoneExpr, &Pred) -> usize,
) -> Quantity {
    match operand {
        Amount::Count {
            set: SetExpr::Matching { zone, filter },
        } => Quantity::from(i64::try_from(count(zone, filter)).expect("bounded visible objects")),
        Amount::CountersOn {
            object: Ref::Source,
            counter: Some(counter),
        } => source.map_or_else(Quantity::zero, |object| object.counter_count(counter)),
        Amount::Times { factor, of } => {
            let mut value = repeated_amount(of, source, count);
            value.multiply(factor);
            value
        }
        _ => Quantity::zero(),
    }
}

impl Planner<'_> {
    fn tap_helper(&self, source: &Source<'_>) -> Option<usize> {
        let cost = source.tap_other.as_ref()?;
        self.view
            .objects
            .iter()
            .enumerate()
            .filter(|(index, object)| {
                (*index != source.object_index || !source.taps && !cost.another)
                    && !self.used[*index]
                    && !self.tapped[*index]
                    && !object.tapped
                    && controlled_permanent(self.view, object)
                    && self.exclude != Some(&object.handle)
                    && !self.reserved.contains(&&object.handle)
                    && query::matches_battlefield_pred(
                        &query::in_view(self.view, object),
                        self.view.viewer,
                        &cost.filter,
                    )
                    .is_yes()
            })
            // The helper may be summoning sick. Prefer one that cannot pay a tap
            // symbol, then one without a mana source in this payment plan.
            .min_by_key(|(index, object)| {
                (
                    available_tap(object),
                    self.sources.iter().any(|s| s.object_index == *index),
                    *index,
                )
            })
            .map(|(index, _)| index)
    }

    fn amount(&self, source: &Source<'_>, color: Option<Color>) -> Quantity {
        if matches!(source.production, ManaProduction::ChooseDevotion {}) {
            return color.map_or_else(Quantity::zero, |color| {
                devotion(self.view, self.view.viewer, color)
            });
        }
        let ManaProduction::Repeated { count, .. } = &source.production else {
            return source.amount.clone();
        };
        repeated_amount(
            count,
            self.view.objects.get(source.object_index),
            |zone, filter| {
                self.view
                    .objects
                    .iter()
                    .enumerate()
                    .filter(|(index, object)| {
                        let mut facts = mtg_core::query::in_view(self.view, object);
                        if *index == source.object_index || self.tapped[*index] {
                            facts = facts.after_tap();
                        }
                        // Reserved convokers and improvisers are still untapped during
                        // mana production (CR 601.2g–h). Require a match in both states
                        // so a reserved tap can never improve the counted mana quote.
                        mtg_core::query::matches_zone_pred(&facts, self.view.viewer, zone, filter)
                            .is_yes()
                            && (!self.reserved.contains(&&object.handle)
                                || mtg_core::query::matches_zone_pred(
                                    &facts.after_tap(),
                                    self.view.viewer,
                                    zone,
                                    filter,
                                )
                                .is_yes())
                    })
                    .count()
            },
        )
    }

    fn balance(&self, color: &Color, nested: bool) -> Quantity {
        let mut amount = self.pool.get(color).cloned().unwrap_or_default();
        if !nested && let Some(spell) = self.scoped_mana.get(color) {
            amount.add(spell);
        }
        amount
    }

    fn can_fund(&self, cost: &ManaCost, nested: bool) -> bool {
        let mut pool = self.pool.clone();
        if !nested {
            for (color, amount) in &self.scoped_mana {
                pool.entry(*color).or_default().add(amount);
            }
        }
        spend(cost, &pool).is_some()
    }

    fn fund(&mut self, cost: &ManaCost, nested: bool) -> bool {
        let mut required = BTreeMap::<Color, Quantity>::new();
        for c in &cost.colored {
            required.entry(*c).or_default().add(&1.into());
        }
        // A source whose own cost cannot be funded (one filter-land
        // announcement) is skipped, and its object stays free for another
        // announcement of the same ability (CR 107.4e, 605.3a).
        let mut skipped = vec![false; self.sources.len()];
        for _ in 0..=2 * self.sources.len() {
            if self.can_fund(cost, nested) {
                return true;
            }
            let needed = required
                .iter()
                .filter_map(|(&color, amount)| {
                    let available = self.balance(&color, nested);
                    (available < *amount).then(|| {
                        let mut missing = amount.clone();
                        missing.subtract(&available);
                        (color, missing)
                    })
                })
                .collect::<BTreeMap<_, _>>();
            let deficit = needed.keys().next().copied();
            let chosen = self
                .sources
                .iter()
                .enumerate()
                .filter(|(index, source)| !self.used[source.object_index] && !skipped[*index])
                .filter(|(_, source)| {
                    source.tap_other.is_none() || self.tap_helper(source).is_some()
                })
                .filter(|(_, source)| deficit.is_none_or(|color| source.colors.contains(&color)))
                .filter(|(_, source)| {
                    !matches!(source.production, ManaProduction::Repeated { .. })
                        || self.amount(source, None) > Quantity::zero()
                })
                .min_by_key(|(index, source)| {
                    let mut needed = needed.clone();
                    let mut useful = Quantity::zero();
                    let color = deficit.or_else(|| source.colors.first().copied());
                    let symbols = match &source.production {
                        ManaProduction::Fixed { symbols }
                        | ManaProduction::Repeated { symbols, .. } => symbols.as_slice(),
                        _ => color.as_slice(),
                    };
                    let output = self.amount(source, color);
                    for symbol in symbols {
                        if let Some(missing) = needed.get_mut(symbol) {
                            let amount = missing.clone().min(output.clone());
                            missing.subtract(&amount);
                            useful.add(&amount);
                        }
                    }
                    (
                        source.cost.is_some(),
                        source
                            .cost
                            .as_ref()
                            .is_some_and(|cost| spend(cost, &self.pool).is_none()),
                        source.harm,
                        std::cmp::Reverse(useful),
                        source.tap_other.is_some(),
                        source.colors.len(),
                        source.land,
                        *index,
                    )
                })
                .map(|(index, _)| index);
            let Some(i) = chosen else { return false };
            let saved = (
                self.used.clone(),
                self.tapped.clone(),
                self.pool.clone(),
                self.plan.len(),
            );
            self.used[self.sources[i].object_index] = true;
            if self.fund_source_cost(i).is_none() {
                (self.used, self.tapped, self.pool) = (saved.0, saved.1, saved.2);
                self.plan.truncate(saved.3);
                skipped[i] = true;
                continue;
            }
            let source = &self.sources[i];
            let tap_other = self.tap_helper(source);
            let colors = if matches!(source.production, ManaProduction::LandsCouldProduce { .. })
                && (source.taps || self.tapped.iter().any(|tapped| *tapped))
            {
                let mut view = self.view.clone();
                for (index, object) in view.objects.iter_mut().enumerate() {
                    object.tapped |=
                        self.tapped[index] || (index == source.object_index && source.taps);
                }
                production_colors(
                    self.catalog,
                    &view,
                    &source.production,
                    view.viewer,
                    Some(&view.objects[source.object_index]),
                )
            } else {
                source.colors.clone()
            };
            let color = match source.production {
                ManaProduction::Fixed { .. } | ManaProduction::Repeated { .. } => None,
                _ => deficit
                    .filter(|color| colors.contains(color))
                    .or_else(|| colors.first().copied()),
            };
            let symbols = match &source.production {
                ManaProduction::Fixed { symbols } | ManaProduction::Repeated { symbols, .. } => {
                    symbols.as_slice()
                }
                _ => color.as_slice(),
            };
            let amount = self.amount(source, color);
            self.tapped[source.object_index] = source.taps;
            if let Some(helper) = tap_other {
                self.tapped[helper] = true;
                self.used[helper] = true;
            }
            for &c in symbols {
                self.pool.entry(c).or_default().add(&amount);
            }
            self.plan.push(PlannedMana {
                source: source.handle.clone(),
                ability: Some(source.ability.clone()),
                tap_other: tap_other.map(|index| self.view.objects[index].handle.clone()),
                color,
                bundle: source.choose_bundle.then(|| symbols.to_vec()),
                hybrid: source.hybrid.clone(),
            });
        }
        false
    }

    fn fund_source_cost(&mut self, index: usize) -> Option<usize> {
        let Some(cost) = self.sources[index].cost.clone() else {
            return Some(index);
        };
        if spend(&cost, &self.pool).is_none() && !self.fund(&cost, true) {
            return None;
        }
        for (color, quantity) in spend(&cost, &self.pool)? {
            self.pool.get_mut(&color)?.subtract(&quantity);
        }
        Some(index)
    }
}

/// CR 107.4e, 601.2f, 602.2b: every announcement of the ability's hybrid
/// symbols with the mana cost it fixes, in candidate order; an ability
/// without hybrid symbols has its one printed cost.
fn hybrid_costs(
    ability: &ManaAbility,
) -> Vec<(Option<ManaCost>, Vec<mtg_contracts::HybridPayment>)> {
    let mut costs = vec![(ability.costs.mana().cloned(), vec![])];
    for symbol in &ability.hybrid_mana {
        costs = costs
            .into_iter()
            .flat_map(|(cost, chosen)| {
                symbol.colors.iter().filter_map(move |payment| {
                    let color = payment.color()?;
                    let mut cost = cost.clone().unwrap_or(ManaCost {
                        generic: Quantity::zero(),
                        colored: vec![],
                    });
                    cost.colored.push(color);
                    let mut chosen = chosen.clone();
                    chosen.push(*payment);
                    Some((Some(cost), chosen))
                })
            })
            .collect();
    }
    costs
}

/// CR 903.4: the combined color identity of `player`'s commanders, as the
/// engine reads it from their public commander histories.
fn commander_colors(view: &PermittedView, player: PlayerId) -> Vec<Color> {
    view.commanders
        .iter()
        .filter(|c| c.history.owner == player)
        .flat_map(|c| c.history.color_identity.iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn controlled_permanent(view: &PermittedView, object: &mtg_core::VisibleObject) -> bool {
    object.zone == Zone::Battlefield && !object.phased_out && object.controller == view.viewer
}

pub(crate) fn available_tap(object: &mtg_core::VisibleObject) -> bool {
    !object.tapped
        && (!object
            .characteristics
            .as_ref()
            .is_some_and(|c| c.has_type(CardKind::Creature))
            || object.attack_ready
            || object.keywords.contains(&KeywordAbility::Haste))
}

fn usable_printed(
    ability: &ManaAbility,
    object: &mtg_core::VisibleObject,
    life: &Quantity,
) -> bool {
    !ability
        .costs
        .has_source_object_cost(mtg_contracts::ChosenCostAction::Sacrifice)
        && ability
            .costs
            .chosen()
            .is_none_or(|cost| cost.action == mtg_contracts::ChosenCostAction::Tap)
        && ability.costs.life().is_none_or(|n| life >= n)
        && (!ability.taps_source() || available_tap(object))
        && ability
            .costs
            .removed_counters()
            .is_none_or(|cost| object.can_remove_counters(cost))
        && !(ability.restriction.is_some() && object.mana_ability_used == Some(true))
}

/// CR 602.5: whether an "Activate only if" condition provably holds in the
/// permitted view, read the way the rules core reads it. Each counted object
/// must be decided from public facts; an undecided object or an unaudited
/// condition leaves the source out, so a plan never names a source the
/// payment window may not offer.
fn condition_holds(
    view: &PermittedView,
    source: &mtg_core::VisibleObject,
    condition: Option<&mtg_contracts::kir::Cond>,
) -> bool {
    use mtg_contracts::kir::{CondSite, check_cond};
    let Some(condition) = condition else {
        return true;
    };
    check_cond(CondSite::Activation { source: true }, condition).is_ok()
        && view_condition(view, view.viewer, Some(source), condition, true) == Some(true)
}

/// A condition read from the permitted view: battlefield counts, the
/// viewer's graveyard and hand size, and the source's own facts. `None`
/// when any read is undecided or is not planned from the view (turn
/// history, opponents' boards, names, life). With `taps`, a read of tapped
/// status is undecided: the plan's own taps would change it.
fn view_condition(
    view: &PermittedView,
    you: PlayerId,
    source: Option<&mtg_core::VisibleObject>,
    condition: &mtg_contracts::kir::Cond,
    taps: bool,
) -> Option<bool> {
    use mtg_contracts::kir::{Amount, Atom, Cmp, Cond, Pred, Ref, SetExpr, ZoneExpr};
    use mtg_core::query::{Tri, in_view, matches_battlefield_pred, matches_pred};
    fn reads_tapped(atoms: &[Atom]) -> bool {
        atoms.iter().any(|a| match a {
            Atom::Tapped | Atom::Untapped => true,
            Atom::AnyOf { alternatives } => alternatives.iter().any(|p| reads_tapped(&p.0)),
            _ => false,
        })
    }
    let usable = |filter: &Pred| !(taps && reads_tapped(&filter.0));
    let decided = |answers: &mut dyn Iterator<Item = Tri>| -> Option<i64> {
        let mut count = 0i64;
        for answer in answers {
            match answer {
                Tri::Yes => count += 1,
                Tri::No => {}
                Tri::Unknown => return None,
            }
        }
        Some(count)
    };
    let count = |set: &SetExpr| -> Option<i64> {
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } if usable(filter) => decided(
                &mut view
                    .objects
                    .iter()
                    .filter(|o| o.zone == Zone::Battlefield)
                    .map(|o| matches_battlefield_pred(&in_view(view, o), you, filter)),
            ),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } if of.is_you() => decided(
                &mut view
                    .objects
                    .iter()
                    .filter(|o| o.zone == (Zone::Graveyard { owner: you }) && o.token.is_none())
                    .map(|o| matches_pred(&in_view(view, o), you, filter)),
            ),
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if of.is_you() && filter.0.is_empty() => view
                .players
                .iter()
                .find(|p| p.player == you)
                .map(|p| i64::from(p.hand_count)),
            _ => None,
        }
    };
    match condition {
        Cond::Not { condition } => {
            view_condition(view, you, source, condition, taps).map(|held| !held)
        }
        Cond::All { conditions } => conditions
            .iter()
            .map(|c| view_condition(view, you, source, c, taps))
            .collect::<Option<Vec<_>>>()
            .map(|held| held.into_iter().all(|h| h)),
        Cond::Exists { set } => count(set).map(|n| n > 0),
        Cond::Compare {
            left: Amount::Count { set },
            cmp,
            right: Amount::Fixed { value },
        } => {
            let actual = Quantity::from(count(set)?);
            Some(match cmp {
                Cmp::AtLeast => actual >= *value,
                Cmp::AtMost => actual <= *value,
                Cmp::Exactly => actual == *value,
            })
        }
        Cond::Satisfies {
            object: Ref::Source,
            filter,
        } if usable(filter) => match matches_pred(&in_view(view, source?), you, filter) {
            Tri::Yes => Some(true),
            Tri::No => Some(false),
            Tri::Unknown => None,
        },
        _ => None,
    }
}

/// The colors one ability of a permanent `controller` controls produces.
pub(super) fn devotion(view: &PermittedView, player: PlayerId, color: Color) -> Quantity {
    let symbols: usize = view
        .objects
        .iter()
        .filter(|object| {
            object.zone == Zone::Battlefield && !object.phased_out && object.controller == player
        })
        .filter_map(|object| object.characteristics.as_ref())
        .map(|c| c.devotion_symbols(&[color]))
        .sum();
    Quantity::from(i64::try_from(symbols).expect("bounded visible devotion"))
}

fn production_colors(
    catalog: &Catalog,
    view: &PermittedView,
    mana: &ManaProduction,
    controller: PlayerId,
    source: Option<&mtg_core::VisibleObject>,
) -> Vec<Color> {
    match active_production(view, controller, mana) {
        ManaProduction::Fixed { symbols } => symbols.clone(),
        ManaProduction::SourceChosenColor => vec![],
        ManaProduction::Instead { .. } => vec![],
        // Counted board sources may become productive as earlier sources
        // tap. The planner checks their live projected count before use.
        ManaProduction::Repeated { symbols, count } => {
            if repeated_amount(count, source, |_, _| 1) > Quantity::zero() {
                symbols.clone()
            } else {
                vec![]
            }
        }
        ManaProduction::Bundles { options } => options.iter().flatten().copied().collect(),
        ManaProduction::AnyColor => vec![Color::W, Color::U, Color::B, Color::R, Color::G],
        ManaProduction::ChooseDevotion {} => [Color::W, Color::U, Color::B, Color::R, Color::G]
            .into_iter()
            .filter(|color| devotion(view, controller, *color) > Quantity::zero())
            .collect(),
        ManaProduction::CommanderColor => commander_colors(view, controller),
        // Unbound, a choice that includes the entry color knows only its
        // printed colors.
        ManaProduction::Choose { colors, .. } => colors.clone(),
        ManaProduction::LandsCouldProduce {
            controller: lands,
            colors_only,
        } => lands_could_produce(
            &could_produce_table(catalog, view),
            controller,
            *lands,
            *colors_only,
        ),
    }
}

/// CR 614.15, 605.3b, 106.7: choose the branch from the controller's
/// public board or current land-play count. Admitted tests ignore taps.
pub(super) fn active_production<'a>(
    view: &PermittedView,
    controller: PlayerId,
    production: &'a ManaProduction,
) -> &'a ManaProduction {
    let ManaProduction::Instead {
        condition,
        original,
        replacement,
    } = production
    else {
        return production;
    };
    let replace = match condition {
        ManaReplacementCondition::Controlled { condition } => {
            view_condition(view, controller, None, condition, false) == Some(true)
        }
        ManaReplacementCondition::LandPlayedThisTurn => {
            view.active == Some(controller) && view.turn.lands_played > 0
        }
    };
    if replace { replacement } else { original }
}

fn names_land(player: PlayerId, lands: ManaLandController, land_controller: PlayerId) -> bool {
    match lands {
        ManaLandController::You => land_controller == player,
        ManaLandController::Opponents => land_controller != player,
    }
}

/// CR 106.7 over the public battlefield, with the engine's semantics: each
/// land's types seed from its intrinsic and defined productions, relative to
/// its own controller; "could produce" lands then add the types of the lands
/// they name until nothing changes (a least fixed point, independent of
/// object order). Keyed by object index.
fn could_produce_table(
    catalog: &Catalog,
    view: &PermittedView,
) -> BTreeMap<usize, (PlayerId, BTreeSet<Color>)> {
    let mut table = BTreeMap::new();
    let mut reads = vec![];
    for (index, o) in view.objects.iter().enumerate() {
        let Ok(d) = definition(catalog, &o.oracle_id) else {
            continue;
        };
        let c = o.characteristics.as_ref().unwrap_or(&d.characteristics);
        if o.zone != Zone::Battlefield || o.phased_out || !c.has_type(CardKind::Land) {
            continue;
        }
        let mut types: BTreeSet<Color> = c
            .subtypes
            .iter()
            .filter_map(|s| basic_land_color(s))
            .collect();
        // CR 106.7, 113.10a: granted abilities are abilities the land has.
        let granted = granted_mana(catalog, view, o).map(|(_, a)| a);
        for ability in d.mana_abilities.iter().chain(granted) {
            match &ability.production {
                ManaProduction::LandsCouldProduce {
                    controller,
                    colors_only,
                } => reads.push((index, *controller, *colors_only)),
                ManaProduction::Repeated { symbols, count } => {
                    let value = repeated_amount(count, Some(o), |zone, filter| {
                        view.objects
                            .iter()
                            .filter(|object| {
                                mtg_core::query::matches_zone_pred(
                                    &mtg_core::query::in_view(view, object),
                                    o.controller,
                                    zone,
                                    filter,
                                )
                                .is_yes()
                            })
                            .count()
                    });
                    if value > Quantity::zero() {
                        types.extend(symbols);
                    }
                }
                production => {
                    let production =
                        production.bind_color(o.entry_selection.and_then(|choice| choice.color()));
                    types.extend(production_colors(
                        catalog,
                        view,
                        &production,
                        o.controller,
                        Some(o),
                    ))
                }
            }
        }
        table.insert(index, (o.controller, types));
    }
    loop {
        let mut changed = false;
        for &(index, lands, colors_only) in &reads {
            let owner = table[&index].0;
            let mut found: BTreeSet<Color> = table
                .values()
                .filter(|(controller, _)| names_land(owner, lands, *controller))
                .flat_map(|(_, types)| types.iter().copied())
                .collect();
            if colors_only {
                found.remove(&Color::C);
            }
            let types = &mut table.get_mut(&index).expect("table land").1;
            let before = types.len();
            types.extend(found);
            changed |= types.len() != before;
        }
        if !changed {
            return table;
        }
    }
}

fn lands_could_produce(
    table: &BTreeMap<usize, (PlayerId, BTreeSet<Color>)>,
    player: PlayerId,
    lands: ManaLandController,
    colors_only: bool,
) -> Vec<Color> {
    let mut colors: BTreeSet<Color> = table
        .values()
        .filter(|(controller, _)| names_land(player, lands, *controller))
        .flat_map(|(_, types)| types.iter().copied())
        .collect();
    if colors_only {
        colors.remove(&Color::C);
    }
    colors.into_iter().collect()
}

pub(super) fn spendable_pool(view: &PermittedView) -> Option<BTreeMap<Color, Quantity>> {
    let player = view.players.iter().find(|p| p.player == view.viewer)?;
    Some(player.mana.clone())
}

pub(super) fn plan_for(
    catalog: &Catalog,
    view: &PermittedView,
    cost: &ManaCost,
    exclude: Option<&ObjectHandle>,
) -> Option<std::collections::VecDeque<PlannedMana>> {
    plan_for_payment(catalog, view, cost, exclude, &[])
}

pub(super) fn plan_for_payment(
    catalog: &Catalog,
    view: &PermittedView,
    cost: &ManaCost,
    exclude: Option<&ObjectHandle>,
    eligible: &[mtg_contracts::RestrictedMana],
) -> Option<std::collections::VecDeque<PlannedMana>> {
    plan_with_reservations(catalog, view, cost, exclude, eligible, &[])
}

pub(super) fn plan_with_reservations(
    catalog: &Catalog,
    view: &PermittedView,
    cost: &ManaCost,
    exclude: Option<&ObjectHandle>,
    eligible: &[mtg_contracts::RestrictedMana],
    reserved: &[&ObjectHandle],
) -> Option<std::collections::VecDeque<PlannedMana>> {
    let pool = spendable_pool(view)?;
    let mut scoped_mana = BTreeMap::<Color, Quantity>::new();
    for unit in eligible {
        scoped_mana.entry(unit.color).or_default().add(&unit.amount);
    }
    let mut sources = vec![];
    for (object_index, o) in view.objects.iter().enumerate() {
        if !controlled_permanent(view, o)
            || exclude == Some(&o.handle)
            || reserved.contains(&&o.handle)
        {
            continue;
        }
        // A token plans only the abilities statics grant it (CR 113.10a);
        // its own printed and intrinsic mana are not planned.
        let d = match (&o.token, definition(catalog, &o.oracle_id)) {
            (None, Ok(d)) => Some(d),
            (None, Err(_)) => continue,
            (Some(_), _) if o.granted_abilities.is_empty() => continue,
            (Some(_), _) => None,
        };
        let Some(c) = o.characteristics.as_ref().or(d.map(|d| &d.characteristics)) else {
            continue;
        };
        let land = c.has_type(CardKind::Land);
        let life = view
            .players
            .iter()
            .find(|p| p.player == view.viewer)
            .map(|p| p.life.clone())
            .unwrap_or_default();
        let printed = d
            .iter()
            .flat_map(|d| d.mana_abilities.iter().enumerate())
            .map(|(index, a)| {
                (
                    ManaAbilityIdentity::Printed {
                        index: index as u32,
                    },
                    a,
                )
            });
        let granted = granted_mana(catalog, view, o).map(|(id, a)| {
            (
                ManaAbilityIdentity::Granted { grant: id.clone() },
                a,
            )
        });
        for (identity, ability) in printed.chain(granted) {
            if ability
                .spend_restriction
                .as_ref()
                .is_some_and(|rule| !rule.permits_resolution_payment())
                || !usable_printed(ability, o, &life)
                || !condition_holds(view, o, ability.condition.as_ref())
            {
                continue;
            }
            let productions = match active_production(view, o.controller, &ability.production) {
                ManaProduction::Bundles { options } => options
                    .iter()
                    .cloned()
                    .map(|symbols| (ManaProduction::Fixed { symbols }, true))
                    .collect(),
                production => vec![(
                    production.bind_color(o.entry_selection.and_then(|choice| choice.color())),
                    false,
                )],
            };
            for (production, choose_bundle) in productions {
                let colors = production_colors(catalog, view, &production, view.viewer, Some(o));
                if colors.is_empty() {
                    continue;
                }
                // CR 107.4e, 602.2b: each announcement fixes one cost; the
                // object is still used at most once.
                for (cost, hybrid) in hybrid_costs(ability) {
                    sources.push(Source {
                        object_index,
                        ability: identity.clone(),
                        handle: &o.handle,
                        amount: match &production {
                            ManaProduction::Choose { amount, .. } => amount.clone(),
                            _ => 1.into(),
                        },
                        land,
                        taps: ability.taps_source(),
                        tap_other: ability.costs.chosen().cloned(),
                        production: production.clone(),
                        choose_bundle,
                        colors: colors.clone(),
                        cost,
                        hybrid,
                        harm: !ability.riders.is_empty() || ability.costs.life().is_some(),
                    });
                }
            }
        }
        if land && d.is_some() && available_tap(o) {
            for color in c
                .subtypes
                .iter()
                .filter_map(|subtype| basic_land_color(subtype))
            {
                sources.push(Source {
                    object_index,
                    ability: ManaAbilityIdentity::Intrinsic { color },
                    handle: &o.handle,
                    amount: 1.into(),
                    land,
                    taps: true,
                    tap_other: None,
                    production: ManaProduction::Fixed {
                        symbols: vec![color],
                    },
                    choose_bundle: false,
                    colors: vec![color],
                    cost: None,
                    hybrid: vec![],
                    harm: false,
                });
            }
        }
    }
    let mut planner = Planner {
        catalog,
        view,
        reserved,
        exclude,
        sources,
        used: vec![false; view.objects.len()],
        tapped: vec![false; view.objects.len()],
        pool,
        scoped_mana,
        plan: vec![],
    };
    planner.fund(cost, false).then(|| planner.plan.into())
}

/// CR 107.4e-f, 601.2f: the first announcement whose `cost` plus its
/// announced mana the view funds.
pub(super) fn hybrid_plan(
    catalog: &Catalog,
    view: &mtg_core::PermittedView,
    cost: ManaCost,
    symbols: &[mtg_contracts::ColorHybridSymbol],
) -> Option<(
    Vec<mtg_contracts::HybridPayment>,
    std::collections::VecDeque<PlannedMana>,
)> {
    first_announcement(view, symbols, |choices| {
        let mut total = cost.clone();
        for choice in choices {
            choice.add_to(&mut total);
        }
        plan_with_reservations(catalog, view, &total, None, &[], &[])
    })
}

/// CR 107.4e-f, 119.4: the first announcement, one alternative per symbol in
/// candidate order (each symbol's colored alternative first), whose
/// Phyrexian life the viewer can pay and that `fund` accepts. The choices
/// are enumerated lazily, so the first viable one allocates nothing more.
pub(super) fn first_announcement<T>(
    view: &PermittedView,
    symbols: &[mtg_contracts::ColorHybridSymbol],
    mut fund: impl FnMut(&[mtg_contracts::HybridPayment]) -> Option<T>,
) -> Option<(Vec<mtg_contracts::HybridPayment>, T)> {
    use mtg_contracts::HybridPayment;
    let payer = view.players.iter().find(|p| p.player == view.viewer)?;
    let mut digits = vec![0usize; symbols.len()];
    let mut choices: Vec<HybridPayment> = symbols.iter().map(|s| s.colors[0]).collect();
    loop {
        let life = choices
            .iter()
            .filter(|c| **c == HybridPayment::PayTwoLife)
            .count();
        let payable = life == 0 || payer.life >= Quantity::from(2 * life as i64);
        if payable && let Some(found) = fund(&choices) {
            return Some((choices, found));
        }
        // Advance the last symbol fastest, so earlier symbols keep their
        // colored alternative longest.
        let mut i = symbols.len();
        loop {
            if i == 0 {
                return None;
            }
            i -= 1;
            digits[i] += 1;
            if digits[i] < symbols[i].colors.len() {
                choices[i] = symbols[i].colors[digits[i]];
                break;
            }
            digits[i] = 0;
            choices[i] = symbols[i].colors[0];
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use mtg_compiler::compile_frozen_witness as compile_fixture;
    use mtg_core::{
        Budget, CommanderHistory, Game, MatchConfig, Prepared, QueryResult, QueryValue,
    };

    /// A public view of a Foundations pod with its board cleared; the viewer
    /// is seat 3.
    fn view() -> PermittedView {
        let p = Prepared::admit_pod(
            mtg_compiler::catalog::embedded_catalog("match").unwrap(),
            MatchConfig::for_profile("commander-foundations-v1", [3; 32], PlayerId(3)).unwrap(),
        )
        .unwrap();
        let mut g = Game::new(p);
        g.advance(Budget::unlimited());
        let QueryResult::Complete(QueryValue::Observation(o)) =
            g.observe(PlayerId(3), Budget::unlimited())
        else {
            panic!("view")
        };
        let mut v = o.view;
        v.objects.clear();
        v.stack.clear();
        v.commanders.clear();
        v
    }

    fn land(c: &Catalog, name: &str, controller: u8) -> mtg_core::VisibleObject {
        let d = c.definitions.iter().find(|d| d.name == name).unwrap();
        mtg_core::VisibleObject {
            entry_selection: None,
            faces: None,
            face_down: false,
            exiled_by: None,
            phased_out: false,
            entered_this_turn: false,
            mana_ability_used: None,
            attached_to: None,
            attached_player: None,
            attachments: vec![],
            keywords: vec![],
            granted_abilities: vec![],
            restrictions: vec![],
            token: None,
            loyalty_counters: 0.into(),
            loyalty_used_this_turn: false,
            plus_one_counters: 0.into(),
            counters: vec![],
            characteristics: Some(d.characteristics.clone()),
            marked_damage: 0.into(),
            attack_ready: true,
            handle: ObjectHandle(format!("{name}-{controller}")),
            oracle_id: d.oracle_id.clone(),
            owner: PlayerId(controller),
            controller: PlayerId(controller),
            zone: Zone::Battlefield,
            tapped: false,
        }
    }

    /// Cryptolith Rite (CR 113.10a, 613.1f): its catalog definition and the
    /// grant id of the mana ability its first static gives.
    fn cryptolith_rite(c: &mut Catalog) -> (u32, u32) {
        let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
            mtg_compiler::fixtures::CURRENT_HEADER,
            include_str!(
                "../../../../tests/fixtures/cards/043f869d-b11c-4c0d-9591-2bf0df7bde55.json"
            ),
        ) else {
            panic!("frozen Cryptolith Rite lowers");
        };
        let grant = definition
            .static_abilities
            .iter()
            .enumerate()
            .find_map(|(s, a)| match &a.effect {
                mtg_contracts::StaticEffect::Continuous { changes, .. } => {
                    changes.iter().position(|change| {
                        matches!(change, mtg_contracts::kir::Change::GrantAbility { .. })
                    })
                    .map(|change| (s as u32, change as u32))
                }
                _ => None,
            })
            .expect("Cryptolith Rite grants a mana ability");
        c.definitions.push(*definition);
        grant
    }

    /// CR 113.10a, 106.7: a Forest that has a granted any-color ability is
    /// planned through that ability for blue, and its controller's other
    /// "could produce" reads see blue too. The view names the grant; its text
    /// is read from the grantor's printed static.
    #[test]
    fn granted_any_color_land_is_planned_by_its_granted_identity() {
        let mut c = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let (static_ability, change) = cryptolith_rite(&mut c);
        let mut v = view();
        let rite = land(&c, "Cryptolith Rite", 3);
        let grant = mtg_core::GrantedAbilityId {
            grantor: rite.handle.clone(),
            static_ability,
            change,
        };
        let mut forest = land(&c, "Forest", 3);
        forest.granted_abilities = vec![mtg_core::VisibleGrantedAbility {
            id: grant.clone(),
            kind: mtg_core::GrantedAbilityKind::Mana,
        }];
        v.objects.push(forest);
        v.objects.push(rite);
        let cost = ManaCost {
            generic: 0.into(),
            colored: vec![Color::U],
        };
        let plan = plan_for(&c, &v, &cost, None).expect("granted blue");
        assert_eq!(plan.len(), 1);
        assert_eq!(
            plan[0].ability,
            Some(ManaAbilityIdentity::Granted {
                grant: grant.clone()
            })
        );
        let table = could_produce_table(&c, &v);
        assert!(table.values().any(|(_, colors)| colors.contains(&Color::U)));
        let granted = v.objects[0].granted_abilities.clone();
        v.objects[0].granted_abilities.clear();
        assert!(plan_for(&c, &v, &cost, None).is_none());

        // A grant whose grantor is not in view is not planned.
        v.objects[0].granted_abilities = granted.clone();
        let rite = v.objects.pop().unwrap();
        assert!(plan_for(&c, &v, &cost, None).is_none());
        v.objects.push(rite);
        v.objects[0].granted_abilities.clear();

        // A token with no catalog definition (a creature token under
        // Cryptolith Rite) plans only its granted ability.
        let token = &mut v.objects[0];
        token.oracle_id.clear();
        token.token = Some(mtg_core::VisibleToken {
            name: "Saproling".into(),
            keywords: vec![],
        });
        let green = ManaCost {
            generic: 0.into(),
            colored: vec![Color::G],
        };
        assert!(plan_for(&c, &v, &green, None).is_none());
        v.objects[0].granted_abilities = granted;
        let plan = plan_for(&c, &v, &cost, None).expect("granted token blue");
        assert_eq!(
            plan[0].ability,
            Some(ManaAbilityIdentity::Granted { grant })
        );
    }

    fn commander(owner: u8, color: Color) -> mtg_core::VisibleCommander {
        mtg_core::VisibleCommander {
            designation: format!("commander-{owner}"),
            oracle_id: String::new(),
            history: CommanderHistory {
                owner: PlayerId(owner),
                color_identity: vec![color],
                command_casts: BTreeMap::new(),
                combat_damage: BTreeMap::new(),
            },
        }
    }

    /// CR 106.7, 903.4: an opponent's Command Tower could produce its own
    /// controller's commander colors, and an opponent's Exotic Orchard
    /// could produce what its opponents' lands could, which chains back to
    /// the viewer's own Forest. The planner's set matches the engine's
    /// least fixed point.
    #[test]
    fn could_produce_reads_each_land_relative_to_its_controller() {
        let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
        let orchard = ManaProduction::LandsCouldProduce {
            controller: ManaLandController::Opponents,
            colors_only: true,
        };
        let mut v = view();
        v.commanders = vec![commander(0, Color::B), commander(3, Color::G)];
        v.objects = vec![
            land(&c, "Exotic Orchard", 3),
            land(&c, "Command Tower", 0),
            land(&c, "Exotic Orchard", 1),
        ];
        assert_eq!(
            production_colors(&c, &v, &orchard, PlayerId(3), None),
            vec![Color::B]
        );
        v.objects.push(land(&c, "Forest", 3));
        assert_eq!(
            production_colors(&c, &v, &orchard, PlayerId(3), None),
            vec![Color::B, Color::G]
        );
        assert_eq!(
            production_colors(&c, &v, &ManaProduction::CommanderColor, PlayerId(0), None),
            vec![Color::B]
        );
    }

    /// Temple of the False God: "{T}: Add {C}{C}. Activate only if you
    /// control five or more lands." The plan names it exactly when the public
    /// board proves the condition (CR 602.5).
    #[test]
    fn temple_of_the_false_god_is_planned_only_with_five_lands() {
        let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
            mtg_compiler::fixtures::CURRENT_HEADER,
            include_str!(
                "../../../../tests/fixtures/cards/cfdd5dc6-593e-495a-8cfe-3a56b3c4c7df.json"
            ),
        ) else {
            panic!("frozen Temple of the False God lowers");
        };
        let mut c = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        c.definitions.push(*definition);
        let generic = |n: i64| ManaCost {
            generic: n.into(),
            colored: vec![],
        };
        for lands in [4usize, 5] {
            let mut v = view();
            v.objects.push(land(&c, "Temple of the False God", 3));
            for i in 1..lands {
                let mut forest = land(&c, "Forest", 3);
                forest.handle = ObjectHandle(format!("Forest-{i}"));
                v.objects.push(forest);
            }
            // Every land, with the Temple's two: lands + 1 mana.
            let all = plan_for(&c, &v, &generic(lands as i64 + 1), None);
            assert_eq!(all.is_some(), lands == 5, "{lands}");
            if let Some(plan) = all {
                assert!(plan.iter().any(|p| p.source == v.objects[0].handle));
            }
            // Without the condition the Forests alone still pay what they can.
            if lands == 4 {
                let forests = plan_for(&c, &v, &generic(3), None).unwrap();
                assert!(forests.iter().all(|p| p.source != v.objects[0].handle));
            }
        }
    }

    /// CR 107.4e, 605.3a: with an empty pool, Fetid Heath cannot pay its
    /// white {W/B} input, but a Swamp pays the black one, which then filters
    /// into {W}{W}.
    /// Announcements are tried lazily in candidate order, the last symbol
    /// varying fastest, and stop at the first one `fund` accepts; one
    /// needing more life than the viewer has is never offered to `fund`.
    #[test]
    fn hybrid_announcements_are_searched_lazily_in_candidate_order() {
        use mtg_contracts::{ColorHybridSymbol, HybridPayment::*};
        let mut v = view();
        let pair = ColorHybridSymbol {
            colors: [Mana(Color::W), Mana(Color::U)],
        };
        let mut tried = vec![];
        let found = first_announcement(&v, &[pair; 3], |choices| {
            tried.push(choices.to_vec());
            (choices[0] == Mana(Color::W) && choices[2] == Mana(Color::U)).then_some(())
        });
        assert_eq!(
            found.unwrap().0,
            [Mana(Color::W), Mana(Color::W), Mana(Color::U)]
        );
        assert_eq!(tried.len(), 2);
        let phyrexian = ColorHybridSymbol {
            colors: [Mana(Color::G), PayTwoLife],
        };
        let viewer = v.viewer;
        v.players
            .iter_mut()
            .find(|p| p.player == viewer)
            .unwrap()
            .life = 3.into();
        let mut tried = vec![];
        let found = first_announcement(&v, &[phyrexian; 2], |choices| {
            tried.push(choices.to_vec());
            None::<()>
        });
        assert!(found.is_none());
        assert_eq!(
            tried,
            [
                vec![Mana(Color::G), Mana(Color::G)],
                vec![Mana(Color::G), PayTwoLife],
                vec![PayTwoLife, Mana(Color::G)],
            ]
        );
    }

    #[test]
    fn a_filter_land_tries_its_other_hybrid_input() {
        let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
            mtg_compiler::fixtures::CURRENT_HEADER,
            include_str!(
                "../../../../tests/fixtures/cards/42bf259d-4bb9-49c3-b4ec-223dca62f4d6.json"
            ),
        ) else {
            panic!("frozen Fetid Heath must lower")
        };
        catalog.definitions.push(*definition);
        let mut view = view();
        view.objects.push(land(&catalog, "Fetid Heath", 3));
        view.objects.push(land(&catalog, "Swamp", 3));
        let cost = ManaCost {
            generic: 0.into(),
            colored: vec![Color::W, Color::W],
        };
        let plan = plan_for(&catalog, &view, &cost, None).expect("Swamp feeds the Heath");
        let steps: Vec<_> = plan
            .iter()
            .map(|p| (p.source.clone(), p.hybrid.clone(), p.bundle.clone()))
            .collect();
        assert_eq!(
            steps,
            [
                (view.objects[1].handle.clone(), vec![], None),
                (
                    view.objects[0].handle.clone(),
                    vec![mtg_contracts::HybridPayment::Mana(Color::B)],
                    Some(vec![Color::W, Color::W])
                ),
            ]
        );
    }

    #[test]
    fn a_one_drop_uses_a_forest_before_an_unfundable_cataracts_bundle() {
        let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
            mtg_compiler::fixtures::CURRENT_HEADER,
            include_str!(
                "../../../../tests/fixtures/cards/d98b4250-3492-4864-9c4c-42db09b3ccd4.json"
            ),
        ) else {
            panic!("frozen Cascading Cataracts must lower")
        };
        catalog.definitions.push(*definition);
        let mut view = view();
        view.objects.push(land(&catalog, "Cascading Cataracts", 3));
        for index in 0..4 {
            let mut forest = land(&catalog, "Forest", 3);
            forest.handle = ObjectHandle(format!("Forest-{index}"));
            view.objects.push(forest);
        }
        let cost = ManaCost {
            generic: 0.into(),
            colored: vec![Color::G],
        };
        let plan =
            plan_for(&catalog, &view, &cost, None).expect("a Forest pays for Llanowar Elves");
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].source, view.objects[1].handle);
    }

    #[test]
    fn mana_with_only_a_spend_rider_can_fund_a_generic_cost() {
        let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
            mtg_compiler::fixtures::CURRENT_HEADER,
            include_str!(
                "../../../../tests/fixtures/cards/36937483-30cb-449a-8028-75017a124922.json"
            ),
        ) else {
            panic!("frozen Boseiju must lower")
        };
        catalog.definitions.push(*definition);
        let mut view = view();
        view.objects
            .push(land(&catalog, "Boseiju, Who Shelters All", 3));
        let cost = ManaCost {
            generic: 1.into(),
            colored: vec![],
        };
        let plan = plan_for(&catalog, &view, &cost, None).expect("Boseiju can pay a generic cost");
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].source, view.objects[0].handle);
    }

    #[test]
    fn chosen_mana_tap_plans_a_summoning_sick_helper_and_excludes_reserved_objects() {
        let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
            mtg_compiler::fixtures::CURRENT_HEADER,
            include_str!(
                "../../../../tests/fixtures/cards/e6b77545-de5c-4f4a-b7ea-83498fb33ba8.json"
            ),
        ) else {
            panic!("frozen Holdout Settlement must lower")
        };
        catalog.definitions.push(*definition);
        let mut view = view();
        view.objects.push(land(&catalog, "Holdout Settlement", 3));
        let cost = ManaCost {
            generic: 0.into(),
            colored: vec![Color::U],
        };
        assert!(plan_for(&catalog, &view, &cost, None).is_none());
        let mut helper = land(&catalog, "Grizzly Bears", 3);
        helper.attack_ready = false;
        view.objects.push(helper);
        let helper = &view.objects[1].handle;
        let plan = plan_for(&catalog, &view, &cost, None).unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].source, view.objects[0].handle);
        assert_eq!(plan[0].tap_other.as_ref(), Some(helper));
        assert_eq!(plan[0].color, Some(Color::U));
        assert!(plan_with_reservations(&catalog, &view, &cost, None, &[], &[helper]).is_none());
        // A missing characteristic layer must decline the same object as
        // the shared permitted-view predicate, even with a visible handle.
        view.objects[1].characteristics = None;
        let source = catalog
            .definitions
            .iter()
            .find(|d| d.name == "Holdout Settlement")
            .unwrap();
        let predicate = &source
            .mana_abilities
            .iter()
            .find_map(|a| a.costs.chosen())
            .unwrap()
            .filter;
        assert_eq!(
            query::matches_battlefield_pred(
                &query::in_view(&view, &view.objects[1]),
                view.viewer,
                predicate
            ),
            query::Tri::Unknown
        );
        assert!(plan_for(&catalog, &view, &cost, None).is_none());
    }

    #[test]
    fn counted_mana_plan_reads_taps_in_payment_order() {
        let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let mtg_compiler::CompileResult::Lowered { mut definition } = compile_fixture(
            mtg_compiler::fixtures::CURRENT_HEADER,
            include_str!(
                "../../../../tests/fixtures/cards/7c427c3d-ecd8-45ef-bebd-8f10f4a311db.json"
            ),
        ) else {
            panic!("frozen Cradle must lower")
        };
        let ManaProduction::Repeated { count, .. } = &mut definition.mana_abilities[0].production
        else {
            panic!("expected repeated production")
        };
        let Amount::Count {
            set: SetExpr::Matching { filter, .. },
        } = count.as_mut()
        else {
            panic!("expected a board count")
        };
        filter.0.push(mtg_contracts::kir::Atom::Untapped);
        catalog.definitions.push(*definition);

        let mut empty_board = view();
        empty_board.objects.push(land(&catalog, "Gaea's Cradle", 3));
        empty_board.objects.push(land(&catalog, "Forest", 3));
        let generic = ManaCost {
            generic: 1.into(),
            colored: vec![],
        };
        let plan = plan_for(&catalog, &empty_board, &generic, None).expect("Forest pays");
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].source, empty_board.objects[1].handle);

        let mut view = view();
        view.objects.push(land(&catalog, "Gaea's Cradle", 3));
        let mut island = land(&catalog, "Island", 3);
        island
            .characteristics
            .as_mut()
            .unwrap()
            .additional_types
            .push(CardKind::Creature);
        view.objects.push(island);
        let mut creature = land(&catalog, "Forest", 3);
        let facts = creature.characteristics.as_mut().unwrap();
        facts.kind = CardKind::Creature;
        facts.subtypes.clear();
        view.objects.push(creature);

        let mut cost = ManaCost {
            generic: 0.into(),
            colored: vec![Color::U, Color::G],
        };
        let plan =
            plan_for(&catalog, &view, &cost, None).expect("Island and one untapped creature");
        assert_eq!(plan[0].source, view.objects[1].handle);
        assert_eq!(plan[1].source, view.objects[0].handle);
        cost.colored.push(Color::G);
        assert!(plan_for(&catalog, &view, &cost, None).is_none());

        cost.colored = vec![Color::G];
        let reserved = [&view.objects[1].handle, &view.objects[2].handle];
        assert!(plan_with_reservations(&catalog, &view, &cost, None, &[], &reserved).is_none());

        view.objects[2].tapped = true;
        let reserved = [&view.objects[1].handle];
        assert!(plan_with_reservations(&catalog, &view, &cost, None, &[], &reserved).is_none());
    }

    #[test]
    fn conditional_mana_plan_quotes_only_the_current_branch() {
        let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
            mtg_compiler::fixtures::CURRENT_HEADER,
            include_str!(
                "../../../../tests/fixtures/cards/5f2be3c2-060a-43e1-b63b-9cd3c78ffcb0.json"
            ),
        ) else {
            panic!("frozen Ilysian Caryatid must lower")
        };
        catalog.definitions.push(*definition);
        let mut view = view();
        view.objects.push(land(&catalog, "Ilysian Caryatid", 3));
        let mut creature = land(&catalog, "Grizzly Bears", 2);
        creature.characteristics.as_mut().unwrap().power = Some(4.into());
        view.objects.push(creature);
        let mut cost = ManaCost {
            generic: 0.into(),
            colored: vec![Color::U, Color::U],
        };
        assert!(plan_for(&catalog, &view, &cost, None).is_none());
        view.objects[1].controller = PlayerId(3);
        let plan = plan_for(&catalog, &view, &cost, None).expect("two mana of one color");
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].source, view.objects[0].handle);
        assert_eq!(plan[0].color, Some(Color::U));
        cost.colored[1] = Color::B;
        assert!(plan_for(&catalog, &view, &cost, None).is_none());
    }

    #[test]
    fn devotion_mana_plan_uses_the_requested_colors_devotion() {
        let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
            mtg_compiler::fixtures::CURRENT_HEADER,
            include_str!(
                "../../../../tests/fixtures/cards/cfb8cdde-11f6-441a-942b-32d8c191fc90.json"
            ),
        ) else {
            panic!("frozen Nyx Lotus must lower")
        };
        catalog.definitions.push(*definition);
        let mut view = view();
        view.objects.push(land(&catalog, "Nyx Lotus", 3));
        let first = land(&catalog, "Grizzly Bears", 3);
        let mut second = first.clone();
        second.handle = ObjectHandle("second Bear".into());
        view.objects.extend([first, second]);

        let mut cost = ManaCost {
            generic: 0.into(),
            colored: vec![Color::G, Color::G],
        };
        let plan =
            plan_for(&catalog, &view, &cost, None).expect("two green devotion funds the cost");
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].color, Some(Color::G));
        cost.colored.push(Color::G);
        assert!(plan_for(&catalog, &view, &cost, None).is_none());
        cost.colored = vec![Color::R];
        assert!(plan_for(&catalog, &view, &cost, None).is_none());
    }

    #[test]
    fn any_color_source_is_planned_in_the_missing_color() {
        let source = ObjectHandle("any-color-provider".into());
        let view = view();
        let catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let mut planner = Planner {
            catalog: &catalog,
            view: &view,
            reserved: &[],
            exclude: None,
            sources: vec![Source {
                object_index: 0,
                ability: ManaAbilityIdentity::Printed { index: 0 },
                handle: &source,
                land: false,
                taps: true,
                tap_other: None,
                amount: 1.into(),
                production: ManaProduction::AnyColor,
                choose_bundle: false,
                colors: vec![Color::W, Color::U, Color::B, Color::R, Color::G],
                cost: None,
                hybrid: vec![],
                harm: false,
            }],
            used: vec![false],
            tapped: vec![false],
            pool: BTreeMap::new(),
            scoped_mana: BTreeMap::new(),
            plan: vec![],
        };
        let cost = ManaCost {
            generic: 0.into(),
            colored: vec![Color::B],
        };
        assert!(planner.fund(&cost, false));
        assert_eq!(planner.plan[0].color, Some(Color::B));
        assert!(spend(&cost, &planner.pool).is_some());
    }
}
