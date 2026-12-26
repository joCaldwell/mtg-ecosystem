//! The one reader of a printed description (CR 109.2, 608.2h). Nothing else
//! takes the terms of an [`ast::ObjectFilter`] apart. Who and what its words
//! name is the place's to say ([`Place`]); whether the place can know what a
//! term asks is the contracts' (`mtg_contracts::kir::described`).
use super::*;

/// What a description is of, which the reader of its zone and class knows.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Thing<'a> {
    /// CR 109.2, 110.1: a permanent.
    Permanent,
    /// CR 109.2a: a card, in the printed zone the caller has read.
    Card(Option<&'a ast::ZoneRef>),
    /// CR 109.2b, 112.1: a spell.
    Spell,
    /// CR 113.1c: an activated or triggered ability on the stack.
    Ability,
    /// CR 113.7, 609.7: the source of an ability or of damage, wherever it is.
    Source,
}

/// The parts of a description its reader took first.
#[derive(Clone, Copy, Default)]
pub(super) struct Taken<'a> {
    /// Alternatives that are in different places.
    pub(super) apart: Option<&'a [ast::ObjectFilter]>,
    /// Whether "with a single target" and "or player" were read too.
    pub(super) first: bool,
}

impl Thing<'_> {
    /// What the class of `filter` says it is of.
    pub(crate) fn said(filter: &ast::ObjectFilter) -> Self {
        match filter.cls {
            Some(ast::ObjectFilterCls::Card) => Self::Card(None),
            Some(ast::ObjectFilterCls::Spell) => Self::Spell,
            _ => Self::Permanent,
        }
    }

    fn is_in(self, zone: &ast::ZoneRef) -> bool {
        match self {
            Self::Permanent => battlefield(zone),
            Self::Card(read) => read == Some(zone),
            Self::Spell | Self::Ability | Self::Source => false,
        }
    }
}

fn refused(term: impl AsRef<str>) -> Failure {
    operand("describe", term)
}

/// What everything `filter` names is, and nothing else is.
pub(crate) fn describe(
    filter: &ast::ObjectFilter,
    of: Thing<'_>,
    at: &mut dyn Place,
) -> Result<Pred, Failure> {
    use ast::ObjectFilterCls::Spell;
    // "An Equipment spell or a spell that …" says it of each.
    let spells = || {
        filter.cls == Some(Spell)
            || (filter.any_of.as_ref())
                .is_some_and(|arms| arms.iter().all(|a| a.cls == Some(Spell)))
    };
    if matches!(of, Thing::Spell) && !spells() {
        return Err(refused("cls:not_a_spell"));
    }
    let is = terms(filter, of, at, 0, Taken::default())?;
    // The least of nothing is no number, so the thing is one of them.
    if let Some((kir::Extremum::Least, among)) = least_or_greatest(filter) {
        let set = matching(among, at)?;
        let within = |atom: &Atom| is.0.contains(atom);
        if !matches!(&set, SetExpr::Matching { filter, .. } if filter.0.iter().all(within)) {
            return Err(refused("least:population"));
        }
    }
    Ok(is)
}

/// The terms of a description or of one part of it, in one fixed order: the
/// types come first, as the words of a quality read them
/// ([`kir::nouns::quality`]).
pub(super) fn terms(
    filter: &ast::ObjectFilter,
    of: Thing<'_>,
    at: &mut dyn Place,
    depth: usize,
    taken: Taken<'_>,
) -> Result<Pred, Failure> {
    let ast::ObjectFilter {
        // Said together with another field.
        controlled_by: _,
        not_chosen_type: _,
        chosen_type: _,
        chosen_color: _,
        value_of_choice: _,
        chosen_name: _,
        parity: _,
        attached_to: _,
        blocking: _,
        blocked_by: _,
        colorless: _,
        multicolored: _,
        monocolored: _,
        targets: _,
        targets_only: _,
        types,
        non_types,
        cls,
        permanent,
        supertypes,
        non_supertypes,
        subtypes,
        non_subtypes,
        colors,
        non_colors,
        name,
        not_name,
        mana_cost_contains,
        with_ability,
        without_ability,
        non_token,
        properties,
        compared,
        counter_constraints,
        status,
        non_status,
        attacking,
        ring_bearer,
        has_attached,
        happened,
        commander,
        non_commander,
        control: _,
        own,
        owned_by,
        zone,
        all_of,
        any_of,
        none_of,
        other,
        other_than,
        ability_kind,
        mana_ability,
        tap_in_cost,
        loyalty_ability,
        tap_symbol_in_cost,
        ability_keyword,
        ability_source,
        sticker,
        kicked,
        adventure,
        controller_matches,
        cast,
        cast_for_keyword_cost,
        outside_game,
        drafted_not_in_deck,
        outside_zone,
        single_target,
        or_player,
        or_opponent,
        has_abilities,
        held_ability,
        relation,
        from_among,
    } = filter;
    let linked = of == Thing::Card(None) && exiled_with_this(filter);
    // Said of an ability, of where a thing isn't, or of an earlier step:
    // whoever reads those takes them first.
    for (term, said) in [
        (
            "ability_kind",
            ability_kind.is_some() && !matches!(of, Thing::Ability),
        ),
        ("mana_ability", mana_ability.is_some()),
        ("tap_in_cost", tap_in_cost.is_some()),
        ("loyalty_ability", loyalty_ability.is_some()),
        ("tap_symbol_in_cost", tap_symbol_in_cost.is_some()),
        ("ability_keyword", ability_keyword.is_some()),
        ("sticker", sticker.is_some()),
        ("kicked", kicked.is_some() && !matches!(of, Thing::Spell)),
        (
            "controller_matches",
            controller_matches.is_some() && !matches!(of, Thing::Permanent),
        ),
        ("cast", cast.is_some()),
        ("cast_for_keyword_cost", cast_for_keyword_cost.is_some()),
        ("outside_game", outside_game.is_some()),
        ("drafted_not_in_deck", drafted_not_in_deck.is_some()),
        ("outside_zone", outside_zone.is_some() && !taken.first),
        ("single_target", single_target.is_some() && !taken.first),
        ("or_player", or_player.is_some() && !taken.first),
        ("or_opponent", or_opponent.is_some() && !taken.first),
        ("has_abilities", has_abilities.is_some()),
        ("relation", relation.is_some() && !linked),
        ("linked_exile_other", linked && other.is_some()),
        ("from_among", from_among.is_some()),
        ("depth", depth > 8),
        ("zone", zone.as_deref().is_some_and(|zone| !of.is_in(zone))),
    ] {
        if said {
            return Err(refused(term));
        }
    }
    let mut is = vec![];

    // CR 205.2b: "artifact creature" requires both types, creature first.
    let kind = |kind: &String| card_kind(kind, "describe");
    let mut kinds = (listed(types, "types")?.iter())
        .map(kind)
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(first) = kinds.iter().position(|kind| *kind == CardKind::Creature) {
        kinds.swap(0, first);
    }
    is.extend(kinds.into_iter().map(|kind| Atom::Type { kind }));
    use ast::ObjectFilterCls as Class;
    match (cls, of) {
        (None, _)
        | (Some(Class::Permanent), Thing::Permanent)
        | (Some(Class::Card), Thing::Card(_))
        | (Some(Class::Spell), Thing::Spell)
        | (Some(Class::Ability), Thing::Ability)
        | (Some(Class::Source), Thing::Source) => {}
        (Some(Class::Token), Thing::Permanent) => is.push(Atom::Token),
        (Some(other), _) => return Err(refused(format!("cls:{}", variant(other)))),
    }
    // CR 110.4a: off the battlefield "permanent" is a card's type.
    if permanent.is_some() && !matches!(of, Thing::Permanent) {
        is.push(Atom::permanent_card());
    }
    for other in listed(non_types, "non_types")? {
        is.push(not(Atom::Type { kind: kind(other)? }));
    }
    for (names, said) in [(supertypes, true), (non_supertypes, false)] {
        for name in listed(names, "supertypes")? {
            let supertype =
                kir::Supertype::named(name).ok_or_else(|| refused(format!("supertypes:{name}")))?;
            is.push(said_or_not(said, Atom::Supertype { supertype }));
        }
    }
    for (names, said) in [(subtypes, true), (non_subtypes, false)] {
        for subtype in listed(names, "subtypes")? {
            if subtype.is_empty() {
                return Err(refused("subtypes:empty"));
            }
            let subtype = subtype.clone();
            is.push(said_or_not(said, Atom::Subtype { subtype }));
        }
    }
    for (printed, said) in [(colors, true), (non_colors, false)] {
        for printed in listed(printed, "colors")? {
            let color = color(printed);
            is.push(said_or_not(said, Atom::Color { color }));
        }
    }
    how_many_colors(filter, &mut is)?;
    // CR 201.2, 201.6: a printing with another name is the same Oracle card
    // (CR 201.3), so the Oracle name is the whole comparison.
    let named = name.as_deref().map(|name| (&name.value, true));
    let not_named = not_name.as_deref().map(|name| (&name.value, false));
    for (name, said) in named.into_iter().chain(not_named) {
        if name.is_empty() {
            return Err(refused("name:empty"));
        }
        let name = name.clone();
        is.push(said_or_not(said, Atom::Named { name }));
    }
    // CR 107.3, 202.1: "with {X} in its mana cost"; no other symbol is read.
    match mana_cost_contains.as_deref() {
        None => {}
        Some([symbol]) if symbol == "X" => is.push(Atom::ManaCostX {}),
        Some(_) => return Err(refused("mana_cost_contains")),
    }
    for (names, said) in [(with_ability, true), (without_ability, false)] {
        for name in listed(names, "with_ability")? {
            let keyword =
                held_keyword(name).ok_or_else(|| refused(format!("with_ability:{name}")))?;
            is.push(said_or_not(said, Atom::Keyword { keyword }));
        }
    }
    // CR 702.33d: another spell's kicker is any it was printed with.
    if kicked.is_some() {
        is.push(Atom::history(kir::HistoryQuery::paid_cost(
            mtg_contracts::PaidOptions::Keyword(mtg_contracts::CastKeyword::Kicker),
        )));
    }
    if let Some(has) = held_ability.as_deref() {
        let ability = held_ability_test(&has.ability).ok_or_else(|| refused("held_ability"))?;
        is.push(said_or_not(has.held, Atom::Has { ability }));
    }
    if adventure.is_some() {
        is.push(Atom::Layout {
            layout: FaceLayout::Inset(Inset::Adventure),
        });
    }
    match non_token {
        None => {}
        Some(true) => is.push(not(Atom::Token)),
        Some(false) => return Err(refused("non_token:false")),
    }
    is.extend(chosen_terms(filter, at.lasting())?);

    let greatest = greatest_term(filter);
    match greatest {
        Some((property, stat, end, among)) => {
            let set = matching(among, at)?;
            let most = Amount::extremum_stat_of(end, at.member(), set, stat);
            is.push(bound(property, most));
        }
        // CR 608.2h: a number its place reads.
        None => {
            for property in listed(properties, "properties")? {
                let value = lower_number(at, &property.comparison.value)?;
                is.push(bound(property, value));
            }
        }
    }
    for how in listed(compared, "compared")? {
        is.push(comparison(how, at)?);
    }
    for constraint in listed(counter_constraints, "counter_constraints")? {
        let (counter, cmp, value) = lower_counter_comparison(constraint, "describe")?;
        is.push(Atom::Counters {
            counter,
            cmp,
            value,
        });
    }

    for (names, said) in [(status, true), (non_status, false)] {
        for name in listed(names, "status")? {
            // CR 702.62b: in exile, with suspend and a time counter on it.
            if name == "suspended" && said && matches!(of, Thing::Card(_)) {
                is.push(Atom::Keyword {
                    keyword: KeywordAbility::Suspend,
                });
                is.push(Atom::Counters {
                    counter: Some(kir::CounterKind::Time),
                    cmp: kir::Cmp::AtLeast,
                    value: Quantity::from(1),
                });
                continue;
            }
            // CR 712.1: whichever way its two faces are used.
            if name == "double-faced" {
                let faced = |layout| Pred(vec![Atom::Layout { layout }]);
                is.push(said_or_not(
                    said,
                    Atom::AnyOf {
                        alternatives: vec![
                            faced(FaceLayout::Transforming),
                            faced(FaceLayout::ModalDoubleFaced),
                        ],
                    },
                ));
                continue;
            }
            let status = crate::compose::condition::status_atom(name)
                .ok_or_else(|| refused(format!("status:{name}")))?;
            is.push(said_or_not(said, status));
        }
    }
    if let Some(defenders) = attacking {
        is.push(Atom::Attacking {
            defender: Some(attacked_player(defenders, &at.you())?),
        });
    }
    if linked {
        is.push(Atom::exiled_with_source());
    }
    if ring_bearer.is_some() {
        is.push(Atom::Marked {
            name: kir::MarkName::RingBearer,
            is: None,
        });
    }
    // CR 301.5a, 303.4b: "with an Aura attached to it" is "enchanted".
    match has_attached.as_deref() {
        None => {}
        Some(attached) if only_field(attached) == Some("subtypes") => {
            is.push(match strings(&attached.subtypes) {
                [aura] if aura == "Aura" => Atom::Enchanted,
                [equipment] if equipment == "Equipment" => Atom::Equipped,
                _ => return Err(refused("has_attached")),
            });
        }
        Some(_) => return Err(refused("has_attached")),
    }
    is.extend(related(filter, at)?);
    if let Some(who) = controller_matches {
        is.extend(crate::compose::turn_facts::of_controller(who, &|why| {
            refused(why)
        })?);
    }
    if let Some(source) = ability_source {
        let (Thing::Ability, Some(source)) = (of, one_filter(source)) else {
            return Err(refused("ability_source"));
        };
        is.push(Atom::From {
            source: describe(source, Thing::Source, at)?,
        });
    }

    for said in happened.iter().flatten() {
        let graveyard = match of {
            Thing::Card(zone) => zone,
            _ => None,
        };
        is.push(did(said, graveyard, at)?);
    }

    // CR 903.3d: the designation, control and ownership are independent.
    // CR 903.3e: "your commanders", wherever they are ([`super::set`]).
    let yours = everywhere(filter);
    if commander.is_some() {
        is.push(Atom::CommanderOf {
            player: if yours {
                at.you()
            } else {
                PlayerExpr::EachPlayer
            },
        });
    }
    if non_commander.is_some() {
        is.push(not(Atom::CommanderOf {
            player: PlayerExpr::EachPlayer,
        }));
    }
    if let Some(player) = printed_controller(filter, at)? {
        is.push(Atom::ControlledBy { player });
    }
    // CR 108.3, 110.2: ownership is independent of current control.
    match own {
        None => {}
        Some(_) if yours => {}
        Some(ast::ObjectFilterOwn::You) => is.push(Atom::OwnedBy { player: at.you() }),
        // CR 102.3: "but don't own".
        Some(ast::ObjectFilterOwn::NotYou | ast::ObjectFilterOwn::Opponent) => {
            is.push(Atom::OwnedBy {
                player: PlayerExpr::opponents_of(at.you()),
            });
        }
    }
    if let Some(who) = owned_by {
        is.push(Atom::OwnedBy {
            player: players::player(who, at)?,
        });
    }
    is.extend(aimed(filter, at)?);

    // CR 205.2b: what the parts of the description say together, or one of
    // them, or none.
    if let Some(parts) = all_of.as_deref() {
        if parts.is_empty() {
            return Err(refused("all_of:empty"));
        }
        for part in parts.iter().filter(|part| !only_apart(part, taken)) {
            is.extend(terms(part, of, at, depth + 1, Taken::default())?.0);
        }
    }
    let together = |parts: &&[ast::ObjectFilter]| {
        aims(filter).is_none() && taken.apart.is_none_or(|apart| !std::ptr::eq(apart, *parts))
    };
    if let Some(parts) = any_of.as_deref().filter(together) {
        // Battle cards are not admitted (`Atom::permanent_card`), so beside
        // another kind a battle names nothing (CR 310).
        let mut arms = vec![];
        for part in parts.iter().filter(|part| !only_battles(part)) {
            arms.push(terms(part, of, at, depth + 1, Taken::default())?);
        }
        match arms.len() {
            0 => return Err(refused("any_of:empty")),
            1 => is.append(&mut arms[0].0),
            _ => is.push(one_of(arms)),
        }
    }
    if let Some(parts) = none_of {
        for part in parts {
            is.push(Atom::Not {
                is: terms(part, of, at, depth + 1, Taken::default())?,
            });
        }
    }

    if other.is_some()
        && let Some(object) = at.other(filter)?
    {
        is.push(Atom::IsNot { object });
    }
    if let Some(than) = other_than.as_deref() {
        let object = match than {
            ast::ObjectFilterOtherThan::ObjectRef(object) => at.related(object)?,
            ast::ObjectFilterOtherThan::AffectedObject(_) => {
                at.changed().ok_or_else(|| refused("other_than"))?
            }
        };
        is.push(Atom::IsNot { object });
    }
    // The archive repeats a population on the set it is "among".
    let mut once = Vec::with_capacity(is.len());
    for atom in is {
        if !once.contains(&atom) {
            once.push(atom);
        }
    }
    Ok(Pred(once))
}

/// Whether `filter` says "exiled with this" ([`with_source`]).
pub(crate) fn exiled_with_this(filter: &ast::ObjectFilter) -> bool {
    filter.relation.as_deref().is_some_and(with_source)
}

/// CR 607.2a: "exiled with this <noun>", or "with it": no object but the
/// source has cards exiled with it.
pub(crate) fn with_source(relation: &ast::ObjectRelation) -> bool {
    matches!(relation, ast::ObjectRelation::LinkedExile(linked)
        if linked.period.is_none() && linked.who.is_none()
            && matches!(&*linked.source, ast::ObjectRef::This(_)
                | ast::ObjectRef::SelfObject(_)
                | ast::ObjectRef::It(_)))
}

fn not(atom: Atom) -> Atom {
    Atom::Not {
        is: Pred(vec![atom]),
    }
}

fn said_or_not(said: bool, atom: Atom) -> Atom {
    if said { atom } else { not(atom) }
}

fn only_battles(filter: &ast::ObjectFilter) -> bool {
    only_field(filter) == Some("types") && strings(&filter.types) == ["battle"]
}

/// CR 903.3e: whether it says "commanders you own" and neither where they are
/// nor that they are permanents.
pub(crate) fn everywhere(filter: &ast::ObjectFilter) -> bool {
    filter.commander.is_some()
        && filter.own == Some(ast::ObjectFilterOwn::You)
        && filter.zone.is_none()
        && filter.types.is_none()
        && !says_whose(filter)
}

/// Whether a description says who controls its things.
pub(crate) fn says_whose(filter: &ast::ObjectFilter) -> bool {
    filter.control.is_some() || filter.controlled_by.is_some()
}

/// CR 109.5, 102.3, 608.2c: who controls the things of a description.
pub(crate) fn printed_controller(
    filter: &ast::ObjectFilter,
    at: &mut dyn Place,
) -> Result<Option<PlayerExpr>, Failure> {
    use ast::ObjectFilterControl::{NotYou, Opponent, ThatPlayer, You};
    Ok(Some(
        match (filter.control, filter.controlled_by.as_deref()) {
            (None, None) => return Ok(None),
            (Some(You), None) => at.you(),
            (Some(Opponent | NotYou), None) => PlayerExpr::opponents_of(at.you()),
            (Some(ThatPlayer), None) => at.that_player(filter)?,
            (None, Some(who)) => {
                let who = players::player(who, at)?;
                at.controls(who)
            }
            (Some(_), Some(_)) => return Err(refused("controlled_by")),
        },
    ))
}

/// What any one of `alternatives` is: "artifact or creature" is one term of
/// types.
pub(super) fn one_of(alternatives: Vec<Pred>) -> Atom {
    let kinds = (alternatives.iter())
        .map(|one| match one.0.as_slice() {
            [Atom::Type { kind }] => Some(*kind),
            _ => None,
        })
        .collect::<Option<Vec<_>>>();
    match kinds {
        Some(kinds) if kinds.len() == 1 => Atom::Type { kind: kinds[0] },
        Some(kinds) => Atom::AnyType { kinds },
        None => Atom::AnyOf { alternatives },
    }
}

/// Whether `part` says nothing but the alternatives its reader took.
fn only_apart(part: &ast::ObjectFilter, taken: Taken<'_>) -> bool {
    (part.any_of.as_deref().zip(taken.apart)).is_some_and(|(arms, apart)| std::ptr::eq(arms, apart))
}

/// CR 301.5, 303.4, 509.1g-h: "attached to", "blocking" and "blocked by"
/// something.
fn related(filter: &ast::ObjectFilter, at: &mut dyn Place) -> Result<Vec<Atom>, Failure> {
    let mut is = vec![];
    match filter.attached_to.as_deref() {
        None => {}
        // CR 303.4: a plural that names no other object is the enchanted player.
        Some(ast::ObjectFilterAttachedTo::ObjectRef(host))
            if !(matches!(**host, ast::ObjectRef::Them(_))
                && crate::references::names_source(host)) =>
        {
            is.push(match one_filter(host) {
                // "Attached to a creature": any one that is.
                Some(host) => Atom::Attached {
                    to: describe(host, Thing::Permanent, at)?,
                },
                None => Atom::AttachedTo {
                    host: at.related(host)?,
                },
            });
        }
        Some(_) => return Err(refused("attached_to:player")),
    }
    if let Some(attacker) = filter.blocking.as_deref() {
        is.push(Atom::Blocking {
            attacker: Some(at.related(attacker)?),
        });
    }
    if let Some(blocker) = filter.blocked_by.as_deref() {
        is.push(Atom::Blocked {
            by: Some(at.related(blocker)?),
        });
    }
    Ok(is)
}

const COLORS: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

/// CR 105.1–2: tests of the five current colors (CR 613.1e), represented
/// by the same conjunctive and disjunctive predicates as named colors.
fn how_many_colors(filter: &ast::ObjectFilter, is: &mut Vec<Atom>) -> Result<(), Failure> {
    match filter.colorless {
        None => {}
        Some(true) => is.extend(Pred::colorless().0),
        Some(false) => is.push(Atom::AnyOf {
            alternatives: COLORS.map(|color| Pred(vec![Atom::Color { color }])).into(),
        }),
    }
    for (said, atom, term) in [
        (filter.monocolored, Atom::monocolored(), "monocolored"),
        (filter.multicolored, Atom::multicolored(), "multicolored"),
    ] {
        match said {
            None => {}
            Some(true) => is.push(atom),
            Some(false) => return Err(refused(format!("{term}:false"))),
        }
    }
    Ok(())
}

/// "That targets you or a creature you control": alternatives that say only
/// what is targeted.
pub(super) fn aims(filter: &ast::ObjectFilter) -> Option<&[ast::ObjectFilter]> {
    let arms = filter.any_of.as_deref()?;
    (!arms.is_empty() && arms.iter().all(|arm| only_field(arm) == Some("targets"))).then_some(arms)
}

/// CR 115.9b–c: "that targets …" and "that targets only …".
fn aimed(filter: &ast::ObjectFilter, at: &mut dyn Place) -> Result<Vec<Atom>, Failure> {
    let any = (aims(filter).into_iter().flatten()).filter_map(|arm| arm.targets.as_deref());
    let mut is = vec![];
    for (to, only) in [
        (filter.targets.as_deref().into_iter().collect(), false),
        (any.collect(), false),
        (filter.targets_only.as_deref().into_iter().collect(), true),
    ] {
        let to: Vec<_> = to;
        let mut things = vec![];
        for to in to {
            things.extend(aim(to, at)?);
        }
        if !things.is_empty() {
            is.push(Atom::Targets { things, only });
        }
    }
    Ok(is)
}

fn aim(
    to: &ast::ObjectFilterAttachedTo,
    at: &mut dyn Place,
) -> Result<Vec<kir::TargetKind>, Failure> {
    use ast::{Amount, ObjectRef, PlayerRef};
    let object = match to {
        ast::ObjectFilterAttachedTo::PlayerRef(player) => {
            return match &**player {
                PlayerRef::APlayer(_) => Ok(vec![kir::TargetKind::player(PlayerExpr::EachPlayer)]),
                PlayerRef::You(_) | PlayerRef::AnOpponent(_) => {
                    Ok(vec![kir::TargetKind::player(players::player(player, at)?)])
                }
                _ => Err(refused("targets")),
            };
        }
        ast::ObjectFilterAttachedTo::ObjectRef(object) => &**object,
    };
    match object {
        ObjectRef::Filter(what)
            if what.up_to.is_none()
                && what.group_constraints.is_none()
                && what.random.is_none()
                && match &*what.count {
                    Amount::Fixed(count) => count.value == 1,
                    // "One or more creatures".
                    Amount::Chosen(count) => count.minimum == 1 && count.maximum.is_none(),
                    _ => false,
                } =>
        {
            things(&what.filter, at)
        }
        _ => {
            let object = at.object(object)?;
            Ok(vec![kir::TargetKind::permanent(Pred(vec![Atom::Is {
                object,
            }]))])
        }
    }
}

/// CR 605.1, 602.1, 107.5: the kinds of ability a description asks for.
fn held_ability_test(ability: &ast::ObjectFilter) -> Option<kir::AbilityTest> {
    let activated = ability.ability_kind == Some(ast::ObjectFilterAbilityKind::Activated);
    match present_fields(ability).as_slice() {
        ["cls", "mana_ability"] if ability.mana_ability == Some(true) => {
            Some(kir::AbilityTest::Mana)
        }
        ["cls", "ability_kind", "mana_ability"]
            if activated && ability.mana_ability == Some(false) =>
        {
            Some(kir::AbilityTest::Nonmana)
        }
        ["cls", "ability_kind", "tap_in_cost"] if activated => Some(kir::AbilityTest::TapCost),
        _ => None,
    }
}
