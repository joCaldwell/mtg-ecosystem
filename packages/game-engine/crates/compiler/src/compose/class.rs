//! CR 711.2, 717.2–3: split a level symbol or Class bar from the abilities
//! it gates. Each body goes through the ordinary block account and lowering.
use super::*;

pub(super) fn level(n: i64) -> Result<u8, Failure> {
    u8::try_from(n)
        .ok()
        .filter(|n| *n >= 2)
        .ok_or_else(|| unsupported("class", "class:level"))
}

pub(super) fn band(ability: &ast::Ability) -> Option<&ast::StaticEffectLevelBand> {
    let ast::Ability::Static(a) = ability else {
        return None;
    };
    match a.effect.as_ref() {
        ast::StaticEffect::LevelBand(band) => Some(band),
        _ => None,
    }
}

pub(super) fn split(
    face: &mut ParseResult,
    abilities: Vec<ast::Ability>,
) -> Result<Vec<ast::Ability>, Failure> {
    if !abilities
        .iter()
        .any(|a| matches!(a, ast::Ability::ClassLevelBar(_)) || band(a).is_some())
        || abilities.len() != face.lines.len()
    {
        return Ok(abilities);
    }
    let mut blocks = Vec::new();
    let mut expected = 2;
    let mut upper = None;
    for (mut ability, line) in abilities.into_iter().zip(std::mem::take(&mut face.lines)) {
        let mut parts = line.text.split('\n');
        let header = parts.next().unwrap_or_default();
        let mut shift = header.len() + 1;
        let is_band = band(&ability).is_some();
        let (bodies, prefix) = match &mut ability {
            ast::Ability::ClassLevelBar(bar) => {
                if upper.is_some()
                    || bar.level != expected
                    || !header.ends_with(&format!(": Level {expected}"))
                    || bar.abilities.is_empty()
                    || parts.clone().count() != bar.abilities.len()
                {
                    return Err(unsupported("class", "class:bar"));
                }
                expected += 1;
                (std::mem::take(&mut bar.abilities), "/abilities")
            }
            ast::Ability::Static(a) if is_band => {
                let ast::StaticEffect::LevelBand(b) = a.effect.as_mut() else {
                    unreachable!()
                };
                let (min, max) = (b.range.min, b.range.max);
                let range = max.map_or_else(|| format!("{min}+"), |n| format!("{min}-{n}"));
                if expected != 2
                    || min < 0
                    || header != format!("LEVEL {range}")
                    || !matches!((upper, max), (None, Some(n)) if n >= min)
                        && !matches!((upper, max), (Some(Some(n)), None) if min > n)
                {
                    return Err(unsupported("level-band", "level-band:range"));
                }
                upper = Some(max);
                if let Some(pt) = &b.base_pt {
                    let text = parts.next().unwrap_or_default();
                    if text != format!("{}/{}", pt.power, pt.toughness) {
                        return Err(unsupported("level-band", "level-band:pt"));
                    }
                    shift += text.len() + 1;
                }
                if parts.clone().count() != b.abilities.len() {
                    return Err(unsupported("level-band", "level-band:lines"));
                }
                (std::mem::take(&mut b.abilities), "/effect/abilities")
            }
            _ => {
                if upper.is_some() {
                    return Err(unsupported("level-band", "level-band:unscoped"));
                }
                if expected != 2 {
                    return Err(unsupported("class", "class:unscoped"));
                }
                blocks.push(ability);
                face.lines.push(line);
                continue;
            }
        };
        blocks.push(ability);
        face.lines
            .push(anchor_words::part_line(&line, header, 0, |key| {
                key.starts_with("/costs/").then(|| key.to_owned())
            }));
        for (i, (body, text)) in bodies.into_iter().zip(parts).enumerate() {
            if !(matches!(
                body,
                ast::Ability::Activated(_) | ast::Ability::Triggered(_) | ast::Ability::Static(_)
            ) || is_band
                && matches!(&body, ast::Ability::Keywords(k) if k.keywords.iter().all(|kw| kw.keyword != "level up")))
                || band(&body).is_some()
            {
                let group = if is_band { "level-band" } else { "class" };
                return Err(unsupported(group, format!("{group}:ability")));
            }
            face.lines.push(anchor_words::nested_line(
                &line,
                text,
                shift,
                &format!("{prefix}/{i}"),
            )?);
            blocks.push(body);
            shift += text.len() + 1;
        }
    }
    if matches!(upper, Some(Some(_))) {
        return Err(unsupported("level-band", "level-band:incomplete"));
    }
    Ok(blocks)
}

/// CR 711.2: one source static collects the box, keywords and grants in this striation.
pub(super) struct Band {
    before: Definition,
    label: u32,
    condition: kir::Cond,
    changes: Vec<kir::Change>,
}

impl Band {
    pub(super) fn new(band: &ast::StaticEffectLevelBand, before: Definition, label: u32) -> Self {
        let bound = |cmp, n: i64| kir::Cond::Compare {
            left: kir::Amount::CountersOn {
                object: Ref::Source,
                counter: Some(kir::CounterKind::Level),
            },
            cmp,
            right: kir::Amount::fixed(n),
        };
        let lower = bound(Cmp::AtLeast, band.range.min);
        let condition = match band.range.max {
            Some(max) => kir::Cond::All {
                conditions: vec![lower, bound(Cmp::AtMost, max)],
            },
            None => lower,
        };
        let changes = band
            .base_pt
            .iter()
            .map(|pt| kir::Change::SetPowerToughness {
                power: Some(kir::Amount::fixed(pt.power)),
                toughness: Some(kir::Amount::fixed(pt.toughness)),
            })
            .collect();
        Self {
            before,
            label,
            condition,
            changes,
        }
    }

    pub(super) fn finish(
        mut self,
        def: &mut Definition,
        labels: &mut SourceLabels,
    ) -> Result<(), Failure> {
        let keywords = def.keywords.split_off(self.before.keywords.len());
        if !keywords.is_empty() {
            self.changes.push(kir::Change::AddKeywords { keywords });
        }
        gate(
            def,
            labels,
            self.before,
            "level-band",
            self.condition,
            self.label,
            self.changes,
        )
    }
}

pub(super) fn condition(cmp: Cmp, level: u8) -> kir::Cond {
    kir::Cond::Satisfies {
        object: Ref::Source,
        filter: Pred(vec![Atom::Marked {
            name: kir::MarkName::Level,
            is: Some(kir::MarkIs::Number {
                cmp,
                number: level.into(),
            }),
        }]),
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
        limit: None,
        condition: Some(condition(Cmp::Exactly, level - 1)),
    });
    ability.program.instructions.push(Instruction::Kernel {
        node: kir::Node::Do(Verb::Mark {
            on: kir::MarkHolder::Objects(SetExpr::One {
                object: Ref::Source,
            }),
            name: kir::MarkName::Level,
            change: kir::MarkChange::Set(level),
        }),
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
    group: &str,
    gate: kir::Cond,
    label: u32,
    mut changes: Vec<kir::Change>,
) -> Result<(), Failure> {
    use kir::{Change, GrantedAbility, Scope};
    let reject = || unsupported(group, format!("{group}:ability-shape"));
    let mut statics = def
        .static_abilities
        .split_off(before.static_abilities.len());
    for ability in &mut statics {
        if ability.functioning_zone != FunctioningZone::Battlefield {
            return Err(reject());
        }
        let (StaticEffect::Continuous(kir::Lasting {
            hold: kir::Open { condition, .. },
            ..
        })
        | StaticEffect::Rule { condition, .. }) = &mut ability.effect
        else {
            return Err(unsupported(group, format!("{group}:static-condition")));
        };
        *condition = Some(match condition.take() {
            Some(other) => kir::Cond::All {
                conditions: vec![gate.clone(), other],
            },
            None => gate.clone(),
        });
    }
    changes.extend(
        def.triggered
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
            .map(|ability| Change::GrantAbility { ability }),
    );
    if !changes.is_empty() {
        labels.triggered.truncate(before.triggered.len());
        labels.activated.truncate(before.activated.len());
        labels.mana.truncate(before.mana_abilities.len());
        statics.push(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: StaticEffect::Continuous(kir::Lasting {
                hold: kir::Open {
                    scope: Scope::Source,
                    condition: Some(gate),
                },
                changes,
            }),
        });
        labels.statics.push(label);
    }
    if statics.is_empty() || *def != before {
        return Err(reject());
    }
    def.static_abilities.extend(statics);
    Ok(())
}
