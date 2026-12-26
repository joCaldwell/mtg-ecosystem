//! Decision linking, trigger object mentions, and quantity/result antecedents.
use super::*;

/// CR 608.2c-d: "If you do"/"If you don't" refers to the one optional
/// instruction of the sentence it reads ([`decision_sentence`]), or to its
/// only instruction, a required one (CR 118.12). That sentence is bare or
/// (for "if you do") under its own "if" condition.
pub(super) fn decisions_linked(paths: &AbilityPaths<'_>) -> bool {
    paths.nodes().all(|(path, node)| {
        let ast::AbilityNode::Sentence(sentence) = node else {
            return true;
        };
        let Some((who, outcome)) = sentence
            .condition
            .as_deref()
            .and_then(super::super::control::decision_read)
        else {
            return true;
        };
        let Some((list, _)) = path.rsplit_once('/') else {
            return true;
        };
        if !(list == "/effects" || list.ends_with("/effects")) {
            return true;
        }
        let Some(at) = read_sentence(paths, path) else {
            return false;
        };
        let Some(prior) = paths.sentence(&at) else {
            return false;
        };
        // CR 118.12: imperative exile prints no payer. Only "If you do"
        // can read it, and lowering must prove the exact source reference.
        if matches!(
            super::super::control::object_payment(prior, sentence),
            Some(ast::Effect::Exile(_))
        ) {
            return true;
        }
        // CR 608.2d: a separately printed decider is read only by a
        // sentence that names its player (checked where it lowers).
        decider_field(paths, &at, outcome).is_some()
            && prior
                .steps
                .iter()
                .all(|step| step.modifiers().decided_by.is_none_or(|_| who.is_some()))
    })
}

/// The sentence printed just before the sentence at `path`.
pub(super) fn prior_sentence(path: &str) -> Option<String> {
    let (list, index) = path.rsplit_once('/')?;
    let prior = index.parse::<usize>().ok()?.checked_sub(1)?;
    Some(format!("{list}/{prior}"))
}

/// The sentence whose decision the sentence at `path` reads.
fn read_sentence(paths: &AbilityPaths<'_>, path: &str) -> Option<String> {
    let (list, index) = path.rsplit_once('/')?;
    let at = |index| format!("{list}/{index}");
    let read = super::super::control::decision_sentence(index.parse().ok()?, |index| {
        paths.sentence(&at(index))
    })?;
    Some(at(read))
}

/// CR 118.12, 608.2c: the one decision of the sentence at `prior` that a "if
/// [player] does / doesn't / can't" sentence reads, as the sentence-relative
/// path of its printed decider: an "unless [player] pays" condition's payer
/// (CR 118.12a), the chooser of its one optional step (CR 608.2d), or the
/// player who takes its one required action.
pub(super) fn decider_field(
    paths: &AbilityPaths<'_>,
    prior: &str,
    outcome: ast::ConditionPrecedingActionOutcome,
) -> Option<String> {
    let ast::Sentence {
        condition,
        condition_kind,
        condition_position: None,
        otherwise: None,
        bindings: _,
        after_conditional: None,
        steps,
    } = paths.sentence(prior)?
    else {
        return None;
    };
    let mut optional = steps
        .iter()
        .enumerate()
        .filter(|(_, step)| step.modifiers().optional);
    match (condition.as_deref(), condition_kind) {
        (Some(ast::Condition::Pays(_)), Some(ast::SentenceConditionKind::Unless)) => {
            return optional.next().is_none().then(|| "condition/who".into());
        }
        (None, None) => {}
        // CR 608.2c: "If C, you may X. If you do, ..." reads X's decision,
        // which a failed C never offered; only "does" reads through it.
        (Some(condition), Some(ast::SentenceConditionKind::If))
            if (outcome == ast::ConditionPrecedingActionOutcome::Performed
                || steps
                    .iter()
                    .any(|step| matches!(step, ast::Effect::PlayCard(_))))
                && !matches!(condition, ast::Condition::Pays(_))
                && super::super::control::decision_read(condition).is_none() => {}
        _ => return None,
    }
    let (index, step) = match (optional.next(), optional.next(), steps.as_slice()) {
        (Some(one), None, _) => one,
        (None, _, [step])
            if super::super::control::required_action(paths.sentence(prior)?).is_some()
                && (paths.player(&format!("{prior}/steps/0/who"))).is_none_or(one_decider) =>
        {
            (0, step)
        }
        _ => return None,
    };
    let field = match (step.modifiers().decided_by, step) {
        (Some(_), _) => "decidedBy",
        (None, ast::Effect::PlayCard(_)) => "instruction/who",
        (None, _) => "who",
    };
    Some(format!("steps/{index}/{field}"))
}

/// CR 118.12: a decision has one decider; a group of players ("each
/// player sacrifices") records none.
fn one_decider(player: &ast::PlayerRef) -> bool {
    use ast::PlayerRef as P;
    match player {
        P::You(_)
        | P::ThatPlayer(_)
        | P::ThePlayer(_)
        | P::They(_)
        | P::Controller(_)
        | P::Owner(_)
        | P::DefendingPlayer(_)
        | P::AttackingPlayer(_) => true,
        P::TargetOpponent(target) => target.count.is_none(),
        P::TargetPlayer(target) => target.count.is_none(),
        _ => false,
    }
}

/// CR 603.2: the exact printed fields that name a role in each
/// alternative. A reference can read only a role supplied by every branch.
pub(super) fn trigger_object_mentions(
    trigger: &ast::Trigger,
    at: &str,
) -> Vec<(String, EventObjectRole)> {
    use EventObjectRole as Role;
    use ast::Trigger as T;
    if let T::EventGated(gated) = trigger {
        return trigger_object_mentions(&gated.event, &format!("{at}/event"));
    }
    if let T::AnyOf(any) = trigger {
        if any.grouping.is_some() {
            return Vec::new();
        }
        let branches: Vec<_> = any
            .events
            .iter()
            .enumerate()
            .map(|(index, event)| trigger_object_mentions(event, &format!("{at}/events/{index}")))
            .collect();
        // CR 700.4: a death is a leave, so beside a leave ("dies or is put
        // into exile") the dying object is the one that left.
        let leaves = branches
            .iter()
            .flatten()
            .any(|(_, role)| *role == Role::LeftBattlefield);
        let branches: Vec<Vec<_>> = branches
            .into_iter()
            .map(|branch| {
                branch
                    .into_iter()
                    .map(|(at, role)| match role {
                        Role::Died if leaves => (at, Role::LeftBattlefield),
                        role => (at, role),
                    })
                    .collect()
            })
            .collect();
        // CR 603.2c: the object that "attacks or blocks" is one thing, which
        // each event calls something else.
        let subjects: Option<Vec<_>> = (branches.iter().zip(&any.events))
            .map(|(branch, event)| {
                let (at, role) = branch.first()?;
                let own = *role != Role::Host
                    && ["/what", "/with", "/abilitySource"]
                        .iter()
                        .any(|field| at.ends_with(field));
                let mut named = own;
                event.visit_operands(|operand, node| {
                    if let ast::AbilityNode::Object(object) = node {
                        named &= !(at.ends_with(operand) && is_source(object));
                    }
                });
                named.then(|| at.clone())
            })
            .collect();
        let common = |role| {
            branches
                .iter()
                .all(|branch| branch.iter().any(|(_, candidate)| *candidate == role))
        };
        let mut named: Vec<_> = branches
            .iter()
            .flatten()
            .filter(|(_, role)| common(*role))
            .cloned()
            .collect();
        for at in subjects.into_iter().flatten() {
            if !named.iter().any(|(other, _)| *other == at) {
                named.push((at, Role::Subject));
            }
        }
        return named;
    }
    let fields: &[(&str, Role)] = match trigger {
        T::Enters(_) => &[("what", Role::Entered)],
        T::Dies(_) => &[("what", Role::Died)],
        T::PutIntoGraveyard(put)
            if matches!(
                *put.from,
                ast::TriggerPutIntoGraveyardFrom::Zone(ast::Zone::Battlefield)
            ) =>
        {
            &[("what", Role::Died)]
        }
        T::Leaves(_) => &[("what", Role::LeftBattlefield)],
        T::PutIntoZone(put) if super::super::events::leave_destination(put).is_some() => {
            &[("what", Role::LeftBattlefield)]
        }
        T::Sacrifices(_) => &[("what", Role::Sacrificed)],
        T::Exploits(_) => &[("exploited", Role::Sacrificed)],
        T::Cast(_) | T::Copy(_) => &[("what", Role::CastSpell)],
        T::TapsForMana(_) => &[("what", Role::ManaProducer)],
        T::AddsManaFromAbility(_) => &[("abilitySource", Role::ManaProducer)],
        T::Recipient(t) if super::super::events::card_crews(t) => {
            &[("recipient", Role::AbilitySource)]
        }
        T::Attacks(_) => &[("what", Role::Attacked)],
        T::PlayerAttacks(attack) if attack.with.is_some() => &[("with", Role::Attacked)],
        T::Activate(event)
            if !trigger.grouped()
                && (event.what.ability_source.as_deref()).is_some_and(|of| !is_source(of)) =>
        {
            &[("what/abilitySource", Role::AbilitySource)]
        }
        T::IsDealtDamage(_) => &[("what", Role::Damaged)],
        // The source named as either stays the source.
        T::BecomesAttached(event) => match (is_source(&event.what), is_source(&event.to)) {
            (true, _) => &[("to", Role::Host)],
            (_, true) => &[("what", Role::Subject)],
            _ => &[("what", Role::Subject), ("to", Role::Host)],
        },
        T::BecomesUnattached(event) if !is_source(&event.from) => &[("from", Role::Host)],
        T::Variant33(turn) if turn.trigger == ast::TriggerVariant33Trigger::TurnedFaceUp => {
            &[("what", Role::TurnedFaceUp)]
        }
        // The source named as the subject stays the source.
        T::Transforms(turn) if !is_source(&turn.what) => &[("what", Role::Transformed)],
        T::Blocks(event) if event.blocking.is_some() && event.blocking_grouping.is_none() => {
            if is_source(&event.what) {
                &[("blocking", Role::CombatCounterpart)]
            } else {
                &[
                    ("what", Role::Subject),
                    ("blocking", Role::CombatCounterpart),
                ]
            }
        }
        T::BecomesBlocked(event) if event.by.is_some() && event.by_grouping.is_none() => {
            if is_source(&event.what) {
                &[("by", Role::CombatCounterpart)]
            } else {
                &[("what", Role::Subject), ("by", Role::CombatCounterpart)]
            }
        }
        // The source named as the subject stays the source.
        T::BecomesBlocked(event) if event.grouping.is_none() && !is_source(&event.what) => {
            &[("what", Role::Attacked)]
        }
        T::AttacksAndIsntBlocked(event) if event.grouping.is_none() && !is_source(&event.what) => {
            &[("what", Role::Attacked)]
        }
        T::DealsDamage(event)
            if matches!(
                event.to.as_deref(),
                Some(ast::TriggerDealsDamageTo::ObjectRef(_))
            ) && event.grouping.is_none()
                && event.recipients.is_none() =>
        {
            &[("what", Role::DealtDamage), ("to", Role::Damaged)]
        }
        T::DealsDamage(_) => &[("what", Role::DealtDamage)],
        // CR 603.2: the permanent the event happened to. A group has no one
        // such object, and the source named as the subject stays the source.
        T::Blocks(_) | T::BecomesTarget(_) | T::Variant25(_) | T::Variant34(_) | T::Exerts(_)
            if !trigger.grouped() && event_what(trigger).is_some_and(|what| !is_source(what)) =>
        {
            &[("what", Role::Subject)]
        }
        T::CounterChange(_)
            if !trigger.grouped() && event_what(trigger).is_some_and(|what| !is_source(what)) =>
        {
            &[("on/what", Role::Subject)]
        }
        // CR 400.7e: the card the event put into a public zone.
        T::PutIntoGraveyard(put) if !is_source(&put.what) => &[("what", Role::ZoneChangeSuccessor)],
        T::Discards(discard) if !discard.what.as_deref().is_some_and(is_source) => {
            &[("what", Role::ZoneChangeSuccessor)]
        }
        _ => &[],
    };
    fields
        .iter()
        .map(|(field, role)| (format!("{at}/{field}"), *role))
        .collect()
}

/// The object an event that names only one happened to.
fn event_what(trigger: &ast::Trigger) -> Option<&ast::ObjectRef> {
    use ast::Trigger as T;
    match trigger {
        T::Blocks(event) => Some(&event.what),
        T::BecomesTarget(event) => Some(&event.what),
        T::Variant25(event) => Some(&event.what),
        T::Variant34(event) => Some(&event.what),
        T::Exerts(event) => Some(&event.what),
        T::CounterChange(event) => match event.on.as_ref() {
            ast::CounterChangeRecipient::CounterChangeSingleRecipient(one) => match one.as_ref() {
                ast::CounterChangeSingleRecipient::Object(object) => Some(&object.what),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// CR 201.5: the printed words name the ability's own source.
fn is_source(node: &ast::ObjectRef) -> bool {
    matches!(
        node,
        ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
    )
}

/// CR 608.2h: the player a target object's description relates to it: the
/// opponent who controls a target permanent, or who owns a target card in
/// their graveyard.
pub(super) fn target_relation(target: &ast::ObjectRefTarget) -> Option<PlayerRelation> {
    let filter = &target.filter;
    if filter.control == Some(ast::ObjectFilterControl::Opponent) {
        return Some(PlayerRelation::Controller);
    }
    filter
        .zone
        .as_deref()
        .filter(|zone| {
            zone.zone == ast::Zone::Graveyard
                && matches!(zone.owner.as_deref(), Some(ast::ZoneRefOwner::AnOpponent))
        })
        .map(|_| PlayerRelation::Owner)
}

/// The event whose replacement, a static ability's or one an instruction
/// creates, performs the instructions `path` is in.
fn replaced_event<'a>(
    paths: &AbilityPaths<'a>,
    ability: &'a ast::Ability,
    path: &str,
) -> Option<&'a ast::ReplacementEvent> {
    let (step, _) = path.split_once("/replacement/replace/effects/")?;
    match paths.effect(step) {
        Some(ast::Effect::CreateReplacement(created)) => Some(&created.replacement.event),
        _ => static_body(ability, path),
    }
}

/// The replacement a static ability states, when `path` is in the
/// instructions it performs instead.
fn static_body<'a>(ability: &'a ast::Ability, path: &str) -> Option<&'a ast::ReplacementEvent> {
    path.strip_prefix("/effect/replacement/replace/effects/")?;
    let ast::Ability::Static(block) = ability else {
        return None;
    };
    let ast::StaticEffect::Replacement(replacement) = block.effect.as_ref() else {
        return None;
    };
    Some(&replacement.replacement.event)
}

/// CR 614.1a: the spell in "If a spell cast this way would be put into your
/// graveyard, exile it instead", which the permission before it lowers.
fn cast_with_permission(ability: &ast::Ability, path: &str) -> Option<ResolvedRef> {
    let member = path.strip_suffix("/replacement/replace/effects/0/steps/0/what")?;
    let at: usize = member.strip_prefix("/effect/effects/")?.parse().ok()?;
    let ast::Ability::Static(block) = ability else {
        return None;
    };
    let ast::StaticEffect::Group(group) = block.effect.as_ref() else {
        return None;
    };
    let ast::StaticEffect::Replacement(replacement) = group.effects.get(at)? else {
        return None;
    };
    matches!(
        crate::rules::move_replaced(&replacement.replacement, None),
        Ok(crate::rules::MoveExile::CastSpell)
    )
    .then(|| bound_var(&format!("{member}/replacement/event/what")))
}

/// CR 614.1a: the object a replaced move or destruction affects: the source
/// ("if this would die, exile it instead"), or the one permanent or card the
/// event names. The static lowerer proves the complete replacement.
pub(super) fn affected_move(
    ability: &ast::Ability,
    affected: &ast::ObjectRefReplacementEventObject,
    path: &str,
) -> Option<ResolvedRef> {
    use ast::ObjectRefReplacementEventObjectRole as Part;
    // CR 614.6: what the damage that is never dealt would have been dealt to
    // or by, when the event names only permanents there.
    if let Some(ast::ReplacementEvent::Damage(event)) = static_body(ability, path) {
        use mtg_contracts::kir::EventObjectRole as Role;
        let role = match affected.role {
            Part::Recipient => Role::Damaged,
            Part::Source => Role::DealtDamage,
            Part::Affected => return None,
        };
        let permanents = (event.to.as_deref()).is_some_and(|to| {
            to.iter()
                .all(|to| matches!(to, ast::ConditionTargetsTarget::ObjectRef(_)))
        });
        return (role == Role::DealtDamage || permanents).then(|| event_object(role));
    }
    if affected.role != Part::Affected {
        return None;
    }
    // CR 614.1a: "... and it wasn't cast" asks about the same object.
    let asked = "/effect/replacement/condition/of/of/what/what";
    let first = "/effect/replacement/replace/effects/0/steps/0/what";
    let path = if path == asked { first } else { path };
    if let Some(cast) = cast_with_permission(ability, path) {
        return Some(cast);
    }
    let (subject, moved) = match static_body(ability, path)? {
        ast::ReplacementEvent::MoveZone(event) => (&*event.what, Some(event)),
        ast::ReplacementEvent::Destroy(event) => (&*event.what, None),
        ast::ReplacementEvent::Discard(event) => (&*event.what, None),
        _ => return None,
    };
    match subject {
        ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_) => Some(source()),
        ast::ObjectRef::Filter(_) => {
            use ast::ObjectRelationZoneChangeFrom as From;
            let event = moved?;
            if path.ends_with("/effects/0/steps/0/what") {
                return Some(bound_var("/effect/replacement/event/what"));
            }
            // CR 603.10a, 608.2h: a later step reads the permanent as it
            // last existed on the battlefield.
            matches!(event.from.as_deref(), Some(From::ZoneRef(from))
                if from.zone == ast::Zone::Battlefield)
            .then(|| event_object(mtg_contracts::kir::EventObjectRole::LeftBattlefield))
        }
        _ => None,
    }
}

/// CR 608.2h, 614.1a: the player whose event is replaced.
pub(super) fn affected_player(
    paths: &AbilityPaths<'_>,
    ability: &ast::Ability,
    affected: &ast::PlayerRefReplacementEventPlayer,
    path: &str,
) -> Option<ResolvedRef> {
    use ast::PlayerRefReplacementEventPlayerRole as Part;
    use mtg_contracts::kir::EventPlayerRole as Role;
    let role = match replaced_event(paths, ability, path)? {
        ast::ReplacementEvent::Damage(event)
            if affected.role == Part::Recipient
                && (event.to.as_deref()).is_some_and(|to| {
                    to.iter()
                        .all(|to| matches!(to, ast::ConditionTargetsTarget::PlayerRef(_)))
                }) =>
        {
            Role::DamagedPlayer
        }
        _ if affected.role != Part::Actor => return None,
        ast::ReplacementEvent::Draw(_) => Role::DrawingPlayer,
        ast::ReplacementEvent::Variant4(event)
            if event.event == ast::ReplacementEventVariant4Event::GainLife =>
        {
            Role::ActingPlayer
        }
        _ => return None,
    };
    Some(kernel_player_ref(role))
}

impl Walker<'_> {
    /// Where the decider a decision condition's subject at `path` names is
    /// printed (see [`decider_field`]).
    pub(super) fn decider(&self, path: &str) -> Option<String> {
        let sentence = path.strip_suffix("/condition/who")?;
        let condition = self.paths.condition(&format!("{sentence}/condition"))?;
        let (Some(_), outcome) = super::super::control::decision_read(condition)? else {
            return None;
        };
        let prior = read_sentence(self.paths, sentence)?;
        let field = decider_field(self.paths, &prior, outcome)?;
        Some(format!("{prior}/{field}"))
    }

    /// CR 608.2c, 609.3: the named players come from the preceding action
    /// on the same group. Only a mandatory single discard or sacrifice
    /// proves that a live player who didn't act couldn't act.
    pub(super) fn player_result_antecedent(
        &self,
        path: &str,
        filtered: &ast::PlayerRefFiltered,
        read: crate::rules::card_result::PlayerResultRead,
    ) -> Proof<String> {
        use crate::rules::card_result::PlayerResultRead::{Drew, Performed, Searched, Unable};
        use ast::{Effect as E, PlayerRef as P};
        let base = filtered.base.as_ref();
        if !matches!(base, P::EachPlayer(_) | P::EachOpponent(_)) {
            return Err(no("player_result:group"));
        }
        let Some((prior, effect)) = self.paths.prior_player_step(path).map_err(no)? else {
            return Err(no("player_result:unproved"));
        };
        if read == Searched {
            return Ok(prior);
        }
        let selects_one = |object: &ast::ObjectRef| {
            matches!(object, ast::ObjectRef::Filter(selection)
                if matches!(selection.count.as_ref(), ast::Amount::Fixed(n) if n.value == 1)
                    && selection.up_to.is_none()
                    && selection.group_constraints.is_none()
                    && selection.random.is_none())
        };
        let subject = match (read, effect) {
            (Drew, E::Draw(draw)) if draw.optional.is_none() => draw.who.as_ref(),
            // CR 608.2d: "[group] may [act]. For each [of them] who does".
            (Performed, E::OptionalGroup(group)) => group.who.as_ref(),
            (Performed, step)
                if let ast::StepModifiers {
                    optional: true,
                    decided_by: Some(decider),
                } = step.modifiers() =>
            {
                decider
            }
            (Unable, E::Discard(discard))
                if discard.optional.is_none()
                    && discard.random.is_none()
                    && discard.for_each.is_none()
                    && matches!(discard.what.as_ref(), ast::CostDiscardWhat::ObjectRef(object)
                        if selects_one(object)) =>
            {
                discard.who.as_ref()
            }
            (Unable, E::Sacrifice(sacrifice))
                if sacrifice.optional.is_none() && selects_one(&sacrifice.what) =>
            {
                sacrifice.who.as_ref()
            }
            // CR 614.6, 614.15: a replacement that substitutes an
            // instruction can erase an action the player was able to take.
            // A destination redirect keeps the committed ZoneAction.
            (Unable, E::SelfReplacement(_)) => {
                return Err(no("player_result:replacement_substitutes_action"));
            }
            _ => return Err(no("player_result:unsupported_producer")),
        };
        if subject != base {
            return Err(no("player_result:group"));
        }
        Ok(prior)
    }

    /// CR 603.2, 608.2c, 608.2h: the step or the trigger whose damage or life
    /// change an amount names. The word names its kind, so what stands between
    /// them is no matter; two of that kind would be a guess.
    pub(super) fn measured_event(
        &self,
        path: &str,
        quantity: &ast::AmountVariant,
    ) -> Proof<Option<String>> {
        use ast::AmountVariantLifeChangeChange::{Gained, Lost};
        use ast::{AmountVariant as Q, ReplacementEventVariant4Event as Life, Trigger};
        let (scope, step): (_, &dyn Fn(&ast::Effect) -> bool) = match quantity {
            Q::Damage(damage) => (damage.scope, &|step| matches!(step, ast::Effect::Damage(_))),
            Q::LifeChange(change) => (change.scope, &|step| {
                matches!(step, ast::Effect::Variant98(life)
                    if (life.effect == Life::GainLife) == (change.change == Gained))
            }),
            _ => return Ok(None),
        };
        let (body, trigger) = match self.delayed_body(path) {
            Some((at, delayed)) => (at, Some(&*delayed.trigger)),
            None => ("", self.trigger),
        };
        let mine = |who: &ast::PlayerRef, change: &ast::AmountVariantLifeChange| {
            matches!(who, ast::PlayerRef::You(_)) && change.who.as_deref() == Some(who)
        };
        let triggered = match (trigger, quantity) {
            (Some(Trigger::GainsLife(gains)), Q::LifeChange(change)) => {
                change.change == Gained && mine(&gains.who, change)
            }
            (Some(Trigger::LosesLife(loses)), Q::LifeChange(change)) => {
                change.change == Lost && mine(&loses.who, change)
            }
            (Some(Trigger::DealsDamage(_)), Q::Damage(_)) => true,
            _ => false,
        } && scope == ast::ObjectRelationEventResultScope::Contextual;
        // CR 603.7c: a delayed trigger's own instructions are what it reads.
        let block = match body {
            "" => mode_split(path).0,
            body => body,
        };
        let before = (self.step_within(block, path, "amount:quantity:unproved", step)).ok();
        match (triggered, before) {
            (true, None) => Ok(Some(format!("{body}/trigger"))),
            (false, Some(step)) => Ok(Some(step)),
            _ => Err(no("amount:quantity:event")),
        }
    }

    /// CR 603.2, 608.2c, 608.2h–i: a settled quantity in the same
    /// sequence takes precedence over a recorded trigger amount. A step
    /// that consumes "that many" carries its antecedent forward. The step's
    /// own actual could differ (for example, when a replacement doubles
    /// the counters placed).
    pub(super) fn quantity_antecedent(&self, path: &str) -> Proof<String> {
        // This proves the lexical producer. The lowered event pattern must
        // supply its amount before the body can read it. CR 603.7: a delayed
        // trigger's text reads its own event.
        let (body, triggered) = match self.delayed_body(path) {
            Some((at, _)) => (at, true),
            None => ("", self.kind == "triggered" && self.trigger.is_some()),
        };
        if let Some(at) = self.paths.reflexive_body(path)
            && step_of(&path[at.len()..]).is_some_and(first_instruction)
        {
            return (self.reflexive_step(at)).ok_or_else(|| no("amount:quantity:unproved"));
        }
        let later_in_option = matches!(self.paths.faced_option(path), Some((_, 1..)));
        if triggered
            && !later_in_option
            && step_of(&path[body.len()..]).is_some_and(first_instruction)
        {
            return Ok(format!("{body}/trigger"));
        }
        let Some((prior, effect)) = self.paths.prior_quantity_step(path).map_err(no)? else {
            // CR 601.2h, 602.2b: a chosen removal in the activation's
            // printed costs has already paid its quantity when this first
            // instruction reads it. The cost lowerer checks the bounds,
            // source and counter kind of the accounted term.
            if self.kind == "activated" && step_of(path).is_some_and(first_instruction) {
                let mut removals = self.paths.nodes().filter_map(|(at, node)| {
                    let (_, rest) = index(at.strip_prefix("/costs/")?)?;
                    let ast::AbilityNode::Cost(ast::Cost::RemoveCounters(remove)) = node else {
                        return None;
                    };
                    let open = match remove.count.as_ref() {
                        ast::CostRemoveCountersCount::Amount(count) => {
                            matches!(count.as_ref(), ast::Amount::Chosen(_))
                        }
                        ast::CostRemoveCountersCount::All => true,
                    };
                    (rest.is_empty() && open).then_some(at)
                });
                if let Some(cost) = removals.next() {
                    return if removals.next().is_none() {
                        Ok(cost.to_owned())
                    } else {
                        Err(no("amount:quantity:ambiguous"))
                    };
                }
            }
            return Err(no("amount:quantity:unproved"));
        };

        let mut mentions = Vec::new();
        effect.visit_operands(|relative, node| {
            if matches!(node, ast::AbilityNode::Amount(ast::Amount::ThatMuch(_))) {
                mentions.push(format!("{prior}{relative}"));
            }
        });
        if !mentions.is_empty() {
            let mut antecedent = None;
            for mention in mentions {
                let Some(producer) = self.out.iter().find_map(|entry| match entry {
                    RefEntry::Ref(row) if row.path == mention && row.scope.is_none() => {
                        match row.r#ref.as_ref() {
                            ResolvedRef::Past(Past::Number(at)) => Some(at.as_str()),
                            _ => None,
                        }
                    }
                    _ => None,
                }) else {
                    return Err(no("amount:quantity:unproved"));
                };
                if antecedent
                    .replace(producer)
                    .is_some_and(|first| first != producer)
                {
                    return Err(no("amount:quantity:ambiguous"));
                }
            }
            let producer = antecedent.expect("a quantity mention was found");
            self.quantity_member_scope(producer, path)?;
            return Ok(producer.to_owned());
        }

        // CR 608.2c: the quantity is what the step actually did: the objects
        // it acted on, the cards drawn, the life lost or the counters
        // removed. An optional one is read only under its own "if you do".
        // A printed number could be the one the word repeats, so its step is
        // refused.
        macro_rules! head {
            ($e:ident, $who:expr, $stated:expr) => {
                (
                    $who,
                    $stated
                        || $e.starting_with.is_some()
                        || $e.for_each_beyond.is_some()
                        || $e.for_each_vote.is_some(),
                    $e.decided_by.is_some()
                        || $e.duration.is_some()
                        || $e.optional.is_some() && !self.under_if_you_do(&prior, path),
                )
            };
        }
        use ast::{Effect as E, PlayerRef as P};
        let stated = |amount: &ast::Amount, each: &Option<Box<ast::ObjectFilter>>| {
            each.is_none() && matches!(amount, ast::Amount::Fixed(_))
        };
        let (who, iterated, conditional) = match effect {
            E::Discard(e) => head!(e, Some(&*e.who), e.for_each.is_some()),
            E::Sacrifice(e) => head!(e, Some(&*e.who), e.for_each.is_some()),
            E::Draw(e) => head!(e, Some(&*e.who), stated(&e.amount, &e.for_each)),
            E::Mill(e) => head!(e, Some(&*e.who), stated(&e.amount, &e.for_each)),
            E::Variant98(e) => head!(e, Some(&*e.who), stated(&e.amount, &e.for_each)),
            E::ShuffleIntoLibrary(e) => head!(e, Some(&*e.who), e.for_each.is_some()),
            E::MoveZone(e) => head!(e, e.who.as_deref(), e.for_each.is_some()),
            E::ReturnToHand(e) => head!(e, e.who.as_deref(), e.for_each.is_some()),
            E::Exile(e) => head!(e, e.who.as_deref(), e.for_each.is_some()),
            E::Destroy(e) => head!(e, None, e.for_each.is_some()),
            E::RemoveCounters(e) => head!(e, None, e.for_each.is_some()),
            // CR 107.3f: the amount of mana its payer chose and paid.
            E::PayCost(e) => head!(
                e,
                Some(&*e.who),
                !matches!(e.costs.as_slice(), [ast::Cost::ManaAmount(_)])
            ),
            // CR 608.2c-d: the number a player chose.
            E::Number(e) => head!(e, Some(&*e.who), false),
            _ => return Err(no("amount:quantity:unsupported-producer")),
        };
        if iterated {
            return Err(no("amount:quantity:unsupported-producer"));
        }
        self.quantity_member_scope(&prior, path)?;
        if !(matches!(
            who,
            None | Some(
                P::You(_)
                    | P::TargetPlayer(_)
                    | P::TargetOpponent(_)
                    | P::ThatPlayer(_)
                    | P::DefendingPlayer(_)
                    | P::EachPlayer(_)
                    | P::EachOpponent(_)
            )
        )) || conditional
        {
            return Err(no("amount:quantity:unproved"));
        }
        Ok(prior)
    }

    /// CR 603.12: the step whose doing is the event of the reflexive trigger
    /// at `at`.
    fn reflexive_step(&self, at: &str) -> Option<String> {
        let (own, _) = at.rsplit_once("/steps/")?;
        let (list, index) = own.rsplit_once('/')?;
        let sentences =
            (0..=index.parse().ok()?).map(|s| self.paths.sentence(&format!("{list}/{s}")));
        let sentences: Vec<_> = sentences.collect::<Option<_>>()?;
        let (reader, before) = sentences.split_last()?;
        let governed = before
            .last()
            .is_some_and(|before| before.condition.is_some());
        let (sentence, step) = super::super::control::reflexive_producer(reader, before, governed)?;
        Some(format!("{list}/{sentence}/steps/{step}"))
    }

    /// CR 118.12, 608.2c: whether `reader` stands under "if you do" of the
    /// sentence that holds `producer`.
    fn under_if_you_do(&self, producer: &str, reader: &str) -> bool {
        let Some((own, _)) = reader.split_once("/steps/") else {
            return false;
        };
        prior_sentence(own).as_deref() == producer.rsplit_once("/steps/").map(|(list, _)| list)
            && self.paths.sentence(own).is_some_and(|sentence| {
                sentence.condition_kind == Some(ast::SentenceConditionKind::If)
                    && sentence
                        .condition
                        .as_deref()
                        .and_then(super::super::control::decision_read)
                        == Some((None, ast::ConditionPrecedingActionOutcome::Performed))
            })
    }

    /// CR 608.2e: a discard's actual belongs to the same member in the
    /// following action. The stable domains here retain their membership
    /// across the sequence, apart from players leaving the game.
    fn quantity_member_scope(&self, producer: &str, reader: &str) -> Proof<()> {
        use ast::PlayerRef as P;

        let from = self.paths.player(&format!("{producer}/who"));
        if !matches!(
            from,
            Some(
                P::EachPlayer(_)
                    | P::EachOpponent(_)
                    | P::EachOpponentOf(_)
                    | P::Group(_)
                    | P::ThosePlayers(_)
                    | P::YourTeam(_)
                    | P::Filtered(_)
            )
        ) {
            return Ok(());
        }
        // The innermost step, inside a mode too.
        let to = reader.rsplit_once("/steps/").and_then(|(list, rest)| {
            let at = rest.split('/').next()?;
            self.paths.player(&format!("{list}/steps/{at}/who"))
        });
        if matches!(
            (from, to),
            (Some(P::EachPlayer(_)), Some(P::EachPlayer(_)))
                | (Some(P::EachOpponent(_)), Some(P::EachOpponent(_)))
        ) {
            Ok(())
        } else {
            Err(no("amount:quantity:per-member"))
        }
    }

    /// The object named directly by this trigger, outside any nested event.
    pub(super) fn trigger_subject_role(&self) -> Option<EventObjectRole> {
        Self::subject_role(&self.event_objects)
    }

    pub(super) fn subject_role(mentions: &[(String, EventObjectRole)]) -> Option<EventObjectRole> {
        mentions
            .iter()
            .find(|(path, _)| path == "/trigger/what")
            .map(|(_, role)| *role)
    }

    /// CR 603.7: the innermost delayed event shadows the printed trigger.
    pub(super) fn cast_subject(&self, path: &str) -> bool {
        let delayed;
        let (trigger, mentions) = if let Some((_, body)) = self.delayed_body(path) {
            delayed = trigger_object_mentions(&body.trigger, "/trigger");
            (Some(body.trigger.as_ref()), &delayed)
        } else {
            (self.trigger, &self.event_objects)
        };
        matches!(trigger, Some(ast::Trigger::Cast(_)))
            && Self::subject_role(mentions) == Some(EventObjectRole::CastSpell)
    }

    pub(super) fn source_event_role(&self) -> Option<EventObjectRole> {
        if !self.source_event {
            return None;
        }
        self.trigger_subject_role()
    }

    pub(super) fn is_event_source(&self, event: &ResolvedRefEventObject) -> bool {
        self.source_event_role()
            .is_some_and(|role| crate::resolution::object_role_label(role) == event.role)
    }

    /// CR 614.1a: the consequence refers to the exact subject of the proposed move.
    pub(super) fn installed_move_target(&self, path: &str) -> Option<ResolvedRef> {
        let subject = self.paths.installed_move_subject(path)?;
        if matches!(self.paths.object(&subject), Some(ast::ObjectRef::Filter(_))) {
            return Some(bound_var(&subject));
        }
        self.out.iter().find_map(|entry| match entry {
            RefEntry::Ref(row) if row.path == subject => Some(row.r#ref.as_ref().clone()),
            _ => None,
        })
    }

    /// The one top-level step of `path`'s mode before it whose effect
    /// `matches`. CR 608.2c, 608.2h: a sentence's "where X is ..." is read by
    /// its first instruction that prints X.
    pub(super) fn earlier_step(
        &self,
        path: &str,
        reason: &str,
        matches: impl Fn(&ast::Effect) -> bool,
    ) -> Proof<String> {
        self.step_within(mode_split(path).0, path, reason, matches)
    }

    /// [`Self::earlier_step`], among the instructions printed at `block`.
    fn step_within(
        &self,
        block: &str,
        path: &str,
        reason: &str,
        matches: impl Fn(&ast::Effect) -> bool,
    ) -> Proof<String> {
        let reader = (path[block.len()..].split('/').nth(3) == Some("bindings"))
            .then(|| self.x_reader(path))
            .flatten();
        let path = reader.as_deref().unwrap_or(path);
        let mut copies = vec![];
        for sentence in (0..)
            .map(|s| format!("{block}/effects/{s}"))
            .take_while(|sentence| self.paths.sentence(sentence).is_some())
        {
            for step in (0..)
                .map(|k| format!("{sentence}/steps/{k}"))
                .take_while(|step| self.paths.effect(step).is_some())
            {
                if self.paths.effect(&step).is_some_and(&matches)
                    && after(&step[block.len()..], &path[block.len()..])
                    && !path.starts_with(&format!("{step}/"))
                {
                    copies.push(step);
                }
            }
        }
        let [step] = <[String; 1]>::try_from(copies).map_err(|_| no(reason))?;
        Ok(step)
    }

    /// The amount of the first step in `path`'s sentence that prints X.
    fn x_reader(&self, path: &str) -> Option<String> {
        let sentence = super::discourse::sentence_of(path);
        (0..)
            .map(|k| format!("{sentence}/steps/{k}"))
            .map_while(|step| Some((self.paths.effect(&step)?, step)))
            .find(|(effect, _)| crate::step_shape::reads_x(effect))
            .map(|(_, step)| format!("{step}/x"))
    }

    /// CR 608.2g, 614.1a: in "If that spell would be put into a graveyard,
    /// exile it instead." right after a sentence that casts a card while
    /// resolving, or one for each player, or that lets you cast one later,
    /// "that spell" is the spell that cast makes.
    pub(super) fn cast_spell(&self, path: &str) -> Option<String> {
        let step = path.strip_suffix("/replacement/event/what")?;
        let ast::Effect::CreateReplacement(replacement) = self.paths.effect(step)? else {
            return None;
        };
        let sentence = step.strip_suffix("/steps/0")?;
        let (head, n) = sentence.rsplit_once('/')?;
        let previous = format!("{head}/{}", n.parse::<usize>().ok()?.checked_sub(1)?);
        let last = (0..)
            .map(|k| format!("{previous}/steps/{k}"))
            .take_while(|step| self.paths.effect(step).is_some())
            .last()?;
        let casts = match self.paths.effect(&last)? {
            ast::Effect::PlayCard(_) | ast::Effect::GrantPlayPermission(_) => true,
            ast::Effect::ForEach(each) => matches!(each.effects.as_slice(), [sentence]
                if matches!(sentence.steps.as_slice(), [ast::Effect::PlayCard(_)])),
            _ => false,
        };
        (casts
            && matches!(
                crate::rules::move_exile(replacement),
                Ok(crate::rules::MoveExile::CastSpell)
            ))
        .then_some(last)
    }
}
