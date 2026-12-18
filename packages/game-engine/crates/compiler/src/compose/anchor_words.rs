//! CR 614.12c, 607.2m: an anchor-word block ("As this enters, choose A or
//! B." then one bulleted "A — [ability]" line per word) is read as its
//! choice block followed by one block per option, each option's ability
//! printed under its word. The face's typed abilities and its lines are
//! split together once; everything after reads the split face.
use super::*;
use crate::ingest::{ParseResult, SourceLine};

/// What an anchor-word split made of one block.
#[derive(Clone, Debug)]
pub(super) enum Anchor {
    /// The choice: its printed words in order.
    Choice(Vec<String>),
    /// The ability printed under word `word` of the choice at block `choice`.
    Option { choice: usize, word: usize },
}

/// A face's typed abilities, `None` when they do not decode, and what an
/// anchor-word split made of each block.
pub(super) struct SplitFace {
    pub(super) typed: Option<Vec<ast::Ability>>,
    pub(super) anchors: Vec<Option<Anchor>>,
}

const BULLET: &str = "\u{2022} ";

/// Splits each anchor-word block of `face` in place: its lines become the
/// split lines and the returned typed abilities match them one to one.
/// A face the account declines anyway is returned unsplit.
pub(super) fn split(face: &mut ParseResult) -> Result<SplitFace, Failure> {
    let typed = mtg_contracts::check_unique_json(face.abilities.get())
        .ok()
        .and_then(|()| ast::decode_abilities_str(face.abilities.get()).ok());
    let typed = typed
        .map(|abilities| super::class::split(face, abilities))
        .transpose()?;
    let unsplit = |typed| SplitFace {
        anchors: vec![None; face.lines.len()],
        typed,
    };
    let Some(abilities) = typed else {
        return Ok(unsplit(None));
    };
    if !face.ok
        || face.lines.iter().any(|line| !line.ok)
        || abilities.len() != face.lines.len()
        || !abilities
            .iter()
            .any(|ability| matches!(ability, ast::Ability::AnchorWords(a) if !a.options.is_empty()))
    {
        return Ok(unsplit(Some(abilities)));
    }
    let mut typed = Vec::new();
    let mut lines = Vec::new();
    let mut anchors = Vec::new();
    for (ability, line) in abilities.into_iter().zip(std::mem::take(&mut face.lines)) {
        let ast::Ability::AnchorWords(anchor) = ability else {
            typed.push(ability);
            lines.push(line);
            anchors.push(None);
            continue;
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

/// CR 614.12c: an option links only a triggered ability here; it is read
/// as that ability printed under its anchor word.
fn option_ability(
    ability: ast::AbilityAnchorWordsOptionsItemAbility,
    word: &str,
) -> Result<ast::Ability, Failure> {
    let ast::AbilityAnchorWordsOptionsItemAbility::Triggered(triggered) = ability else {
        return Err(unsupported("compose.kind", "anchor-words:option-kind"));
    };
    let ast::AbilityAnchorWordsOptionsItemAbilityTriggered {
        ability_word,
        trigger,
        condition,
        effects,
        limit,
        variable_constraints,
        action_limit,
    } = *triggered;
    if ability_word.is_some() {
        return Err(unsupported("compose.kind", "anchor-words:option-word"));
    }
    Ok(ast::Ability::Triggered(Box::new(ast::AbilityTriggered {
        ability_word: Some(word.to_owned()),
        trigger,
        condition,
        effects,
        limit,
        variable_constraints,
        action_limit,
    })))
}

/// CR 614.12c, 607.2m: links the triggered abilities an option block added
/// to `definition` (beside `before`) to word `word` of the choice at static
/// ability `choice`. The block must add at least one triggered ability and
/// change nothing else.
pub(super) fn link_option(
    definition: &mut Definition,
    before: &Definition,
    choice: usize,
    word: usize,
) -> Result<(), Failure> {
    let first = before.triggered.len();
    let mut rest = definition.clone();
    rest.triggered.truncate(first);
    if definition.triggered.len() <= first || rest != *before {
        return Err(unsupported("compose.kind", "anchor-words:option-shape"));
    }
    let added = (first..definition.triggered.len())
        .map(|index| u32::try_from(index).map_err(|_| invalid("triggered", "index range")))
        .collect::<Result<Vec<_>, _>>()?;
    match definition
        .static_abilities
        .get_mut(choice)
        .map(|ability| &mut ability.effect)
    {
        Some(StaticEffect::ChooseOnEntry {
            choice: kir::EntryChoiceSpec::Anchor { options },
        }) => options
            .get_mut(word)
            .ok_or_else(|| invalid("anchor-words", "option out of range"))?
            .triggered
            .extend(added),
        _ => return Err(invalid("anchor-words", "choice is not an anchor choice")),
    }
    Ok(())
}

/// Re-root the printed evidence for an ability split from a containing block.
pub(super) fn nested_line(
    line: &SourceLine,
    text: &str,
    shift: usize,
    prefix: &str,
) -> Result<SourceLine, Failure> {
    let mut part = part_line(line, text, shift, |key| {
        let rest = key.strip_prefix(prefix)?;
        (rest.is_empty() || rest.starts_with('/')).then(|| rest.to_owned())
    });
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
