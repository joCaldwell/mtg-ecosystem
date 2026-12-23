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

/// CR 115.3, 601.2b-c: one selection uses the announced X or the eligible
/// object set. Admitted are audited simultaneous battlefield actions and a
/// lasting change of every legal member (CR 608.2b, 611.2c), whatever the
/// same sentence's single-target form lowers to.
fn variable_batch(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
) -> Result<Option<Vec<Instruction>>, Failure> {
    use kir::VariableTargetCount::*;
    if verb_kind(step).is_none() {
        return Ok(None);
    }
    let original = step;
    let mut step = step.clone();
    let Some(target) = field(&mut step).cloned() else {
        return Ok(None);
    };
    let Some((count, up_to, selection)) = printed_count(&target) else {
        return Ok(None);
    };
    // CR 601.2c, 115.6: the slot is optional when the occurrence may be
    // empty ("any number", "up to X"); "one or more" needs one. An X the
    // sentence binds is not announced: "up to X" reads it once, as the
    // targets are announced; an exact bound X stays refused.
    let computed = cx.x.is_some();
    let (variable, optional) = match (count, up_to) {
        (ast::Amount::X(_), _) if computed && up_to != Some(true) => {
            return Err(unsupported("bindings", "bound X as a target count"));
        }
        // The declaration read this count into the program.
        _ if paid_count(&target).is_some() => match cx.program.variable_target_count.take() {
            Some(count @ Computed { .. }) => (count, false),
            _ => return Ok(None),
        },
        (ast::Amount::X(_), Some(true)) if computed => (Any, true),
        (ast::Amount::X(_), None) => (X, false),
        (ast::Amount::X(_), Some(true)) => (X, true),
        (ast::Amount::Chosen(count), None) if count.maximum.is_none() && count.minimum <= 1 => {
            (Any, count.minimum == 0)
        }
        _ => return Ok(None),
    };
    if !cx.program.targets.is_empty() {
        return Ok(None);
    }
    let Some(selection) = selection.clone() else {
        return Ok(None);
    };
    let variable = match count {
        ast::Amount::X(_) if computed => Computed {
            count: cx.bound_x().ok_or_else(|| operand("target", "count"))?,
        },
        _ => variable,
    };
    member(
        field(&mut step).ok_or_else(|| operand("target", "count"))?,
        &Group {
            count: 1,
            required: 1,
            selection,
        },
        0,
    )?;
    if any_target_damage(original) {
        single_recipient(&mut step);
    }
    let step = crate::references::copied(original, step);
    let leaf = lower_step(cx, &step)?;
    let instruction = occurrence(cx, original, leaf, false)?;
    let [slot] = cx.program.targets.as_mut_slice() else {
        return Err(operand("target", "count"));
    };
    slot.announcement.optional = optional;
    cx.program.variable_target_count = Some(variable);
    Ok(Some(vec![instruction]))
}

/// "[from] that player's graveyard".
fn their_graveyard(
    zone: ast::Zone,
    owner: Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>,
) -> bool {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    zone == ast::Zone::Graveyard && owner == Some(&Owner::ThatPlayer)
}

/// CR 601.2c: "for each opponent, [act on] up to one target [object]
/// that player controls" or "[card] from that player's graveyard"
/// announces one optional pick per member of
/// `players` (opponents or each player), each pick's filter reading its
/// own player ([`Ref::PickPlayer`]). The step is then performed once over
/// the legal picks, as any variable occurrence is. `None` when the step's
/// operand is not such a pick.
pub(super) fn per_player(
    cx: &mut StepCx<'_>,
    path: &str,
    players: &PlayerExpr,
    step: &ast::Effect,
) -> Result<Option<Instruction>, Failure> {
    let mut probe = step.clone();
    let mut graveyard = false;
    let slot = match &mut probe {
        ast::Effect::ExileUntil(exile) => match exile.what.as_mut_slice() {
            [what] => Some(what),
            _ => None,
        },
        ast::Effect::PlayCard(play) => {
            graveyard = matches!(play.instruction.from.as_deref(),
                Some(ast::CardPlayInstructionFrom::ZoneRef(zone)) if their_graveyard(zone.zone, zone.owner.as_deref()));
            Some(&mut *play.instruction.what)
        }
        step => field(step),
    };
    let Some(ast::ObjectRef::Target(target)) = slot else {
        return Ok(None);
    };
    graveyard |= target
        .filter
        .zone
        .as_deref()
        .is_some_and(|zone| their_graveyard(zone.zone, zone.owner.as_deref()));
    if target.filter.control != Some(ast::ObjectFilterControl::ThatPlayer)
        && target.filter.controlled_by.is_none()
        && !graveyard
    {
        return Ok(None);
    }
    match (&*target.count, target.up_to) {
        (ast::Amount::Fixed(one), Some(true)) if one.value == 1 => {}
        (ast::Amount::Fixed(one), None) if one.value == 1 => {
            return Err(operand("target_count", "per_player:required"));
        }
        _ => return Err(operand("target_count", "per_player:count")),
    }
    if *players != PlayerExpr::opponents(cx.context) && *players != PlayerExpr::EachPlayer {
        return Err(operand("target_count", "per_player:players"));
    }
    if !cx.program.targets.is_empty() {
        return Err(operand("target_count", "per_player:shared_announcement"));
    }
    let entry = reanimation(step);
    let member = cx.vars.bind_named(path);
    let outer = cx.pick_player.replace(member.id());
    let leaf = lower_step(cx, entry.as_deref().unwrap_or(step));
    cx.pick_player = outer;
    drop(member);
    let instruction = match entry {
        Some(_) => chosen_entry(cx, &leaf?)?,
        None => occurrence(cx, step, leaf?, true)?,
    };
    let [slot] = cx.program.targets.as_mut_slice() else {
        return Err(operand("target_count", "per_player:slots"));
    };
    let picked = slot
        .filter
        .as_ref()
        .and_then(|filter| filter.predicate.as_ref())
        .is_some_and(|pred| pred.0.contains(&slot.domain.pick_atom()));
    if !picked {
        return Err(operand("target_count", "per_player:pick_unbound"));
    }
    slot.announcement.optional = true;
    cx.program.variable_target_count = Some(kir::VariableTargetCount::PerPlayer {
        players: players.clone(),
    });
    Ok(Some(instruction))
}

/// "You may put [the pick] onto the battlefield", without its "may".
fn reanimation(step: &ast::Effect) -> Option<crate::references::Copied<ast::Effect>> {
    let mut copy = step.clone();
    let ast::Effect::MoveZone(entry) = &mut copy else {
        return None;
    };
    if entry.to.zone != ast::Zone::Battlefield || entry.decided_by.is_some() {
        return None;
    }
    entry.optional.take()?;
    Some(crate::references::copied(step, copy))
}

/// CR 608.2d, 608.2f: a "may" printed for each player's pick is one choice
/// per legal pick. You choose any number of them, and the chosen cards
/// enter together.
fn chosen_entry(cx: &mut StepCx<'_>, leaf: &Instruction) -> Result<Instruction, Failure> {
    let Some(Verb::Move { what, to }) = leaf.verb() else {
        return Err(operand("target_count", "per_player:optional"));
    };
    if *what != SetExpr::target(0) {
        return Err(operand("target_count", "per_player:optional"));
    }
    let picks = SetExpr::Targets { slots: vec![0] };
    let chosen = cx.vars.bind();
    let node = kir::Node::Choose {
        var: chosen.id(),
        chooser: kir::ChoiceBy::Decision {
            player: PlayerExpr::you(cx.context),
        },
        domain: kir::ChoiceDomain::Objects {
            set: picks.clone(),
            minimum: Amount::fixed(0),
            maximum: Amount::Count { set: picks },
        },
        body: Box::new(kir::Node::Do(Verb::Move {
            what: SetExpr::Pool {
                pool: Ref::BoundVar { id: chosen.id() },
            },
            to: to.clone(),
        })),
    };
    if !cx.program.whole_target_set(&node) {
        return Err(operand("target_count", "per_player:optional"));
    }
    Ok(Instruction::Kernel {
        node,
        source_block: cx.source_block,
    })
}

/// The verb of a single-target leaf over the legal members of the sole
/// occurrence: a linked exile, one damage event (CR 120.3, 608.2b), or free
/// casts made one at a time in the caster's order (CR 608.2g).
fn member_batch(cx: &StepCx<'_>, leaf: &Instruction) -> Option<Instruction> {
    let one = kir::Ref::Target { slot: 0 };
    let verb = match leaf.verb()? {
        Verb::Move {
            what,
            to: to @ Destination::ExileUntilSourceLeaves,
        } if *what == SetExpr::target(0) => Verb::Move {
            what: SetExpr::Targets { slots: vec![0] },
            to: to.clone(),
        },
        Verb::Play {
            what,
            action,
            spell,
            cost,
            any_number: false,
            graveyard_exile,
        } if *what == SetExpr::target(0) => Verb::Play {
            what: SetExpr::Targets { slots: vec![0] },
            action: *action,
            spell: spell.clone(),
            cost: cost.clone(),
            any_number: true,
            graveyard_exile: *graveyard_exile,
        },
        Verb::Damage { source, hits } => match hits.as_slice() {
            [kir::DamageHit { to, amount }]
                if to.as_slice() == [kir::DamageTo::Ref { who: one }] =>
            {
                Verb::Damage {
                    source: *source,
                    hits: vec![kir::DamageHit {
                        to: vec![kir::DamageTo::Objects {
                            set: SetExpr::Targets { slots: vec![0] },
                        }],
                        amount: amount.clone(),
                    }],
                }
            }
            _ => return None,
        },
        _ => return None,
    };
    verb.batches_targets(1).then(|| cx.act(verb))
}

/// Whether a variable occurrence's step acts on its members at once
/// (`Some(true)`) or as one lasting change of each (`Some(false)`).
fn verb_kind(step: &ast::Effect) -> Option<bool> {
    let simultaneous = matches!(
        step,
        ast::Effect::Variant105(_)
            | ast::Effect::DoubleCounters(_)
            | ast::Effect::Destroy(_)
            | ast::Effect::Exile(_)
            | ast::Effect::ReturnToHand(_)
            | ast::Effect::ShuffleIntoLibrary(_)
            | ast::Effect::MoveZone(_)
            | ast::Effect::RemoveFromCombat(_)
    ) || any_target_damage(step)
        || matches!(step, ast::Effect::Variant37(phase)
        if phase.effect == ast::EffectVariant37Effect::PhaseOut);
    let lasting = matches!(
        step,
        ast::Effect::Pump(_)
            | ast::Effect::SwitchPt(_)
            | ast::Effect::GainAbilities(_)
            | ast::Effect::Become(_)
            | ast::Effect::ModifyCharacteristics(_)
            | ast::Effect::GainControl(_)
            | ast::Effect::Cant(_)
    );
    (simultaneous || lasting).then_some(simultaneous)
}

/// CR 115.4: damage to a counted "any target" occurrence.
fn any_target_damage(step: &ast::Effect) -> bool {
    damaged(step)
        .is_some_and(|to| matches!(to, ast::ObjectRef::AnyTarget(_)) && printed_count(to).is_some())
}

/// CR 601.2c: whether `step` is a variable batch over "up to X" targets,
/// which reads a sentence's bound X as its computed count.
pub(super) fn computed_count(step: &ast::Effect) -> bool {
    let mut step = step.clone();
    verb_kind(&step).is_some()
        && field(&mut step).is_some_and(|target| {
            matches!(
                printed_count(target),
                Some((ast::Amount::X(_), Some(true), _))
            )
        })
}

/// The variable occurrence's one instruction over its legal members. A
/// per-player occurrence also admits a linked exile (CR 610.3b, each
/// member linked to the source); it and an "any target" occurrence admit
/// damage, one event dealing the amount to each legal member (CR 120.3).
fn occurrence(
    cx: &StepCx<'_>,
    step: &ast::Effect,
    leaf: Instruction,
    per_player: bool,
) -> Result<Instruction, Failure> {
    if (per_player || any_target_damage(step))
        && let Some(instruction) = member_batch(cx, &leaf)
    {
        return Ok(instruction);
    }
    let simultaneous = verb_kind(step).ok_or_else(|| operand("target", "count"))?;
    if simultaneous {
        batch(cx, &[leaf])
            .filter(|Instruction::Kernel { node, .. }| cx.program.whole_target_set(node))
    } else {
        over_occurrence(leaf)
    }
    .ok_or_else(|| operand("target", "count"))
}

/// CR 608.2b, 611.2c: the single-target lasting change, read over every
/// legal member of the sole occurrence as one effect. A value chosen first
/// is chosen once for the whole set (CR 608.2d).
fn over_occurrence(leaf: Instruction) -> Option<Instruction> {
    let Instruction::Kernel {
        mut node,
        source_block,
    } = leaf;
    let verb = match &mut node {
        kir::Node::Do(verb) => verb,
        kir::Node::Choose {
            domain: kir::ChoiceDomain::Value { .. },
            body,
            ..
        } => match &mut **body {
            kir::Node::Do(verb) => verb,
            _ => return None,
        },
        _ => return None,
    };
    // CR 611.2c: a combat restriction restricts each member alone.
    let what = match verb {
        Verb::Continuous(kir::Lasting {
            hold: kir::Fixed { what, .. },
            ..
        })
        | Verb::SetCombatRules {
            affects: kir::CombatScope::Target { target: what },
            ..
        } => what,
        _ => return None,
    };
    if *what != SetExpr::target(0) {
        return None;
    }
    *what = SetExpr::Targets { slots: vec![0] };
    node.batches_targets(1)
        .then_some(Instruction::Kernel { node, source_block })
}

/// Lower one step whose operand is a counted occurrence, or `None` when it
/// is not one. The group is the program's only target occurrence; a later
/// step may name the same occurrence again (one selection identity).
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
) -> Result<Option<Vec<Instruction>>, Failure> {
    // CR 601.2d: a divided total is fixed when the division is announced,
    // and each of its targets receives at least one.
    let divided = match divided_total(step) {
        Some(None) => return Err(operand("target", "divided:total")),
        Some(Some(total)) if total > MAX_GROUP => {
            return Err(operand("target", format!("divided:{total}")));
        }
        divided => divided.flatten(),
    };
    let Some((group, steps)) = members(step) else {
        return variable_batch(cx, step);
    };
    // CR 608.2f, 603.2c: counters put on each of several targets are one
    // simultaneous placement event over the group's legal members.
    let counters = matches!(step, ast::Effect::PutCounters(_));
    if group.count > MAX_GROUP {
        return Err(operand(
            "target",
            format!("{}:{}", group.code(), group.count),
        ));
    }
    let identities: Vec<String> = (0..group.count).map(|i| group.identity(i)).collect();
    let rebound = cx
        .program
        .targets
        .iter()
        .map(|t| &t.selection_id)
        .eq(identities.iter());
    if !(cx.program.targets.is_empty()
        || rebound && cx.program.minimum_target_count() as u32 == group.required)
    {
        return Err(operand(
            "target",
            format!("{}:shared_announcement", group.code()),
        ));
    }
    for target in &mut cx.program.targets {
        target.announcement.optional = false;
    }
    // CR 701.35a: a detained member is two leaves, each on its own slot.
    // The leaves are emitted in runs of one per member (every combat half,
    // then every ban), so each run is one order-free action over the group.
    let mut runs: Vec<Vec<Instruction>> = vec![];
    for (index, member) in steps.iter().enumerate() {
        let instructions = match &**member {
            ast::Effect::Detain(detain) => {
                reads_only(member, &["what"])?;
                super::combat::detain(cx, &detain.what)?
            }
            _ => vec![lower_step(cx, member)?],
        };
        if index == 0 {
            runs.resize_with(instructions.len(), Vec::new);
        } else if instructions.len() != runs.len() {
            return Err(operand("target", format!("{}:leaf", group.code())));
        }
        // Each member reads exactly its own slot as independent leaves.
        for (run, instruction) in runs.iter_mut().zip(instructions) {
            let Instruction::Kernel { node, .. } = &instruction;
            if node.group_leaf_slot() != Some(index as u32)
                || cx.program.targets.len() <= index
                || cx.program.targets[index].selection_id != identities[index]
            {
                return Err(operand("target", format!("{}:leaf", group.code())));
            }
            run.push(instruction);
        }
    }
    if cx.program.targets.len() != group.count as usize || cx.program.target_group().is_none() {
        return Err(operand("target", format!("{}:shape", group.code())));
    }
    for (index, target) in cx.program.targets.iter_mut().enumerate() {
        target.announcement.optional = index as u32 >= group.required;
    }
    if counters {
        let out: Vec<Instruction> = runs.into_iter().flatten().collect();
        return Ok(Some(vec![placement(cx, &out)?]));
    }
    if let (Some(total), ast::Effect::DistributeCounters(_)) = (divided, step) {
        let out: Vec<Instruction> = runs.into_iter().flatten().collect();
        let verb = divide_counters(&out)?;
        if cx.program.division.is_some() {
            return Err(operand("target", "divided:shared"));
        }
        if !matches!(
            cx.program
                .targets
                .last()
                .and_then(mtg_contracts::TargetSpec::route),
            Some(kir::TargetRoute::Entity | kir::TargetRoute::Object)
        ) {
            return Err(operand("target", "divided:route"));
        }
        cx.program.division = Some(kir::Division {
            total: kir::Amount::fixed(i64::from(total)),
        });
        return Ok(Some(vec![cx.act(verb)]));
    }
    // CR 608.2f: each run is one action over the group when it batches.
    let batched: Option<Vec<Instruction>> = runs.iter().map(|run| batch(cx, run)).collect();
    // Damage dealt to the members apart would be one event per member
    // (CR 120.3).
    if matches!(step, ast::Effect::Damage(_)) && batched.is_none() && cx.context != Context::Spell {
        return Err(operand("target", format!("{}:damage_source", group.code())));
    }
    if let Some(total) = divided {
        let verb = divide(batched.as_deref(), group.count)
            .ok_or_else(|| operand("target", "divided:shape"))?;
        if cx.program.division.is_some() {
            return Err(operand("target", "divided:shared"));
        }
        // The division is announced for object and any-target slots only.
        if !matches!(
            cx.program
                .targets
                .last()
                .and_then(mtg_contracts::TargetSpec::route),
            Some(kir::TargetRoute::Entity | kir::TargetRoute::Object)
        ) {
            return Err(operand("target", "divided:route"));
        }
        cx.program.division = Some(kir::Division {
            total: kir::Amount::fixed(i64::from(total)),
        });
        return Ok(Some(vec![cx.act(verb)]));
    }
    if matches!(step, ast::Effect::Destroy(action) if action.optional.is_some())
        || matches!(step, ast::Effect::ExchangeControl(action) if action.optional.is_some())
    {
        let Some([Instruction::Kernel { node, source_block }]) =
            batched.and_then(|actions| <[Instruction; 1]>::try_from(actions).ok())
        else {
            return Err(operand("target", "optional_group"));
        };
        return Ok(Some(vec![Instruction::Kernel {
            node: kir::Node::Optional {
                chooser: PlayerExpr::you(cx.context),
                up_to: false,
                node: Box::new(node),
            },
            source_block,
        }]));
    }
    Ok(Some(
        batched.unwrap_or_else(|| runs.into_iter().flatten().collect()),
    ))
}

/// CR 601.2d, 608.2b: the group's one damage event with member `k` dealt
/// the share announced for slot `k`.
fn divide(batched: Option<&[Instruction]>, count: u32) -> Option<Verb> {
    let [instruction] = batched? else {
        return None;
    };
    let Verb::Damage { source, hits } = instruction.verb()? else {
        return None;
    };
    let verb = Verb::Damage {
        source: *source,
        hits: (0..count)
            .zip(hits)
            .map(|(slot, hit)| kir::DamageHit {
                to: hit.to.clone(),
                amount: kir::Amount::Var {
                    of: kir::Ref::DividedShare { slot },
                },
            })
            .collect(),
    };
    verb.batches_targets(count as usize).then_some(verb)
}

/// CR 601.2d, 608.2f: one placement event; slot `k`'s target gets the share
/// announced for slot `k`.
fn divide_counters(members: &[Instruction]) -> Result<Verb, Failure> {
    let mut parts = vec![];
    for (index, instruction) in members.iter().enumerate() {
        let Some(part) = instruction.verb().and_then(Verb::sole_counter_part) else {
            return Err(operand("target", "divided:counters:leaf"));
        };
        if part.on != SetExpr::target(index as u32) || part.amount != kir::Amount::fixed(1) {
            return Err(operand("target", "divided:counters:leaf"));
        }
        parts.push(kir::CounterPart {
            on: part.on.clone(),
            counter: part.counter.clone(),
            amount: kir::Amount::Var {
                of: kir::Ref::DividedShare { slot: index as u32 },
            },
        });
    }
    Ok(Verb::PutCounters { parts })
}

/// CR 608.2b, 608.2f: the per-member placements of one counted occurrence,
/// identical but for their slot, become one placement on every legal member.
fn placement(cx: &StepCx<'_>, members: &[Instruction]) -> Result<Instruction, Failure> {
    let mut shape = None;
    for (index, instruction) in members.iter().enumerate() {
        let Some(kir::CounterPart {
            on,
            counter,
            amount,
        }) = instruction.verb().and_then(Verb::sole_counter_part)
        else {
            return Err(operand("target", "group:counters:leaf"));
        };
        if *on != SetExpr::target(index as u32)
            || shape.is_some_and(|(c, a)| (c, a) != (counter, amount))
        {
            return Err(operand("target", "group:counters:leaf"));
        }
        shape = Some((counter, amount));
    }
    let (counter, amount) = shape.ok_or_else(|| operand("target", "group:counters:leaf"))?;
    Ok(Instruction::Kernel {
        node: kir::Node::Do(Verb::put_counters(
            SetExpr::Targets {
                slots: (0..members.len() as u32).collect(),
            },
            counter.clone(),
            amount.clone(),
        )),
        source_block: cx.source_block,
    })
}

/// CR 608.2f, 603.2c, 120.3, 613.7b: one instruction over several targets
/// affects every legal member at once, as one event or one effect with one
/// timestamp. Each leaf with its member erased must be the same action, and
/// the result must act on the whole group (`Verb::batches_targets`); a leaf
/// reading its own member stays a leaf.
fn batch(cx: &StepCx<'_>, leaves: &[Instruction]) -> Option<Instruction> {
    let graveyard = matches!(
        cx.program.targets[0].domain,
        TargetDomain::GraveyardCard { .. }
            | TargetDomain::OwnGraveyardCard
            | TargetDomain::OwnGraveyardCreatureCard
    );
    let any_target = cx.program.targets[0].domain == TargetDomain::AnyDamageTarget;
    if !graveyard
        && !any_target
        && !matches!(
            cx.program.targets[0].domain,
            TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
        )
    {
        return None;
    }
    let count = leaves.len();
    let what = || SetExpr::Targets {
        slots: (0..count as u32).collect(),
    };
    let effect = |leaf: &Instruction| match leaf.verb()? {
        verb if any_target && !matches!(verb, Verb::Damage { .. }) => None,
        Verb::Move {
            to: to @ Destination::Battlefield { .. },
            ..
        } if graveyard => Some(Verb::Move {
            what: what(),
            to: to.clone(),
        }),
        Verb::Move {
            to:
                to @ (Destination::Exile { .. }
                | Destination::OwnerHand
                | Destination::OwnerLibraryShuffled),
            ..
        } => Some(Verb::Move {
            what: what(),
            to: to.clone(),
        }),
        _ if graveyard => None,
        Verb::Tap { .. } => Some(Verb::Tap { what: what() }),
        Verb::Untap { .. } => Some(Verb::Untap { what: what() }),
        Verb::PhaseOut { .. } => Some(Verb::PhaseOut { what: what() }),
        Verb::ExchangeControl { .. } => Some(Verb::ExchangeControl { what: what() }),
        Verb::ClearStatus { status, .. } => Some(Verb::ClearStatus {
            what: what(),
            status: *status,
        }),
        // CR 701.10e, 608.2f: one placement across the legal targets.
        Verb::AddExistingCounters {
            players: None,
            amount,
            ..
        } if amount.reads_held_kind() => Some(Verb::AddExistingCounters {
            on: what(),
            players: None,
            amount: amount.clone(),
        }),
        Verb::Destroy {
            regeneration_forbidden: false,
            ..
        } => Some(Verb::Destroy {
            what: what(),
            regeneration_forbidden: false,
        }),
        // CR 120.3: one damage event dealing the amount to each member.
        Verb::Damage { source, hits } => match hits.as_slice() {
            [kir::DamageHit { amount, .. }] => Some(Verb::Damage {
                source: *source,
                hits: (0..count as u32)
                    .map(|slot| kir::DamageHit {
                        to: vec![kir::DamageTo::Ref {
                            who: kir::Ref::Target { slot },
                        }],
                        amount: amount.clone(),
                    })
                    .collect(),
            }),
            _ => None,
        },
        // CR 611.2c, 613.7b: one continuous effect over the legal members.
        verb @ Verb::Continuous(kir::Lasting {
            hold: kir::Fixed { until, .. },
            changes,
        }) if verb.uniform_continuous().is_some() => Some(Verb::Continuous(kir::Lasting {
            hold: kir::Fixed {
                what: what(),
                until: until.clone(),
            },
            changes: changes.clone(),
        })),
        Verb::SetCombatRules {
            affects: kir::CombatScope::Target { .. },
            rules,
            until,
        } => Some(Verb::SetCombatRules {
            affects: kir::CombatScope::Target { target: what() },
            rules: rules.clone(),
            until: until.clone(),
        }),
        _ => None,
    };
    let first = effect(leaves.first()?)?;
    (first.batches_targets(count)
        && leaves
            .iter()
            .skip(1)
            .all(|leaf| effect(leaf).as_ref() == Some(&first)))
    .then(|| cx.act(first))
}
