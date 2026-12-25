//! Public-view board reading: object text, ability loss, devotion, and land productions.
use super::planner::Makes;
use super::{granted_mana, repeated_amount, view_condition};
use crate::query::mana_made::{ManaMade, ManaQuestion};
use crate::query::{
    self,
    production::{TextLoss, text_loss},
};
use mtg_contracts::kir::{
    Amount, Atom, Lasting, Layer, Open, PickedValue, Pred, Scope, SetExpr, ZoneExpr,
};
use mtg_contracts::predefined_tokens::PrintedAbilities;
use mtg_contracts::{
    ActivatedAbility, CardKind, Catalog, Color, Definition, FaceLayout, FunctioningZone,
    ManaAbility, ManaColors, ManaOutput, ManaProduction, ManaSplit, Quantity, StaticEffect,
    basic_land_color,
};
use mtg_view::{ManaText, PermittedView, PlayerId, VisibleAnswer, VisibleObject, Zone};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn devotion_of<'a>(
    objects: impl Iterator<Item = &'a VisibleObject>,
    player: PlayerId,
    colors: &[Color],
) -> Quantity {
    let symbols: usize = objects
        .filter(|object| {
            object.zone == Zone::Battlefield && !object.phased_out && object.controller == player
        })
        .filter_map(|object| object.characteristics.as_ref())
        .map(|c| c.devotion_symbols(colors))
        .sum();
    Quantity::from(i64::try_from(symbols).expect("bounded visible devotion"))
}

/// The colors and amounts of `production` as `controller`'s `source` would add
/// them now, read from the public board. An ability's costs don't matter, and
/// what the view doesn't tell adds nothing. `table`: what lands are known to
/// produce, read when absent.
pub(super) fn view_made(
    catalog: &Catalog,
    view: &PermittedView,
    controller: PlayerId,
    source: &VisibleObject,
    production: &ManaProduction,
    table: Option<&LandTypes>,
) -> ManaMade {
    let production = active_production(view, controller, Some(source), production)
        .bind_color(|link| chosen_color(source, link));
    let members = |zone: &ZoneExpr, filter: &Pred| {
        (view.objects.iter().enumerate())
            .filter(|(_, object)| {
                let facts = query::in_view(view, object);
                query::matches_zone_pred(&facts, controller, zone, filter).is_yes()
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
    };
    let colors = |colors: &ManaColors| -> Result<Vec<Color>, std::convert::Infallible> {
        let types: BTreeSet<Color> = match colors {
            ManaColors::Listed { colors } => return Ok(colors.clone()),
            ManaColors::Commander {} => {
                let commanders = view.commanders.iter().map(|c| &c.history);
                query::commander_colors(commanders, controller).unwrap_or_default()
            }
            ManaColors::CouldProduce {
                lands: SetExpr::Matching { zone, filter },
                colors_only,
            } => {
                let read;
                let table = match table {
                    Some(table) => table,
                    None => {
                        read = could_produce_table(catalog, view);
                        &read
                    }
                };
                (members(zone, filter).iter())
                    .filter_map(|index| table.get(index))
                    .flatten()
                    .copied()
                    .filter(|color| !(*colors_only && *color == Color::C))
                    .collect()
            }
            ManaColors::Among {
                set: SetExpr::Matching { zone, filter },
            } => (members(zone, filter).iter())
                .filter_map(|index| view.objects[*index].characteristics.as_ref())
                .flat_map(|read| read.colors.iter().copied())
                .filter(|color| *color != Color::C)
                .collect(),
            _ => BTreeSet::new(),
        };
        Ok(types.into_iter().collect())
    };
    let amount = |amount: &Amount| {
        Ok(match amount {
            Amount::Devotion { colors, .. } => devotion_of(view.objects.iter(), controller, colors),
            // CR 106.7: what its cost removes is at least one.
            Amount::Var { .. } => 1.into(),
            amount => repeated_amount(amount, Some(source), |zone, filter| {
                members(zone, filter).len()
            }),
        })
    };
    ManaMade::read(&production, colors, amount).unwrap_or_else(|never| match never {})
}

/// One way to use an ability's production, as the planner counts it.
pub(super) struct PlannedOutput {
    pub(super) makes: Makes,
    pub(super) amount: Quantity,
    pub(super) colors: Vec<Color>,
    /// The seat is asked for the whole list.
    pub(super) bundle: bool,
}

/// The ways to use `source`'s production; none when an amount that the
/// planner doesn't recount is read as the mana is added.
pub(super) fn planned_outputs(
    catalog: &Catalog,
    view: &PermittedView,
    source: &VisibleObject,
    production: &ManaProduction,
) -> Vec<PlannedOutput> {
    let production = active_production(view, source.controller, Some(source), production)
        .bind_color(|link| chosen_color(source, link));
    let made = || view_made(catalog, view, view.viewer, source, &production, None);
    let one = |makes, amount, colors: Vec<Color>| {
        let row = PlannedOutput {
            makes,
            amount,
            colors,
            bundle: false,
        };
        (!row.colors.is_empty())
            .then_some(row)
            .into_iter()
            .collect()
    };
    if by_devotion(&production) {
        return one(Makes::Devotion, 1.into(), made().colors());
    }
    if let [outputs] = production.options.as_slice()
        && let [output] = outputs.as_slice()
    {
        match (&output.colors, output.split, output.amount.as_fixed()) {
            (ManaColors::CouldProduce { .. }, ManaSplit::One, Some(amount)) => {
                let makes = Makes::Lands {
                    production: production.clone(),
                };
                return one(makes, amount.clone(), made().colors());
            }
            // A counted board may become productive as earlier sources tap.
            // The planner checks its live count before use.
            (ManaColors::Listed { colors }, ManaSplit::Each, None) => {
                let some = repeated_amount(&output.amount, Some(source), |_, _| 1);
                if some <= Quantity::zero() {
                    return vec![];
                }
                let makes = Makes::Counted {
                    symbols: colors.clone(),
                    count: output.amount.clone(),
                };
                return one(makes, 1.into(), colors.clone());
            }
            _ => {}
        }
    }
    if (production.options.iter().flatten()).any(|output| output.amount.as_fixed().is_none()) {
        return vec![];
    }
    let made = made();
    let list = |symbols: Vec<Color>, bundle| PlannedOutput {
        colors: symbols.clone(),
        makes: Makes::Fixed { symbols },
        amount: 1.into(),
        bundle,
    };
    match made.question() {
        Ok(ManaQuestion::Color { choices }) => {
            let mut rows: Vec<PlannedOutput> = vec![];
            for (color, amount) in choices {
                match rows.iter_mut().find(|row| row.amount == amount) {
                    Some(row) => row.colors.push(color),
                    None => rows.extend::<Vec<_>>(one(Makes::Color, amount, vec![color])),
                }
            }
            rows
        }
        Ok(question) => {
            let bundle = !matches!(question, ManaQuestion::Nothing { .. });
            (made.outputs(mtg_contracts::MAX_MANA_BUNDLES))
                .unwrap_or_default()
                .into_iter()
                .filter(|symbols| !symbols.is_empty())
                .map(|symbols| list(symbols, bundle))
                .collect()
        }
        Err(_) => vec![],
    }
}

/// Whether each option is one color, as many as the devotion to it.
fn by_devotion(production: &ManaProduction) -> bool {
    !production.options.is_empty()
        && production
            .options
            .iter()
            .all(|outputs| match outputs.as_slice() {
                [
                    ManaOutput {
                        colors: ManaColors::Listed { colors },
                        amount: Amount::Devotion { player, colors: to },
                        split: ManaSplit::Each,
                    },
                ] => player.is_you() && colors.len() == 1 && colors == to,
                _ => false,
            })
}

/// CR 614.15, 605.3b, 106.7: choose the branch from the controller's
/// public board or current land-play count. Admitted tests ignore taps.
pub(super) fn active_production<'a>(
    view: &PermittedView,
    controller: PlayerId,
    source: Option<&VisibleObject>,
    mut production: &'a ManaProduction,
) -> &'a ManaProduction {
    while let Some(instead) = &production.instead
        && view_condition(view, controller, source, &instead.condition, false) == Some(true)
    {
        production = &instead.production;
    }
    production
}

/// CR 607.2d: the color `object` keeps as its last answer to `link`.
pub(super) fn chosen_color(object: &VisibleObject, link: u32) -> Option<PickedValue> {
    let kept = object.choices.iter().rev().find(|row| row.link == link)?;
    match kept.value {
        VisibleAnswer::Color { color } => Some(PickedValue::Colors {
            colors: vec![color],
        }),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct PossibleAbilityLoss<'a> {
    all: BTreeSet<&'a str>,
    printed: BTreeSet<&'a str>,
}

/// CR 111.3, 707.2, 709.4–5: interference scans need an upper bound
/// on printed text. A source needs a single proved set of mana abilities.
pub(super) enum ObjectRows<'a> {
    Template(&'static PrintedAbilities),
    /// A token's text is one of these, its creator's recipes.
    Recipes(Vec<&'a PrintedAbilities>),
    Active(&'a Definition),
    /// Several texts, none of them proved to be the whole: both faces of a
    /// card, or each card of a merged permanent (CR 702.140e).
    Several(Vec<&'a Definition>),
}

pub(super) struct AbilityRows<'a> {
    pub(super) mana: &'a [ManaAbility],
    pub(super) statics: &'a [mtg_contracts::StaticAbility],
    pub(super) triggered: &'a [mtg_contracts::TriggeredAbility],
}

impl<'a> ObjectRows<'a> {
    pub(super) fn possible(&self) -> impl Iterator<Item = AbilityRows<'a>> {
        let (recipes, texts) = match self {
            Self::Template(t) => (std::slice::from_ref(t), &[][..]),
            Self::Recipes(recipes) => (recipes.as_slice(), &[][..]),
            Self::Active(d) => (&[][..], std::slice::from_ref(d)),
            Self::Several(texts) => (&[][..], texts.as_slice()),
        };
        let recipes = recipes.iter().map(|t| AbilityRows {
            mana: &t.mana_abilities,
            statics: &t.static_abilities,
            triggered: &t.triggered,
        });
        recipes.chain(texts.iter().map(|d| AbilityRows {
            mana: &d.mana_abilities,
            statics: &d.static_abilities,
            triggered: &d.triggered,
        }))
    }

    pub(super) fn active(&self) -> Option<&'a Definition> {
        match self {
            Self::Active(face) => Some(face),
            _ => None,
        }
    }

    pub(super) fn mana(&self) -> Option<&'a [ManaAbility]> {
        match self {
            Self::Template(t) => Some(&t.mana_abilities),
            Self::Active(d) => Some(&d.mana_abilities),
            Self::Several(_) | Self::Recipes(_) => None,
        }
    }

    pub(super) fn activated(&self) -> Option<&'a [ActivatedAbility]> {
        match self {
            Self::Template(t) => Some(&t.activated),
            Self::Active(d) => Some(&d.activated),
            Self::Several(_) | Self::Recipes(_) => None,
        }
    }
}

pub(super) fn printed_mana<'a>(
    object: &VisibleObject,
    rows: Option<&ObjectRows<'a>>,
    loss: &PossibleAbilityLoss<'_>,
) -> &'a [ManaAbility] {
    // The template already proves active printed text. Copies of cards
    // need the same CR 613.1f proof as the cards themselves.
    rows.filter(|r| matches!(r, ObjectRows::Template(_)) || loss.printed_is_proved(object))
        .and_then(ObjectRows::mana)
        .unwrap_or_default()
}

impl<'a> PossibleAbilityLoss<'a> {
    fn of(&mut self, text: TextLoss) -> &mut BTreeSet<&'a str> {
        match text {
            TextLoss::All => &mut self.all,
            TextLoss::Printed => &mut self.printed,
        }
    }

    pub(super) fn intrinsic_is_proved(&self, object: &VisibleObject) -> bool {
        !self.all.contains(object.handle.0.as_str())
    }

    pub(super) fn printed_is_proved(&self, object: &VisibleObject) -> bool {
        !object.face_down
            && self.intrinsic_is_proved(object)
            && !self.printed.contains(object.handle.0.as_str())
    }
}

/// CR 613.1f and 305.7: omit printed text when a public ability removal or
/// land-type setter could reach it. This screen only rules out recipients
/// using stable public facts. It does not apply continuous effects.
pub(super) fn possible_ability_loss<'a>(
    catalog: &Catalog,
    view: &'a PermittedView,
) -> PossibleAbilityLoss<'a> {
    let mut loss = PossibleAbilityLoss::default();
    let board = || {
        view.objects
            .iter()
            .filter(|object| object.zone == Zone::Battlefield && !object.phased_out)
    };
    for effect in &view.effects {
        if effect.removes_all_abilities {
            loss.all
                .extend(effect.cards.iter().map(|handle| handle.0.as_str()));
        }
    }
    let mut unknown_scanned_controllers = BTreeSet::new();
    // A permanent whose text is proved removes nothing, and its unknown
    // source must not bring in the match's other cards.
    for holder in board().filter(|object| !no_mana_text(object)) {
        let rows = object_rows(catalog, holder);
        // Without a face proof, keep every checked possibility.
        let roots = if rows.is_some() {
            &[][..]
        } else if let Some(root) = catalog
            .definition_by_oracle_id(holder.values_oracle_id())
            .filter(|_| holder.merged.is_empty() && holder.mana_text.is_none())
        {
            std::slice::from_ref(root)
        } else {
            if holder.attached_to.is_none()
                && !unknown_scanned_controllers.insert(holder.controller)
            {
                // Same controller + no attachment: only Scope::Source could differ.
                // Check if any catalog static has Scope::Source removal for this holder.
                for definition in definition_faces(catalog.definitions.as_slice()) {
                    for ability in &definition.static_abilities {
                        if ability.functioning_zone != FunctioningZone::Battlefield {
                            continue;
                        }
                        let StaticEffect::Continuous(Lasting {
                            hold:
                                Open {
                                    scope: Scope::Source,
                                    ..
                                },
                            changes,
                        }) = &ability.effect
                        else {
                            continue;
                        };
                        if let Some(text) = text_loss(changes) {
                            loss.of(text).insert(holder.handle.0.as_str());
                        }
                    }
                }
                continue;
            }
            catalog.definitions.as_slice()
        };
        let checked = rows
            .iter()
            .flat_map(ObjectRows::possible)
            .map(|r| r.statics);
        for abilities in
            checked.chain(definition_faces(roots).map(|d| d.static_abilities.as_slice()))
        {
            for ability in abilities {
                if ability.functioning_zone != FunctioningZone::Battlefield {
                    continue;
                }
                let StaticEffect::Continuous(Lasting {
                    hold: Open { scope: affects, .. },
                    changes,
                }) = &ability.effect
                else {
                    continue;
                };
                let Some(text) = text_loss(changes) else {
                    continue;
                };
                let removed = loss.of(text);
                let after_types = changes.iter().all(|change| change.layer() > Layer::Type);
                removed.extend(board().filter_map(|object| {
                    let possibly_affected = match affects {
                        Scope::Source => holder.handle == object.handle,
                        Scope::Matching { filter, .. } => {
                            let other_host = affects.attachment().is_some()
                                && holder
                                    .attached_to
                                    .as_ref()
                                    .is_some_and(|host| host != &object.handle);
                            !other_host
                                && (!after_types
                                    || !filter.0.iter().any(|atom| {
                                        matches!(
                                            atom,
                                            Atom::Type { .. }
                                                | Atom::NotType { .. }
                                                | Atom::AnyType { .. }
                                        ) && query::matches_atom(
                                            object,
                                            holder.controller.into(),
                                            atom,
                                        ) == query::Tri::No
                                    }))
                        }
                    };
                    possibly_affected.then_some(object.handle.0.as_str())
                }));
            }
        }
    }
    loss
}

/// CR 111.3, 708.2, 731.2a: whether an object's printed rows can't affect
/// production, except by moving power ([`ManaText`]). Its grants still can.
pub(super) fn no_mana_text(object: &VisibleObject) -> bool {
    object.face_down
        || matches!(
            object.mana_text,
            Some(ManaText::Quiet | ManaText::PowerOnly)
        )
}

/// CR 707.2, 707.8, 723.3c: the printed text an object may have, or `None`
/// where the view doesn't tell. `values_oracle_id` and `names` describe the
/// card whose values it has, which a copy effect changes; `faces` always
/// describes the physical card, so it speaks only for that card's own text.
pub(super) fn object_rows<'a>(
    catalog: &'a Catalog,
    object: &VisibleObject,
) -> Option<ObjectRows<'a>> {
    if object.face_down {
        return None;
    }
    // CR 702.140e: a merged permanent has the abilities of each component
    // that gives any. A token names no card here, and one that is a copy,
    // or was as it merged, doesn't have its own card's text.
    if !object.merged.is_empty() {
        if object.copied_oracle_id.is_some() {
            return None;
        }
        return (object.merged.iter())
            .filter(|component| !component.face_down)
            .map(|component| {
                let card = catalog.definition_by_oracle_id(&component.oracle_id)?;
                let labels = card.source_labels.as_ref();
                let text = labels.map(|l| l.text.as_str()).filter(|t| !t.is_empty());
                (component.text.as_deref() == text
                    && card.layout == FaceLayout::Single
                    && card.back_face.is_none())
                .then_some(card)
            })
            .collect::<Option<_>>()
            .map(ObjectRows::Several);
    }
    if let Some(token) = &object.token {
        if let Some(token) = token.predefined {
            return Some(ObjectRows::Template(token.printed_abilities()));
        }
        // CR 111.3: a permanent that isn't told to have more text has that of
        // a recipe of its creator ([`VisibleObject::mana_text`]).
        if object.copied_oracle_id.is_none() {
            let told = object.mana_text.is_none()
                && object.zone == Zone::Battlefield
                && !object.phased_out;
            let creator = token.creator_oracle_id.as_deref().filter(|_| told)?;
            let recipes = catalog.definition_by_oracle_id(creator)?.token_recipes();
            let texts = recipes.into_iter().map(|recipe| &recipe.abilities);
            return Some(ObjectRows::Recipes(texts.collect()));
        }
    }
    // CR 707.2, 731.2a: a copy of a merged permanent names its top card
    // alone. A proof doesn't tell the rest of its text.
    if object.mana_text.is_some() {
        return None;
    }
    let root = catalog.definition_by_oracle_id(object.values_oracle_id())?;
    let Some(back) = root.back_face.as_deref() else {
        return (root.layout == FaceLayout::Single).then_some(ObjectRows::Active(root));
    };
    // CR 709.5: which doors are open doesn't matter to an upper bound.
    if root.layout == FaceLayout::Split && object.zone == Zone::Battlefield {
        return Some(ObjectRows::Several(vec![root, back]));
    }
    if let Some([name]) = object.names.as_deref() {
        if *name == root.name {
            return Some(ObjectRows::Active(root));
        }
        if *name == back.name {
            return Some(ObjectRows::Active(back));
        }
    }
    let faces = object.faces.as_ref().filter(|faces| {
        root.layout == FaceLayout::from(faces.layout)
            && root.name == faces.front_name
            && back.name == faces.back_name
    })?;
    match faces.active_face {
        Some(face) => root.face(face.into()).map(ObjectRows::Active),
        None => Some(ObjectRows::Several(vec![root, back])),
    }
}

pub(super) fn definition_faces(roots: &[Definition]) -> impl Iterator<Item = &Definition> {
    roots
        .iter()
        .flat_map(|root| std::iter::once(root).chain(root.back_face.as_deref()))
}

/// The types each land could produce, by object index.
type LandTypes = BTreeMap<usize, BTreeSet<Color>>;

/// CR 106.7 over the public battlefield, with the engine's semantics: each
/// land's types seed from its intrinsic and defined productions, relative to
/// its own controller; "could produce" lands then add the types of the lands
/// they name until nothing changes (a least fixed point, independent of
/// object order).
fn could_produce_table(catalog: &Catalog, view: &PermittedView) -> LandTypes {
    let mut table = BTreeMap::new();
    let mut reads = vec![];
    let loss = possible_ability_loss(catalog, view);
    for (index, o) in view.objects.iter().enumerate() {
        let Some(rows) = object_rows(catalog, o) else {
            continue;
        };
        let (land, subtypes) = match (&o.characteristics, rows.active()) {
            (Some(c), _) => (c.has_type(CardKind::Land), c.subtypes.as_slice()),
            (None, Some(d)) => (
                d.characteristics.has_type(CardKind::Land),
                d.characteristics.subtypes.as_slice(),
            ),
            (None, None) => continue,
        };
        if o.zone != Zone::Battlefield || o.phased_out || !land {
            continue;
        }
        let intrinsic = loss.intrinsic_is_proved(o).then_some(subtypes);
        let mut types: BTreeSet<Color> = intrinsic
            .iter()
            .flat_map(|subtypes| subtypes.iter())
            .filter_map(|s| basic_land_color(s))
            .collect();
        // CR 106.7, 113.10a: granted abilities are abilities the land has.
        let granted = granted_mana(catalog, o).map(|(_, a)| a);
        for ability in printed_mana(o, Some(&rows), &loss).iter().chain(granted) {
            let production = &ability.production;
            if production.reads_lands() {
                reads.push((index, production));
            } else {
                types.extend(view_made(catalog, view, o.controller, o, production, None).colors());
            }
        }
        table.insert(index, types);
    }
    loop {
        let mut changed = false;
        for &(index, production) in &reads {
            let land = &view.objects[index];
            let table_now = Some(&table);
            let found =
                view_made(catalog, view, land.controller, land, production, table_now).colors();
            let types = table.get_mut(&index).expect("table land");
            let before = types.len();
            types.extend(found);
            changed |= types.len() != before;
        }
        if !changed {
            return table;
        }
    }
}
