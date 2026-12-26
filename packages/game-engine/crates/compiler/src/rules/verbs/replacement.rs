//! CR 611.2a, 614.1a: replacement effects a resolving spell or ability
//! creates. What each says is read as a static ability's is
//! ([`stated_replacement`]); a move that ends in exile is read here.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::rules::statics::{Replacing, stated_replacement, uncast_entry, with_body};
use kir::{EventRecipients, Replacement, ReplacementUses, Scope, ZoneExpr};

/// The subjects proved for an exile-on-move replacement (CR 614.1a).
pub(crate) enum MoveExile<'a> {
    CastSpell,
    /// One permanent named as the effect is created.
    Named(&'a ast::ObjectRef),
    /// Every object that matches as it would move.
    Matching(&'a ast::ObjectFilter),
    DealtThisWay(&'a ast::ObjectFilter),
    /// Every object that matches as it would enter without having been cast.
    Entering(&'a ast::ObjectFilter),
}

pub(crate) fn move_exile(
    effect: &ast::EffectCreateReplacement,
) -> Result<MoveExile<'_>, &'static str> {
    let (replacement, duration) = plain(effect).ok_or("replacement")?;
    move_replaced(replacement, duration)
}

/// [`move_exile`] of the replacement itself, which a static ability may state.
pub(crate) fn move_replaced<'a>(
    replacement: &'a ast::ReplacementInstruction,
    duration: Option<&ast::Duration>,
) -> Result<MoveExile<'a>, &'static str> {
    use ast::ObjectRelationZoneChangeFrom as From;
    use ast::ZoneRefOwner as Owner;
    let ast::ReplacementInstruction {
        event,
        occurrence,
        condition,
        optional,
        replace,
    } = replacement;
    let ast::ReplacementEvent::MoveZone(event) = &**event else {
        return Err("replacement");
    };
    let ast::ReplacementEventMoveZone {
        what,
        from,
        to,
        not_controlled_by_before,
        resolving,
    } = &**event;
    let ast::ReplacementInstructionReplace::Effects(replace) = &**replace else {
        return Err("replacement");
    };
    let exile_it = matches!(replace.effects.as_slice(), [sentence]
        if sentence.condition.is_none()
            && sentence.condition_kind.is_none()
            && sentence.condition_position.is_none()
            && sentence.otherwise.is_none()
            && matches!(sentence.steps.as_slice(), [ast::Effect::Exile(exile)]
                if exile.optional.is_none()
                    && exile.decided_by.is_none()
                    && exile.starting_with.is_none()
                    && exile.for_each.is_none()
                    && exile.for_each_beyond.is_none()
                    && exile.for_each_vote.is_none()
                    && exile.duration.is_none()
                    && exile.from.is_none()
                    && exile.who.is_none()
                    && exile.face_down.is_none()
                    && exile.counters.is_none()
                    && exile.pile.is_none()
                    && matches!(&*exile.what, ast::ObjectRef::ReplacementEventObject(object)
                        if object.role == ast::ObjectRefReplacementEventObjectRole::Affected)));
    if *occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || optional.is_some()
        || not_controlled_by_before.is_some()
        || resolving.is_some()
        || !exile_it
    {
        return Err("replacement");
    }
    let one = |f: &ast::ObjectRefFilter| {
        crate::operands::fixed_count(&f.count) == Some(1)
            && f.up_to.is_none()
            && f.group_constraints.is_none()
            && f.random.is_none()
    };
    if condition.is_some() {
        return match &**what {
            ast::ObjectRef::Filter(f) if one(f) && uncast_entry(replacement, event) => {
                Ok(MoveExile::Entering(&f.filter))
            }
            _ => Err("condition"),
        };
    }
    let to = to.as_deref();
    if to.is_some_and(|to| {
        to.zone != ast::Zone::Graveyard || to.position.is_some() || to.depth.is_some()
    }) {
        return Err("move_destination");
    }
    let owner = to.and_then(|to| to.owner.as_deref());
    if from.is_none()
        && to.is_some()
        && duration.is_none()
        && matches!(owner, None | Some(Owner::Your | Owner::Any))
        && play_card::is_cast_spell(what)
    {
        return Ok(MoveExile::CastSpell);
    }
    match from.as_deref() {
        // CR 404.2: "put into your graveyard from anywhere".
        Some(From::Anywhere) => {
            return match &**what {
                ast::ObjectRef::Filter(f)
                    if one(f)
                        && to.is_some()
                        && matches!(owner, None | Some(Owner::Your | Owner::Any)) =>
                {
                    Ok(MoveExile::Matching(&f.filter))
                }
                _ => Err("move_subject"),
            };
        }
        Some(From::ZoneRef(zone))
            if zone.zone == ast::Zone::Battlefield
                && zone.position.is_none()
                && zone.depth.is_none()
                && zone.owner.is_none()
                && owner.is_none() => {}
        _ => return Err("move_zones"),
    }
    match &**what {
        ast::ObjectRef::That(that) if that.plural.is_none() => Ok(MoveExile::Named(what)),
        ast::ObjectRef::It(_) => Ok(MoveExile::Named(what)),
        ast::ObjectRef::Filter(f) if one(f) => match f.filter.happened {
            None => Ok(MoveExile::Matching(&f.filter)),
            Some(_) => referent::dealt_this_way(&f.filter)
                .map(MoveExile::DealtThisWay)
                .ok_or("move_subject:damage_result"),
        },
        _ => Err("move_subject"),
    }
}

/// What an unqualified instruction to create a replacement effect creates.
fn plain(
    effect: &ast::EffectCreateReplacement,
) -> Option<(&ast::ReplacementInstruction, Option<&ast::Duration>)> {
    let ast::EffectCreateReplacement {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration,
        replacement,
    } = effect
    else {
        return None;
    };
    Some((replacement, duration.as_deref()))
}

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectCreateReplacement,
) -> Result<Instruction, Failure> {
    let reject = |code: &str| step("create-replacement", code);
    let (replacement, duration) = plain(effect).ok_or_else(|| reject("replacement"))?;
    if let ast::ReplacementEvent::MoveZone(event) = &*replacement.event {
        return lower_move(cx, effect, event);
    }
    let until = duration
        .and_then(|duration| continuous::until(cx, Some(duration), None))
        .ok_or_else(|| reject("duration"))?;
    if replacement.condition.is_some() {
        return Err(reject("condition"));
    }
    let replacement = stated_replacement(replacement, cx)?;
    Ok(cx.act(Verb::InstallReplacement { replacement, until }))
}

fn lower_move(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectCreateReplacement,
    event: &ast::ReplacementEventMoveZone,
) -> Result<Instruction, Failure> {
    use ast::ObjectRelationZoneChangeFrom::Anywhere;
    use ast::ZoneRefOwner::Your;
    let reject = |code: &str| step("create-replacement", code);
    let subject = move_exile(effect).map_err(reject)?;
    let mut cause = None;
    let object = match subject {
        MoveExile::CastSpell => return play_card::exile_cast_spells(cx),
        MoveExile::Matching(filter) => {
            let thing = match filter.cls {
                Some(ast::ObjectFilterCls::Card) => Thing::Card(None),
                _ => Thing::Permanent,
            };
            let mut at = Printed::rule();
            let mut filter = describe(filter, thing, &mut at)?;
            // CR 111.1, 111.7: a token is no card.
            if matches!(event.from.as_deref(), Some(Anywhere)) {
                filter.0.push(Atom::isnt(Atom::Token));
            }
            Scope::matching(filter)
        }
        MoveExile::Entering(filter) => {
            cause = Some(kir::MoveCause::NotCast);
            Scope::matching(move_subject(filter, false).ok_or_else(|| reject("move_subject"))?)
        }
        MoveExile::DealtThisWay(filter) => {
            Scope::matching(card_result::among_this_way(cx, filter)?)
        }
        // CR 400.7, 608.2c: the permanent an earlier instruction put onto
        // the battlefield, or one the text already named.
        MoveExile::Named(what) => {
            let object = referent::permanent(cx, what)?;
            let any_target = |slot| {
                (cx.program.targets.iter().filter(|spec| spec.slot == slot))
                    .any(|spec| spec.things.len() > 1)
            };
            match (object, what) {
                // CR 115.4: "any target" is "that creature" only while it is
                // a creature.
                (Ref::Target { slot, .. }, ast::ObjectRef::That(that)) if any_target(slot) => {
                    let mut is = describe(&that.filter, Thing::Permanent, &mut Printed::rule())?;
                    is.0.insert(0, Atom::Is { object });
                    Scope::matching(is)
                }
                _ => Scope::one(object),
            }
        }
    };
    let (from, to) = match cause {
        Some(_) => (None, Some(ZoneExpr::Battlefield)),
        None => (
            match event.from.as_deref() {
                Some(Anywhere) => None,
                _ => Some(ZoneExpr::Battlefield),
            },
            event.to.as_deref().map(|to| match to.owner.as_deref() {
                Some(Your) => ZoneExpr::Graveyard {
                    of: PlayerExpr::static_controller(),
                },
                _ => ZoneExpr::Graveyards,
            }),
        ),
    };
    let until = continuous::until(cx, effect.duration.as_deref(), None)
        .ok_or_else(|| reject("move_duration"))?;
    Ok(cx.act(Verb::InstallReplacement {
        replacement: Replacement::each(
            kir::ReplacedEvent::Move {
                object,
                from,
                to,
                cause,
            },
            kir::EventChange::Destination {
                to: Destination::exile(),
                reveal: false,
            },
        ),
        until,
    }))
}

/// CR 611.2c: an instruction's effect names its players and objects as it is
/// created.
impl Replacing for StepCx<'_> {
    fn uses(
        &self,
        occurrence: ast::EffectCreateDelayedTriggerOccurrence,
    ) -> Option<ReplacementUses> {
        Some(prevention::each_or_next(occurrence))
    }

    fn dealer(&mut self, by: &ast::DamagePreventionBy) -> Result<Scope, Failure> {
        prevention::source(self, by)
    }

    fn destination(&mut self, to: &ast::ConditionTargetsTarget) -> Result<kir::Ref, Failure> {
        match to {
            ast::ConditionTargetsTarget::PlayerRef(who)
                if matches!(**who, ast::PlayerRef::You(_)) =>
            {
                Ok(kir::Ref::controller(self.context))
            }
            ast::ConditionTargetsTarget::ObjectRef(what) => {
                match prevention::any_target(self, what)? {
                    Some(slot) => Ok(kir::Ref::Target { slot, member: None }),
                    None => prevention::object(self, what),
                }
            }
            _ => Err(step("redirect-damage", "destination")),
        }
    }

    fn people(&mut self) -> Box<dyn crate::operands::Place + '_> {
        Box::new(self.at(None))
    }

    fn one(&mut self, what: &ast::ObjectRef) -> Result<Scope, Failure> {
        prevention::object(self, what).map(Scope::one)
    }

    /// CR 609.7b: a description is checked as the damage would be dealt, so
    /// its "you" is the effect's own controller. Whose the things are is
    /// known as the effect is created.
    fn place(&mut self, filter: &ast::ObjectFilter) -> Box<dyn crate::operands::Place + '_> {
        let whose = filter.controlled_by.is_some()
            || filter.control == Some(ast::ObjectFilterControl::ThatPlayer);
        match whose {
            true => Box::new(self.at(None)),
            false => Box::new(Printed::rule().lasting_if(false)),
        }
    }

    fn announced(&mut self, to: &ast::ObjectRef) -> Result<Option<EventRecipients>, Failure> {
        let slot = match to {
            ast::ObjectRef::Target(target) => {
                let player =
                    target.filter.or_player.is_some() || target.filter.or_opponent.is_some();
                let requirement = match player {
                    true => TargetRequirement::DamageRecipient,
                    false => TargetRequirement::Permanent,
                };
                Some(printed_target(self, to, requirement)?)
            }
            to => prevention::any_target(self, to)?,
        };
        Ok(slot.map(|slot| EventRecipients::target(slot, &self.program.targets[slot as usize])))
    }

    fn body(
        &self,
        replacement: Replacement,
        sentences: &[ast::Sentence],
    ) -> Result<Replacement, Failure> {
        // CR 615.5: with_body also reads "if damage is prevented this way".
        if !matches!(replacement.change, kir::EventChange::Prevent { .. }) {
            crate::rules::statics::plain_steps(sentences)
                .ok_or_else(|| step("create-replacement", "control"))?;
        }
        with_body(
            replacement,
            sentences,
            self.source_block,
            self.vars,
            self.spell_source,
        )
    }
}
