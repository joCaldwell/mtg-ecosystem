use super::*;
use std::borrow::Cow;

pub(crate) fn bind_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    id: &str,
    domain: TargetDomain,
) -> Result<u32, Failure> {
    if program.targets.iter().any(|target| {
        target.selection_id != id
            && (domain == TargetDomain::StackOrBattlefield
                || target.domain == TargetDomain::StackOrBattlefield)
    }) {
        return Err(operand("target", "cross_zone:multiple_slots"));
    }
    // CR 115.3, 700.2c: only repeated reads of the same occurrence
    // must agree. Executes checks the complete selected program's routes.
    if id.is_empty() {
        return Err(unsupported("targets", "empty target selection"));
    }
    if let Some(slot) = slots.get(id) {
        if program.targets[*slot as usize].domain != domain {
            return Err(unsupported(
                "targets",
                "conflicting target occurrence domain",
            ));
        }
        return Ok(*slot);
    }
    let slot = u32::try_from(program.targets.len())
        .map_err(|_| invalid("targets", "structural slot limit"))?;
    program.targets.push(TargetSpec::new(slot, id, domain));
    slots.insert(id.into(), slot);
    Ok(slot)
}

/// CR 601.2c: one printed target occurrence, however many it names
/// ([`target_number`]) and whatever they satisfy together
/// ([`target_together`]).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn target_occurrence(
    what: &ast::ObjectRef,
) -> Result<(&ast::ObjectFilter, &str), Failure> {
    let ast::ObjectRef::Target(target) = what else {
        return Err(operand("target", format!("ref_{}", variant(what))));
    };
    let ast::ObjectRefTarget {
        filter,
        count: _,
        up_to: _,
        group_constraints: _,
        random,
        chosen_by,
        selection_id,
    } = &**target;
    for (field, present) in [
        ("random", random.is_some()),
        ("chosen_by", chosen_by.is_some()),
    ] {
        if present {
            return Err(operand("target", field));
        }
    }
    let selection = selection_id
        .as_deref()
        .ok_or_else(|| operand("target", "selection_id"))?;
    Ok((filter, selection))
}

/// CR 601.2c, 608.2b: what the targets of a printed occurrence must satisfy
/// as a group.
fn target_together(what: &ast::ObjectRef, announced: bool) -> Result<Option<Together>, Failure> {
    use ast::GroupConstraintPairwiseDifferentProperty as Property;
    use ast::ObjectFilterImplicitComparisonAttribute as Attribute;
    let ast::ObjectRef::Target(target) = what else {
        return Ok(None);
    };
    let refused = || operand("target", "group_constraints");
    let zone = target_zone(&target.filter);
    let one_graveyard = zone.is_some_and(|zone| {
        zone.owner.as_deref()
            == Some(&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::AnySingle)
    });
    let printed = match target.group_constraints.as_deref() {
        None => None,
        Some([ast::GroupConstraint::SameController(_)]) => Some(Together::Same {
            by: Compared::Controller,
        }),
        Some([ast::GroupConstraint::PairwiseDifferent(different)]) => Some(Together::Different {
            by: match different.property {
                Property::Controller => Compared::Controller,
                Property::Power => Compared::Power,
                Property::ManaValue => Compared::ManaValue,
                Property::Name => Compared::Name,
            },
        }),
        Some([ast::GroupConstraint::AttributeSum(sum)])
            if sum.comparison.op == ast::ComparisonOp::Le =>
        {
            Some(Together::TotalAtMost {
                stat: match sum.attribute {
                    Attribute::Power => kir::Stat::Power,
                    Attribute::Toughness => kir::Stat::Toughness,
                    Attribute::ManaValue => kir::Stat::ManaValue,
                },
                amount: match &*sum.comparison.value {
                    ast::Amount::Fixed(most) => Amount::fixed(most.value),
                    ast::Amount::X(_) if announced => Amount::announced_x(),
                    _ => return Err(refused()),
                },
            })
        }
        Some(_) => return Err(refused()),
    };
    match (printed, one_graveyard) {
        (printed, false) => Ok(printed),
        (None, true) => Ok(Some(Together::Same {
            by: Compared::Owner,
        })),
        (Some(_), true) => Err(refused()),
    }
}

/// CR 107.3, 115.6, 601.2c: the number of targets a printed count announces.
/// `x` is the X the sentence binds, read as the targets are announced.
pub(crate) fn target_number(
    count: &ast::Amount,
    up_to: Option<bool>,
    x: Option<Amount>,
) -> Result<TargetNumber, Failure> {
    let refused = || operand("target", if up_to.is_some() { "up_to" } else { "count" });
    let fixed = |amount: &ast::Amount| match amount {
        ast::Amount::Fixed(count) => u32::try_from(count.value).ok().filter(|count| *count > 0),
        _ => None,
    };
    if up_to == Some(false) {
        return Err(refused());
    }
    let up_to = up_to.is_some();
    Ok(match count {
        // CR 601.2c: "one or two target creatures" announces one or two.
        ast::Amount::Chosen(chosen) if !up_to => {
            let least = u32::try_from(chosen.minimum).map_err(|_| refused())?;
            match chosen.maximum.as_deref() {
                Some(most) => {
                    let most = fixed(most)
                        .filter(|most| least <= *most)
                        .ok_or_else(refused)?;
                    TargetNumber::between(least, most)
                }
                None if least <= 1 => TargetNumber::at_least(least),
                None => return Err(refused()),
            }
        }
        ast::Amount::X(_) => TargetNumber::computed(x.unwrap_or_else(Amount::announced_x), up_to),
        count => {
            let count = fixed(count).ok_or_else(refused)?;
            if up_to {
                TargetNumber::up_to(count)
            } else {
                TargetNumber::exactly(count)
            }
        }
    })
}

/// A verb's requirement on an announced object or attached host. The
/// printed filter supplies the target's characteristics.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetRequirement {
    Permanent,
    /// A permanent, a spell, or "spell or permanent" (CR 109.2-b): a verb
    /// that reaches the stack as well as the battlefield. The context names
    /// `you` for a "spell you control" arm (CR 109.5).
    SpellOrPermanent,
    /// A rule needs a creature. The caller cites that rule.
    Creature,
    /// The compiler currently admits only a creature in this operand.
    AdmittedCreature,
    /// A creature or planeswalker, including "target player or planeswalker".
    DamageRecipient,
}

impl TargetRequirement {
    pub(crate) fn noncreature_rejection(self) -> Option<&'static str> {
        match self {
            Self::Permanent | Self::SpellOrPermanent => None,
            Self::Creature => Some("requires_creature"),
            Self::AdmittedCreature => Some("recipient_type_not_admitted"),
            Self::DamageRecipient => Some("damage_recipient_type"),
        }
    }
}

/// What a target's description reads outside its own printed terms.
pub(crate) struct TargetReads<'a> {
    /// The player a printed "that player" or "defending player" resolved
    /// to, when the caller has the block account.
    pub controller: Option<&'a PlayerExpr>,
    /// The player a graveyard's printed owner resolved to, when it names
    /// one.
    pub owner: Option<&'a PlayerExpr>,
    pub context: Context,
    /// CR 107.3: a printed X is the announced X; no sentence binds it.
    pub announced: bool,
    /// How many targets the occurrence announces.
    pub number: TargetNumber,
    /// The event object's stat each printed comparison names ("that spell's
    /// mana value"), by the comparison's position.
    pub measured: Vec<Option<Amount>>,
}

impl TargetReads<'_> {
    pub(crate) fn new(context: Context, announced: bool) -> Self {
        Self {
            controller: None,
            owner: None,
            context,
            announced,
            number: TargetNumber::default(),
            measured: vec![],
        }
    }
}

/// A printed battlefield, with nothing else said about the zone.
pub(crate) fn battlefield(zone: &ast::ZoneRef) -> bool {
    matches!(
        zone,
        ast::ZoneRef {
            zone: ast::Zone::Battlefield,
            position: None,
            depth: None,
            owner: None,
        }
    )
}

/// The zone a target's description prints, once for all of it or the same
/// way on every alternative ("target Dragon creature card or Ugin
/// planeswalker card from your graveyard").
pub(crate) fn target_zone(filter: &ast::ObjectFilter) -> Option<&ast::ZoneRef> {
    if let Some(zone) = filter.zone.as_deref() {
        return Some(zone);
    }
    let (first, rest) = filter.any_of.as_deref()?.split_first()?;
    let zone = first.zone.as_deref()?;
    rest.iter()
        .all(|other| other.zone.as_deref() == Some(zone))
        .then_some(zone)
}

/// CR 601.2c, 608.2b: announce one occurrence with its printed filter and
/// any distinct-target constraint. The requirement checks that filter
/// before binding the slot.
pub(crate) fn bind_printed_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
    reads: &TargetReads<'_>,
) -> Result<u32, Failure> {
    let (printed, selection) = target_occurrence(what)?;
    let grouped = target_together(what, reads.announced)?.is_some();
    if let TargetRequirement::SpellOrPermanent = requirement
        && !grouped
        && let Some((domain, filter)) = spell_or_permanent_target(printed, reads)?
    {
        if !reads.number.is_one() {
            return Err(operand("target", "cross_zone:optional"));
        }
        let slot = bind_target(program, slots, selection, domain)?;
        let target = &mut program.targets[slot as usize];
        if target.filter.is_some() && target.filter != filter {
            return Err(operand("target_filter", "conflicting"));
        }
        target.filter = filter;
        return Ok(slot);
    }
    // CR 120.1a, 120.3h: a battle is a damage recipient of its own kind.
    // Battle cards are not admitted, so a printed battle alternative is
    // rejected here rather than dropped from the recipient filter.
    if requirement == TargetRequirement::DamageRecipient && names_battle(printed) {
        return Err(operand("damage_recipient", "battle"));
    }
    // CR 115.1, 120.3: "target player or planeswalker" is an entity domain.
    if requirement == TargetRequirement::DamageRecipient
        && reads.number.is_one()
        && printed.or_player == Some(true)
        && present_fields(printed) == ["types", "or_player"]
        && matches!(printed.types.as_deref(), Some([kind]) if kind == "planeswalker")
    {
        return bind_target(
            program,
            slots,
            selection,
            TargetDomain::PlayerOrPlaneswalker,
        );
    }
    // CR 120.3c,e: keep the full printed filter for a damage target that
    // admits planeswalkers. The creature path also reads distinct occurrences.
    let (domain, filter, distinct_from) = if requirement == TargetRequirement::DamageRecipient
        && let Ok((domain, filter)) = lower_target_filter(printed, reads)
        && filter.types.contains(&CardKind::Planeswalker)
        && filter
            .types
            .iter()
            .all(|kind| matches!(kind, CardKind::Creature | CardKind::Planeswalker))
    {
        (domain, filter, None)
    } else {
        let (printed, distinct_from) = other_target_filter(what, slots, printed)?;
        let (domain, filter) = lower_target_filter(&printed, reads)?;
        if !filter.requires_creature()
            && let Some(detail) = requirement.noncreature_rejection()
        {
            return Err(operand("target", detail));
        }
        (domain, filter, distinct_from)
    };
    let slot = bind_object_target(program, slots, selection, domain, &reads.number)?;
    let target = &mut program.targets[slot as usize];
    if target.filter.as_ref().is_some_and(|old| *old != filter) {
        return Err(operand("target_filter", "conflicting"));
    }
    target.filter = Some(filter);
    target.together = target_together(what, reads.announced)?;
    distinguish(program, slot, distinct_from);
    Ok(slot)
}

/// The filter or one of its `allOf`/`anyOf` children prints the battle type.
fn names_battle(filter: &ast::ObjectFilter) -> bool {
    filter.types.iter().flatten().any(|kind| kind == "battle")
        || filter
            .all_of
            .iter()
            .chain(&filter.any_of)
            .flatten()
            .any(names_battle)
}

/// CR 109.2–b: a spell, read through the stack target's spell filter
/// (CR 115.1, 608.2b), or a bare spell arm beside a permanent arm. A
/// permanent predicate must belong to the permanent arm; a shared qualifier
/// cannot silently narrow only that arm.
fn spell_or_permanent_target(
    printed: &ast::ObjectFilter,
    reads: &TargetReads<'_>,
) -> Result<Option<(TargetDomain, Option<PermanentFilter>)>, Failure> {
    use ast::ObjectFilterCls::Spell;

    if printed.cls == Some(Spell) && printed.single_target.is_none() {
        let atoms = lower_stack_spell_filter(printed, &PlayerExpr::you(reads.context))?.0;
        return Ok(Some((
            TargetDomain::Stack {
                classes: vec![StackTargetClass::Spell],
                predicate: (!atoms.is_empty()).then_some(Pred(atoms)),
                target_count: None,
            },
            None,
        )));
    }
    let Some(permanent) = cross_zone_arms(printed)? else {
        return Ok(None);
    };
    let (domain, filter) = lower_target_filter(
        permanent,
        &TargetReads {
            controller: reads.controller,
            ..TargetReads::new(reads.context, false)
        },
    )?;
    if domain != TargetDomain::BattlefieldPermanent {
        return Err(operand("target_filter", "cross_zone:permanent_controller"));
    }
    Ok(Some((TargetDomain::StackOrBattlefield, Some(filter))))
}

fn cross_zone_qualifier() -> Failure {
    operand("target_filter", "cross_zone:shared_qualifier")
}

pub(super) fn cross_zone_arms(
    printed: &ast::ObjectFilter,
) -> Result<Option<&ast::ObjectFilter>, Failure> {
    use ast::ObjectFilterCls::{Permanent, Spell};

    let mixed = |branches: &[ast::ObjectFilter]| {
        branches.iter().any(|f| f.cls == Some(Spell))
            && branches.iter().any(|f| f.cls == Some(Permanent))
    };
    let Some(branches) = printed
        .any_of
        .as_deref()
        .filter(|branches| mixed(branches))
        .or_else(|| {
            printed
                .all_of
                .iter()
                .flatten()
                .filter_map(|group| group.any_of.as_deref())
                .find(|branches| mixed(branches))
        })
    else {
        return Ok(None);
    };
    let outer = present_fields(printed);
    if !(outer == ["any_of"]
        || (outer == ["all_of"]
            && matches!(printed.all_of.as_deref(), Some([group]) if present_fields(group) == ["any_of"])))
    {
        return Err(cross_zone_qualifier());
    }
    let [first, second] = branches else {
        return Err(cross_zone_qualifier());
    };
    let (spell, permanent) = if first.cls == Some(Spell) {
        (first, second)
    } else {
        (second, first)
    };
    if present_fields(spell) != ["cls"] || permanent.cls != Some(Permanent) {
        return Err(cross_zone_qualifier());
    }
    Ok(Some(permanent))
}

/// CR 115.3: "other target" can name a distinct occurrence already introduced
/// in this block. Without one, "another" keeps its source restriction.
fn other_target_filter<'f>(
    what: &ast::ObjectRef,
    slots: &BTreeMap<String, u32>,
    filter: &'f ast::ObjectFilter,
) -> Result<(Cow<'f, ast::ObjectFilter>, Option<u32>), Failure> {
    let mut filter = Cow::Borrowed(filter);
    let prior = distinct_slot(what, slots)?;
    if prior.is_some() {
        filter.to_mut().other = None;
    }
    Ok((filter, prior))
}

/// The slot of the earlier target `what`'s "other" names.
fn distinct_slot(
    what: &ast::ObjectRef,
    slots: &BTreeMap<String, u32>,
) -> Result<Option<u32>, Failure> {
    crate::references::distinct_target(what)
        .map(|prior| {
            (slots.get(&prior).copied())
                .ok_or_else(|| operand("target_filter", "other:unbound_target"))
        })
        .transpose()
}

/// CR 115.3: the target of `slot` differs from the one of `prior` and from
/// every target `prior` differs from: "one other target ... and a third".
fn distinguish(program: &mut SpellProgram, slot: u32, prior: Option<u32>) {
    let mut distinct = BTreeSet::from_iter(prior);
    if let Some(prior) = prior {
        distinct.extend(&program.targets[prior as usize].distinct_from);
    }
    program.targets[slot as usize].distinct_from = distinct.into_iter().collect();
}

/// CR 115.4: "any target" or "any other target" as one damage recipient.
pub(crate) fn bind_any_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    what: &ast::ObjectRef,
) -> Result<u32, Failure> {
    let ast::ObjectRef::AnyTarget(target) = what else {
        return Err(operand("target", variant(what)));
    };
    if target.count.is_some()
        || target.up_to.is_some()
        || target.random.is_some()
        || target.chosen_by.is_some()
        || target.excluding.is_some()
    {
        return Err(operand("target", "any_target:qualified"));
    }
    let prior = distinct_slot(what, slots)?;
    if target.other.is_some() && prior.is_none() {
        return Err(operand("target", "any_target:other"));
    }
    let selection = target.selection_id.as_deref().unwrap_or("");
    let slot = bind_target(program, slots, selection, TargetDomain::AnyDamageTarget)?;
    distinguish(program, slot, prior);
    Ok(slot)
}

fn bind_object_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    selection: &str,
    domain: TargetDomain,
    number: &TargetNumber,
) -> Result<u32, Failure> {
    let existing = slots.contains_key(selection);
    let slot = bind_target(program, slots, selection, domain)?;
    let target = &mut program.targets[slot as usize];
    if !existing {
        target.number = number.clone();
    } else if target.number != *number && target.number.each.is_none() {
        return Err(operand("target", "up_to:conflicting_occurrence"));
    }
    Ok(slot)
}

/// Cards of one of your zones chosen or selected at resolution.
#[derive(Debug, PartialEq)]
pub(crate) struct ChosenCards {
    pub from: kir::SelectionZone,
    /// The printed characteristics.
    pub filter: Pred,
    pub count: u32,
    /// "Up to": fewer may be chosen.
    pub up_to: bool,
    /// "At random": nobody chooses.
    pub random: bool,
}

/// CR 608.2c-d, 400.1: choose from the proved player's hand or graveyard
/// as the instruction resolves. These cards are never targeted
/// (CR 115.10). `None` when `what` names no filtered card of either zone.
pub(crate) fn chosen_cards(
    what: &ast::ObjectRef,
    owner: &ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner,
) -> Result<Option<ChosenCards>, Failure> {
    let ast::ObjectRef::Filter(chosen) = what else {
        return Ok(None);
    };
    let Some(zone) = chosen.filter.zone.as_deref() else {
        return Ok(None);
    };
    let from = match zone.zone {
        ast::Zone::Hand => kir::SelectionZone::Hand,
        ast::Zone::Graveyard => kir::SelectionZone::Graveyard,
        _ => return Ok(None),
    };
    let reject = |detail: &str| operand("chosen_cards", detail);
    if zone.position.is_some()
        || zone.depth.is_some()
        || zone.owner.as_deref() != Some(owner)
        || chosen.filter.cls != Some(ast::ObjectFilterCls::Card)
    {
        return Err(reject("zone"));
    }
    // CR 608.2d: "at random" from your graveyard is a selection nobody
    // makes, of exactly as many cards as it can.
    let random = chosen.random.is_some();
    if random && (from != kir::SelectionZone::Graveyard || chosen.up_to.is_some()) {
        return Err(reject("random"));
    }
    if chosen.group_constraints.is_some() {
        return Err(reject("group_constraints"));
    }
    let count = match &*chosen.count {
        ast::Amount::Fixed(n) => u32::try_from(n.value)
            .ok()
            .filter(|&n| n > 0 && (from == kir::SelectionZone::Hand || n <= 7)),
        _ => None,
    }
    .ok_or_else(|| reject("count"))?;
    let up_to = match chosen.up_to {
        None => false,
        Some(true) => true,
        Some(false) => return Err(reject("up_to")),
    };
    let mut printed = (*chosen.filter).clone();
    printed.zone = None;
    let permanent = printed.permanent.take();
    let mut predicate = lower_card_filter(&printed)?;
    if permanent.is_some() {
        predicate.0.push(Atom::permanent_card());
    }
    Ok(Some(ChosenCards {
        from,
        filter: predicate,
        count,
        up_to,
        random,
    }))
}

/// CR 601.2c, 608.2b. Bind a graveyard card with the printed ownership
/// and characteristic restrictions.
pub(crate) fn bind_graveyard_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    what: &ast::ObjectRef,
    own_only: bool,
    reads: &TargetReads<'_>,
) -> Result<u32, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let (filter, selection) = target_occurrence(what)?;
    let invalid_filter = || operand("target", "own_graveyard_filter");
    let zone = target_zone(filter)
        .filter(|z| z.zone == ast::Zone::Graveyard && z.position.is_none() && z.depth.is_none())
        .ok_or_else(invalid_filter)?;
    let (printed, distinct_from) = other_target_filter(what, slots, filter)?;
    let mut printed = printed.into_owned();
    // Alternatives that each print "card" and the one zone share both.
    if printed.zone.take().is_none() {
        for alternative in printed.any_of.iter_mut().flatten() {
            if alternative.cls.take() != Some(ast::ObjectFilterCls::Card) {
                return Err(invalid_filter());
            }
            alternative.zone = None;
        }
        printed.cls.get_or_insert(ast::ObjectFilterCls::Card);
    }
    if printed.cls != Some(ast::ObjectFilterCls::Card) {
        return Err(invalid_filter());
    }
    let foreign = match zone.owner.as_deref() {
        Some(Owner::Your) => None,
        Some(Owner::Any | Owner::AnySingle) if !own_only => Some(TargetDomain::GraveyardCard {
            opponents_only: false,
        }),
        Some(Owner::AnOpponent) if !own_only => Some(TargetDomain::GraveyardCard {
            opponents_only: true,
        }),
        Some(Owner::ThatPlayer | Owner::PlayerRef(_)) if !own_only => {
            Some(TargetDomain::GraveyardCard {
                opponents_only: false,
            })
        }
        _ => return Err(invalid_filter()),
    };
    // CR 601.2c, 603.3d: a named owner is the player the trigger bound or
    // the one a per-player pick is made for. Other players stay refused.
    let named = match zone.owner.as_deref() {
        Some(Owner::ThatPlayer | Owner::PlayerRef(_)) => {
            let player = reads.owner.ok_or_else(invalid_filter)?;
            let pick = matches!(
                player,
                PlayerExpr::Is {
                    who: Ref::PickPlayer
                }
            );
            if !player.is_event_player() && !pick {
                return Err(invalid_filter());
            }
            Some(Atom::OwnedBy {
                player: player.clone(),
            })
        }
        _ => None,
    };
    // CR 400.7e, 601.2c: a card the trigger's event named, or this card,
    // whose ability is activated from the graveyard. A grant has a separate
    // source scope (CR 113.10).
    let excluded = match printed.other.take() {
        None => None,
        Some(_) if crate::references::in_quoted() => {
            return Err(operand("target_filter", "other:quoted"));
        }
        Some(_) => excluded_object(filter)?,
    };
    let permanent = printed.permanent.take();
    let requires_multicolored = printed.multicolored.take();
    // CR 601.2c, 608.2b: the comparisons a permanent target takes. A fixed
    // one keeps its place among the card's own terms.
    let compared = target_properties(&printed, reads.announced, &reads.measured)?;
    let mut measured = compared.into_iter();
    let mut dynamic = vec![];
    if let Some(properties) = &mut printed.properties {
        properties.retain(|property| {
            let atom = measured.next();
            let fixed = lower_fixed_property(property).is_ok();
            dynamic.extend(atom.filter(|_| !fixed));
            fixed
        });
        if properties.is_empty() {
            printed.properties = None;
        }
    }
    let mut predicate = lower_linked_card_filter(&printed)?;
    predicate
        .0
        .extend(excluded.map(|object| Atom::IsNot { object }));
    predicate.0.extend(dynamic);
    if let Some(required) = requires_multicolored {
        if !required {
            return Err(invalid_filter());
        }
        predicate.0.push(Atom::multicolored());
    }
    if permanent.is_some() {
        predicate.0.push(Atom::permanent_card());
    }
    let owned = named.is_some();
    predicate.0.extend(named);
    let domain = if let Some(domain) = foreign {
        domain
    } else if predicate.0.contains(&Atom::Type {
        kind: CardKind::Creature,
    }) {
        TargetDomain::OwnGraveyardCreatureCard
    } else {
        TargetDomain::OwnGraveyardCard
    };
    // Preserve the existing wire shape for unqualified cards and type-only
    // alternatives. Everything else keeps its exact conjunction.
    let simple = if permanent.is_none()
        && !owned
        && present_fields(filter)
            .iter()
            .all(|field| matches!(*field, "cls" | "zone" | "types" | "all_of"))
    {
        match (filter.types.as_deref(), filter.all_of.as_deref()) {
            (None, None) => Some(vec![]),
            (Some([kind]), None) => Some(vec![card_kind(kind, "target_filter")?]),
            (None, Some(group)) => type_alternatives(group, "target_filter").ok(),
            _ => None,
        }
    } else {
        None
    };
    let criteria = match simple {
        Some(kinds) if kinds.is_empty() || domain == TargetDomain::OwnGraveyardCreatureCard => None,
        Some(kinds) => Some(PermanentFilter::any().with_types(kinds)),
        None => Some(PermanentFilter {
            predicate: Some(predicate),
            ..PermanentFilter::any()
        }),
    };
    let already_bound = slots.contains_key(selection);
    let slot = bind_object_target(program, slots, selection, domain, &reads.number)?;
    let target = &mut program.targets[slot as usize];
    if already_bound && target.filter != criteria {
        return Err(operand("target_filter", "conflicting"));
    }
    target.filter = criteria;
    target.together = target_together(what, reads.announced)?;
    distinguish(program, slot, distinct_from);
    Ok(slot)
}
