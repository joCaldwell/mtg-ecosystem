//! CR 115.1, 202.3, 601.2c, 701.6: counter one announced stack object.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::StackTargetClass;

pub(super) fn lower(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let what = stack_reference(cx, what)?;
    Ok(cx.act(Verb::Counter { what }))
}

/// CR 201.5, 112.1, 115.1: a spell's self reference names its own
/// invocation; a cast-event antecedent names the spell in the event.
pub(super) fn stack_reference(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Ref, Failure> {
    if matches!(what, ast::ObjectRef::Target(_)) {
        return Ok(Ref::Target {
            slot: bind_stack_target(cx, what)?,
        });
    }
    if matches!(what, ast::ObjectRef::This(this) if this.noun == "spell")
        && cx.context == Context::Spell
    {
        return Ok(Ref::Source);
    }
    match referent::resolve(cx, what)? {
        Ref::EventObject {
            role: kir::EventObjectRole::CastSpell,
        } => Ok(Ref::EventStackObject),
        reference @ Ref::Target { slot }
            if cx
                .program
                .targets
                .get(slot as usize)
                .is_some_and(|target| matches!(target.domain, TargetDomain::Stack { .. })) =>
        {
            Ok(reference)
        }
        _ => Err(operand("stack-object", "unproved_reference")),
    }
}

pub(super) fn bind_stack_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<u32, Failure> {
    let occurrence = || step("counter", "target occurrence");
    let ast::ObjectRef::Target(target) = what else {
        return Err(occurrence());
    };
    let ast::ObjectRefTarget {
        filter,
        count,
        up_to: None,
        group_constraints: None,
        random: None,
        chosen_by: None,
        selection_id: Some(selection_id),
    } = &**target
    else {
        return Err(occurrence());
    };
    if fixed_count(count) != Some(1) {
        return Err(occurrence());
    }
    let domain = stack_domain(filter, &PlayerExpr::you(cx.context))?;
    bind_target(cx.program, cx.slots, selection_id, domain)
}

fn type_predicate(types: Vec<CardKind>) -> Option<Atom> {
    match types.as_slice() {
        [] => None,
        [kind] => Some(Atom::Type { kind: *kind }),
        _ => Some(Atom::AnyType { kinds: types }),
    }
}

// CR 113.1c, 115.1c–d: a lone ability filter and a list member name
// the same classes; a bare "ability" is activated or triggered. An ability
// member cannot carry a spell predicate.
fn ability_classes(filter: &ast::ObjectFilter) -> Option<Vec<StackTargetClass>> {
    use ast::{ObjectFilterAbilityKind, ObjectFilterCls};

    if !matches!(filter.cls, None | Some(ObjectFilterCls::Ability))
        || present_fields(filter)
            .iter()
            .any(|field| !["cls", "ability_kind"].contains(field))
    {
        return None;
    }
    match filter.ability_kind {
        Some(ObjectFilterAbilityKind::Activated) => Some(vec![StackTargetClass::ActivatedAbility]),
        Some(ObjectFilterAbilityKind::Triggered) => Some(vec![StackTargetClass::TriggeredAbility]),
        None if filter.cls.is_some() => Some(vec![
            StackTargetClass::ActivatedAbility,
            StackTargetClass::TriggeredAbility,
        ]),
        _ => None,
    }
}

// CR 112.1, 113.1c, 115.1: heterogeneous stack alternatives share one slot.
fn stack_domain(filter: &ast::ObjectFilter, you: &PlayerExpr) -> Result<TargetDomain, Failure> {
    use StackTargetClass::Spell;
    use ast::ObjectFilterCls;

    let invalid = || step("stack-target", "object classes or spell characteristics");
    let mut filter = filter.clone();
    // A lone `allOf` member is the filter; the count stays with it.
    if let Some([inner]) = filter.all_of.as_deref()
        && present_fields(&filter)
            .iter()
            .all(|field| ["all_of", "single_target"].contains(field))
    {
        let single_target = filter.single_target;
        filter = inner.clone();
        filter.single_target = filter.single_target.or(single_target);
    }
    let control = crate::operands::lower_stack_control(filter.control.take(), you)?;
    let filter = &filter;
    let fields = present_fields(filter);
    let only = |allowed: &[&str]| fields.iter().all(|field| allowed.contains(field));
    let mut classes = BTreeSet::new();
    let mut atoms = vec![];
    match filter {
        filter if filter.any_of.is_none() && filter.cls != Some(ObjectFilterCls::Spell) => {
            classes.extend(ability_classes(filter).ok_or_else(invalid)?);
        }
        filter if filter.cls == Some(ObjectFilterCls::Spell) => {
            classes.insert(Spell);
            atoms = crate::operands::lower_stack_spell_filter(filter, you)?.0;
        }
        ast::ObjectFilter {
            any_of: Some(alternatives),
            ..
        } if only(&["any_of", "cls", "single_target"])
            && matches!(filter.cls, None | Some(ObjectFilterCls::Ability)) =>
        {
            let mut types = Vec::new();
            let mut unrestricted_spell = false;
            for alternative in alternatives {
                match (alternative.cls, alternative.ability_kind) {
                    (_, Some(_)) | (Some(ObjectFilterCls::Ability), None) => {
                        classes.extend(ability_classes(alternative).ok_or_else(invalid)?);
                    }
                    (Some(ObjectFilterCls::Spell), None) if filter.cls.is_none() => {
                        if present_fields(alternative)
                            .iter()
                            .any(|field| !["cls", "types"].contains(field))
                        {
                            return Err(invalid());
                        }
                        match alternative.types.as_deref() {
                            None => unrestricted_spell = true,
                            Some([kind]) => {
                                let kind = card_kind(kind, "stack-target")?;
                                if !types.contains(&kind) {
                                    types.push(kind);
                                }
                            }
                            _ => return Err(invalid()),
                        }
                        classes.insert(Spell);
                    }
                    _ => return Err(invalid()),
                }
            }
            if !unrestricted_spell {
                atoms.extend(type_predicate(types));
            }
        }
        _ => return Err(invalid()),
    }
    if classes.is_empty() {
        return Err(invalid());
    }
    atoms.extend(control);
    Ok(TargetDomain::Stack {
        classes: classes.into_iter().collect(),
        predicate: (!atoms.is_empty()).then_some(Pred(atoms)),
        target_count: filter.single_target.map(|_| 1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lone_and_listed_ability_filters_share_the_class_lowering() {
        for (kind, class) in [
            ("activated", StackTargetClass::ActivatedAbility),
            ("triggered", StackTargetClass::TriggeredAbility),
        ] {
            let single = json!({"cls": "ability", "abilityKind": kind});
            for filter in [single.clone(), json!({"cls": "ability", "anyOf": [single]})] {
                assert_eq!(
                    stack_domain(
                        &serde_json::from_value(filter).unwrap(),
                        &PlayerExpr::you(Context::Spell),
                    )
                    .unwrap(),
                    TargetDomain::Stack {
                        classes: vec![class],
                        predicate: None,
                        target_count: None,
                    },
                );
            }
        }
    }
}
