use super::*;
use mtg_contracts::kir::{TargetKind, ZoneExpr};
use std::borrow::Cow;

/// Announces the target `id` names as one of `things`, or finds it again.
pub(crate) fn bind_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    id: &str,
    things: Vec<TargetKind>,
) -> Result<u32, Failure> {
    bind_target_group(program, slots, id, things, &TargetNumber::default())
}

fn bind_target_group(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    id: &str,
    things: Vec<TargetKind>,
    number: &TargetNumber,
) -> Result<u32, Failure> {
    if id.is_empty() {
        return Err(unsupported("targets", "empty target selection"));
    }
    // CR 115.3, 700.2c: only repeated reads of the same occurrence
    // must agree. Executes checks the complete selected program's routes.
    if let Some(slot) = slots.get(id) {
        let target = &program.targets[*slot as usize];
        if target.things != things {
            return Err(operand("target_filter", "conflicting"));
        }
        if target.number != *number && target.number.each.is_none() {
            return Err(operand("target", "up_to:conflicting_occurrence"));
        }
        return Ok(*slot);
    }
    let slot = u32::try_from(program.targets.len())
        .map_err(|_| invalid("targets", "structural slot limit"))?;
    let mut target = TargetSpec::new(slot, id, things);
    target.number = number.clone();
    program.targets.push(target);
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
    Ok(match target.group_constraints.as_deref() {
        None => None,
        Some([ast::GroupConstraint::SameController(_)]) => Some(Together::Same {
            by: Compared::Controller,
            with: None,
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
    })
}

/// CR 400.1, 404.1, 601.2c: several cards from "a single graveyard" or "an
/// opponent's graveyard" have one owner, whoever that is. Read once the number
/// of `target`, the occurrence `what`, is known.
pub(crate) fn share_graveyard(
    target: &mut TargetSpec,
    what: &ast::ObjectRef,
) -> Result<(), Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let ast::ObjectRef::Target(printed) = what else {
        return Ok(());
    };
    let one = target_zone(&printed.filter).is_some_and(|zone| {
        let owner = zone.owner.as_deref();
        zone.zone == ast::Zone::Graveyard
            && matches!(owner, Some(Owner::AnySingle | Owner::AnOpponent))
    });
    if !one || !target.number.is_several() {
        return Ok(());
    }
    let shared = Some(Together::Same {
        by: Compared::Owner,
        with: None,
    });
    if target.together.is_some() && target.together != shared {
        return Err(operand("target", "group_constraints"));
    }
    target.together = shared;
    Ok(())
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
        // CR 603.3d: "up to that many target creatures".
        ast::Amount::ThatMuch(_) => TargetNumber::computed(x.ok_or_else(refused)?, up_to),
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
    /// A permanent, a spell or a card in a graveyard (CR 109.2-b): a verb
    /// that reaches them all, and one of them beside another.
    Object,
    /// The compiler currently admits only a creature in this operand.
    AdmittedCreature,
    /// A creature or planeswalker, including "target player or planeswalker".
    DamageRecipient,
}

impl TargetRequirement {
    pub(crate) fn noncreature_rejection(self) -> Option<&'static str> {
        match self {
            Self::Permanent | Self::Object => None,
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
    /// What "with lesser power" is less than.
    pub than: Option<Ref>,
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
            than: None,
        }
    }

    /// The reads of one part of a description. A measured comparison is
    /// found by its position in the whole.
    pub(super) fn part(&self) -> Self {
        Self {
            controller: self.controller,
            owner: self.owner,
            than: self.than,
            ..Self::new(self.context, self.announced)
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
    let together = target_together(what, reads.announced)?;
    let damage = requirement == TargetRequirement::DamageRecipient;
    // CR 120.1a, 120.3h: a battle is a damage recipient of its own kind.
    // Battle cards are not admitted, so a printed battle alternative is
    // rejected here rather than dropped from the recipient filter.
    if damage && names_battle(printed) {
        return Err(operand("damage_recipient", "battle"));
    }
    let (mut printed, distinct_from) = other_target_filter(what, slots, printed)?;
    // CR 115.1, 120.3: "target player or planeswalker" may name either.
    let mut player = None;
    if damage && printed.or_player == Some(true) {
        printed.to_mut().or_player = None;
        player = Some(PlayerExpr::EachPlayer);
    } else if damage && printed.or_opponent == Some(true) {
        printed.to_mut().or_opponent = None;
        player = Some(PlayerExpr::opponents(reads.context));
    }
    let mut things = if requirement == TargetRequirement::Object {
        target_kinds(&printed, reads)?
    } else {
        vec![TargetKind::permanent(lower_target_filter(&printed, reads)?)]
    };
    if !(things.iter()).all(|kind| kind.is.only_creatures() || damage && kind.damageable())
        && let Some(detail) = requirement.noncreature_rejection()
    {
        return Err(operand("target", detail));
    }
    things.extend(player.map(TargetKind::player));
    let slot = bind_target_group(program, slots, selection, things, &reads.number)?;
    program.targets[slot as usize].together = together;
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

/// Where one part of a description looks for its things.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Found {
    Battlefield,
    Stack,
    Graveyard,
}

impl Found {
    fn by(printed: &ast::ObjectFilter) -> Self {
        use ast::ObjectFilterCls::Spell;
        match printed.zone.as_deref() {
            Some(zone) if zone.zone == ast::Zone::Graveyard => Self::Graveyard,
            None if printed.cls == Some(Spell) => Self::Stack,
            _ => Self::Battlefield,
        }
    }
}

/// CR 109.2–b, 601.2c: one kind for each place a description names: "spell
/// or permanent", "creature or creature card in a graveyard". What it says
/// of all of them holds for each.
fn target_kinds(
    printed: &ast::ObjectFilter,
    reads: &TargetReads<'_>,
) -> Result<Vec<TargetKind>, Failure> {
    let Some((arms, mut shared)) = found_apart(printed) else {
        return Ok(vec![target_kind(printed, reads)?]);
    };
    let excluded = excluded_object(printed)?.map(|object| Atom::IsNot { object });
    shared.other = None;
    let mut found: Vec<(Found, TargetKind, Vec<Pred>)> = vec![];
    for arm in arms {
        let kind = target_kind(arm, &reads.part())?;
        let by = Found::by(arm);
        match found.iter_mut().find(|(place, ..)| *place == by) {
            Some((_, first, _)) if first.place != kind.place => {
                return Err(operand("target_filter", "any_of:places"));
            }
            Some((.., alternatives)) => alternatives.push(kind.is),
            None => {
                let is = kind.is.clone();
                found.push((by, kind, vec![is]));
            }
        }
    }
    // The stack first, then the battlefield.
    found.sort_by_key(|(place, ..)| *place != Found::Stack);
    let several = found.len() > 1;
    (found.into_iter())
        .map(|(by, mut kind, alternatives)| {
            if alternatives.len() > 1 {
                kind.is = Pred(vec![one_of(alternatives)]);
            }
            if several && !present_fields(&shared).is_empty() {
                kind.is.0.extend(shared_terms(&shared, by, reads)?.0);
            }
            kind.is.0.extend(excluded.clone());
            Ok(kind)
        })
        .collect()
}

/// The alternatives of a description that are not all in one place, and what
/// it says of each of them.
fn found_apart(printed: &ast::ObjectFilter) -> Option<(&[ast::ObjectFilter], ast::ObjectFilter)> {
    fn apart(filter: &ast::ObjectFilter) -> Option<&[ast::ObjectFilter]> {
        let arms = filter.any_of.as_deref()?;
        let first = Found::by(arms.first()?);
        arms.iter()
            .any(|arm| Found::by(arm) != first)
            .then_some(arms)
    }
    if let Some(arms) = apart(printed) {
        let mut shared = printed.clone();
        shared.any_of = None;
        return Some((arms, shared));
    }
    let groups = printed.all_of.as_deref()?;
    let (at, arms) = (groups.iter().enumerate()).find_map(|(at, group)| {
        let arms = apart(group)?;
        (only_field(group) == Some("any_of")).then_some((at, arms))
    })?;
    let mut shared = printed.clone();
    let rest = shared.all_of.get_or_insert_default();
    rest.remove(at);
    if rest.is_empty() {
        shared.all_of = None;
    }
    Some((arms, shared))
}

/// What a description says of its things in every place, read of those in one.
fn shared_terms(
    shared: &ast::ObjectFilter,
    by: Found,
    reads: &TargetReads<'_>,
) -> Result<Pred, Failure> {
    match by {
        Found::Battlefield => described(shared, reads),
        Found::Stack => {
            let mut shared = shared.clone();
            shared.cls = Some(ast::ObjectFilterCls::Spell);
            stack_kind(&shared, reads).map(|kind| kind.is)
        }
        Found::Graveyard => lower_linked_card_filter(shared),
    }
}

/// CR 109.2–b: what a description of things in one place names.
fn target_kind(
    printed: &ast::ObjectFilter,
    reads: &TargetReads<'_>,
) -> Result<TargetKind, Failure> {
    Ok(match Found::by(printed) {
        Found::Battlefield => TargetKind::permanent(lower_target_filter(printed, reads)?),
        Found::Stack => stack_kind(printed, reads)?,
        Found::Graveyard => graveyard_kind(printed, printed.clone(), false, reads)?,
    })
}

/// CR 112.1: one description of a spell.
fn stack_kind(printed: &ast::ObjectFilter, reads: &TargetReads<'_>) -> Result<TargetKind, Failure> {
    match <[_; 1]>::try_from(stack_kinds(printed, reads)?) {
        Ok([kind]) => Ok(kind),
        Err(_) => Err(operand("target_filter", "any_of:places")),
    }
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
    let slot = bind_target(program, slots, selection, TargetKind::any_target())?;
    distinguish(program, slot, prior);
    Ok(slot)
}

/// Cards of one of your zones chosen or selected at resolution.
#[derive(Debug, PartialEq)]
pub(crate) struct ChosenCards {
    /// Your hand or graveyard.
    pub from: ast::Zone,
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
        from @ (ast::Zone::Hand | ast::Zone::Graveyard) => from,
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
    if random && (from != ast::Zone::Graveyard || chosen.up_to.is_some()) {
        return Err(reject("random"));
    }
    if chosen.group_constraints.is_some() {
        return Err(reject("group_constraints"));
    }
    let count = match &*chosen.count {
        ast::Amount::Fixed(n) => u32::try_from(n.value)
            .ok()
            .filter(|&n| n > 0 && (from == ast::Zone::Hand || n <= 7)),
        _ => None,
    }
    .ok_or_else(|| reject("count"))?;
    let up_to = match chosen.up_to {
        None => false,
        Some(true) => true,
        Some(false) => return Err(reject("up_to")),
    };
    Ok(Some(ChosenCards {
        from,
        filter: zoned_card_filter(&chosen.filter)?,
        count,
        up_to,
        random,
    }))
}

/// The printed characteristics of cards whose zone the caller has read.
pub(crate) fn zoned_card_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    let mut printed = filter.clone();
    printed.zone = None;
    let permanent = printed.permanent.take();
    let printed = crate::references::copied(filter, printed);
    let mut predicate = lower_card_filter(&printed)?;
    if permanent.is_some() {
        predicate.0.push(Atom::permanent_card());
    }
    Ok(predicate)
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
    let (filter, selection) = target_occurrence(what)?;
    let (printed, distinct_from) = other_target_filter(what, slots, filter)?;
    let things = vec![graveyard_kind(
        filter,
        printed.into_owned(),
        own_only,
        reads,
    )?];
    let slot = bind_target_group(program, slots, selection, things, &reads.number)?;
    let target = &mut program.targets[slot as usize];
    target.together = target_together(what, reads.announced)?;
    share_graveyard(target, what)?;
    if let Some(player) = reads.owner.and_then(PlayerExpr::target_slot) {
        if target.together.is_some() {
            return Err(operand("target", "group_constraints"));
        }
        target.together = Some(Together::Same {
            by: Compared::Owner,
            with: Some(player),
        });
    }
    distinguish(program, slot, distinct_from);
    Ok(slot)
}

/// CR 404.1, 601.2c: a card in a graveyard, as `filter` prints it. `printed`
/// is its copy, without an "other" that names an earlier target.
fn graveyard_kind(
    filter: &ast::ObjectFilter,
    mut printed: ast::ObjectFilter,
    own_only: bool,
    reads: &TargetReads<'_>,
) -> Result<TargetKind, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let invalid_filter = || operand("target", "own_graveyard_filter");
    let zone = target_zone(filter)
        .filter(|z| z.zone == ast::Zone::Graveyard && z.position.is_none() && z.depth.is_none())
        .ok_or_else(invalid_filter)?;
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
    let from = match zone.owner.as_deref() {
        Some(Owner::Your) => ZoneExpr::Graveyard {
            of: PlayerExpr::you(reads.context),
        },
        Some(Owner::AnOpponent) if !own_only => ZoneExpr::Graveyard {
            of: PlayerExpr::opponents(reads.context),
        },
        // CR 404.1: "cards from graveyards" names no owner.
        None
        | Some(
            Owner::Any | Owner::AnySingle | Owner::ThatPlayer | Owner::Their | Owner::PlayerRef(_),
        ) if !own_only => ZoneExpr::Graveyards,
        _ => return Err(invalid_filter()),
    };
    // CR 400.7: "that was put there this turn" is about the card itself.
    let buried = (printed.zone_change_history.take())
        .map(|clause| zone_change_history(&clause, Some(zone), "target_filter"))
        .transpose()?;
    // CR 601.2c, 603.3d: a named owner is the player the trigger bound or
    // the one a per-player pick is made for. Another target is a condition
    // on the whole group ([`Together::Same`]). Other players stay refused.
    let named = match zone.owner.as_deref() {
        Some(Owner::ThatPlayer | Owner::Their | Owner::PlayerRef(_))
            if !reads.owner.is_some_and(PlayerExpr::is_target) =>
        {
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
    dynamic.extend(implied_comparison(&printed, reads.than.as_ref())?);
    printed.implicit_comparison = None;
    dynamic.extend(shared_with_one(filter, &mut printed)?);
    let mut predicate = lower_linked_card_filter(&printed)?;
    // "Instant or sorcery card": one term for the types.
    if let [Atom::AnyOf { alternatives }] = predicate.0.as_mut_slice() {
        predicate = Pred(vec![one_of(std::mem::take(alternatives))]);
    }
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
    predicate.0.extend(named);
    predicate.0.extend(buried);
    Ok(TargetKind::card(from, predicate))
}
