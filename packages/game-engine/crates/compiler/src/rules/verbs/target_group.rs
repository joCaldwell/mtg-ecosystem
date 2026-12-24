//! Counted target occurrences: "two target creatures", "up to three target
//! cards from your graveyard" (CR 115.1d, 115.3, 601.2c, 608.2b).
//!
//! One printed occurrence announces `count` distinct objects, or at least
//! `required` of them ("up to two": none; "one or two": one). It lowers to
//! `count` slots with one domain and filter, the required ones first; slot `k`
//! is the archive selection identity with `/k` appended for `k > 0`, the
//! shape `SpellProgram::target_group` recognizes. A variable occurrence
//! keeps one slot and records its cardinality on the program. A simultaneous
//! action uses the set of legal members. Order-free effects instead get one
//! independent leaf per slot, after proving each leaf acts only on its member.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Child modules:
//! - `counted`: fixed and divided counted-group lowering, counter placement, and batching.
//! - `variable`: variable-count ("X", "any number", paid-count) and per-player occurrences.

mod counted;
mod variable;

pub(super) use counted::lower;
pub(super) use variable::{computed_count, per_player};

use super::*;

/// The largest counted occurrence the reviewed group decision announces.
const MAX_GROUP: u32 = 7;

struct Group {
    count: u32,
    required: u32,
    selection: String,
}

impl Group {
    fn identity(&self, index: u32) -> String {
        if index == 0 {
            self.selection.clone()
        } else {
            format!("{}/{index}", self.selection)
        }
    }
    fn code(&self) -> &'static str {
        match self.required {
            0 => "up_to",
            r if r == self.count => "count",
            _ => "minimum",
        }
    }
}

/// The one object operand of a step that may hold a counted occurrence.
/// Up-to tap and untap bind their exact filter in the tap lowerer.
fn field(step: &mut ast::Effect) -> Option<&mut ast::ObjectRef> {
    Some(match step {
        ast::Effect::Destroy(destroy) => &mut destroy.what,
        ast::Effect::Pump(pump) => &mut pump.what,
        ast::Effect::SwitchPt(switch) => &mut switch.what,
        ast::Effect::GainAbilities(grant) => match grant.what.as_mut() {
            ast::EffectGainAbilitiesWhat::ObjectRef(what) => what,
            ast::EffectGainAbilitiesWhat::Recipient(_) => return None,
        },
        ast::Effect::Regenerate(regenerate) => &mut regenerate.what,
        ast::Effect::Variant105(tap) => &mut tap.what,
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

fn fixed(amount: &ast::Amount) -> Option<u32> {
    match amount {
        ast::Amount::Fixed(count) => u32::try_from(count.value).ok(),
        _ => None,
    }
}

/// An operand's printed target count, its "up to" and its selection
/// identity. CR 115.4: "N targets" announces N any-target occurrences.
fn printed_count(field: &ast::ObjectRef) -> Option<(&ast::Amount, Option<bool>, &Option<String>)> {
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

/// The counted occurrence an operand announces. `total` is a divided
/// amount's fixed total (CR 601.2d): each chosen target receives at least
/// one, so the occurrence names at most `total` targets, and "any number of
/// targets" is up to `total` of them. "Up to" and "any number of" allow zero
/// (CR 115.6); a printed minimum ("one, two, or three") stays.
fn group(field: &ast::ObjectRef, total: Option<u32>) -> Option<Group> {
    let (count, up_to, selection) = printed_count(field)?;
    // CR 601.2c: "one or two target creatures" announces one or two.
    let (count, required) = match (count, up_to) {
        (ast::Amount::Chosen(chosen), None) => {
            let count = match chosen.maximum.as_deref() {
                Some(maximum) => fixed(maximum)?,
                None => total?,
            };
            let required = u32::try_from(chosen.minimum).ok()?;
            (count, required)
        }
        (count, up_to) => {
            let count = fixed(count)?;
            (count, if up_to == Some(true) { 0 } else { count })
        }
    };
    let (count, required) = match total {
        // CR 601.2d binds each chosen target to at least one, not the count;
        // with zero chosen (CR 115.6) there is nothing to divide.
        Some(total) => (count.min(total), required),
        None => (count, required),
    };
    (count >= 2 && required <= count).then_some(Group {
        count,
        required,
        selection: selection.clone()?,
    })
}

/// CR 601.2d: the fixed total a "divided as you choose" damage step or a
/// counter distribution divides, `Some(None)` for a total that is not fixed, `None` for a step
/// that divides nothing.
fn divided_total(step: &ast::Effect) -> Option<Option<u32>> {
    match step {
        ast::Effect::Damage(damage) if matches!(&*damage.to, ast::DamageTarget::Divided(to) if to.evenly.is_none()) => {
            Some(fixed(&damage.amount))
        }
        ast::Effect::DistributeCounters(d)
            if plain_distribution(d) && matches!(&*d.among, ast::ObjectRef::Target(_)) =>
        {
            Some(fixed(&d.count))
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

/// CR 115.1d: a declared occurrence of a fixed number of objects.
pub(super) fn counted(object: &ast::ObjectRef) -> bool {
    group(object, None).is_some_and(|group| group.required == group.count)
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

/// Rewrite the operand as the occurrence's `index`th single target.
fn member(field: &mut ast::ObjectRef, group: &Group, index: u32) -> Result<(), Failure> {
    let one = || Box::new(ast::Amount::Fixed(Box::new(ast::AmountFixed { value: 1 })));
    match field {
        ast::ObjectRef::Target(target) => {
            target.up_to = None;
            target.count = one();
            target.selection_id = Some(group.identity(index));
        }
        ast::ObjectRef::AnyTarget(target) => {
            target.up_to = None;
            target.count = None;
            target.selection_id = Some(group.identity(index));
        }
        _ => return Err(operand("target", group.code())),
    }
    Ok(())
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

/// The occurrence a step's operand announces, with the step rewritten once
/// per announced object. `None` leaves the step to its own lowerer.
fn members(step: &ast::Effect) -> Option<(Group, Vec<crate::references::Copied<ast::Effect>>)> {
    let mut probe = step.clone();
    let group = group(&*field(&mut probe)?, divided_total(step).flatten())?;
    if group.required == 0 && matches!(step, ast::Effect::Variant105(_)) {
        return None;
    }
    let steps = (0..group.count)
        .map(|index| {
            let mut copy = step.clone();
            // CR 608.2d: the choice belongs to the whole instruction.
            match &mut copy {
                ast::Effect::Destroy(action) => action.optional = None,
                ast::Effect::ExchangeControl(action) => action.optional = None,
                _ => {}
            }
            member(field(&mut copy)?, &group, index).ok()?;
            single_recipient(&mut copy);
            distributed_member(&mut copy);
            Some(crate::references::copied(step, copy))
        })
        .collect::<Option<Vec<_>>>()?;
    Some((group, steps))
}
