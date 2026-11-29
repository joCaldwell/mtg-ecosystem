//! CR 115.1, 202.3, 601.2c, 701.6: counter one announced stack object.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

pub(super) fn lower(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    uncounted(cx)?;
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
    let filter: &ast::ObjectFilter = filter;
    let fields = present_fields(filter);
    let only = |allowed: &[&str]| fields.iter().all(|field| allowed.contains(field));
    // CR 115.1: a target spell narrowed by its types, excluded types and mana value.
    let spell = filter.cls == Some(ast::ObjectFilterCls::Spell)
        && only(&["cls", "all_of", "types", "non_types", "properties"]);
    // CR 113.1a, 602.1, 603.1: an activated or triggered ability on the stack.
    let ability = |kind| {
        filter.any_of.iter().flatten().any(|alternative| {
            present_fields(alternative) == ["ability_kind"]
                && alternative.ability_kind == Some(kind)
        })
    };
    let (domain, filter) = match filter {
        ast::ObjectFilter {
            all_of,
            types,
            non_types,
            properties,
            ..
        } if spell => {
            let types = match (all_of, types) {
                (None, None) => vec![],
                (None, Some(types)) if types.len() == 1 => {
                    vec![card_kind(&types[0], "counter")?]
                }
                (Some(group), None) => type_alternatives(group, "counter")?,
                _ => return Err(step("counter", "spell type conjunction")),
            };
            let non_types = listed(non_types, "nonTypes")?
                .iter()
                .map(|kind| card_kind(kind, "counter"))
                .collect::<Result<Vec<_>, _>>()?;
            let predicate = match properties.as_deref() {
                None => None,
                Some([property])
                    if property.property == ast::PropertyConstraintProperty::ManaValue =>
                {
                    Some(Pred(vec![lower_fixed_property(property)?]))
                }
                _ => return Err(step("counter", "spell property")),
            };
            let filter = (!types.is_empty() || !non_types.is_empty() || predicate.is_some())
                .then_some(PermanentFilter {
                    types,
                    non_types,
                    non_colors: vec![],
                    opponent: false,
                    tapped: false,
                    power: None,
                    predicate,
                });
            (TargetDomain::StackSpell, filter)
        }
        ast::ObjectFilter {
            cls: Some(ast::ObjectFilterCls::Ability),
            any_of: Some(any_of),
            ..
        } if fields == ["any_of", "cls"]
            && any_of.len() == 2
            && ability(ast::ObjectFilterAbilityKind::Activated)
            && ability(ast::ObjectFilterAbilityKind::Triggered) =>
        {
            (TargetDomain::StackActivatedOrTriggeredAbility, None)
        }
        _ => return Err(step("counter", "ability kind")),
    };
    let was_bound = cx.slots.contains_key(selection_id);
    let slot = bind_target(cx.program, cx.slots, selection_id, domain)?;
    let target = &mut cx.program.targets[slot as usize];
    if was_bound && target.filter != filter {
        return Err(step("counter", "conflicting spell filter"));
    }
    target.filter = filter;
    Ok(cx.act(Verb::Counter {
        what: kir::Ref::Target { slot },
    }))
}
