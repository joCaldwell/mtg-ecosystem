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
        ast::ObjectRef::AnyTarget(target) => {
            Some((target.count.as_deref()?, target.up_to, &target.selection_id))
        }
        _ => None,
    }
}

/// CR 601.2d: the total a "divided as you choose" damage step or a counter
/// distribution divides.
fn divided_total(step: &ast::Effect) -> Option<&ast::Amount> {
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

/// CR 115.1d: a declared occurrence of a fixed number of objects.
pub(super) fn counted(object: &ast::ObjectRef) -> bool {
    printed_count(object).is_some_and(|(count, up_to, _)| {
        crate::operands::target_number(count, up_to, None)
            .is_ok_and(|number| number.is_several() && number.fixed().is_some_and(|(a, b)| a == b))
    })
}

/// "The chosen cards": the contextual result of the block's declaration,
/// with no description beyond "cards".
fn chosen(object: &ast::ObjectRef) -> bool {
    matches!(object, ast::ObjectRef::ChoiceResult(choice)
        if choice.which == ast::ObjectFilterChosenColorWhich::Chosen
            && super::card_result::bare_card_filter(&choice.filter))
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

/// The recipient a damage step names as an object: "each of [targets]".
fn damaged(step: &ast::Effect) -> Option<&ast::ObjectRef> {
    match step {
        ast::Effect::Damage(damage) => match &*damage.to {
            ast::DamageTarget::Object(to) => Some(&to.r#ref),
            _ => None,
        },
        _ => None,
    }
}

/// CR 608.2c: "each of them", which the block account resolves to the
/// occurrence `declared` announces.
fn each_declared(object: &ast::ObjectRef, declared: &ast::ObjectRef) -> bool {
    use crate::resolution::vocabulary::{RefEntry, ResolvedRef};
    let Some(them @ ast::ObjectRef::Them(_)) = crate::operands::each_of(object) else {
        return false;
    };
    let Some(RefEntry::Ref(named)) = crate::references::object(them).map(|them| them.entry) else {
        return false;
    };
    let ResolvedRef::Target(target) = &*named.r#ref else {
        return false;
    };
    printed_count(declared).is_some_and(|(_, _, selection)| {
        selection.is_some() && crate::references::selection_of(target.slot) == *selection
    })
}

/// Whether `step` acts on the declared occurrence: "the chosen cards", or
/// damage to "each of them".
fn acts_on_declared(step: &ast::Effect, declared: &ast::ObjectRef) -> bool {
    field(&mut step.clone()).is_some_and(|what| chosen(what))
        || damaged(step).is_some_and(|what| each_declared(what, declared))
}

/// One step of `sentence` acts on the declared occurrence.
pub(super) fn names_chosen(sentence: &ast::Sentence, declared: &ast::ObjectRef) -> bool {
    sentence
        .steps
        .iter()
        .filter(|step| acts_on_declared(step, declared))
        .count()
        == 1
}

/// CR 601.2c, 608.2b: the step acting on "the chosen cards", or on "each of
/// them", acts on the declared occurrence, which it announces.
pub(super) fn announce_chosen(
    sentence: &ast::Sentence,
    declared: &ast::ObjectRef,
) -> crate::references::Copied<Vec<ast::Sentence>> {
    let mut copy = sentence.clone();
    for (step, original) in copy.steps.iter_mut().zip(&sentence.steps) {
        if acts_on_declared(original, declared)
            && let Some(what) = field(step)
        {
            *what = declared.clone();
        }
    }
    crate::references::copied_sentences(std::slice::from_ref(sentence), vec![copy])
}
