use super::*;

/// CR 205, 208, 202.3: the printed characteristics a library card is
/// searched for: card types, supertypes, subtypes, colors and fixed
/// comparisons, their conjunctions ("all of") and alternatives ("any of").
/// A card has no controller, status or permanent keywords in a library.
pub(crate) fn lower_card_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    lower_printed_filter(filter, PrintedSite::Card { announced: false })
}

/// CR 701.23a: a search can compare a printed characteristic with the
/// X announced for this spell or activation.
pub(crate) fn lower_search_filter(
    filter: &ast::ObjectFilter,
    announced: bool,
) -> Result<Pred, Failure> {
    lower_printed_filter(filter, PrintedSite::Card { announced })
}

/// CR 607.2d: a card filter a triggered ability reads at resolution, where
/// "the chosen type" is its source's linked entry choice. A quoted (granted)
/// ability has no linked choice of its own.
pub(crate) fn lower_linked_card_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    lower_printed_filter(filter, PrintedSite::LinkedCard)
}

/// CR 107.3a, 607.2d, 608.2c: a card picked at resolution among cards an
/// earlier step showed. "The chosen type" is the source's linked entry
/// choice, and a comparison can read the X announced for this object or the
/// source's own stat.
pub(crate) fn lower_picked_card_filter(
    filter: &ast::ObjectFilter,
    announced: bool,
) -> Result<Pred, Failure> {
    lower_printed_filter(filter, PrintedSite::PickedCard { announced })
}

/// CR 601.2i, 607.2d, 707.10: cast and copy triggers read frozen
/// spell characteristics and the observing source's linked choice.
pub(crate) fn lower_cast_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    lower_printed_filter(filter, PrintedSite::Cast)
}

/// CR 115.1, 202.3e, 608.2b: a spell target reads printed characteristics
/// and fixed stack mana value at choice and resolution. The caller reads who
/// controls it.
pub(super) fn lower_stack_spell_filter(
    filter: &ast::ObjectFilter,
    context: Context,
) -> Result<Pred, Failure> {
    lower_printed_filter(filter, PrintedSite::StackTarget { context })
}

/// Which characteristics and linked answers the reader can supply.
#[derive(Clone, Copy)]
enum PrintedSite {
    Card { announced: bool },
    LinkedCard,
    PickedCard { announced: bool },
    Cast,
    StackTarget { context: Context },
}

impl PrintedSite {
    fn refused(self) -> Failure {
        match self {
            Self::StackTarget { .. } => super::stack_objects::invalid(),
            _ => trigger_field("cast", "what"),
        }
    }
}

fn lower_printed_filter(filter: &ast::ObjectFilter, site: PrintedSite) -> Result<Pred, Failure> {
    let (pred, needs_creature) = printed_terms(filter, site, 0)?;
    if needs_creature {
        return Err(site.refused());
    }
    Ok(pred)
}

/// CR 208.3: noncreature spells can have printed stats, but the event
/// matcher reads them only on creatures. Carry a comparison's outstanding
/// constraint up to its enclosing conjunction, including across alternatives.
fn printed_terms(
    filter: &ast::ObjectFilter,
    site: PrintedSite,
    depth: usize,
) -> Result<(Pred, bool), Failure> {
    use ast::PropertyConstraintProperty::{ManaValue, Power, Toughness};
    let source_choice = matches!(
        site,
        PrintedSite::LinkedCard | PrintedSite::PickedCard { .. } | PrintedSite::Cast
    ) && !crate::references::in_quoted();
    let spell = matches!(site, PrintedSite::Cast | PrintedSite::StackTarget { .. });
    let mut needs_creature = false;
    if spell {
        for property in filter.properties.iter().flatten() {
            match property.property {
                ManaValue => {}
                Power | Toughness => needs_creature = true,
                _ => return Err(site.refused()),
            }
        }
        // "An Equipment spell or a spell that …" says it of each.
        let each_spell = |arms: &Vec<ast::ObjectFilter>| {
            (arms.iter()).all(|arm| arm.cls == Some(ast::ObjectFilterCls::Spell))
        };
        if depth > 8
            || (depth == 0
                && filter.cls != Some(ast::ObjectFilterCls::Spell)
                && !filter.any_of.as_ref().is_some_and(each_spell))
            || filter
                .cls
                .is_some_and(|class| class != ast::ObjectFilterCls::Spell)
            || present_fields(filter).into_iter().any(|field| {
                if matches!(field, "chosen_type" | "chosen_color") {
                    return !source_choice;
                }
                if matches!(field, "other" | "own") {
                    return !matches!(site, PrintedSite::Cast);
                }
                !matches!(
                    field,
                    "cls"
                        | "types"
                        | "non_types"
                        | "subtypes"
                        | "supertypes"
                        | "non_subtypes"
                        | "non_supertypes"
                        | "colors"
                        | "non_colors"
                        | "colorless"
                        | "monocolored"
                        | "multicolored"
                        | "mana_cost_contains"
                        | "properties"
                        | "with_ability"
                        | "permanent"
                        | "targets"
                        | "targets_only"
                        | "all_of"
                        | "any_of"
                )
            })
        {
            return Err(site.refused());
        }
    }
    let mut plain = filter.clone();
    let mut told = match site {
        PrintedSite::StackTarget { context } => aimed(
            filter,
            |target| lower_target_filter(target, &TargetReads::new(context, false)),
            context,
        )?,
        PrintedSite::Cast => aimed(filter, lower_event_filter, Context::Triggered)?,
        _ => vec![],
    };
    if spell {
        (plain.targets, plain.targets_only) = (None, None);
        // CR 607.2d: "the chosen color" is the source's linked choice.
        if let Some(chosen) = plain.chosen_color.take() {
            if chosen_value_bound() || chosen.which != ast::ObjectFilterChosenColorWhich::Chosen {
                return Err(operand("filter", "chosen_color"));
            }
            told.push(Atom::SourceChosenColor {});
        }
        if plain.other.is_some() {
            told.extend(excluded_object(&plain)?.map(|object| Atom::IsNot { object }));
            plain.other = None;
        }
    }
    (plain.all_of, plain.any_of) = (None, None);
    let permanent = plain.permanent.take().map(|_| Atom::permanent_card());
    // CR 107.3, 202.1: "with {X} in its mana cost"; no other symbol is read.
    let mana_cost_x = match plain.mana_cost_contains.take().as_deref() {
        None => None,
        Some([symbol]) if symbol == "X" => Some(Atom::ManaCostX {}),
        Some(_) => return Err(operand("filter", "mana_cost_contains")),
    };
    match plain.cls.take() {
        None | Some(ast::ObjectFilterCls::Card) => {}
        Some(ast::ObjectFilterCls::Spell) if spell => {}
        Some(other) => return Err(operand("filter", format!("cls:{}", variant(&other)))),
    }
    if let Some(field) = present_fields(&plain).into_iter().find(|field| {
        matches!(
            *field,
            "control" | "status" | "non_token" | "without_ability"
        ) || *field == "with_ability" && !spell
    }) {
        return Err(operand("filter", format!("library_card:{field}")));
    }
    // "You" is named only for who owns a cast spell.
    let terms = FilterSite {
        announced: matches!(
            site,
            PrintedSite::Card { announced: true } | PrintedSite::PickedCard { announced: true }
        ),
        source_choice,
        source_stat: matches!(site, PrintedSite::PickedCard { .. })
            && !crate::references::in_quoted(),
        ..FilterSite::new(PlayerExpr::you(if spell {
            Context::Triggered
        } else {
            Context::Spell
        }))
    };
    let plain = crate::references::copied(filter, plain);
    let mut pred = lower_filter_for(&plain, &terms)?;
    pred.0.extend(permanent);
    pred.0.extend(mana_cost_x);
    if spell {
        // Keep the established cast predicate order for existing definitions.
        pred.0
            .sort_by_key(|atom| !matches!(atom, Atom::Subtype { .. }));
    }
    pred.0.extend(told);
    let mut nested = |child: &ast::ObjectFilter| {
        let (pred, needs) = printed_terms(child, site, depth + 1)?;
        needs_creature |= needs;
        Ok::<_, Failure>(pred)
    };
    if let Some(children) = &filter.all_of {
        if children.is_empty() {
            return Err(operand("filter", "all_of:empty"));
        }
        for child in children {
            pred.0.extend(nested(child)?.0);
        }
    }
    if let Some(children) = &filter.any_of
        && !(spell && aims(filter).is_some())
    {
        if children.is_empty() {
            return Err(operand("filter", "any_of:empty"));
        }
        let alternatives = children.iter().map(nested).collect::<Result<_, _>>()?;
        pred.0.push(Atom::AnyOf { alternatives });
    }
    let needs_creature = needs_creature && !pred.only_creatures();
    Ok((pred, needs_creature))
}

/// The chosen-cost action supplies the zone and controller (CR 118.1).
/// Preserve conjunctions and alternatives from the printed qualifier.
pub(crate) fn lower_cost_permanent_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let site = FilterSite::new(PlayerExpr::you(Context::Activated));
    if let Ok(pred) = lower_filter_for(filter, &site) {
        return Ok(pred);
    }
    let mut plain = filter.clone();
    let all = with_groups_apart(&mut plain, filter);
    let any = &filter.any_of;
    let plain = crate::references::copied(filter, plain);
    let mut pred = lower_filter_for(&plain, &site)?;
    if let Some(children) = all {
        if children.is_empty() {
            return Err(operand("filter", "all_of:empty"));
        }
        for child in children {
            pred.0.extend(lower_cost_permanent_filter(child)?.0);
        }
    }
    if let Some(children) = any {
        let alternatives = children
            .iter()
            .map(lower_cost_permanent_filter)
            .collect::<Result<_, _>>()?;
        pred.0.push(Atom::AnyOf { alternatives });
    }
    Ok(pred)
}

/// Leaves the conjunctions and alternatives of `filter` out of its copy
/// `plain`. They are lowered where they stand, as the account knows them.
fn with_groups_apart<'a>(
    plain: &mut ast::ObjectFilter,
    filter: &'a ast::ObjectFilter,
) -> &'a Option<Vec<ast::ObjectFilter>> {
    plain.all_of = None;
    plain.any_of = None;
    &filter.all_of
}

/// CR 109.1, 201.5: "other than this" in an ability's own filter is the
/// same exclusion of its source as "other".
pub(super) fn excludes_this(filter: &ast::ObjectFilter) -> bool {
    matches!(
        filter.other_than.as_deref(),
        Some(ast::ObjectFilterOtherThan::ObjectRef(object))
            if matches!(**object, ast::ObjectRef::This(_))
                || (matches!(**object, ast::ObjectRef::SelfObject(_))
                    && !crate::references::in_quoted())
    )
}

/// CR 109.5, 201.5: bind a live static predicate, including "other".
pub(crate) fn lower_static_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let mut plain = filter.clone();
    let each = with_groups_apart(&mut plain, filter);
    let any = &filter.any_of;
    plain.other = None;
    let mut other = excluded_object(filter)?;
    let chosen_color = plain.chosen_color.take();
    if excludes_this(&plain) {
        plain.other_than = None;
        other = Some(kir::Ref::Source);
    }
    let plain = crate::references::copied(filter, plain);
    let mut pred = lower_filter_for(&plain, &FilterSite::linked(PlayerExpr::static_controller()))?;
    if let Some(chosen) = chosen_color {
        if chosen_value_bound() {
            return Err(operand("filter", "chosen-color:resolution"));
        }
        if chosen.which != ast::ObjectFilterChosenColorWhich::Chosen {
            return Err(operand("filter", "chosen-color:which"));
        }
        pred.0.push(Atom::SourceChosenColor {});
    }
    if let Some(children) = each {
        if children.is_empty() {
            return Err(operand("filter", "all_of:empty"));
        }
        for child in children {
            pred.0.extend(lower_static_filter(child)?.0);
        }
    }
    if let Some(children) = any {
        if children.is_empty() {
            return Err(operand("filter", "any_of:empty"));
        }
        let alternatives = children
            .iter()
            .map(lower_static_filter)
            .collect::<Result<_, _>>()?;
        pred.0.push(Atom::AnyOf { alternatives });
    }
    pred.0.extend(other.map(|object| Atom::IsNot { object }));
    Ok(pred)
}

/// CR 509.1b, 613.11: a combat restriction's object filter, read from the
/// current object at each declaration, so any keyword may be tested.
pub(crate) fn lower_declaration_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let mut plain = filter.clone();
    let each = with_groups_apart(&mut plain, filter);
    let any = &filter.any_of;
    if plain.other.is_some() {
        return Err(operand("filter", "declaration:other"));
    }
    // "Walls and/or creatures with flying": a postmodifier after noun
    // alternatives may name only the last noun, so the parse is ambiguous.
    let nouns = |f: &ast::ObjectFilter| {
        f.any_of.as_ref().is_some_and(|alternatives| {
            alternatives.iter().any(|a| {
                present_fields(a)
                    .iter()
                    .all(|f| matches!(*f, "types" | "subtypes"))
            })
        })
    };
    let postmodified = plain.with_ability.is_some()
        || plain.without_ability.is_some()
        || plain.properties.is_some();
    if postmodified && (each.iter().flatten().any(nouns) || nouns(filter)) {
        return Err(operand("filter", "declaration:postmodified_alternatives"));
    }
    let plain = crate::references::copied(filter, plain);
    let mut pred = lower_filter_for(&plain, &FilterSite::new(PlayerExpr::static_controller()))?;
    for child in each.iter().flatten() {
        pred.0.extend(lower_declaration_filter(child)?.0);
    }
    if let Some(children) = any {
        if children.is_empty() {
            return Err(operand("filter", "any_of:empty"));
        }
        let alternatives = children
            .iter()
            .map(lower_declaration_filter)
            .collect::<Result<_, _>>()?;
        pred.0.push(Atom::AnyOf { alternatives });
    }
    if each.as_ref().is_some_and(Vec::is_empty) {
        return Err(operand("filter", "all_of:empty"));
    }
    Ok(pred)
}

/// CR 603.2, 109.5, 201.5: the object a trigger event names, relative to
/// the ability's controller; "other" is not the source itself.
pub(crate) fn lower_event_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    lower_permanent_filter(filter, &PlayerExpr::you(Context::Triggered))
}

/// CR 607.2d: the object a trigger's own event names, where "the chosen
/// type" is the source's linked entry choice. A quoted (granted) trigger
/// has no linked choice of its own.
pub(crate) fn lower_linked_event_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let you = PlayerExpr::you(Context::Triggered);
    if crate::references::in_quoted() {
        return lower_permanent_filter(filter, &you);
    }
    lower_filter_at(filter, &FilterSite::linked(you))
}

/// A permanent predicate over printed characteristics, alternatives and
/// controller-relative terms. CR 109.5 binds "you" at the reading site.
pub(crate) fn lower_permanent_filter(
    filter: &ast::ObjectFilter,
    you: &PlayerExpr,
) -> Result<Pred, Failure> {
    lower_filter_at(filter, &FilterSite::new(you.clone()))
}

fn lower_filter_at(filter: &ast::ObjectFilter, site: &FilterSite) -> Result<Pred, Failure> {
    let mut plain = filter.clone();
    let each = with_groups_apart(&mut plain, filter);
    let any = &filter.any_of;
    plain.other = None;
    let other = excluded_object(filter)?;
    let plain = crate::references::copied(filter, plain);
    let mut pred = lower_filter_for(&plain, site)?;
    if let Some(children) = each {
        if children.is_empty() {
            return Err(operand("filter", "all_of:empty"));
        }
        for child in children {
            pred.0.extend(lower_filter_at(child, site)?.0);
        }
    }
    if let Some(children) = any {
        if children.is_empty() {
            return Err(operand("filter", "any_of:empty"));
        }
        let alternatives = children
            .iter()
            .map(|child| lower_filter_at(child, site))
            .collect::<Result<_, _>>()?;
        pred.0.push(Atom::AnyOf { alternatives });
    }
    pred.0.extend(other.map(|object| Atom::IsNot { object }));
    Ok(pred)
}
