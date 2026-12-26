//! CR 614.12c, 607.2m: an anchor-word block ("As this enters, choose A or
//! B." then one bulleted "A — [ability]" line per word) is read as its
//! choice block followed by one block per option, each option's ability
//! printed under its word. The face's typed abilities and its lines are
//! split together once; everything after reads the split face. The two
//! abilities of "You may exert this creature as it attacks. When you do,
//! ..." (CR 607.2h, 701.43d) are split the same way.
use super::*;
use crate::ingest::{ParseResult, SourceLine};

/// What an anchor-word split made of one block.
#[derive(Clone, Debug)]
pub(super) enum Anchor {
    /// The choice: its printed words in order.
    Choice(Vec<String>),
    /// The ability printed under word `word` of the choice at block `choice`.
    Option { choice: usize, word: usize },
    /// CR 607.2h: the trigger that refers only to the cost at block `cost`.
    CostPaid { cost: usize },
    /// An ability the permanent has only while the gate holds.
    Gated(super::gated::Gate),
}

/// A face's typed abilities, `None` when they do not decode, and what an
/// anchor-word split made of each block.
pub(super) struct SplitFace {
    pub(super) typed: Option<Vec<ast::Ability>>,
    pub(super) anchors: Vec<Option<Anchor>>,
}

const BULLET: &str = "\u{2022} ";
const WHEN_YOU_DO: &str = " When you do, ";

/// Splits each anchor-word block of `face` in place: its lines become the
/// split lines and the returned typed abilities match them one to one.
/// A face the account declines anyway is returned unsplit.
pub(super) fn split(face: &mut ParseResult) -> Result<SplitFace, Failure> {
    let typed = mtg_contracts::check_unique_json(face.abilities.get())
        .ok()
        .and_then(|()| ast::decode_abilities_str(face.abilities.get()).ok());
    let Some(abilities) = typed else {
        return Ok(SplitFace {
            typed: None,
            anchors: vec![None; face.lines.len()],
        });
    };
    let (abilities, gates) = super::gated::split(face, abilities)?;
    if !face.ok
        || face.lines.iter().any(|line| !line.ok)
        || abilities.len() != face.lines.len()
        || !abilities.iter().any(|ability| match ability {
            ast::Ability::AnchorWords(a) => !a.options.is_empty(),
            ast::Ability::ExertOnAttack(exert) => exert.reflexive.is_some(),
            _ => false,
        })
    {
        return Ok(SplitFace {
            typed: Some(abilities),
            anchors: gates,
        });
    }
    let mut typed = Vec::new();
    let mut lines = Vec::new();
    let mut anchors = Vec::new();
    let blocks = abilities.into_iter().zip(gates);
    for ((ability, gate), line) in blocks.zip(std::mem::take(&mut face.lines)) {
        let anchor = match ability {
            ability if gate.is_some() => {
                typed.push(ability);
                lines.push(line);
                anchors.push(gate);
                continue;
            }
            ast::Ability::AnchorWords(anchor) => anchor,
            ast::Ability::ExertOnAttack(exert) if exert.reflexive.is_some() => {
                let cost = typed.len();
                let ([first, second], [head, body]) = split_exert(*exert, &line)?;
                typed.extend([first, second]);
                lines.extend([head, body]);
                anchors.extend([None, Some(Anchor::CostPaid { cost })]);
                continue;
            }
            ability => {
                typed.push(ability);
                lines.push(line);
                anchors.push(None);
                continue;
            }
        };
        let ast::AbilityAnchorWords { what, who, options } = *anchor;
        // CR 614.12a: the permanent's controller-to-be chooses.
        if !matches!(*who, ast::PlayerRef::You(_)) {
            return Err(unsupported("compose.kind", "anchor-words:chooser"));
        }
        let parts: Vec<&str> = line.text.split('\n').collect();
        if parts.len() != options.len() + 1 {
            return Err(invalid("lines", "anchor-words:line-count"));
        }
        let choice = typed.len();
        let words: Vec<String> = options.iter().map(|option| option.word.clone()).collect();
        let head = ast::Ability::AnchorWords(Box::new(ast::AbilityAnchorWords {
            what,
            who,
            options: vec![],
        }));
        lines.push(part_line(&line, parts[0], 0, |key| {
            (key != "/options" && !key.starts_with("/options/")).then(|| key.to_owned())
        }));
        typed.push(head);
        anchors.push(Some(Anchor::Choice(words.clone())));
        let mut start = parts[0].len() + 1;
        for (word, (option, part)) in options.into_iter().zip(&parts[1..]).enumerate() {
            let text = part
                .strip_prefix(BULLET)
                .ok_or_else(|| invalid("lines", "anchor-words:bullet"))?;
            let ability = option_ability(*option.ability, &words[word])?;
            let shift = start + BULLET.len();
            let prefix = format!("/options/{word}/ability");
            let part = nested_line(&line, text, shift, &prefix)?;
            lines.push(part);
            typed.push(ability);
            anchors.push(Some(Anchor::Option { choice, word }));
            start += parts[word + 1].len() + 1;
        }
    }
    face.lines = lines;
    Ok(SplitFace {
        typed: Some(typed),
        anchors,
    })
}

/// CR 603.12a, 607.2h: "You may exert [this] as it attacks. When you do,
/// [effect]" as its cost and the trigger on that cost being paid.
fn split_exert(
    exert: ast::AbilityExertOnAttack,
    line: &SourceLine,
) -> Result<([ast::Ability; 2], [SourceLine; 2]), Failure> {
    const EFFECTS: &str = "/reflexive";
    let ast::AbilityExertOnAttack { what, reflexive } = exert;
    let (head, _) = line
        .text
        .split_once(WHEN_YOU_DO)
        .ok_or_else(|| invalid("lines", "exert:when-you-do"))?;
    let shift = head.len() + 1;
    let lines = [
        part_line(line, head, 0, |key| {
            (!key.starts_with(EFFECTS)).then(|| key.to_owned())
        }),
        shifted(
            part_line(line, &line.text[shift..], shift, |key| {
                let rest = key.strip_prefix(EFFECTS)?;
                Some(format!("/effects{rest}"))
            }),
            shift,
        )?,
    ];
    let trigger = ast::Trigger::Exerts(Box::new(ast::TriggerExerts {
        grouping: None,
        group_size: None,
        controller: None,
        occurrence: None,
        not_occurrence: None,
        during: None,
        in_phase: None,
        caused_by: None,
        who: Box::new(ast::PlayerRef::You(Box::new(ast::PlayerRefYou {}))),
        what: what.clone(),
    }));
    let paid = ast::AbilityTriggered {
        ability_word: None,
        trigger: Box::new(trigger),
        condition: None,
        effects: reflexive.unwrap_or_default(),
        limit: None,
        variable_constraints: None,
        action_limit: None,
    };
    let cost = ast::AbilityExertOnAttack {
        what,
        reflexive: None,
    };
    Ok((
        [
            ast::Ability::ExertOnAttack(Box::new(cost)),
            ast::Ability::Triggered(Box::new(paid)),
        ],
        lines,
    ))
}

/// CR 607.2h: makes the trigger a [`Anchor::CostPaid`] block added to
/// `definition` watch the cost at static ability `cost` alone.
pub(super) fn link_cost(
    definition: &mut Definition,
    first: usize,
    cost: usize,
) -> Result<(), Failure> {
    let [added] = &mut definition.triggered[first..] else {
        return Err(unsupported("compose.kind", "exert:linked-shape"));
    };
    let ability = u32::try_from(cost).map_err(|_| invalid("statics", "index range"))?;
    let TriggerCondition::Event { pattern, .. } = &mut added.condition else {
        return Err(invalid("triggered", "exert:event"));
    };
    *pattern = kir::EventPattern::LinkedStaticApplied { ability };
    Ok(())
}

/// One printed part of a split block, at byte `offset` of it: its text, its
/// self-references, the node spans `rooted` keeps, re-rooted at the part,
/// and the block's reminders. The printed-line check has already run and
/// the returned typed abilities carry the AST from here, so the part keeps no
/// raw ability.
pub(super) fn part_line(
    line: &SourceLine,
    text: &str,
    offset: usize,
    rooted: impl Fn(&str) -> Option<String>,
) -> SourceLine {
    SourceLine {
        recorded_costs: Default::default(),
        node_starts: line
            .node_starts
            .iter()
            .filter_map(|(key, at)| Some((rooted(key)?, *at)))
            .collect(),
        node_ends: line
            .node_ends
            .iter()
            .filter_map(|(key, at)| Some((rooted(key)?, *at)))
            .collect(),
        stops: (line.stops.range(offset..=offset + text.len()))
            .filter_map(|(at, owner)| Some((*at - offset, rooted(owner)?)))
            .collect(),
        reminders: line.reminders.clone(),
        printed_names: line
            .printed_names
            .iter()
            .filter(|(at, _)| offset <= at.start && at.end <= offset + text.len())
            .map(|(at, printed)| (at.start - offset..at.end - offset, printed.clone()))
            .collect(),
        text: text.to_owned(),
        ok: line.ok,
        ability: Default::default(),
    }
}

/// CR 614.12c: an option's ability, read as printed under its anchor word.
fn option_ability(
    ability: ast::AbilityAnchorWordsOptionsItemAbility,
    word: &str,
) -> Result<ast::Ability, Failure> {
    use ast::AbilityAnchorWordsOptionsItemAbility as Option;
    let unworded = |printed: &std::option::Option<String>| match printed {
        None => Ok(Some(word.to_owned())),
        Some(_) => Err(unsupported("compose.kind", "anchor-words:option-word")),
    };
    Ok(match ability {
        Option::Triggered(ability) => {
            let ast::AbilityAnchorWordsOptionsItemAbilityTriggered {
                ability_word,
                trigger,
                condition,
                effects,
                limit,
                variable_constraints,
                action_limit,
            } = *ability;
            ast::Ability::Triggered(Box::new(ast::AbilityTriggered {
                ability_word: unworded(&ability_word)?,
                trigger,
                condition,
                effects,
                limit,
                variable_constraints,
                action_limit,
            }))
        }
        Option::Static(ability) => {
            let ast::AbilityAnchorWordsOptionsItemAbilityStatic {
                ability_word,
                effect,
            } = *ability;
            ast::Ability::Static(Box::new(ast::AbilityStatic {
                ability_word: unworded(&ability_word)?,
                effect,
            }))
        }
        Option::Activated(_) => {
            return Err(unsupported("compose.kind", "anchor-words:option-kind"));
        }
    })
}

/// CR 614.12c, 607.2m: the condition that word `word` of the choice at static
/// ability `choice` is the answer.
pub(super) fn condition(
    definition: &Definition,
    choice: usize,
    word: usize,
) -> Result<kir::Cond, Failure> {
    let Some(StaticEffect::ChooseOnEntry { choice }) =
        (definition.static_abilities.get(choice)).map(|ability| &ability.effect)
    else {
        return Err(invalid("anchor-words", "choice is not an anchor choice"));
    };
    let word = (choice.domain.words())
        .and_then(|words| words.get(word))
        .ok_or_else(|| invalid("anchor-words", "option out of range"))?;
    Ok(kir::Cond::ChoseWord {
        of: Ref::linked(choice.link),
        word: word.clone(),
    })
}

/// Re-root the printed evidence for an ability split from a containing block.
pub(super) fn nested_line(
    line: &SourceLine,
    text: &str,
    shift: usize,
    prefix: &str,
) -> Result<SourceLine, Failure> {
    let rooted = |key: &str| {
        let rest = key.strip_prefix(prefix)?;
        (rest.is_empty() || rest.starts_with('/')).then(|| rest.to_owned())
    };
    let mut part = part_line(line, text, shift, rooted);
    part.recorded_costs = (line.recorded_costs.iter())
        .filter_map(|(key, at)| {
            let at = at.start.checked_sub(shift)?..at.end.checked_sub(shift)?;
            Some((rooted(key)?, at))
        })
        .collect();
    shifted(part, shift)
}

/// `part` with its node offsets counted from byte `shift` of its block.
fn shifted(mut part: SourceLine, shift: usize) -> Result<SourceLine, Failure> {
    for at in part
        .node_starts
        .values_mut()
        .flatten()
        .chain(part.node_ends.values_mut())
    {
        *at = at
            .checked_sub(shift)
            .ok_or_else(|| invalid("lines", "nested node start"))?;
    }
    Ok(part)
}
