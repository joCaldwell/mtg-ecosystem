use super::*;
use mtg_contracts::kir::TargetKind;

/// Announces the target `id` names as one of `things`, or finds it again.
pub(crate) fn bind_target(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    id: &str,
    things: Vec<TargetKind>,
) -> Result<u32, Failure> {
    bind_target_group(program, slots, TargetSpec::new(0, id, things))
}

/// CR 115.3, 700.2c: compare the complete declaration before reusing a
/// slot. Never change the first announcement to fit a subsequent read.
pub(crate) fn bind_target_group(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    mut target: TargetSpec,
) -> Result<u32, Failure> {
    let id = &target.selection_id;
    if id.is_empty() || target.things.is_empty() {
        return Err(unsupported("targets", "empty target selection"));
    }
    if let Some(&slot) = slots.get(id) {
        target.slot = slot;
        if program.targets.get(slot as usize) != Some(&target) {
            return Err(operand("target", "conflicting_occurrence"));
        }
        return Ok(slot);
    }
    let slot = u32::try_from(program.targets.len())
        .map_err(|_| invalid("targets", "structural slot limit"))?;
    if target.distinct_from.iter().any(|&other| other >= slot) {
        return Err(operand("target", "other:order"));
    }
    slots.insert(id.clone(), slot);
    target.slot = slot;
    program.targets.push(target);
    Ok(slot)
}

/// CR 115.1, 601.2c: the selection and quantity common to all printed
/// target domains. Its verb supplies the legal kinds before binding.
#[derive(Clone, Copy)]
pub(crate) struct Occurrence<'a> {
    pub id: &'a str,
    pub count: Option<&'a ast::Amount>,
    pub up_to: Option<bool>,
    pub picker: PickedBy<'a>,
}

/// Who chooses a printed target, as the text says it.
#[derive(Clone, Copy)]
pub(crate) enum PickedBy<'a> {
    You,
    /// "Of an opponent's choice", "of their choice".
    Of(&'a ast::PlayerRef),
    /// "Chosen at random".
    Chance,
}

impl<'a> Occurrence<'a> {
    pub(crate) fn new(
        id: &'a Option<String>,
        count: Option<&'a ast::Amount>,
        up_to: Option<bool>,
        random: Option<ast::True>,
        chosen_by: Option<&'a ast::PlayerRef>,
    ) -> Result<Self, Failure> {
        let picker = match (random, chosen_by) {
            (None, None) => PickedBy::You,
            (None, Some(who)) => PickedBy::Of(who),
            (Some(_), None) => PickedBy::Chance,
            (Some(_), Some(_)) => return Err(operand("target", "picker")),
        };
        let id = id
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| operand("target", "selection_id"))?;
        if up_to.is_some() && count.is_none() {
            return Err(operand("target", "up_to"));
        }
        Ok(Self {
            id,
            count,
            up_to,
            picker,
        })
    }
}

pub(crate) fn target_occurrence(what: &ast::ObjectRef) -> Result<Occurrence<'_>, Failure> {
    match what {
        ast::ObjectRef::Target(t) => Occurrence::new(
            &t.selection_id,
            Some(&t.count),
            t.up_to,
            t.random,
            t.chosen_by.as_deref(),
        ),
        ast::ObjectRef::AnyTarget(t) => Occurrence::new(
            &t.selection_id,
            t.count.as_deref(),
            t.up_to,
            t.random,
            t.chosen_by.as_deref(),
        ),
        _ => Err(operand("target", format!("ref_{}", variant(what)))),
    }
}

/// CR 601.2c, 608.2b: what the targets of a printed occurrence must satisfy
/// as a group.
pub(crate) fn target_together(
    what: &ast::ObjectRef,
    announced: bool,
) -> Result<Option<Together>, Failure> {
    let ast::ObjectRef::Target(target) = what else {
        return Ok(None);
    };
    together(
        target.group_constraints.as_deref(),
        &mut |most| match most {
            ast::Amount::Fixed(most) => Ok(Amount::fixed(most.value)),
            ast::Amount::X(_) if announced => Ok(Amount::announced_x()),
            _ => Err(operand("target", "group_constraints")),
        },
    )
}

/// CR 601.2c, 608.2d: what several objects picked at once have in common.
/// `number` reads the most their total may be.
pub(crate) fn together(
    constraints: Option<&[ast::Compared]>,
    number: &mut dyn FnMut(&ast::Amount) -> Result<Amount, Failure>,
) -> Result<Option<Together>, Failure> {
    use ast::ComparedRanksAttribute as Attribute;
    use ast::{ComparedDiffersCharacteristic as Property, ComparedSharesCharacteristic as Shared};
    let refused = || operand("target", "group_constraints");
    let shared = |shared: &ast::ComparedShares| match shared.characteristic {
        _ if shared.among.is_some() => Err(refused()),
        Shared::Controller => Ok(Compared::Controller),
        Shared::Name => Ok(Compared::Name),
        Shared::CardType => Ok(Compared::CardType),
        Shared::PermanentType => Ok(Compared::PermanentType),
        Shared::CreatureType => Ok(Compared::CreatureType),
        Shared::Color => Ok(Compared::Color),
        Shared::LandType => Err(refused()),
    };
    Ok(match constraints {
        None => None,
        Some([ast::Compared::Shares(same)]) => Some(Together::Same {
            by: shared(same)?,
            with: None,
        }),
        // "That share no creature types".
        Some([ast::Compared::Not(inner)])
            if let ast::Compared::Shares(none) = inner.of.as_ref() =>
        {
            Some(Together::Different { by: shared(none)? })
        }
        Some([ast::Compared::Differs(different)]) => Some(Together::Different {
            by: match different.characteristic {
                Property::Controller => Compared::Controller,
                Property::Power => Compared::Power,
                Property::ManaValue => Compared::ManaValue,
                Property::Name => Compared::Name,
            },
        }),
        Some([ast::Compared::Total(sum)]) if sum.comparison.op == ast::ComparisonOp::Le => {
            Some(Together::TotalAtMost {
                stat: match sum.attribute {
                    Attribute::Power => kir::Stat::Power,
                    Attribute::Toughness => kir::Stat::Toughness,
                    Attribute::ManaValue => kir::Stat::ManaValue,
                },
                amount: number(&sum.comparison.value)?,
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
    use ast::ZoneRefOwner as Owner;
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
    /// Any object (CR 109.2-b); the contracts say what each verb may do to a
    /// spell or a card.
    Permanent,
    /// "Target permanent or player".
    PermanentOrPlayer,
    /// The compiler currently admits only a creature in this operand.
    AdmittedCreature,
    /// A creature or planeswalker, including "target player or planeswalker".
    DamageRecipient,
    Stack,
}

impl TargetRequirement {
    pub(crate) fn noncreature_rejection(self) -> Option<&'static str> {
        match self {
            Self::Permanent | Self::PermanentOrPlayer => None,
            Self::AdmittedCreature => Some("recipient_type_not_admitted"),
            Self::Stack => Some("stack_object"),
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
pub(crate) fn distinguish(program: &SpellProgram, target: &mut TargetSpec, prior: Option<u32>) {
    let mut distinct = BTreeSet::from_iter(prior);
    if let Some(prior) = prior {
        distinct.extend(&program.targets[prior as usize].distinct_from);
    }
    target.distinct_from = distinct.into_iter().collect();
}
