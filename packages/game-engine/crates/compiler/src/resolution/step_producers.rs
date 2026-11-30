//! CR 608.2c, 701.20a, 701.23a: the account orders the printed steps. A
//! pronoun can name the nearest search, look or reveal of its kind, or a
//! remainder after the earlier selection from that pool. The typed steps
//! prove the kind of pool and the actual operand read from it.

use super::{
    BlockResolution, StepEntry, ast, root_sentences,
    vocabulary::{ResolvedRefStepResult, StepEntryEventAstEffect as StepKind, StepResultRole},
};

pub(super) fn proves_link(
    block: &BlockResolution,
    ability: &ast::Ability,
    consumer: &str,
    result: &ResolvedRefStepResult,
) -> bool {
    // The longest enclosing step is the member that owns the operand; a
    // sentence's condition ("If it's a permanent card, put it ...") is
    // read as its first step begins (CR 608.2c).
    let owner = match consumer.split_once("/condition/") {
        Some((sentence, _)) if !sentence.contains("/steps/") => format!("{sentence}/steps/0/"),
        _ => consumer.to_owned(),
    };
    let Some((own, (own_path, _))) = block
        .steps
        .iter()
        .map(step_entry)
        .enumerate()
        .filter(|(_, (path, _))| owner.strip_prefix(path).is_some_and(|p| p.starts_with('/')))
        .max_by_key(|(_, (path, _))| path.len())
    else {
        return false;
    };
    let before = &block.steps[..own];
    if result.role == StepResultRole::Remainder {
        return result.step == own_path && remainder(ability, before, own_path);
    }
    let producer = match result.role {
        StepResultRole::Selection => result.step.strip_suffix("/for"),
        StepResultRole::Objects => Some(result.step.as_str()),
        _ => None,
    };
    let Some(producer) = producer else {
        return false;
    };
    let kind = match (result.role, effect_at(ability, producer)) {
        (_, Some(ast::Effect::Search(_))) => StepKind::Search,
        (StepResultRole::Objects, Some(ast::Effect::LookAt(_))) => StepKind::LookAt,
        (StepResultRole::Objects, Some(ast::Effect::Reveal(reveal)))
            if matches!(reveal.what.as_ref(), ast::ObjectRef::LibraryCards(_)) =>
        {
            StepKind::Reveal
        }
        _ => return false,
    };
    before
        .iter()
        .map(step_entry)
        .rfind(|(_, tag)| *tag == kind)
        .map(|(path, _)| path)
        == Some(producer)
}

fn step_entry(entry: &StepEntry) -> (&str, StepKind) {
    match entry {
        StepEntry::Event(e) => (&e.path, e.ast_effect),
        StepEntry::Scope(s) => (&s.path, s.ast_effect),
    }
}

fn remainder(ability: &ast::Ability, before: &[StepEntry], own: &str) -> bool {
    // Only the latest public prefix can supply the pool. If a reveal has
    // no typed location in this proof, it could have supplied a newer pool.
    for (index, (path, kind)) in before.iter().map(step_entry).enumerate().rev() {
        if kind != StepKind::Reveal {
            continue;
        }
        let Some(ast::Effect::Reveal(reveal)) = effect_at(ability, path) else {
            break;
        };
        if matches!(reveal.what.as_ref(), ast::ObjectRef::LibraryCards(_)) {
            if before[index + 1..].iter().map(step_entry).any(|(path, _)| {
                effect_at(ability, path)
                    .and_then(object_operand)
                    .is_some_and(from_among)
            }) {
                return true;
            }
            break;
        }
    }
    // Otherwise the pool must come from an earlier direct sibling of this
    // member in the same simultaneous instruction.
    let Some((parent, _)) = own.rsplit_once("/steps/") else {
        return false;
    };
    matches!(
        effect_at(ability, parent),
        Some(ast::Effect::Simultaneous(_))
    ) && before.iter().map(step_entry).any(|(path, _)| {
        path.strip_prefix(parent)
            .and_then(|rest| rest.strip_prefix("/steps/"))
            .is_some_and(|rest| !rest.contains('/'))
            && matches!(
                effect_at(ability, path).and_then(object_operand),
                Some(ast::ObjectRef::FromPool(_))
            )
    })
}

fn from_among(object: &ast::ObjectRef) -> bool {
    let filter = match object {
        ast::ObjectRef::Filter(object) => &object.filter,
        ast::ObjectRef::All(object) => &object.filter,
        ast::ObjectRef::Each(object) => &object.filter,
        _ => return false,
    };
    matches!(filter.from_among.as_deref(), Some(ast::ObjectRef::Them(_)))
}

fn object_operand(effect: &ast::Effect) -> Option<&ast::ObjectRef> {
    match effect {
        ast::Effect::MoveZone(step) => Some(&step.what),
        ast::Effect::Reveal(step) => Some(&step.what),
        ast::Effect::Exile(step) => Some(&step.what),
        ast::Effect::ReturnToHand(step) => Some(&step.what),
        ast::Effect::Destroy(step) => Some(&step.what),
        ast::Effect::Sacrifice(step) => Some(&step.what),
        ast::Effect::Pump(step) => Some(&step.what),
        ast::Effect::ModifyCharacteristics(step) => Some(&step.what),
        ast::Effect::ChooseObject(step) => match step.what.as_ref() {
            ast::AmountCounterCountOn::ObjectRef(object) => Some(object),
            ast::AmountCounterCountOn::PlayerRef(_) => None,
        },
        ast::Effect::Discard(step) => match step.what.as_ref() {
            ast::CostDiscardWhat::ObjectRef(object) => Some(object),
            ast::CostDiscardWhat::Hand => None,
        },
        ast::Effect::GainAbilities(step) => match step.what.as_ref() {
            ast::EffectGainAbilitiesWhat::ObjectRef(object) => Some(object),
            ast::EffectGainAbilitiesWhat::Recipient(_) => None,
        },
        _ => None,
    }
}

fn index(segment: &str) -> Option<usize> {
    // The account uses the canonical decimal indices of JSON pointers.
    if segment.starts_with('+') || (segment.len() > 1 && segment.starts_with('0')) {
        return None;
    }
    segment.parse().ok()
}

fn sentence_step<'a>(
    effects: &'a [ast::Sentence],
    path: &mut std::str::Split<'_, char>,
) -> Option<&'a ast::Effect> {
    let sentence = effects.get(index(path.next()?)?)?;
    let steps = match path.next()? {
        "steps" => &sentence.steps,
        "otherwise" if path.next()? == "steps" => &sentence.otherwise.as_ref()?.steps,
        _ => return None,
    };
    steps.get(index(path.next()?)?)
}

/// Resolve a locator in the block's own effects. A structural path without
/// a typed projection supplies no evidence for the producer proof.
fn effect_at<'a>(ability: &'a ast::Ability, path: &str) -> Option<&'a ast::Effect> {
    let mut path = path.strip_prefix("/effects/")?.split('/');
    let mut effect = sentence_step(root_sentences(ability)?, &mut path)?;
    while let Some(field) = path.next() {
        effect = match (effect, field) {
            (ast::Effect::OptionalGroup(group), "steps") => {
                group.steps.get(index(path.next()?)?)?
            }
            (ast::Effect::Simultaneous(group), "steps") => group.steps.get(index(path.next()?)?)?,
            (ast::Effect::ForEach(group), "effects") => sentence_step(&group.effects, &mut path)?,
            (ast::Effect::CreateDelayedTrigger(trigger), "effects") => {
                sentence_step(&trigger.effects, &mut path)?
            }
            (ast::Effect::CreateReflexiveTrigger(trigger), "effects") => {
                sentence_step(&trigger.effects, &mut path)?
            }
            (ast::Effect::Modal(modal), "options") => {
                let option = modal.options.get(index(path.next()?)?)?;
                if path.next()? != "effects" {
                    return None;
                }
                sentence_step(&option.effects, &mut path)?
            }
            (ast::Effect::SelfReplacement(replacement), "original") => {
                match replacement.original.as_ref() {
                    ast::EffectSelfReplacementOriginal::Effect(effect) => effect,
                    ast::EffectSelfReplacementOriginal::InstructionSequence(group)
                        if path.next()? == "sequence" =>
                    {
                        sentence_step(&group.sequence, &mut path)?
                    }
                    _ => return None,
                }
            }
            (ast::Effect::SelfReplacement(replacement), "instead") => {
                match replacement.instead.as_ref() {
                    ast::EffectSelfReplacementInstead::Array(steps) => {
                        steps.get(index(path.next()?)?)?
                    }
                    ast::EffectSelfReplacementInstead::InstructionSequence(group)
                        if path.next()? == "sequence" =>
                    {
                        sentence_step(&group.sequence, &mut path)?
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    Some(effect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn fixture(raw: &str) -> (BlockResolution, Value) {
        let manifest = include_str!("../../../../tests/fixtures/archive-manifest-phase1-r5.json");
        let (compiled, trace) =
            crate::reference_trace::traced_record(|| crate::compile_frozen_witness(manifest, raw));
        assert!(matches!(compiled, crate::CompileResult::Lowered { .. }));
        let account = trace.proved_account.unwrap();
        let block = serde_json::from_value(account["faces"][0]["blocks"][0].clone()).unwrap();
        let row: Value = serde_json::from_str(raw).unwrap();
        (block, row["faces"][0]["result"]["abilities"][0].clone())
    }

    #[test]
    fn a_search_link_names_the_nearest_found_selection() {
        let raw = include_str!(
            "../../../../tests/fixtures/phase1-r5/4f2adfd0-c8ab-4bcc-ae55-cb0e798aec7f.json"
        ); // Time of Need
        let (mut block, mut ability) = fixture(raw);
        let mut result = ResolvedRefStepResult {
            step: "/effects/0/steps/0/for".into(),
            role: StepResultRole::Selection,
        };
        let proves = |block: &BlockResolution, ability: &Value, result: &ResolvedRefStepResult| {
            proves_link(
                block,
                &serde_json::from_value(ability.clone()).unwrap(),
                "/effects/0/steps/2/what",
                result,
            )
        };
        assert!(proves(&block, &ability, &result));

        // Another search in the same sentence now supplies the selection.
        let steps = ability["effects"][0]["steps"].as_array_mut().unwrap();
        steps[1] = steps[0].clone();
        let StepEntry::Event(search) = &block.steps[0] else {
            panic!("search must be an event");
        };
        let mut search = search.clone();
        search.path = "/effects/0/steps/1".into();
        block.steps[1] = StepEntry::Event(search);
        assert!(!proves(&block, &ability, &result));
        result.step = "/effects/0/steps/1/for".into();
        assert!(proves(&block, &ability, &result));
        result.step = "/effects/0/steps/1".into();
        assert!(!proves(&block, &ability, &result));
    }

    #[test]
    fn a_reveal_remainder_requires_a_typed_selection_from_its_prefix() {
        let raw = include_str!(
            "../../../../tests/fixtures/phase1-r5/a89ebf63-63c9-42cd-98b4-ec852cd9b0a8.json"
        ); // Grisly Salvage
        let (block, mut ability) = fixture(raw);
        let result = ResolvedRefStepResult {
            step: "/effects/2/steps/0".into(),
            role: StepResultRole::Remainder,
        };
        let proves = |ability: &Value| {
            proves_link(
                &block,
                &serde_json::from_value(ability.clone()).unwrap(),
                "/effects/2/steps/0/what",
                &result,
            )
        };
        assert!(proves(&ability));
        let filter = ability["effects"][1]["steps"][0]["what"]["filter"]
            .as_object_mut()
            .unwrap();
        assert!(filter.remove("fromAmong").is_some());
        assert!(!proves(&ability));
    }

    #[test]
    fn a_member_remainder_requires_the_earlier_sibling_pool() {
        let raw = include_str!(
            "../../../../tests/fixtures/phase1-r5/f6bd2902-7f8b-419e-bbc7-bcab0c1b7e01.json"
        ); // Impulse
        let (block, mut ability) = fixture(raw);
        let result = ResolvedRefStepResult {
            step: "/effects/1/steps/0/steps/1".into(),
            role: StepResultRole::Remainder,
        };
        let proves = |ability: &Value| {
            proves_link(
                &block,
                &serde_json::from_value(ability.clone()).unwrap(),
                "/effects/1/steps/0/steps/1/what",
                &result,
            )
        };
        assert!(proves(&ability));
        let siblings = ability["effects"][1]["steps"][0]["steps"]
            .as_array_mut()
            .unwrap();
        siblings.swap(0, 1);
        assert!(!proves(&ability));
    }
}
