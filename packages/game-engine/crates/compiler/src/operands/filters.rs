use super::*;

/// CR 608.2h: an "all"/"each" operand is the set of battlefield permanents
/// that satisfy its whole filter when the instruction is performed.
///
/// CR 109.1, 201.5: a printed "other" in a permanent's own ability
/// excludes that ability's exact source. Composition proves the referent
/// for every such operand before lowering
/// ([`Resolution::source_exclusions`](crate::resolution::Resolution::source_exclusions)); a spell's "other"
/// names an antecedent instead and rejects here. A printed X is the
/// announced X only when `announced` holds (no sentence binds X).
pub(crate) fn lower_board_set(
    what: &ast::ObjectRef,
    context: Context,
    announced: bool,
) -> Result<SetExpr, Failure> {
    if let Some(rest) = picked_rest(what, false) {
        return Ok(rest);
    }
    let filter = match what {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        other => return Err(operand("set", format!("ref_{}", variant(other)))),
    };
    Ok(SetExpr::battlefield(board_filter(
        filter, context, announced,
    )?))
}

/// The predicate of a battlefield operand read at resolution, ending with
/// the source exclusion its printed "other" denotes in a permanent's own
/// ability (CR 608.2c reads "other"; CR 109.1, 201.5 name the source). Composition proves that referent for every
/// such operand before lowering; a spell's "other" rejects here.
pub(crate) fn board_filter(
    filter: &ast::ObjectFilter,
    context: Context,
    announced_bound: bool,
) -> Result<Pred, Failure> {
    let mut plain = filter.clone();
    let other = excluded_object(filter)?;
    if context == Context::Spell && other == Some(kir::Ref::Source) {
        return Err(operand("filter", "other"));
    }
    plain.other = None;
    // CR 109.2: "on the battlefield" is the zone the operand already reads.
    plain.zone = plain.zone.filter(|zone| {
        !matches!(
            **zone,
            ast::ZoneRef {
                zone: ast::Zone::Battlefield,
                position: None,
                depth: None,
                owner: None,
            }
        )
    });
    let site = FilterSite {
        announced: announced_bound,
        ..FilterSite::new(PlayerExpr::you(context))
    };
    let plain = crate::references::copied(filter, plain);
    let mut pred = lower_filter_for(&plain, &site)?;
    pred.0.extend(other.map(|object| Atom::IsNot { object }));
    Ok(pred)
}

/// CR 109.1, 201.5, 608.2c: the object a printed "other" leaves out where
/// no instruction binds one: the ability's source, the permanent it is
/// attached to or the object its trigger event names.
pub(crate) fn excluded_object(filter: &ast::ObjectFilter) -> Result<Option<kir::Ref>, Failure> {
    use crate::resolution::vocabulary::{RefEntry, ResolvedRef};
    match filter.other {
        None => return Ok(None),
        Some(false) => return Err(operand("filter", "other:false")),
        Some(true) => {}
    }
    let Some(resolved) = crate::references::other(filter) else {
        return Ok(Some(kir::Ref::Source));
    };
    if let Some(role) = resolved.event_object_role() {
        return Ok(Some(kir::Ref::EventObject { role }));
    }
    Ok(Some(match &resolved.entry {
        RefEntry::Ref(entry) if matches!(*entry.r#ref, ResolvedRef::Source(_)) => kir::Ref::Source,
        RefEntry::Ref(entry) if matches!(*entry.r#ref, ResolvedRef::AttachedTo(_)) => {
            kir::Ref::AttachedTo
        }
        _ => return Err(operand("filter", "other:referent")),
    }))
}

/// CR 301.5, 303.4, 509.1g-h: what a printed "attached to", "blocking" or
/// "blocked by" says, the other object named by `name`.
pub(crate) fn relations(
    filter: &ast::ObjectFilter,
    mut name: impl FnMut(&ast::ObjectRef) -> Result<kir::Ref, Failure>,
) -> Result<Vec<Atom>, Failure> {
    let mut atoms = vec![];
    match filter.attached_to.as_deref() {
        None => {}
        // CR 303.4: a plural that names no other object is the enchanted player.
        Some(ast::DamageHistoryPredicateSourceTo::ObjectRef(host))
            if matches!(**host, ast::ObjectRef::Them(_))
                && crate::references::names_source(host) =>
        {
            return Err(operand("filter", "attached_to:player"));
        }
        Some(ast::DamageHistoryPredicateSourceTo::ObjectRef(host)) => {
            atoms.push(Atom::AttachedTo { host: name(host)? });
        }
        Some(_) => return Err(operand("filter", "attached_to:player")),
    }
    if let Some(attacker) = filter.blocking.as_deref() {
        atoms.push(Atom::Blocking {
            attacker: Some(name(attacker)?),
        });
    }
    if let Some(blocker) = filter.blocked_by.as_deref() {
        atoms.push(Atom::Blocked {
            by: Some(name(blocker)?),
        });
    }
    Ok(atoms)
}

/// Takes them out of a copy of the printed filter.
pub(crate) fn take_relations(filter: &mut ast::ObjectFilter) {
    filter.attached_to = None;
    filter.blocking = None;
    filter.blocked_by = None;
}

/// CR 201.5, 303.4, 301.5, 608.2c: the object `node` names where no
/// instruction binds one: the ability's source, what that is attached to or
/// the object its trigger event names.
pub(crate) fn standing_object(node: &ast::ObjectRef) -> Result<kir::Ref, Failure> {
    if crate::references::grantor(node) {
        return Err(operand("filter", "relation:grantor"));
    }
    if crate::references::names_source(node) {
        return Ok(kir::Ref::Source);
    }
    if crate::references::names_attached_host(node) {
        return Ok(kir::Ref::AttachedTo);
    }
    crate::references::object(node)
        .and_then(|resolved| resolved.event_object_role())
        .map(|role| kir::Ref::EventObject { role })
        .ok_or_else(|| operand("filter", "relation:referent"))
}

/// "artifact or enchantment": one `allOf` group of single-type alternatives.
pub(crate) fn type_alternatives(
    all_of: &[ast::ObjectFilter],
    kind: &str,
) -> Result<Vec<CardKind>, Failure> {
    let [group] = all_of else {
        return Err(operand(kind, "all_of:conjunction"));
    };
    let alternatives = match (only_field(group), group.any_of.as_deref()) {
        (Some("any_of"), Some(alternatives)) => alternatives,
        _ => return Err(operand(kind, "all_of:group")),
    };
    if alternatives.len() < 2 {
        return Err(operand(kind, "any_of:alternatives"));
    }
    alternatives
        .iter()
        .map(
            |alternative| match (only_field(alternative), alternative.types.as_deref()) {
                (Some("types"), Some([only])) => card_kind(only, kind),
                _ => Err(operand(kind, "any_of:alternative")),
            },
        )
        .collect()
}

/// CR 608.2h: every printed term of a board filter becomes one predicate
/// atom, in this fixed order; a term with no atom rejects the operand.
pub(crate) fn lower_filter(filter: &ast::ObjectFilter, context: Context) -> Result<Pred, Failure> {
    lower_filter_for(filter, &FilterSite::new(PlayerExpr::you(context)))
}

/// CR 702: a keyword a thing is said to have.
pub(crate) fn held_keyword(name: &str) -> Option<KeywordAbility> {
    spelled(match name {
        "first-strike" => "first strike",
        "double-strike" => "double strike",
        other => other,
    })
}

/// CR 608.2h: a board filter one bound object is tested against, as it is
/// now or as it last existed; "you" is the reading site's controller.
pub(crate) fn lower_object_filter(
    filter: &ast::ObjectFilter,
    you: PlayerExpr,
) -> Result<Pred, Failure> {
    lower_filter_for(filter, &FilterSite::new(you))
}

/// Where a filter is read: what its site lets its terms name.
#[derive(Clone)]
pub(crate) struct FilterSite {
    /// CR 109.5: the player "you" names at this site.
    pub(super) you: PlayerExpr,
    /// CR 107.3: the value of X announced for this invocation is bound.
    pub(super) announced: bool,
    /// CR 607.2d: "the chosen type" is the source's linked choice.
    pub(super) source_choice: bool,
    /// CR 608.2h: a bound can read the source's own power, toughness or
    /// mana value as the filter is applied.
    pub(super) source_stat: bool,
}

impl FilterSite {
    pub(crate) fn new(you: PlayerExpr) -> Self {
        Self {
            you,
            announced: false,
            source_choice: false,
            source_stat: false,
        }
    }

    /// A permanent's own continuous effect or spend rule, which reads its
    /// source's linked choice.
    pub(crate) fn linked(you: PlayerExpr) -> Self {
        Self {
            source_choice: true,
            ..Self::new(you)
        }
    }
}

/// The one lowering of a filter's terms to predicate atoms; a term with no
/// atom at `site` rejects the operand.
pub(crate) fn lower_filter_for(
    filter: &ast::ObjectFilter,
    site: &FilterSite,
) -> Result<Pred, Failure> {
    let (you, announced_bound, source_choice) = (&site.you, site.announced, site.source_choice);
    if let Some(field) = present_fields(filter)
        .into_iter()
        .find(|field| !BOARD_FILTER_TERMS.contains(field) && !CHOSEN_TERMS.contains(field))
    {
        return Err(operand("filter", field));
    }
    let mut atoms = relations(filter, standing_object)?;
    atoms.extend(chosen_terms(filter, source_choice, "filter")?);
    // CR 110.1: "permanent" names the zone, which the set already fixes.
    match &filter.cls {
        None | Some(ast::ObjectFilterCls::Permanent) => {}
        Some(ast::ObjectFilterCls::Token) => atoms.push(Atom::Token),
        Some(other) => return Err(operand("filter", format!("cls:{}", variant(other)))),
    }
    // CR 205.2: a list of card types requires every one of them.
    for kind in listed(&filter.types, "types")? {
        atoms.push(Atom::Type {
            kind: card_kind(kind, "filter")?,
        });
    }
    if let Some(all_of) = &filter.all_of {
        match type_alternatives(all_of, "filter") {
            Ok(kinds) => atoms.push(Atom::AnyType { kinds }),
            Err(error) => atoms.push(
                color_alternatives(all_of)
                    .or_else(|| type_or_subtype_alternatives(all_of))
                    .ok_or(error)?,
            ),
        }
    }
    for kind in listed(&filter.non_types, "non_types")? {
        atoms.push(Atom::NotType {
            kind: card_kind(kind, "filter")?,
        });
    }
    for (list, field, has) in [
        (&filter.supertypes, "supertypes", true),
        (&filter.non_supertypes, "non_supertypes", false),
    ] {
        for name in listed(list, field)? {
            let supertype = kir::Supertype::named(name)
                .ok_or_else(|| operand("filter", format!("{field}:{name}")))?;
            atoms.push(if has {
                Atom::Supertype { supertype }
            } else {
                Atom::NotSupertype { supertype }
            });
        }
    }
    for subtype in listed(&filter.subtypes, "subtypes")? {
        if subtype.is_empty() {
            return Err(operand("filter", "subtypes:empty"));
        }
        atoms.push(Atom::Subtype {
            subtype: subtype.clone(),
        });
    }
    for subtype in listed(&filter.non_subtypes, "non_subtypes")? {
        if subtype.is_empty() {
            return Err(operand("filter", "non_subtypes:empty"));
        }
        atoms.push(Atom::NotSubtype {
            subtype: subtype.clone(),
        });
    }
    atoms.extend(name_atoms(filter, "filter")?);
    atoms.extend(history_terms(filter, "filter")?);
    for c in listed(&filter.colors, "colors")? {
        atoms.push(Atom::Color { color: color(c) });
    }
    for c in listed(&filter.non_colors, "non_colors")? {
        atoms.push(Atom::NotColor { color: color(c) });
    }
    lower_color_cardinality(filter, &mut atoms)?;
    if let Some(player) = filter.controlled_by.as_deref() {
        let player = match player {
            ast::PlayerRef::EnchantedPlayer(_) => PlayerExpr::Is {
                who: kir::Ref::AttachedPlayer,
            },
            other => chosen_player(other, source_choice)
                .ok_or_else(|| operand("filter", "controlled_by"))?,
        };
        atoms.push(Atom::ControlledBy { player });
    }
    if let Some(control) = &filter.control {
        atoms.push(lower_control(control, you)?);
    }
    if filter.ring_bearer.is_some() {
        atoms.push(Atom::Designated {
            designation: kir::ObjectDesignation::RingBearer,
        });
    }
    for status in listed(&filter.status, "status")? {
        atoms.push(
            crate::compose::condition::status_atom(status)
                .ok_or_else(|| operand("filter", format!("status:{status}")))?,
        );
    }
    if let Some(defenders) = &filter.attacking {
        atoms.push(Atom::Attacking {
            defender: Some(attacked_player(defenders, you)?),
        });
    }
    match filter.non_token {
        None => {}
        Some(true) => atoms.push(Atom::NotToken),
        Some(false) => return Err(operand("filter", "non_token:false")),
    }
    for (list, field, has) in [
        (&filter.with_ability, "with_ability", true),
        (&filter.without_ability, "without_ability", false),
    ] {
        for ability in listed(list, field)? {
            let keyword = held_keyword(ability)
                .ok_or_else(|| operand("filter", format!("{field}:{ability}")))?;
            atoms.push(if has {
                Atom::Keyword { keyword }
            } else {
                Atom::NotKeyword { keyword }
            });
        }
    }
    for property in listed(&filter.properties, "properties")? {
        let measured = site
            .source_stat
            .then(|| super::amounts::source_stat(&property.comparison.value))
            .flatten();
        atoms.push(match measured {
            Some(value) => measured_property(property, value)?,
            None => filter_property(property, announced_bound, source_choice)?,
        });
    }
    // CR 108.3, 110.2: ownership is independent of current control.
    match filter.own {
        Some(ast::ObjectFilterOwn::You) => atoms.push(Atom::OwnedBy {
            player: you.clone(),
        }),
        // CR 102.3: "but don't own".
        Some(ast::ObjectFilterOwn::NotYou) => atoms.push(Atom::OwnedBy {
            player: PlayerExpr::opponents_of(you.clone()),
        }),
        Some(owner) => return Err(operand("filter", format!("own:{}", owner.as_str()))),
        None => {}
    }
    lower_counter_constraints(filter, "filter", &mut atoms)?;
    // CR 903.3d: designation and control are independent, so the printed
    // controller qualifier stays its own atom above.
    if filter.commander.is_some() {
        // CR 903.3e: "your commanders" are found in every zone, which no set
        // of permanents reads.
        if filter.own.is_some()
            && filter.zone.is_none()
            && filter.types.is_none()
            && filter.control.is_none()
            && filter.controlled_by.is_none()
        {
            return Err(operand("filter", "commander:every_zone"));
        }
        atoms.push(Atom::CommanderOf {
            player: PlayerExpr::EachPlayer,
        });
    }
    Ok(Pred(atoms))
}

/// "a [filter]": exactly one object, with no quantity qualifier.
pub(crate) fn one_filter(what: &ast::ObjectRef) -> Option<&ast::ObjectFilter> {
    let ast::ObjectRef::Filter(what) = what else {
        return None;
    };
    match what.as_ref() {
        ast::ObjectRefFilter {
            filter,
            count,
            up_to: None,
            group_constraints: None,
            random: None,
        } if matches!(count.as_ref(), ast::Amount::Fixed(n) if n.value == 1) => Some(filter),
        _ => None,
    }
}

/// CR 508.1b: a single planeswalker with only a controller qualifier.
pub(crate) fn attacked_planeswalker(
    what: &ast::ObjectRef,
    you: &PlayerExpr,
    player: Option<&PlayerExpr>,
    error: impl Fn(&str) -> Failure,
) -> Result<PlayerExpr, Failure> {
    planeswalker_controller(one_filter(what), you, player, error)
}

/// "Or a planeswalker they control": `player` is whom the same words named
/// before it.
fn planeswalker_controller(
    filter: Option<&ast::ObjectFilter>,
    you: &PlayerExpr,
    player: Option<&PlayerExpr>,
    error: impl Fn(&str) -> Failure,
) -> Result<PlayerExpr, Failure> {
    let reject = || error("");
    let filter = filter.ok_or_else(reject)?;
    let types = filter.types.as_deref().ok_or_else(reject)?;
    if types.iter().any(|kind| kind == "battle") {
        return Err(error(":battle"));
    }
    if types != ["planeswalker"]
        || !matches!(
            present_fields(filter).as_slice(),
            ["types"] | ["types", "control"] | ["types", "controlled_by"]
        )
    {
        return Err(reject());
    }
    if let Some(who) = filter.controlled_by.as_deref() {
        return match (who, player) {
            (ast::PlayerRef::They(_), Some(player)) => Ok(player.clone()),
            _ => Err(reject()),
        };
    }
    match filter.control {
        None => Ok(PlayerExpr::EachPlayer),
        Some(ast::ObjectFilterControl::You) => Ok(you.clone()),
        Some(ast::ObjectFilterControl::Opponent | ast::ObjectFilterControl::NotYou) => {
            Ok(PlayerExpr::opponents_of(you.clone()))
        }
        _ => Err(reject()),
    }
}

/// CR 506.2, 508.1b: board and target filters, and a condition on declared
/// attackers, read the same alternatives relative to the controller of the
/// spell or ability.
pub(crate) fn attacked_player(
    defenders: &[ast::CombatDefender],
    you: &PlayerExpr,
) -> Result<kir::AttackDefenderTest, Failure> {
    use ast::CombatDefender::{Object, Player};
    let reject = |detail: &str| operand("filter", format!("attacking:{detail}"));
    let (defender, object) = match defenders {
        [Player(player)] => (player, None),
        [Player(player), Object(object)] | [Object(object), Player(player)] => {
            (player, Some(object))
        }
        _ => return Err(reject("defenders")),
    };
    let who = match &*defender.who {
        ast::PlayerRef::You(_) => you.clone(),
        ast::PlayerRef::AnOpponent(_) => PlayerExpr::opponents_of(you.clone()),
        ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
        other => chosen_player(other, true).ok_or_else(|| reject("player"))?,
    };
    let planeswalker_controller = (object.map(|object| {
        // CR 508.1b: each creature attacks one of them, so "planeswalkers
        // you control" is "a planeswalker you control".
        let filter = match &*object.what {
            ast::ObjectRef::Each(each) => Some(&*each.filter),
            what => one_filter(what),
        };
        planeswalker_controller(filter, you, Some(&who), |suffix| {
            reject(&format!("object{suffix}"))
        })
    }))
    .transpose()?;
    let test = kir::AttackDefenderTest {
        player: Some(kir::AttackPlayerTest::Player { who }),
        planeswalker_controller,
    };
    if !test.filter_readable() {
        return Err(reject("binding"));
    }
    Ok(test)
}

/// CR 201.2, 201.6: "named <name>" and "not named <name>" compare the
/// printed Oracle name with each of an object's names; an object with no
/// name (CR 708.2a) is not named anything. Printings with an alternate
/// printed or flavour name are the same Oracle card (CR 201.3), so the
/// Oracle name is the whole comparison. This is the only lowering of
/// both atoms, shared by board and target filters.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn name_atoms(filter: &ast::ObjectFilter, kind: &str) -> Result<Vec<Atom>, Failure> {
    let mut atoms = vec![];
    if let Some(printed) = &filter.name {
        let ast::ObjectFilterName { name: _, value } = &**printed;
        if value.is_empty() {
            return Err(operand(kind, "name:empty"));
        }
        atoms.push(Atom::Named {
            name: value.clone(),
        });
    }
    if let Some(printed) = &filter.not_name {
        let ast::ObjectFilterNotName { name: _, value } = &**printed;
        if value.is_empty() {
            return Err(operand(kind, "not_name:empty"));
        }
        atoms.push(Atom::NotNamed {
            name: value.clone(),
        });
    }
    Ok(atoms)
}

/// CR 105.1–2: tests of the five current colors (CR 613.1e), represented
/// by the same conjunctive and disjunctive predicates as named colors.
pub(super) fn lower_color_cardinality(
    filter: &ast::ObjectFilter,
    atoms: &mut Vec<Atom>,
) -> Result<(), Failure> {
    match filter.colorless {
        None => {}
        Some(true) => atoms.extend(COLORS.map(|color| Atom::NotColor { color })),
        Some(false) => atoms.push(Atom::AnyOf {
            alternatives: COLORS.map(|color| Pred(vec![Atom::Color { color }])).into(),
        }),
    }
    match filter.monocolored {
        None => {}
        Some(true) => atoms.push(Atom::monocolored()),
        Some(false) => return Err(operand("filter", "monocolored:false")),
    }
    match filter.multicolored {
        None => {}
        Some(true) => atoms.push(Atom::multicolored()),
        Some(false) => return Err(operand("filter", "multicolored:false")),
    }
    Ok(())
}

const COLORS: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

/// One conjunct containing only a disjunction of at least two alternatives.
fn single_group(all_of: &[ast::ObjectFilter]) -> Option<&[ast::ObjectFilter]> {
    let [group] = all_of else { return None };
    match (only_field(group), group.any_of.as_deref()) {
        (Some("any_of"), Some(terms @ [_, _, ..])) => Some(terms),
        _ => None,
    }
}

/// CR 205.2b, 205.3: each alternative tests one card type or subtype.
/// The group's surrounding qualifiers still apply to every alternative.
fn type_or_subtype_alternatives(all_of: &[ast::ObjectFilter]) -> Option<Atom> {
    let alternatives = single_group(all_of)?
        .iter()
        .map(|term| {
            let atom = match only_field(term)? {
                "types" => {
                    let [name] = term.types.as_deref()? else {
                        return None;
                    };
                    Atom::Type {
                        kind: card_kind(name, "filter").ok()?,
                    }
                }
                "subtypes" => {
                    let [name] = term.subtypes.as_deref()? else {
                        return None;
                    };
                    if name.is_empty() {
                        return None;
                    }
                    Atom::Subtype {
                        subtype: name.clone(),
                    }
                }
                _ => return None,
            };
            Some(Pred(vec![atom]))
        })
        .collect::<Option<_>>()?;
    Some(Atom::AnyOf { alternatives })
}

fn color_alternatives(all_of: &[ast::ObjectFilter]) -> Option<Atom> {
    let alternatives = single_group(all_of)?
        .iter()
        .map(
            |alternative| match (only_field(alternative), alternative.colors.as_deref()) {
                (Some("colors"), Some([printed])) => Some(Pred(vec![Atom::Color {
                    color: color(printed),
                }])),
                _ => None,
            },
        )
        .collect::<Option<_>>()?;
    Some(Atom::AnyOf { alternatives })
}

/// CR 107.3a, 608.2h: only a site with an announced X, or one whose account
/// says so, can read it as a comparison bound. Strict inequalities keep their signed offset.
pub(super) fn filter_property(
    property: &ast::PropertyConstraint,
    announced: bool,
    lasting: bool,
) -> Result<Atom, Failure> {
    let value = &property.comparison.value;
    match &**value {
        ast::Amount::X(_) if announced || crate::references::announced_x(value) => {
            measured_property(property, Amount::announced_x())
        }
        ast::Amount::ChosenNumber(_) if let Some(number) = chosen_number(lasting) => {
            measured_property(property, number)
        }
        _ => lower_fixed_property(property),
    }
}

/// CR 208.1: "its power" in "toughness greater than its power".
pub(crate) fn own_stat(property: &ast::PropertyConstraint) -> Option<Amount> {
    use ast::PropertyConstraintProperty::{Power, Toughness};
    let ast::Amount::Attribute(own) = &*property.comparison.value else {
        return None;
    };
    let stat = match own.attribute {
        Power => kir::Stat::Power,
        Toughness => kir::Stat::Toughness,
        _ => return None,
    };
    crate::references::describes(&own.of).then_some(Amount::StatOf {
        object: Ref::Described,
        stat,
    })
}

/// CR 208.1, 202.3: a fixed comparison of power, toughness or mana value.
pub(crate) fn lower_fixed_property(property: &ast::PropertyConstraint) -> Result<Atom, Failure> {
    if let Some(own) = own_stat(property) {
        return measured_property(property, own);
    }
    let (cmp, bound) = fixed_comparison(&property.comparison, "filter", "properties")?;
    property_atom(property, cmp, Amount::fixed(bound))
}

/// CR 208.1, 202.3, 608.2h: power, toughness or mana value compared with
/// a number read as the filter is applied. Integers: "greater than N" is
/// "at least N+1" and "less than N" is "at most N-1" (CR 107.1).
pub(crate) fn measured_property(
    property: &ast::PropertyConstraint,
    value: Amount,
) -> Result<Atom, Failure> {
    let (cmp, value) = match property.comparison.op {
        ast::ComparisonOp::Ge => (Cmp::AtLeast, value),
        ast::ComparisonOp::Gt => (
            Cmp::AtLeast,
            Amount::Sum {
                terms: vec![value, Amount::fixed(1)],
            },
        ),
        ast::ComparisonOp::Le => (Cmp::AtMost, value),
        ast::ComparisonOp::Lt => (
            Cmp::AtMost,
            Amount::Difference {
                minuend: Box::new(value),
                subtrahend: Box::new(Amount::fixed(1)),
            },
        ),
        ast::ComparisonOp::Eq => (Cmp::Exactly, value),
    };
    property_atom(property, cmp, value)
}

fn property_atom(
    property: &ast::PropertyConstraint,
    cmp: Cmp,
    value: Amount,
) -> Result<Atom, Failure> {
    use ast::PropertyConstraintProperty::{BasePower, BaseToughness, ManaValue, Power, Toughness};
    let base = matches!(property.property, BasePower | BaseToughness);
    Ok(match property.property {
        Power | BasePower => Atom::Power { cmp, value, base },
        Toughness | BaseToughness => Atom::Toughness { cmp, value, base },
        ManaValue => Atom::ManaValue { cmp, value },
    })
}

fn fixed_comparison(
    comparison: &ast::Comparison,
    family: &str,
    field: &str,
) -> Result<(Cmp, i64), Failure> {
    let ast::Amount::Fixed(bound) = &*comparison.value else {
        return Err(operand(
            family,
            format!("{field}:{}", variant(&*comparison.value)),
        ));
    };
    let bound = bound.value;
    let overflow = || operand(family, format!("{field}:bound"));
    // Integers: "less than N" is "at most N-1" (CR 107.1).
    Ok(match comparison.op {
        ast::ComparisonOp::Ge => (Cmp::AtLeast, bound),
        ast::ComparisonOp::Gt => (Cmp::AtLeast, bound.checked_add(1).ok_or_else(overflow)?),
        ast::ComparisonOp::Le => (Cmp::AtMost, bound),
        ast::ComparisonOp::Lt => (Cmp::AtMost, bound.checked_sub(1).ok_or_else(overflow)?),
        ast::ComparisonOp::Eq => (Cmp::Exactly, bound),
    })
}

// CR 122.1: count markers on the current permanent. Targets read the
// same facts at announcement and the resolution recheck (CR 601.2c, 608.2b).
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower_counter_constraints(
    filter: &ast::ObjectFilter,
    family: &str,
    atoms: &mut Vec<Atom>,
) -> Result<(), Failure> {
    for constraint in listed(&filter.counter_constraints, "counter_constraints")? {
        let (counter, cmp, value) = lower_counter_comparison(constraint, family)?;
        atoms.push(Atom::Counters {
            counter,
            cmp,
            value,
        });
    }
    Ok(())
}

pub(crate) fn lower_counter_comparison(
    constraint: &ast::ObjectFilterCounterConstraintsItem,
    family: &str,
) -> Result<(Option<kir::CounterKind>, Cmp, Quantity), Failure> {
    use ast::ObjectFilterCounterConstraintsItemCounter as Kind;
    let counter = match &*constraint.counter {
        Kind::Any => None,
        Kind::CounterSpec(spec) => Some(
            object_counter_kind(&spec.r#type)
                .map_err(|_| operand(family, "counter_constraints:kind"))?,
        ),
    };
    let (cmp, bound) = fixed_comparison(&constraint.comparison, family, "counter_constraints")?;
    if bound < 0 {
        return Err(operand(family, "counter_constraints:negative"));
    }
    Ok((counter, cmp, bound.into()))
}

/// The controller an object filter names, read for `you`.
pub(super) fn lower_control(
    control: &ast::ObjectFilterControl,
    you: &PlayerExpr,
) -> Result<Atom, Failure> {
    match control {
        // CR 109.5: "you control" uses the binding for this ability.
        ast::ObjectFilterControl::You => Ok(Atom::ControlledBy {
            player: you.clone(),
        }),
        // CR 102.3: "your opponents control".
        ast::ObjectFilterControl::Opponent | ast::ObjectFilterControl::NotYou => {
            Ok(Atom::ControlledBy {
                player: PlayerExpr::opponents_of(you.clone()),
            })
        }
        other => Err(operand("filter", format!("control:{}", variant(other)))),
    }
}

/// The filter terms a board set represents.
const BOARD_FILTER_TERMS: [&str; 33] = [
    "combat_history",
    "zone_change_history",
    "damage_history",
    "attached_to",
    "blocking",
    "blocked_by",
    "controlled_by",
    "ring_bearer",
    "cls",
    "name",
    "not_name",
    "types",
    "all_of",
    "non_types",
    "supertypes",
    "non_supertypes",
    "subtypes",
    "non_subtypes",
    "colors",
    "non_colors",
    "colorless",
    "monocolored",
    "multicolored",
    "control",
    "status",
    "attacking",
    "non_token",
    "with_ability",
    "without_ability",
    "properties",
    "own",
    "counter_constraints",
    "commander",
];

/// The sole printed term of a filter, if it has exactly one.
pub(super) fn only_field(filter: &ast::ObjectFilter) -> Option<&'static str> {
    match present_fields(filter).as_slice() {
        [field] => Some(field),
        _ => None,
    }
}

/// Every printed term of a filter, by field name. Exhaustive over
/// `ast::ObjectFilter`: a field the parser adds fails to compile here until
/// it is named.
pub(crate) fn present_fields(filter: &ast::ObjectFilter) -> Vec<&'static str> {
    let ast::ObjectFilter {
        characteristic_relations,
        all_of,
        damage_history,
        zone_change_history,
        any_of,
        none_of,
        types,
        non_types,
        cls,
        ability_kind,
        mana_ability,
        tap_in_cost,
        loyalty_ability,
        tap_symbol_in_cost,
        ability_keyword,
        ability_source,
        attached_to,
        has_attached,
        blocking,
        blocked_by,
        attacking,
        permanent,
        commander,
        non_commander,
        ring_bearer,
        sticker,
        subtypes,
        non_subtypes,
        supertypes,
        non_supertypes,
        colors,
        non_colors,
        colorless,
        multicolored,
        monocolored,
        non_token,
        status,
        non_status,
        combat_history,
        other,
        other_than,
        kicked,
        mana_cost_contains,
        adventure,
        control,
        controlled_by,
        controller_matches,
        cast,
        cast_for_keyword_cost,
        not_cast_this_way,
        name,
        not_name,
        chosen_type,
        not_chosen_type,
        chosen_color,
        value_of_choice,
        chosen_name,
        own,
        parity,
        owned_by,
        zone,
        outside_game,
        drafted_not_in_deck,
        outside_zone,
        properties,
        implicit_comparison,
        implicit_same_controller,
        targets,
        targets_only,
        single_target,
        or_player,
        or_opponent,
        with_ability,
        without_ability,
        has_abilities,
        counter_constraints,
        relation,
        from_among,
    } = filter;
    let fields: [(&'static str, bool); 78] = [
        (
            "characteristic_relations",
            characteristic_relations.is_some(),
        ),
        ("all_of", all_of.is_some()),
        ("damage_history", damage_history.is_some()),
        ("zone_change_history", zone_change_history.is_some()),
        ("any_of", any_of.is_some()),
        ("none_of", none_of.is_some()),
        ("types", types.is_some()),
        ("non_types", non_types.is_some()),
        ("cls", cls.is_some()),
        ("ability_kind", ability_kind.is_some()),
        ("mana_ability", mana_ability.is_some()),
        ("tap_in_cost", tap_in_cost.is_some()),
        ("loyalty_ability", loyalty_ability.is_some()),
        ("tap_symbol_in_cost", tap_symbol_in_cost.is_some()),
        ("ability_keyword", ability_keyword.is_some()),
        ("ability_source", ability_source.is_some()),
        ("attached_to", attached_to.is_some()),
        ("has_attached", has_attached.is_some()),
        ("blocking", blocking.is_some()),
        ("blocked_by", blocked_by.is_some()),
        ("attacking", attacking.is_some()),
        ("permanent", permanent.is_some()),
        ("commander", commander.is_some()),
        ("non_commander", non_commander.is_some()),
        ("ring_bearer", ring_bearer.is_some()),
        ("sticker", sticker.is_some()),
        ("subtypes", subtypes.is_some()),
        ("non_subtypes", non_subtypes.is_some()),
        ("supertypes", supertypes.is_some()),
        ("non_supertypes", non_supertypes.is_some()),
        ("colors", colors.is_some()),
        ("non_colors", non_colors.is_some()),
        ("colorless", colorless.is_some()),
        ("multicolored", multicolored.is_some()),
        ("monocolored", monocolored.is_some()),
        ("non_token", non_token.is_some()),
        ("status", status.is_some()),
        ("non_status", non_status.is_some()),
        ("combat_history", combat_history.is_some()),
        ("other", other.is_some()),
        ("other_than", other_than.is_some()),
        ("kicked", kicked.is_some()),
        ("mana_cost_contains", mana_cost_contains.is_some()),
        ("adventure", adventure.is_some()),
        ("control", control.is_some()),
        ("controlled_by", controlled_by.is_some()),
        ("controller_matches", controller_matches.is_some()),
        ("cast", cast.is_some()),
        ("cast_for_keyword_cost", cast_for_keyword_cost.is_some()),
        ("not_cast_this_way", not_cast_this_way.is_some()),
        ("name", name.is_some()),
        ("not_name", not_name.is_some()),
        ("chosen_type", chosen_type.is_some()),
        ("not_chosen_type", not_chosen_type.is_some()),
        ("chosen_color", chosen_color.is_some()),
        ("value_of_choice", value_of_choice.is_some()),
        ("chosen_name", chosen_name.is_some()),
        ("own", own.is_some()),
        ("parity", parity.is_some()),
        ("owned_by", owned_by.is_some()),
        ("zone", zone.is_some()),
        ("outside_game", outside_game.is_some()),
        ("drafted_not_in_deck", drafted_not_in_deck.is_some()),
        ("outside_zone", outside_zone.is_some()),
        ("properties", properties.is_some()),
        ("implicit_comparison", implicit_comparison.is_some()),
        (
            "implicit_same_controller",
            implicit_same_controller.is_some(),
        ),
        ("targets", targets.is_some()),
        ("targets_only", targets_only.is_some()),
        ("single_target", single_target.is_some()),
        ("or_player", or_player.is_some()),
        ("or_opponent", or_opponent.is_some()),
        ("with_ability", with_ability.is_some()),
        ("without_ability", without_ability.is_some()),
        ("has_abilities", has_abilities.is_some()),
        ("counter_constraints", counter_constraints.is_some()),
        ("relation", relation.is_some()),
        ("from_among", from_among.is_some()),
    ];
    fields
        .into_iter()
        .filter_map(|(field, present)| present.then_some(field))
        .collect()
}
