//! "The sacrificed creature", "the exiled card" and kin: the one object an
//! earlier selection, cost or step of the block recorded (CR 608.2h).
use super::object_evidence;
use super::*;

/// The one object a spell's additional cost records and the event that
/// acted on it.
pub(super) type CostObject = (Choice, ast::ObjectRelationEventResultEvent);

/// CR 601.2b, 601.2h, 118.8: the one object a spell's additional cost
/// records, when the face's additional costs are exactly one mandatory term
/// and it acts on one selected object. Any other term, or more than one,
/// records no single object "the sacrificed creature", "the revealed card"
/// or "the discarded card" can name.
pub(super) fn cost_object(abilities: &[ast::Ability]) -> Option<CostObject> {
    let mut terms = abilities.iter().enumerate().flat_map(|(block, ability)| {
        let (costs, optional) = match ability {
            ast::Ability::AdditionalCost(cost) => (cost.costs.as_slice(), cost.optional.is_some()),
            _ => (&[][..], false),
        };
        costs
            .iter()
            .enumerate()
            .map(move |(index, cost)| (block, index, cost, optional))
    });
    let (block, index, cost, optional) = terms.next()?;
    let event = match cost {
        ast::Cost::Sacrifice(_) | ast::Cost::Reveal(_) | ast::Cost::Discard(_) => {
            object_evidence::selected_event(Some(cost), None)?
        }
        _ => return None,
    };
    if terms.next().is_some() || optional {
        return None;
    }
    let step = format!("/costs/{index}/what");
    let category = "cost".into();
    Some((
        Choice {
            block,
            step,
            category,
        },
        event,
    ))
}

impl Walker<'_> {
    /// An `ObjectRef::Related` mention: the selection, cost or earlier step
    /// whose object it names, or a decline naming the printed reference.
    pub(super) fn related(
        &mut self,
        path: &str,
        related: &ast::ObjectRefRelated,
        printed_ref: Option<&str>,
    ) -> Proof<()> {
        match related {
            // CR 701.21a, 701.9a: "the sacrificed creature" or "the
            // discarded card" is the one object the block's sacrifice or
            // discard selected; CR 118.8: "the exiled card" or "the
            // revealed card" the one its cost selected.
            // CR 601.2b, 601.2h, 701.20a: in a spell, it may instead be
            // the one object the spell's additional cost recorded, an
            // earlier block of the face.
            _ if let Some(event) = resolution::contextual_result(related)
                && (event == ast::ObjectRelationEventResultEvent::Sacrifice
                    || self
                        .selections
                        .iter()
                        .any(|(_, selected)| *selected == event)
                    || self.cost_object.is_some_and(|(_, cost)| *cost == event)) =>
            {
                let cost = self
                    .cost_object
                    .filter(|(_, cost)| self.kind == "spell" && *cost == event)
                    .map(|(choice, _)| choice);
                let selected: Vec<_> = self
                    .selections
                    .iter()
                    .filter(|(_, selected)| *selected == event)
                    .map(|(step, _)| step)
                    .collect();
                let reference = match (selected.as_slice(), cost) {
                    ([step], None)
                        if event == ast::ObjectRelationEventResultEvent::Sacrifice
                            && self.named.iter().any(|(name, at)| {
                                at == *step
                                    && matches!(
                                        name,
                                        Named::TriggerRole {
                                            role: EventObjectRole::Sacrificed,
                                            ..
                                        }
                                    )
                            }) =>
                    {
                        event_object(EventObjectRole::Sacrificed)
                    }
                    ([step], None) => {
                        if !step.starts_with("/costs/")
                            && !step_of(step).is_some_and(|s| {
                                s != step_of(path).unwrap_or_default() && after(s, path)
                            })
                        {
                            return Err(no("related:sacrificed"));
                        }
                        step_result(step.as_str(), StepResultRole::Selection)
                    }
                    ([], Some(cost)) => {
                        ResolvedRef::LinkedResult(Box::new(ResolvedRefLinkedResult {
                            block: i64::try_from(cost.block).map_err(|_| no("cost:block"))?,
                            step: cost.step.clone(),
                            role: StepResultRole::Selection,
                        }))
                    }
                    _ => return Err(no("related:sacrificed")),
                };
                self.refer(path.to_owned(), reference);
            }
            // CR 406.2, 608.2c: "the cards exiled this way" and "the
            // exiled card" are the objects of the one earlier exile of
            // this mode.
            _ if resolution::exile_event_result(related) => {
                let exile = self.earlier_step(path, "ref:related", |effect| match effect {
                    ast::Effect::Exile(_) => true,
                    ast::Effect::ScanLibrary(scan) => {
                        scan.operation == ast::EffectScanLibraryOperation::Exile
                    }
                    ast::Effect::MoveZone(effect) => effect.to.zone == ast::Zone::Exile,
                    _ => false,
                })?;
                self.refer(
                    path.to_owned(),
                    step_result(&exile, StepResultRole::Objects),
                );
            }
            _ if matches!(related.relation.as_ref(), ast::ObjectRelation::EventResult(event)
                            if event.event == ast::ObjectRelationEventResultEvent::Mill
                                && event.period.is_none() && event.who.is_none()) =>
            {
                let mill = self.earlier_step(path, "ref:related", |effect| {
                    matches!(effect, ast::Effect::Mill(_))
                })?;
                self.refer(path.to_owned(), step_result(&mill, StepResultRole::Objects));
            }
            _ => return Err(Decline(format!("ref:{}", printed_ref.unwrap_or("object")))),
        }
        Ok(())
    }
}
