//! CR 702.169, 702.178, 711.2, 717.2-3, 722.2: abilities a permanent has only
//! at a level or a number of counters, once solved or at max speed. Each is
//! split from its symbol or word and goes through the ordinary block account
//! and lowering; [`gate`] then adds the condition.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::anchor_words::{self, Anchor};
use super::*;
use kir::{Change, GrantedAbility};

/// What one printed ability waits for.
#[derive(Clone, Copy, Debug)]
pub(super) enum Gate {
    /// CR 717.2c: a Class of this level.
    Level(u8),
    /// CR 702.169.
    Solved,
    /// CR 702.178a.
    MaxSpeed,
}

impl Gate {
    pub(super) fn group(self) -> &'static str {
        match self {
            Self::Level(_) => "class",
            Self::Solved => "case-solved",
            Self::MaxSpeed => "max-speed",
        }
    }

    pub(super) fn condition(self) -> kir::Cond {
        let at_least = |number| kir::MarkIs::Number {
            cmp: Cmp::AtLeast,
            number,
        };
        match self {
            Self::Level(level) => marked(kir::MarkName::Level, Some(at_least(level.into()))),
            Self::Solved => marked(kir::MarkName::Solved, None),
            Self::MaxSpeed => kir::Cond::max_speed(PlayerExpr::static_controller()),
        }
    }
}

/// Whether this permanent has the mark.
fn marked(name: kir::MarkName, is: Option<kir::MarkIs>) -> kir::Cond {
    kir::Cond::Satisfies {
        object: Ref::Source,
        filter: Pred(vec![Atom::Marked { name, is }]),
    }
}

pub(super) fn level(n: i64) -> Result<u8, Failure> {
    u8::try_from(n)
        .ok()
        .filter(|n| *n >= 2)
        .ok_or_else(|| unsupported("class", "class:level"))
}

/// A symbol whose abilities are all one static ability's (CR 711.2, 722.2).
pub(super) enum Symbol<'a> {
    Level(&'a ast::StaticEffectLevelBand),
    Station(&'a ast::StaticEffectStationBand),
}

pub(super) fn symbol(ability: &ast::Ability) -> Option<Symbol<'_>> {
    let ast::Ability::Static(a) = ability else {
        return None;
    };
    match a.effect.as_ref() {
        ast::StaticEffect::LevelBand(band) => Some(Symbol::Level(band)),
        ast::StaticEffect::StationBand(band) => Some(Symbol::Station(band)),
        _ => None,
    }
}

/// The heading a symbol prints, up to its first ability.
fn heading(symbol: &Symbol<'_>) -> String {
    match symbol {
        Symbol::Level(band) => {
            let (min, max) = (band.range.min, band.range.max);
            let range = max.map_or_else(|| format!("{min}+"), |n| format!("{min}-{n}"));
            let mut heading = format!("LEVEL {range}\n");
            if let Some(pt) = &band.base_pt {
                heading += &format!("{}/{}\n", pt.power, pt.toughness);
            }
            heading
        }
        Symbol::Station(band) => format!("{}+ | ", band.threshold),
    }
}

/// CR 711.2, 722.2: symbols in order, each reaching past the one before.
fn follows(last: Option<&(i64, Option<i64>)>, symbol: &Symbol<'_>) -> Option<(i64, Option<i64>)> {
    let next = match symbol {
        Symbol::Level(band) => (band.range.min, band.range.max),
        Symbol::Station(band) => (band.threshold, None),
    };
    let ordered = match (last, symbol) {
        (None, Symbol::Level(_)) => next.0 >= 0 && next.1.is_some_and(|n| n >= next.0),
        (Some((_, Some(top))), Symbol::Level(_)) => next.1.is_none() && next.0 > *top,
        (Some((_, None)), Symbol::Level(_)) => false,
        (last, Symbol::Station(_)) => last.map_or(0, |(from, _)| *from) < next.0,
    };
    ordered.then_some(next)
}

/// Splits every gated block of `face` in place, so its lines match the
/// returned abilities one to one.
pub(super) fn split(
    face: &mut ParseResult,
    abilities: Vec<ast::Ability>,
) -> Result<(Vec<ast::Ability>, Vec<Option<Anchor>>), Failure> {
    if abilities.len() != face.lines.len() {
        let anchors = vec![None; abilities.len()];
        return Ok((abilities, anchors));
    }
    let (mut blocks, mut lines, mut anchors) = (vec![], vec![], vec![]);
    let (mut class, mut last) = (1, None);
    for (mut ability, line) in abilities.into_iter().zip(std::mem::take(&mut face.lines)) {
        let gate = match &ability {
            ast::Ability::MaxSpeed(_) => Some((Gate::MaxSpeed, "Max speed \u{2014} ")),
            ast::Ability::CaseSolved(_) => Some((Gate::Solved, "Solved \u{2014} ")),
            _ => None,
        };
        if let Some((gate, word)) = gate {
            let refuse = |what| unsupported(gate.group(), format!("{}:{what}", gate.group()));
            let text = line.text.strip_prefix(word).ok_or_else(|| refuse("word"))?;
            lines.push(anchor_words::nested_line(
                &line,
                text,
                word.len(),
                "/ability",
            )?);
            blocks.push(match ability {
                ast::Ability::MaxSpeed(one) => *one.ability,
                ast::Ability::CaseSolved(one) => {
                    solved(*one.ability).ok_or_else(|| refuse("ability"))?
                }
                _ => unreachable!("matched above"),
            });
            anchors.push(Some(Anchor::Gated(gate)));
            continue;
        }
        let (heading, bodies, prefix, gate) = if let Some(symbol) = symbol(&ability) {
            let refuse = || unsupported("band", "band:symbol");
            last = Some(follows(last.as_ref(), &symbol).ok_or_else(refuse)?);
            let heading = heading(&symbol);
            let ast::Ability::Static(a) = &mut ability else {
                unreachable!("a symbol is static")
            };
            let bodies = match a.effect.as_mut() {
                ast::StaticEffect::LevelBand(band) => &mut band.abilities,
                ast::StaticEffect::StationBand(band) => &mut band.abilities,
                _ => unreachable!("a symbol is a band"),
            };
            (heading, std::mem::take(bodies), "/effect/abilities", None)
        } else if let ast::Ability::ClassLevelBar(bar) = &mut ability {
            class += 1;
            let heading = line.text.split('\n').next().unwrap_or_default();
            if bar.level != class
                || !heading.ends_with(&format!(": Level {class}"))
                || bar.abilities.is_empty()
            {
                return Err(unsupported("class", "class:bar"));
            }
            let gate = Gate::Level(level(bar.level)?);
            let bodies = std::mem::take(&mut bar.abilities);
            (format!("{heading}\n"), bodies, "/abilities", Some(gate))
        } else {
            if class > 1 || last.is_some() {
                return Err(unsupported("band", "band:unscoped"));
            }
            blocks.push(ability);
            lines.push(line);
            anchors.push(None);
            continue;
        };
        // A symbol with no abilities ends with its heading.
        let whole = format!("{}\n", line.text);
        let texts = whole.strip_prefix(&heading).map(str::lines);
        let texts: Vec<&str> = texts.map(Iterator::collect).unwrap_or_default();
        if !whole.starts_with(&heading) || texts.len() != bodies.len() {
            return Err(unsupported("band", "band:lines"));
        }
        let mut shift = heading.len();
        blocks.push(ability);
        let title = (heading.lines().next().unwrap_or_default()).trim_end_matches(" | ");
        lines.push(anchor_words::part_line(&line, title, 0, |key| {
            key.starts_with("/costs/").then(|| key.to_owned())
        }));
        anchors.push(None);
        for (i, (body, text)) in bodies.into_iter().zip(texts).enumerate() {
            let ordinary = match &body {
                ast::Ability::Activated(_) | ast::Ability::Triggered(_) => true,
                ast::Ability::Static(_) => symbol(&body).is_none(),
                ast::Ability::Keywords(k) => {
                    gate.is_none()
                        && !(k.keywords.iter())
                            .any(|k| matches!(k.keyword.as_str(), "level up" | "station"))
                }
                _ => false,
            };
            if !ordinary {
                return Err(unsupported("band", "band:ability"));
            }
            let prefix = format!("{prefix}/{i}");
            lines.push(anchor_words::nested_line(&line, text, shift, &prefix)?);
            blocks.push(body);
            anchors.push(gate.map(Anchor::Gated));
            shift += text.len() + 1;
        }
    }
    if matches!(last, Some((_, Some(_)))) {
        return Err(unsupported("band", "band:incomplete"));
    }
    face.lines = lines;
    Ok((blocks, anchors))
}

/// CR 702.169a: a solved ability as the ordinary one it prints.
fn solved(ability: ast::AbilityCaseSolvedAbility) -> Option<ast::Ability> {
    use ast::AbilityCaseSolvedAbility as Solved;
    Some(match ability {
        Solved::Activated(one) => {
            let ast::AbilityCaseSolvedAbilityActivated {
                ability_word,
                costs,
                effects,
                restriction,
                cost_modifications,
                variable_constraints,
                variable_definitions,
                payment_restriction,
                keyword,
                permission,
            } = *one;
            ast::Ability::Activated(Box::new(ast::AbilityActivated {
                ability_word,
                costs,
                effects,
                restriction,
                cost_modifications,
                variable_constraints,
                variable_definitions,
                payment_restriction,
                keyword,
                permission,
            }))
        }
        Solved::Triggered(one) => {
            let ast::AbilityCaseSolvedAbilityTriggered {
                ability_word,
                trigger,
                condition,
                effects,
                limit,
                variable_constraints,
                action_limit,
            } = *one;
            ast::Ability::Triggered(Box::new(ast::AbilityTriggered {
                ability_word,
                trigger,
                condition,
                effects,
                limit,
                variable_constraints,
                action_limit,
            }))
        }
        Solved::Static(one) => {
            let ast::AbilityCaseSolvedAbilityStatic {
                ability_word,
                effect,
            } = *one;
            ast::Ability::Static(Box::new(ast::AbilityStatic {
                ability_word,
                effect,
            }))
        }
        Solved::Loyalty(_) | Solved::Keywords(_) => return None,
    })
}

/// CR 720.3a: "At the beginning of your end step, if [condition] and this Case
/// is not solved, this Case becomes solved."
pub(super) fn solves(clause: &ast::Condition, block: u32) -> Result<TriggeredAbility, Failure> {
    let pattern = EventPattern::step(BeginningStep::End, PlayerExpr::you(Context::Triggered));
    let unsolved = kir::Cond::Not {
        condition: Box::new(marked(kir::MarkName::Solved, None)),
    };
    let intervening = both(unsolved, Some(events::intervening(clause, &pattern, None)?));
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(Instruction::Kernel {
        node: kir::Node::Do(Verb::give_mark(SetExpr::source(), kir::MarkName::Solved)),
        source_block: block,
    });
    Ok(TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::Event {
            pattern,
            intervening_if: Some(intervening),
            once_each_turn: false,
            action_once_each_turn: false,
        },
        program,
    })
}

/// `gate`, and then `other` if there is one.
fn both(gate: kir::Cond, other: Option<kir::Cond>) -> kir::Cond {
    match other {
        Some(other) => kir::Cond::All {
            conditions: vec![gate, other],
        },
        None => gate,
    }
}

/// The abilities of one or more blocks, which `condition` gates.
pub(super) struct Gated {
    before: Definition,
    group: &'static str,
    condition: kir::Cond,
    label: u32,
    changes: Vec<kir::Change>,
    solved: bool,
}

impl Gated {
    /// One block's abilities, lowered after `before`.
    pub(super) fn block(gate: Gate, before: Definition, label: u32) -> Self {
        Self {
            solved: matches!(gate, Gate::Solved),
            ..Self::when(gate.group(), gate.condition(), before, label)
        }
    }

    pub(super) fn when(
        group: &'static str,
        condition: kir::Cond,
        before: Definition,
        label: u32,
    ) -> Self {
        Self {
            before,
            group,
            condition,
            label,
            changes: vec![],
            solved: false,
        }
    }

    /// CR 711.2, 722.2: the blocks after a level or station symbol, up to the
    /// next one. A station symbol's box is printed on the card alone, so it
    /// leaves the characteristics the permanent always has (CR 208.3).
    pub(super) fn symbol(
        ability: &ast::Ability,
        def: &mut Definition,
        label: u32,
    ) -> Result<Option<Self>, Failure> {
        let Some(symbol) = symbol(ability) else {
            return Ok(None);
        };
        let bound = |counter, cmp, n: i64| kir::Cond::Compare {
            left: kir::Amount::CountersOn {
                object: Ref::Source,
                counter: Some(counter),
            },
            cmp,
            right: kir::Amount::fixed(n),
        };
        let (condition, changes) = match symbol {
            Symbol::Level(band) => {
                let lower = bound(kir::CounterKind::Level, Cmp::AtLeast, band.range.min);
                let condition = match band.range.max {
                    Some(max) => kir::Cond::All {
                        conditions: vec![lower, bound(kir::CounterKind::Level, Cmp::AtMost, max)],
                    },
                    None => lower,
                };
                let change =
                    |pt: &ast::StaticEffectLevelBandBasePt| kir::Change::SetPowerToughness {
                        power: Some(kir::Amount::fixed(pt.power)),
                        toughness: Some(kir::Amount::fixed(pt.toughness)),
                    };
                (
                    condition,
                    band.base_pt.iter().map(|pt| change(pt)).collect(),
                )
            }
            Symbol::Station(band) => {
                let charge = kir::CounterKind::Named {
                    name: "charge".into(),
                };
                let changes = match &band.creature {
                    None => vec![],
                    Some(_) => {
                        let c = &mut def.characteristics;
                        let (Some(power), Some(toughness)) = (c.power.take(), c.toughness.take())
                        else {
                            return Err(unsupported("band", "band:box"));
                        };
                        vec![
                            kir::Change::AddTypes {
                                kinds: vec![CardKind::Creature],
                            },
                            kir::Change::SetPowerToughness {
                                power: Some(kir::Amount::Fixed { value: power }),
                                toughness: Some(kir::Amount::Fixed { value: toughness }),
                            },
                        ]
                    }
                };
                (bound(charge, Cmp::AtLeast, band.threshold), changes)
            }
        };
        Ok(Some(Self {
            changes,
            ..Self::when("band", condition, def.clone(), label)
        }))
    }

    /// Gates what `def` gained since this opened. Only its abilities may have
    /// changed: a lowering that also installed a cast option, characteristic
    /// or other unconditional effect is refused.
    pub(super) fn close(
        self,
        def: &mut Definition,
        labels: &mut SourceLabels,
    ) -> Result<(), Failure> {
        use kir::Scope;
        let Self {
            before,
            group,
            condition: gate,
            label,
            mut changes,
            solved,
        } = self;
        let refuse = |what: &str| unsupported(group, format!("{group}:{what}"));
        let Gained {
            mut statics,
            keywords,
            mut triggered,
            mut activated,
            mana,
        } = Gained::since(&before, def);
        for ability in &mut statics {
            let (StaticEffect::Continuous(kir::Lasting {
                hold: kir::Open { condition, .. },
                ..
            })
            | StaticEffect::Rule { condition, .. }) = &mut ability.effect
            else {
                return Err(refuse("static-condition"));
            };
            *condition = Some(both(gate.clone(), condition.take()));
        }
        if !keywords.is_empty() {
            changes.push(Change::AddKeywords { keywords });
        }
        if *def != before {
            return Err(refuse("ability-shape"));
        }
        if solved {
            // CR 702.169b-c: a triggered ability asks as its event happens and
            // an activated one as it is activated, never again.
            for ability in &mut triggered {
                match &mut ability.condition {
                    TriggerCondition::Event { pattern, .. } => {
                        pattern.each_happening(&mut |one| {
                            let when = one.when.take().map(|when| *when);
                            one.when = Some(Box::new(both(gate.clone(), when)));
                        });
                    }
                    _ => return Err(refuse("trigger")),
                }
            }
            for ability in &mut activated {
                let restriction = ability.restriction.get_or_insert(ActivationRestriction {
                    window: None,
                    limit: None,
                    condition: None,
                });
                restriction.condition = Some(both(gate.clone(), restriction.condition.take()));
            }
            if !mana.is_empty() || !changes.is_empty() {
                return Err(refuse("ability-shape"));
            }
            def.triggered.extend(triggered);
            def.activated.extend(activated);
        } else {
            labels.triggered.truncate(before.triggered.len());
            labels.activated.truncate(before.activated.len());
            labels.mana.truncate(before.mana_abilities.len());
            // CR 702.178b: the ability functions where the one it gives does.
            let mut granted = vec![(FunctioningZone::Battlefield, changes)];
            let abilities = (triggered.into_iter())
                .map(|a| (a.functioning_zone, GrantedAbility::Triggered(a)))
                .chain(
                    (activated.into_iter())
                        .map(|a| (a.functioning_zone, GrantedAbility::Activated(a))),
                )
                .chain(
                    (mana.into_iter())
                        .map(|a| (FunctioningZone::Battlefield, GrantedAbility::Mana(a))),
                );
            for (zone, ability) in abilities {
                let change = Change::GrantAbility { ability };
                match granted.iter_mut().find(|(at, _)| *at == zone) {
                    Some((_, changes)) => changes.push(change),
                    None => granted.push((zone, vec![change])),
                }
            }
            for (functioning_zone, changes) in granted {
                if changes.is_empty() {
                    continue;
                }
                statics.push(StaticAbility {
                    functioning_zone,
                    effect: StaticEffect::Continuous(kir::Lasting {
                        hold: kir::Open {
                            scope: Scope::Source,
                            condition: Some(gate.clone()),
                        },
                        changes,
                    }),
                });
                labels.statics.push(label);
            }
        }
        def.static_abilities.extend(statics);
        if *def == before {
            return Err(refuse("ability-shape"));
        }
        Ok(())
    }
}

/// The abilities a definition got since an earlier one of itself.
struct Gained {
    statics: Vec<StaticAbility>,
    keywords: Vec<mtg_contracts::Keyword>,
    triggered: Vec<TriggeredAbility>,
    activated: Vec<ActivatedAbility>,
    mana: Vec<ManaAbility>,
}

impl Gained {
    fn since(before: &Definition, def: &mut Definition) -> Self {
        Self {
            statics: (def.static_abilities).split_off(before.static_abilities.len()),
            keywords: def.keywords.split_off(before.keywords.len()),
            triggered: def.triggered.split_off(before.triggered.len()),
            activated: def.activated.split_off(before.activated.len()),
            mana: def.mana_abilities.split_off(before.mana_abilities.len()),
        }
    }
}

/// CR 702.165a: a printed backup ability, whose target, if another creature,
/// "also gains the non-backup abilities of this creature printed below this
/// one until end of turn".
pub(super) struct Backup {
    before: Definition,
    /// Its place among the triggered abilities.
    trigger: usize,
}

impl Backup {
    /// The backups `ability`'s block has just put in `def`.
    pub(super) fn printed(ability: &ast::Ability, def: &Definition) -> Vec<Self> {
        let ast::Ability::Keywords(block) = ability else {
            return vec![];
        };
        let count = (block.keywords.iter())
            .filter(|keyword| keyword.keyword == "backup")
            .count();
        (def.triggered.len().saturating_sub(count)..def.triggered.len())
            .map(|trigger| Self {
                before: def.clone(),
                trigger,
            })
            .collect()
    }

    /// Adds what the face printed below each to its program.
    pub(super) fn close(all: &[Self], def: &mut Definition) -> Result<(), Failure> {
        for Self { before, trigger } in all {
            let mut rest = def.clone();
            let gained = Gained::since(before, &mut rest);
            let below = (gained.triggered.into_iter().enumerate())
                .filter(|(at, _)| {
                    !(all.iter()).any(|other| other.trigger == before.triggered.len() + at)
                })
                .map(|(_, ability)| GrantedAbility::Triggered(ability));
            let mut keywords = gained.keywords;
            keywords.retain(|keyword| keyword.name != KeywordAbility::Backup);
            let mut changes = vec![];
            let mut abilities = vec![];
            for ability in gained.statics {
                match ability.effect {
                    StaticEffect::Continuous(kir::Lasting {
                        hold:
                            kir::Open {
                                scope: kir::Scope::Source,
                                condition: None,
                            },
                        changes: own,
                    }) => changes.extend(own),
                    _ => abilities.push(GrantedAbility::Static(ability)),
                }
            }
            if !keywords.is_empty() {
                changes.push(Change::AddKeywords { keywords });
            }
            abilities.extend(below);
            abilities.extend(gained.activated.into_iter().map(GrantedAbility::Activated));
            abilities.extend(gained.mana.into_iter().map(GrantedAbility::Mana));
            changes.extend((abilities.into_iter()).map(|ability| Change::GrantAbility { ability }));
            if changes.is_empty() {
                continue;
            }
            let target = Ref::Target {
                slot: 0,
                member: None,
            };
            let gains = kir::Node::If {
                condition: kir::Cond::Satisfies {
                    object: target,
                    filter: Pred(vec![Atom::IsNot {
                        object: Ref::Source,
                    }]),
                },
                then: Box::new(kir::Node::Do(kir::Verb::continuous(
                    kir::SetExpr::target(0),
                    kir::Until::EndOfTurn,
                    changes,
                ))),
                otherwise: None,
            };
            let steps = &mut def.triggered[*trigger].program.instructions;
            let Some(Instruction::Kernel { source_block, .. }) = steps.first() else {
                return Err(unsupported("keyword", "keyword:backup:program"));
            };
            steps.push(Instruction::Kernel {
                source_block: *source_block,
                node: gains,
            });
        }
        Ok(())
    }
}

/// CR 717.2a: "[Cost]: This Class becomes level N. Activate only if this Class
/// is level N-1 and only as a sorcery."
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
    let is = kir::MarkIs::Number {
        cmp: Cmp::Exactly,
        number: u32::from(level) - 1,
    };
    ability.restriction = Some(ActivationRestriction {
        window: None,
        limit: None,
        condition: Some(marked(kir::MarkName::Level, Some(is))),
    });
    ability.program.instructions.push(Instruction::Kernel {
        node: kir::Node::Do(Verb::Mark {
            on: kir::MarkHolder::Objects(SetExpr::source()),
            name: kir::MarkName::Level,
            change: kir::MarkChange::Set(level),
        }),
        source_block,
    });
    Ok(ability)
}
