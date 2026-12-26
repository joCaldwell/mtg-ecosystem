use super::*;

/// CR 301.5f, 303.4m: "equipped <noun>", "enchanted <noun>" and "fortified
/// land" in a permanent's ability name the object its source is attached
/// to. The block account proved the mention, including the source's
/// last-known host once its trigger event or a cost moved it (CR 113.7a,
/// 608.2h). A spell is attached to nothing. A creature requirement is
/// checked against the printed noun.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(in crate::rules) fn attached_host(
    cx: &StepCx<'_>,
    object: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<Option<Ref>, Failure> {
    let noun = match object {
        ast::ObjectRef::Variant29(host) => host.noun.as_str(),
        ast::ObjectRef::Fortified(_) => "land",
        _ => return Ok(None),
    };
    if cx.context == Context::Spell {
        return Err(operand("object", "attached:spell"));
    }
    if noun != "creature"
        && let Some(detail) = requirement.noncreature_rejection()
    {
        return Err(operand("object", format!("attached:{detail}")));
    }
    Ok(Some(Ref::AttachedTo))
}

/// An object an operand reads (its controller, owner, counters or a
/// characteristic). The source's last-known facts are kept; its host's are
/// not, so a host read rejects at `operand:object:variant29`.
pub(super) fn pilot_object(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    match object {
        // CR 201.5a: inside a quoted ability the card's name is the grantor.
        ast::ObjectRef::SelfObject(_) if crate::references::grantor(object) => {
            grantor_allowed()?;
            Ok(Ref::Grantor)
        }
        ast::ObjectRef::SelfObject(_) if crate::references::in_quoted() => {
            Err(operand("object", "quoted:self"))
        }
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_) => Ok(Ref::Source),
        ast::ObjectRef::Target(_) => Ok(Ref::Target {
            slot: printed_target(cx, object, TargetRequirement::Permanent)?,
            member: None,
        }),
        ast::ObjectRef::It(_)
        | ast::ObjectRef::That(_)
        | ast::ObjectRef::ReplacementEventObject(_)
        | ast::ObjectRef::PreventionEventObject(_) => referent::resolve(cx, object),
        // CR 601.2h, 602.2b: the one object the invocation's cost acted on,
        // a spell's additional cost or an ability's, as the account linked
        // it; the checker admits it only where the cost records exactly one
        // object.
        ast::ObjectRef::Related(_) if let Some(of) = crate::references::paid_as(object) => {
            Ok(Ref::Past {
                of,
                role: kir::StepRole::Objects,
                side: Some(kir::Side::Was),
            })
        }
        ast::ObjectRef::Related(_)
            if cx.event.is(kir::EventAct::Sacrifices)
                && crate::references::object(object).and_then(|r| r.event_object_role())
                    == Some(kir::EventObjectRole::Subject) =>
        {
            referent::resolve(cx, object)
        }
        _ => Err(operand("object", variant(object))),
    }
}

/// The object an amount measures (CR 608.2h): the one object an earlier
/// step or the cost left in a public zone, or any object operand.
pub(super) fn measured_object(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Ref, Failure> {
    match named::measured(cx, object)? {
        Some(measured) => Ok(measured),
        None => pilot_object(cx, object),
    }
}

/// What "with lesser power" is less than: the trigger event's own object.
pub(super) fn than(cx: &StepCx<'_>) -> Option<Ref> {
    let role = kir::EventObjectRole::Subject;
    (cx.event.supplies_object(role)).then_some(Ref::EventObject { role })
}

impl StepCx<'_> {
    /// What `filter` names, read as the step is performed.
    pub(crate) fn describe(
        &mut self,
        filter: &ast::ObjectFilter,
        of: Thing<'_>,
    ) -> Result<Pred, Failure> {
        describe(filter, of, &mut self.at(None))
    }

    /// The cards `filter` names, in the zone its instruction says.
    pub(crate) fn cards(&mut self, filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
        self.describe(filter, Thing::Card(None))
    }

    /// The cards `filter` names, in the zone it prints, which its instruction
    /// has read.
    pub(crate) fn zoned(&mut self, filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
        self.describe(filter, Thing::Card(filter.zone.as_deref()))
    }

    /// The set `filter` names, where it says, maybe that of `subject`.
    pub(crate) fn set(
        &mut self,
        filter: &ast::ObjectFilter,
        subject: Option<&PlayerExpr>,
    ) -> Result<SetExpr, Failure> {
        let mut at = Step {
            mover: subject,
            ..self.at(subject)
        };
        crate::operands::set(filter, &mut at)
    }

    /// The permanents `filter` names, maybe those of `subject`.
    pub(crate) fn permanents(
        &mut self,
        filter: &ast::ObjectFilter,
        subject: Option<&PlayerExpr>,
    ) -> Result<Pred, Failure> {
        describe(filter, Thing::Permanent, &mut self.at(subject))
    }
}

pub(super) fn pilot_board_set(
    cx: &mut StepCx<'_>,
    set: &ast::ObjectRef,
    relative_player: Option<&PlayerExpr>,
) -> Result<SetExpr, Failure> {
    if let Some(set) =
        crate::operands::picked_rest(set, false).or_else(|| crate::operands::chosen_objects(set))
    {
        return Ok(set);
    }
    if let Some(placed) = crate::operands::counters_put_set(set) {
        return placed;
    }
    if let Some(set) = named::live(cx, set)? {
        return Ok(set);
    }
    match set {
        ast::ObjectRef::All(set) => cx.set(&set.filter, relative_player),
        ast::ObjectRef::Each(set) => cx.set(&set.filter, relative_player),
        _ => Err(operand("set", variant(set))),
    }
}

/// CR 404.1, 608.2h: the set `what` names off the battlefield.
pub(super) fn cards_elsewhere(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    let filter = match what {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        _ => return Ok(None),
    };
    // CR 607.2a: what an ability exiled is not told by where it is.
    if filter.relation.is_some() {
        return Ok(None);
    }
    let set = cx.set(filter, None)?;
    let there = !matches!(&set, SetExpr::Matching { zone, .. } if zone.is_battlefield());
    Ok(there.then_some(set))
}
