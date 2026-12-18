//! CR 717.2–3: split a bar into its activation and the printed abilities
//! it gates. Each body goes through the ordinary block account and lowering.
use super::*;

pub(super) fn level(n: i64) -> Result<u8, Failure> {
    u8::try_from(n)
        .ok()
        .filter(|n| *n >= 2)
        .ok_or_else(|| unsupported("class", "class:level"))
}

pub(super) fn split(
    face: &mut ParseResult,
    abilities: Vec<ast::Ability>,
) -> Result<Vec<ast::Ability>, Failure> {
    if !abilities
        .iter()
        .any(|a| matches!(a, ast::Ability::ClassLevelBar(_)))
        || abilities.len() != face.lines.len()
    {
        return Ok(abilities);
    }
    let mut blocks = Vec::new();
    let mut expected = 2;
    for (ability, line) in abilities.into_iter().zip(std::mem::take(&mut face.lines)) {
        let ast::Ability::ClassLevelBar(mut bar) = ability else {
            if expected != 2 {
                return Err(unsupported("class", "class:unscoped"));
            }
            blocks.push(ability);
            face.lines.push(line);
            continue;
        };
        let mut parts = line.text.split('\n');
        let header = parts.next().unwrap_or_default();
        if bar.level != expected
            || !header.ends_with(&format!(": Level {expected}"))
            || bar.abilities.is_empty()
            || parts.clone().count() != bar.abilities.len()
        {
            return Err(unsupported("class", "class:bar"));
        }
        expected += 1;
        let bodies = std::mem::take(&mut bar.abilities);
        blocks.push(ast::Ability::ClassLevelBar(bar));
        face.lines
            .push(anchor_words::part_line(&line, header, 0, |key| {
                key.starts_with("/costs/").then(|| key.to_owned())
            }));
        let mut shift = header.len() + 1;
        for (i, (body, text)) in bodies.into_iter().zip(parts).enumerate() {
            if !matches!(
                body,
                ast::Ability::Activated(_) | ast::Ability::Triggered(_) | ast::Ability::Static(_)
            ) {
                return Err(unsupported("class", "class:ability"));
            }
            face.lines.push(anchor_words::nested_line(
                &line,
                text,
                shift,
                &format!("/abilities/{i}"),
            )?);
            blocks.push(body);
            shift += text.len() + 1;
        }
    }
    Ok(blocks)
}

fn condition(cmp: Cmp, level: u8) -> kir::Cond {
    kir::Cond::Satisfies {
        object: Ref::Source,
        filter: Pred(vec![Atom::ClassLevel { cmp, level }]),
    }
}

pub(super) fn activation(
    bar: &ast::AbilityClassLevelBar,
    printed: costs::PrintedCosts<'_>,
    source_block: u32,
) -> Result<ActivatedAbility, Failure> {
    let level = level(bar.level)?;
    let mut ability = activation_header(&bar.costs, SpellTiming::MainPhase, printed)?;
    if ability.functioning_zone != FunctioningZone::Battlefield {
        return Err(unsupported("class", "class:activation-zone"));
    }
    ability.restriction = Some(ActivationRestriction {
        window: None,
        once_each_turn: false,
        times_each_turn: None,
        condition: Some(condition(Cmp::Exactly, level - 1)),
    });
    ability.program.instructions.push(Instruction::Kernel {
        node: kir::Node::Do(Verb::SetClassLevel { level }),
        source_block,
    });
    Ok(ability)
}

// Only the printed abilities may have changed. Reject a lowering that also
// installed a cast option, characteristic or other unconditional effect.
pub(super) fn gate(
    def: &mut Definition,
    labels: &mut SourceLabels,
    before: Definition,
    level: u8,
    label: u32,
) -> Result<(), Failure> {
    use kir::{Change, GrantedAbility, Scope};
    let reject = || unsupported("class", "class:ability-shape");
    let gate = condition(Cmp::AtLeast, level);
    let mut statics = def
        .static_abilities
        .split_off(before.static_abilities.len());
    for ability in &mut statics {
        if ability.functioning_zone != FunctioningZone::Battlefield {
            return Err(reject());
        }
        let (StaticEffect::Continuous { condition, .. } | StaticEffect::Rule { condition, .. }) =
            &mut ability.effect
        else {
            return Err(unsupported("class", "class:static-condition"));
        };
        *condition = Some(match condition.take() {
            Some(other) => kir::Cond::All {
                conditions: vec![gate.clone(), other],
            },
            None => gate.clone(),
        });
    }
    let changes: Vec<_> = def
        .triggered
        .drain(before.triggered.len()..)
        .map(GrantedAbility::Triggered)
        .chain(
            def.activated
                .drain(before.activated.len()..)
                .map(GrantedAbility::Activated),
        )
        .chain(
            def.mana_abilities
                .drain(before.mana_abilities.len()..)
                .map(GrantedAbility::Mana),
        )
        .map(|ability| Change::GrantAbility { ability })
        .collect();
    if !changes.is_empty() {
        labels.triggered.truncate(before.triggered.len());
        labels.activated.truncate(before.activated.len());
        labels.mana.truncate(before.mana_abilities.len());
        statics.push(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: StaticEffect::Continuous {
                affects: Scope::Source,
                changes,
                condition: Some(gate),
            },
        });
        labels.statics.push(label);
    }
    if statics.is_empty() || *def != before {
        return Err(reject());
    }
    def.static_abilities.extend(statics);
    Ok(())
}
