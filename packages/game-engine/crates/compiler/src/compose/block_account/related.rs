//! "The sacrificed creature", "the exiled card" and kin: the one object an
//! earlier selection, cost or step of the block recorded (CR 608.2h).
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
    let event = steps::cost(cost).picked_event()?;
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

/// What an earlier paragraph's `choice` chose.
fn linked_choice(choice: &Choice) -> Option<ResolvedRef> {
    Some(ResolvedRef::Past(Past::Linked {
        block: choice.block,
        of: Box::new(Past::Picked(choice.step.clone())),
    }))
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
            _ if matches!(related.relation.as_ref(), ast::ObjectRelation::LinkedObject(link)
                if link.kind == ast::ObjectRelationLinkedObjectKind::Paired
                && link.ends == ast::ObjectRelationLinkedObjectEnds::Both
                && related.number == ast::ObjectRefCopyResultNumber::Plural) =>
            {
                self.refer(path.to_owned(), bound_var(path));
            }

            // CR 701.21a, 701.9a: "the sacrificed creature" or "the
            // discarded card" is the one object the block's sacrifice or
            // discard selected; CR 118.8: "the exiled card" or "the
            // revealed card" the one its cost selected.
            // CR 601.2b, 601.2h, 701.20a: in a spell, it may instead be
            // the one object the spell's additional cost recorded, an
            // earlier block of the face.
            _ if let Some(event) = resolution::event_result(related)
                && related.number == ast::ObjectRefCopyResultNumber::Singular
                && (self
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
                            && self.mentions.iter().any(|(name, at)| {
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
                        ResolvedRef::Past(Past::Picked((step.as_str()).into()))
                    }
                    ([], Some(cost)) => linked_choice(cost).ok_or_else(|| no("cost:block"))?,
                    _ => return Err(no("related:sacrificed")),
                };
                if matches!(reference, ResolvedRef::Past(Past::Linked { .. })) {
                    (self.mentions).push((Named::Paid(reference.clone()), path.to_owned()));
                }
                self.refer(path.to_owned(), reference);
            }
            // CR 601.2h, 608.2h: "the sacrificed creatures" that no
            // instruction sacrificed are what the cost took.
            _ if related.number == ast::ObjectRefCopyResultNumber::Plural
                && let Some(event) = resolution::event_result(related)
                && let Some(paid) = self.paid(path, event) =>
            {
                self.refer(path.to_owned(), paid);
            }
            // CR 608.2c, 701.20a: "the revealed cards" are those the one
            // earlier library reveal showed.
            _ if reveal_result(&related.relation)
                && related.number == ast::ObjectRefCopyResultNumber::Plural
                && !described(&related.filter) =>
            {
                // Or those the one reveal picked from among looked-at cards.
                let picked = match self.reveals(path).as_slice() {
                    [(at, _)] => Some(format!("{at}/what")).filter(|what| {
                        (self.refined.iter()).any(|pool| self.picks(pool).contains(&what.as_str()))
                    }),
                    _ => None,
                };
                let revealed = match picked {
                    Some(what) => ResolvedRef::Past(Past::Picked(what)),
                    None => ResolvedRef::Past(Past::Step(self.library_reveal(path)?)),
                };
                self.refer(path.to_owned(), revealed);
            }
            // CR 608.2c, 701.20a: "the revealed card" is the one card the one
            // earlier reveal showed.
            _ if reveal_result(&related.relation)
                && related.number == ast::ObjectRefCopyResultNumber::Singular
                && !described(&related.filter)
                && let [(at, ast::Effect::Reveal(reveal))] = self.reveals(path).as_slice()
                && let Some(shown) = one_shown(at, &reveal.what) =>
            {
                self.refer(path.to_owned(), shown);
            }
            // CR 406.2, 608.2c: "the cards exiled this way", "the milled
            // card" and "the card returned this way" are the objects of the
            // one earlier instruction of this mode that did so.
            _ if let Some(event) = resolution::event_result(related) => {
                let step = self.earlier_step(path, "ref:related", |effect| {
                    steps::effect(effect).done == Some(event)
                })?;
                self.refer(path.to_owned(), ResolvedRef::Past(Past::Step(step)));
            }
            _ => return Err(Decline(format!("ref:{}", printed_ref.unwrap_or("object")))),
        }
        Ok(())
    }

    /// CR 601.2h, 602.2b, 608.2h: what the cost that performed `event` took,
    /// when no instruction before `path` performs it.
    pub(super) fn paid(
        &self,
        path: &str,
        event: ast::ObjectRelationEventResultEvent,
    ) -> Option<ResolvedRef> {
        if path.starts_with("/costs/")
            || (self.paths.nodes()).any(|(at, node)| {
                matches!(node, ast::AbilityNode::Effect(effect)
                    if steps::effect(effect).done == Some(event))
                    && after(at, path)
            })
        {
            return None;
        }
        // CR 701.21a: "sacrifice this creature and any number of others"
        // took the source too, which no list of what was chosen holds.
        let takes_source = (self.paths.nodes()).any(|(at, node)| {
            matches!(node, ast::AbilityNode::Cost(cost)
                if at.starts_with("/costs/")
                    && steps::cost(cost).moves_source()
                    && steps::cost(cost).done == Some(event))
        });
        if takes_source {
            return None;
        }
        let mut own = (self.selections.iter())
            .filter(|(at, selected)| *selected == event && at.starts_with("/costs/"));
        match (own.next(), own.next()) {
            (Some((at, _)), None) => Some(ResolvedRef::Past(Past::Picked((at.as_str()).into()))),
            (None, _) => (self.cost_object)
                .filter(|(_, paid)| self.kind == "spell" && *paid == event)
                .and_then(|(choice, _)| linked_choice(choice)),
            _ => None,
        }
    }

    /// Record that a later selection was drawn from `step`'s objects.
    pub(super) fn refine(&mut self, step: String) {
        if !self.refined.contains(&step) {
            self.refined.push(step);
        }
    }

    /// The instructions of `path`'s mode, printed before it, that reveal
    /// cards, however deep they lie.
    pub(super) fn reveals(&self, path: &str) -> Vec<(&str, &ast::Effect)> {
        let (mode, _) = mode_split(path);
        self.paths
            .nodes()
            .filter_map(|(at, node)| match node {
                ast::AbilityNode::Effect(effect) if mode_split(at).0 == mode && after(at, path) => {
                    let reveals = match effect {
                        ast::Effect::Reveal(_) => true,
                        ast::Effect::ScanLibrary(scan) => {
                            scan.operation == ast::EffectScanLibraryOperation::Reveal
                        }
                        _ => false,
                    };
                    reveals.then_some((at, effect))
                }
                _ => None,
            })
            .collect()
    }

    /// Whether an instruction before `path` reveals a printed count of
    /// library cards.
    pub(super) fn reveals_library(&self, path: &str) -> bool {
        self.reveals(path)
            .iter()
            .any(|(_, effect)| reveals_library(effect))
    }

    /// CR 608.2c: the reveal "revealed this way" names: the one reveal
    /// before `path`, of a printed count of library cards. With two, the
    /// text does not say which.
    pub(super) fn library_reveal(&self, path: &str) -> Proof<String> {
        match self.reveals(path).as_slice() {
            [(at, effect)] if reveals_library(effect) => Ok((*at).to_owned()),
            _ => Err(no("ref:related")),
        }
    }
}

/// The one card the reveal at `at` shows.
fn one_shown(at: &str, what: &ast::ObjectRef) -> Option<ResolvedRef> {
    let one = |count: &ast::Amount| matches!(count, ast::Amount::Fixed(n) if n.value == 1);
    match what {
        ast::ObjectRef::LibraryCards(cards) if one(&cards.count) => {
            Some(ResolvedRef::Past(Past::Step(at.into())))
        }
        ast::ObjectRef::Filter(card) if one(&card.count) => {
            Some(ResolvedRef::Past(Past::Picked(format!("{at}/what"))))
        }
        _ => None,
    }
}

fn reveals_library(effect: &ast::Effect) -> bool {
    match effect {
        ast::Effect::Reveal(reveal) => {
            matches!(reveal.what.as_ref(), ast::ObjectRef::LibraryCards(_))
        }
        ast::Effect::ScanLibrary(scan) => scan.operation == ast::EffectScanLibraryOperation::Reveal,
        _ => false,
    }
}

/// "Revealed this way" or "the revealed", by any player, with no period.
pub(super) fn reveal_result(relation: &ast::ObjectRelation) -> bool {
    matches!(relation, ast::ObjectRelation::EventResult(result)
        if result.event == ast::ObjectRelationEventResultEvent::Reveal
            && result.period.is_none()
            && result.who.is_none())
}

/// "Cards revealed this way", of any description but "other".
pub(super) fn revealed_this_way(filter: &ast::ObjectFilter) -> bool {
    filter.other.is_none() && filter.relation.as_deref().is_some_and(reveal_result)
}

/// "The revealed cards", all of them.
pub(super) fn revealed_cards(object: &ast::ObjectRef) -> bool {
    matches!(object, ast::ObjectRef::Related(related)
        if reveal_result(&related.relation) && !described(&related.filter))
}

/// "The rest of those cards" says no more than "the rest".
pub(super) fn rest_of_those(object: &mut ast::ObjectRef) {
    if let ast::ObjectRef::Rest(rest) = object
        && rest.of.as_deref().is_some_and(those_cards)
    {
        rest.of = None;
    }
}

/// "Those cards", said of nothing more.
fn those_cards(object: &ast::ObjectRef) -> bool {
    matches!(object, ast::ObjectRef::That(that)
        if that.plural.is_some() && !described(&that.filter))
}

/// Whether `filter` says more of its objects than that they are cards of
/// one relation.
pub(super) fn described(filter: &ast::ObjectFilter) -> bool {
    filter
        .cls
        .is_some_and(|cls| cls != ast::ObjectFilterCls::Card)
        || crate::operands::present_fields(filter)
            .iter()
            .any(|field| !matches!(*field, "cls" | "relation"))
}
