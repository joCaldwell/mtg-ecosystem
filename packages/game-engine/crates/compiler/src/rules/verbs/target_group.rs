//! Counted target occurrences: "two target creatures", "up to three target
//! cards from your graveyard" (CR 115.1d, 115.3, 601.2c, 608.2b).
//!
//! One printed occurrence announces one target group: its number of distinct
//! picks, and one domain and filter. A simultaneous action uses the set of
//! legal picks. A step reading its own pick instead gets one leaf per pick.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Child modules:
//! - `counted`: any number of targets, divided or not, and acting on a whole group.
//! - `per_player`: one target for each player.

mod counted;
mod per_player;

pub(super) use counted::lower;
pub(super) use per_player::per_player;

use super::*;

/// The one object operand of a step that may hold a counted occurrence.
/// Up-to tap and untap bind their exact filter in the tap lowerer.
pub(super) fn field(step: &mut ast::Effect) -> Option<&mut ast::ObjectRef> {
    Some(match step {
        ast::Effect::Destroy(destroy) => &mut destroy.what,
        ast::Effect::Pump(pump) => &mut pump.what,
        ast::Effect::SwitchPt(switch) => &mut switch.what,
        ast::Effect::GainAbilities(grant) => match grant.what.as_mut() {
            ast::EffectGainAbilitiesWhat::ObjectRef(what) => what,
            ast::EffectGainAbilitiesWhat::Recipient(_) => return None,
        },
        ast::Effect::Regenerate(regenerate) => &mut regenerate.what,
        ast::Effect::Variant104(tap) => &mut tap.what,
        ast::Effect::Variant37(phase) if phase.effect == ast::EffectVariant37Effect::PhaseOut => {
            &mut phase.what
        }
        ast::Effect::RemoveFromCombat(removal) => &mut removal.what,
        ast::Effect::PutCounters(counters) => &mut counters.on,
        ast::Effect::DoubleCounters(d)
            if matches!(&*d.counter, ast::EffectDoubleCountersCounter::EachKind)
                && matches!(&*d.on, ast::ObjectRef::Target(t) if t.up_to.is_none()
                    && matches!(&*t.count, ast::Amount::Chosen(n) if n.minimum == 0 && n.maximum.is_none())) =>
        {
            &mut d.on
        }
        ast::Effect::DistributeCounters(d) if plain_distribution(d) => &mut d.among,
        ast::Effect::Exile(exile) => &mut exile.what,
        ast::Effect::ReturnToHand(movement) => &mut movement.what,
        ast::Effect::MoveZone(movement) => &mut movement.what,
        ast::Effect::ShuffleIntoLibrary(action)
            if matches!(&*action.who, ast::PlayerRef::You(_)) =>
        {
            match action.what.as_mut_slice() {
                [what] => what,
                _ => return None,
            }
        }
        ast::Effect::Damage(damage) => match damage.to.as_mut() {
            ast::DamageTarget::Object(to) => &mut to.r#ref,
            ast::DamageTarget::Divided(to) if to.evenly.is_none() => &mut to.among,
            _ => return None,
        },
        ast::Effect::Cant(cant) => &mut cant.what,
        ast::Effect::Detain(detain) => &mut detain.what,
        ast::Effect::Become(becoming) => &mut becoming.what,
        ast::Effect::GainControl(control) => &mut control.what,
        ast::Effect::ExchangeControl(exchange) => match exchange.what.as_mut_slice() {
            [what] => what,
            _ => return None,
        },
        ast::Effect::ModifyCharacteristics(modify) => &mut modify.what,
        _ => return None,
    })
}

/// An operand's printed target count, its "up to" and its selection
/// identity. CR 115.4: "N targets" announces N any-target occurrences.
pub(super) fn printed_count(
    field: &ast::ObjectRef,
) -> Option<(&ast::Amount, Option<bool>, &Option<String>)> {
    match field {
        ast::ObjectRef::Target(target) => {
            Some((&*target.count, target.up_to, &target.selection_id))
        }
        ast::ObjectRef::AnyTarget(target)
            if target.other.is_none()
                && target.random.is_none()
                && target.chosen_by.is_none()
                && target.excluding.is_none() =>
        {
            Some((target.count.as_deref()?, target.up_to, &target.selection_id))
        }
        _ => None,
    }
}

/// CR 601.2d: the total a "divided as you choose" damage step or a counter
/// distribution divides.
pub(super) fn divided_total(step: &ast::Effect) -> Option<&ast::Amount> {
    match step {
        ast::Effect::Damage(damage) if matches!(&*damage.to, ast::DamageTarget::Divided(to) if to.evenly.is_none()) => {
            Some(&damage.amount)
        }
        ast::Effect::DistributeCounters(d)
            if plain_distribution(d) && matches!(&*d.among, ast::ObjectRef::Target(_)) =>
        {
            Some(&d.count)
        }
        _ => None,
    }
}

/// CR 601.2d: "distribute N counters among ... target ..." with none of
/// the optional, chooser, starting, per-count or duration riders.
pub(crate) fn plain_distribution(d: &ast::EffectDistributeCounters) -> bool {
    d.optional.is_none() && unqualified_distribution(d)
}

/// A distribution with no riders beyond a printed "you may" (CR 608.2d).
pub(crate) fn unqualified_distribution(d: &ast::EffectDistributeCounters) -> bool {
    d.decided_by.is_none()
        && d.starting_with.is_none()
        && d.for_each.is_none()
        && d.for_each_beyond.is_none()
        && d.for_each_vote.is_none()
        && d.duration.is_none()
}

/// CR 601.2d: a member of a counter division is one counter put on its
/// one target; its amount becomes the slot's announced share.
fn distributed_member(step: &mut ast::Effect) {
    let ast::Effect::DistributeCounters(d) = step else {
        return;
    };
    *step = ast::Effect::PutCounters(Box::new(ast::EffectPutCounters {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        counter: d.counter.clone(),
        count: Box::new(ast::Amount::Fixed(Box::new(ast::AmountFixed { value: 1 }))),
        on: d.among.clone(),
        who: None,
        up_to: None,
        max_total: None,
    }));
}

/// CR 601.2b-c: the number of any targets a declaration announces from what
/// was paid ("any target, then another target for each time this spell was
/// kicked"), one being printed.
pub(super) fn paid_count(object: &ast::ObjectRef) -> Option<&ast::Amount> {
    match printed_count(object)? {
        (count @ ast::Amount::Plus(_), None, _)
            if matches!(object, ast::ObjectRef::AnyTarget(_)) =>
        {
            Some(count)
        }
        _ => None,
    }
}

/// Rewrite the operand as the occurrence's one-target form.
fn single(field: &mut ast::ObjectRef) {
    let one = || Box::new(ast::Amount::Fixed(Box::new(ast::AmountFixed { value: 1 })));
    match field {
        ast::ObjectRef::Target(target) => {
            target.up_to = None;
            target.count = one();
        }
        ast::ObjectRef::AnyTarget(target) => {
            target.up_to = None;
            target.count = None;
        }
        _ => {}
    }
}

/// CR 115.4, 601.2d: a member of a damage group is dealt damage as its
/// one-target form: one any target, or one target object.
fn single_recipient(step: &mut ast::Effect) {
    let ast::Effect::Damage(damage) = step else {
        return;
    };
    let among = match damage.to.as_ref() {
        ast::DamageTarget::Divided(to) => &*to.among,
        ast::DamageTarget::Object(to) => &*to.r#ref,
        _ => return,
    };
    *damage.to = match among {
        ast::ObjectRef::AnyTarget(target) => {
            ast::DamageTarget::AnyTarget(Box::new(ast::DamageTargetAnyTarget {
                random: None,
                selection_id: target.selection_id.clone(),
            }))
        }
        among => ast::DamageTarget::Object(Box::new(ast::DamageTargetObject {
            r#ref: Box::new(among.clone()),
        })),
    };
}

/// The step for one of its occurrence's targets.
fn one_member(step: &ast::Effect) -> crate::references::Copied<ast::Effect> {
    // CR 608.2d: the choice belongs to the whole instruction.
    let (_, mut copy) = step.take_offer();
    if let Some(object) = field(&mut copy) {
        single(object);
    }
    single_recipient(&mut copy);
    distributed_member(&mut copy);
    crate::references::copied(step, copy)
}
