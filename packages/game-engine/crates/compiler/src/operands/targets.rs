use super::*;
use mtg_contracts::kir::TargetKind;

/// Announces the target `id` names as one of `things`, or finds it again.
pub(crate) fn bind_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    id: &str,
    things: Vec<TargetKind>,
) -> Result<u32, Failure> {
    bind_target_group(program, slots, id, things, &TargetNumber::default())
}

pub(crate) fn bind_target_group(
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
pub(crate) fn target_together(
    what: &ast::ObjectRef,
    announced: bool,
) -> Result<Option<Together>, Failure> {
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

/// The slot of the earlier target `what`'s "other" names.
pub(crate) fn distinct_slot(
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
pub(crate) fn distinguish(program: &mut SpellProgram, slot: u32, prior: Option<u32>) {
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
    at: &mut dyn Place,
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
        filter: describe(&chosen.filter, Thing::Card(Some(zone)), at)?,
        count,
        up_to,
        random,
    }))
}
