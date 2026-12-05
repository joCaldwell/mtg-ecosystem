//! CR 115.1, 202.3, 601.2c, 701.6: counter one announced stack object.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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
    let domain = stack_domain(filter)?;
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
// the same class. An ability member cannot carry a spell predicate.
fn ability_class(filter: &ast::ObjectFilter) -> Option<StackTargetClass> {
    use ast::{ObjectFilterAbilityKind, ObjectFilterCls};

    if !matches!(filter.cls, None | Some(ObjectFilterCls::Ability))
        || present_fields(filter)
            .iter()
            .any(|field| !["cls", "ability_kind"].contains(field))
    {
        return None;
    }
    match filter.ability_kind? {
        ObjectFilterAbilityKind::Activated => Some(StackTargetClass::ActivatedAbility),
        ObjectFilterAbilityKind::Triggered => Some(StackTargetClass::TriggeredAbility),
        _ => None,
    }
}

// CR 112.1, 113.1c, 115.1: heterogeneous stack alternatives share one slot.
fn stack_domain(filter: &ast::ObjectFilter) -> Result<TargetDomain, Failure> {
    use StackTargetClass::Spell;
    use ast::ObjectFilterCls;

    let invalid = || step("stack-target", "object classes or spell characteristics");
    let fields = present_fields(filter);
    let only = |allowed: &[&str]| fields.iter().all(|field| allowed.contains(field));
    let mut classes = BTreeSet::new();
    let mut atoms = vec![];
    match filter {
        filter if filter.ability_kind.is_some() => {
            classes.insert(ability_class(filter).ok_or_else(invalid)?);
        }
        ast::ObjectFilter {
            all_of,
            types,
            non_types,
            properties,
            ..
        } if filter.cls == Some(ObjectFilterCls::Spell)
            && only(&[
                "cls",
                "all_of",
                "types",
                "non_types",
                "properties",
                "single_target",
            ]) =>
        {
            classes.insert(Spell);
            let types = match (all_of, types) {
                (None, None) => vec![],
                (None, Some(types)) if types.len() == 1 => {
                    vec![card_kind(&types[0], "counter")?]
                }
                (Some(group), None) => type_alternatives(group, "counter")?,
                _ => return Err(step("counter", "spell type conjunction")),
            };
            atoms.extend(type_predicate(types));
            for kind in listed(non_types, "nonTypes")? {
                atoms.push(Atom::NotType {
                    kind: card_kind(kind, "stack-target")?,
                });
            }
            match properties.as_deref() {
                None => {}
                Some([property])
                    if property.property == ast::PropertyConstraintProperty::ManaValue =>
                {
                    atoms.push(lower_fixed_property(property)?);
                }
                _ => return Err(invalid()),
            }
        }
        ast::ObjectFilter {
            any_of: Some(alternatives),
            ..
        } if only(&["any_of", "cls"])
            && matches!(filter.cls, None | Some(ObjectFilterCls::Ability)) =>
        {
            let mut types = Vec::new();
            let mut unrestricted_spell = false;
            for alternative in alternatives {
                match (alternative.cls, alternative.ability_kind) {
                    (_, Some(_)) => {
                        classes.insert(ability_class(alternative).ok_or_else(invalid)?);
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
                    stack_domain(&serde_json::from_value(filter).unwrap()).unwrap(),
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
