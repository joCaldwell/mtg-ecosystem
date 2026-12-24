//! CR 603.7, 603.12, 113.10: the printed clause of a block's one follow-up
//! trigger or one quoted grant, which a label shows instead of the whole
//! line. Any other count keeps the line; a clause is never required.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{Change, StaticEffect, StaticRule};
use mtg_contracts::{ClauseAt, SourceClause};

/// The face's clauses, sorted by key.
pub(super) fn clauses(
    definition: &Definition,
    labels: &SourceLabels,
    lines: &[SourceLine],
    typed_blocks: &[ast::Ability],
) -> Vec<SourceClause> {
    let mut out: Vec<SourceClause> = followups(definition, lines, typed_blocks)
        .chain(grants(definition, labels, lines, typed_blocks))
        .collect();
    out.sort_by_key(|clause| clause.at);
    out
}

/// The paths of a block's printed delayed and reflexive steps, nested
/// included.
fn printed_followups(tree: &ast::Ability) -> Vec<String> {
    let mut found = BTreeSet::new();
    tree.visit_nodes(|path, node| {
        if let ast::AbilityNode::Step(e) | ast::AbilityNode::Effect(e) = node
            && matches!(
                e,
                ast::Effect::CreateDelayedTrigger(_) | ast::Effect::CreateReflexiveTrigger(_)
            )
        {
            found.insert(path.to_owned());
        }
    });
    found.into_iter().collect()
}

/// CR 603.7, 603.12: a block whose programs create exactly one delayed or
/// reflexive trigger, nested included, labels it with that step's printed
/// sentence, or with the one sentence of its sole reminder that names the
/// trigger's step (a keyword's follow-up, CR 207.2).
fn followups<'a>(
    definition: &'a Definition,
    lines: &'a [SourceLine],
    typed_blocks: &'a [ast::Ability],
) -> impl Iterator<Item = SourceClause> + 'a {
    let mut found: BTreeMap<u32, Vec<&kir::Node>> = BTreeMap::new();
    for program in definition.face_programs() {
        for Instruction::Kernel { node, .. } in &program.instructions {
            node.each_node(&mut |node| {
                let mut texts = node.created_programs();
                if let Some(first) = texts.find_map(|program| program.instructions.first()) {
                    let nodes = found.entry(first.source_block()).or_default();
                    // Both programs of a spell with a program for a paid
                    // cost can hold the one printed trigger.
                    if !nodes.contains(&node) {
                        nodes.push(node);
                    }
                }
            });
        }
    }
    found.into_iter().filter_map(|(block, nodes)| {
        let [node] = nodes[..] else { return None };
        let line = lines.get(block as usize)?;
        let text = match &printed_followups(typed_blocks.get(block as usize)?)[..] {
            [] => keyword_followup(node, &line.reminders)?.to_owned(),
            [path] => {
                let start = (*line.node_starts.get(path)?)?;
                line.printed(sentence(&line.text, start, *line.node_ends.get(path)?)?)?
            }
            _ => return None,
        };
        Some(SourceClause {
            at: ClauseAt::Followup { block },
            text,
        })
    })
}

/// CR 207.2, 603.7: the one sentence of a block's sole reminder naming the
/// step a keyword's delayed trigger waits for.
fn keyword_followup<'a>(node: &kir::Node, reminders: &'a [String]) -> Option<&'a str> {
    let kir::Node::Delayed { ability, .. } = node else {
        return None;
    };
    let Some(kir::EventPattern::StepBegins { step, .. }) = ability.condition.event() else {
        return None;
    };
    let name = match *step {
        BeginningStep::Upkeep => "upkeep",
        BeginningStep::Draw => "draw step",
        BeginningStep::BeginningOfCombat => "beginning of combat",
        BeginningStep::EndOfCombat => "end of combat",
        BeginningStep::End => "end step",
        BeginningStep::PrecombatMain
        | BeginningStep::PostcombatMain
        | BeginningStep::SecondMain
        | BeginningStep::Main => "main phase",
        BeginningStep::Cleanup => "cleanup step",
    };
    let [reminder] = reminders else { return None };
    let reminder = reminder.strip_prefix('(')?.strip_suffix(')')?;
    let mut named = sentences(reminder).filter(|s| s.contains(name));
    let (Some(one), None) = (named.next(), named.next()) else {
        return None;
    };
    Some(one)
}

/// CR 113.10, 114.2: a block with one quoted grant and one quoted ability
/// labels that grant with the text between its quote marks; so does a block
/// with one emblem and one emblem quote. A modal spell repeats a grant in
/// each selection of its modes (CR 700.2): equal grants count as one, and
/// each is labelled. Keyword grants are not sites (they have no quote
/// marks); a spell-rule grant is a site with no clause.
fn grants<'a>(
    definition: &'a Definition,
    labels: &'a SourceLabels,
    lines: &'a [SourceLine],
    typed_blocks: &'a [ast::Ability],
) -> impl Iterator<Item = SourceClause> + 'a {
    // By block, and whether the site is an emblem.
    let mut sites: BTreeMap<(u32, bool), Vec<Option<Site<'a>>>> = BTreeMap::new();
    for (s, ability) in definition.static_abilities.iter().enumerate() {
        let Some(&block) = labels.statics.get(s) else {
            continue;
        };
        let static_ability = s as u32;
        let found = sites.entry((block, false)).or_default();
        match &ability.effect {
            StaticEffect::Continuous(kir::Lasting { changes, .. }) => {
                found.extend(change_sites(changes, |change| ClauseAt::Static {
                    static_ability,
                    change,
                }))
            }
            StaticEffect::EnterAsCopy { exceptions, .. } => {
                for (index, exception) in exceptions.iter().enumerate() {
                    if matches!(exception, kir::CopyException::Ability { .. }) {
                        let at = ClauseAt::Static {
                            static_ability,
                            change: index as u32,
                        };
                        found.push(Some((at, Gives::Exception(exception))));
                    }
                }
            }
            StaticEffect::Rule {
                rule: StaticRule::SpellAbility(_),
                ..
            } => found.push(None),
            _ => {}
        }
    }
    for (step, (block, verb)) in definition.grant_steps().into_iter().enumerate() {
        let step = step as u32;
        if let kir::Verb::CreateEmblem { .. } = verb {
            let at = ClauseAt::Step { step, change: 0 };
            let found = sites.entry((block, true)).or_default();
            found.push(Some((at, Gives::Emblem(verb))));
            continue;
        }
        let found = sites.entry((block, false)).or_default();
        if let kir::Verb::Continuous(kir::Lasting { changes, .. }) = verb {
            found.extend(change_sites(changes, |change| ClauseAt::Step {
                step,
                change,
            }));
        }
        let others = mtg_contracts::grant_step_abilities(verb).count()
            - mtg_contracts::step_grants(verb).count();
        found.extend(std::iter::repeat_n(None, others));
    }
    let labelled = sites.into_iter().filter_map(|((block, emblem), sites)| {
        let sites: Vec<Site<'_>> = sites.into_iter().collect::<Option<_>>()?;
        let (_, gives) = sites.first()?;
        if sites.iter().any(|(_, other)| other != gives) {
            return None;
        }
        let line = lines.get(block as usize)?;
        let [quote] = &quoted_abilities(typed_blocks.get(block as usize)?, emblem)[..] else {
            return None;
        };
        let start = (*line.node_starts.get(quote)?)?;
        let text = line.printed(quote_text(&line.text, start, *line.node_ends.get(quote)?)?)?;
        Some(sites.into_iter().map(move |(at, _)| SourceClause {
            at,
            text: text.clone(),
        }))
    });
    labelled.flatten()
}

/// A place that gives a quoted ability: its clause key and what it gives.
type Site<'a> = (ClauseAt, Gives<'a>);

#[derive(Clone, Copy, PartialEq)]
enum Gives<'a> {
    Ability(&'a kir::GrantedAbility),
    Exception(&'a kir::CopyException),
    Emblem(&'a kir::Verb),
}

/// The printed text of each quote of the one token a block creates.
pub(super) struct TokenQuotes {
    block: usize,
    texts: Vec<(ast::Ability, String)>,
}

/// CR 111.3-111.4: the quotes of a block with exactly one token-creating
/// step, nested included, when the text of each is located. With more, the
/// tokens have no label; one is never required.
pub(super) fn token_quotes(site: &QuotedSite<'_>) -> Option<TokenQuotes> {
    let mut created = vec![];
    site.tree.visit_steps(|_, effect| {
        if let ast::Effect::CreateToken(e) = effect {
            created.push(&e.token);
        }
    });
    let [token] = created[..] else { return None };
    let ast::TokenSpec::SpecifiedTokenSpec(spec) = &**token else {
        return None;
    };
    let line = site.line;
    let texts = super::quoted_abilities(spec.abilities.as_deref()?)
        .map(|ability| {
            let path = quoted_path(ability, site).ok()?;
            let start = (*line.node_starts.get(path)?)?;
            let quote = quote_text(&line.text, start, *line.node_ends.get(path)?)?;
            Some((ability.clone(), line.printed(quote)?))
        })
        .collect::<Option<_>>()?;
    let block = site.block;
    Some(TokenQuotes { block, texts })
}

/// The labels of the token made of `parts`: a block per quote and per
/// keyword that gave an ability, which each of those abilities names. Its
/// programs keep the creator's block index, so each block up to that one
/// holds the token's whole text, never the creator's line.
pub(super) fn token_labels(
    quotes: Option<&TokenQuotes>,
    parts: &[(TokenText<'_>, [usize; 4])],
) -> Option<SourceLabels> {
    let creator = quotes.map_or(0, |quotes| quotes.block);
    let mut labels = SourceLabels::default();
    let mut texts = vec![];
    for (part, [mana, activated, triggered, statics]) in parts {
        let text = match part {
            TokenText::Keyword(keyword) => {
                let phrase = printed_keywords::phrase(keyword)?;
                let mut letters = phrase.chars();
                (letters.next()?.to_uppercase().chain(letters)).collect()
            }
            TokenText::Quote(ability) => {
                let mut quotes = quotes?.texts.iter();
                quotes.find(|(quote, _)| quote == *ability)?.1.clone()
            }
        };
        let block = (creator + 1 + texts.len()) as u32;
        for (list, count) in [
            (&mut labels.mana, mana),
            (&mut labels.activated, activated),
            (&mut labels.triggered, triggered),
            (&mut labels.statics, statics),
        ] {
            list.extend(std::iter::repeat_n(block, *count));
        }
        texts.push(text);
    }
    if texts.is_empty() {
        return None;
    }
    labels.text = texts.join("\n");
    labels.blocks = vec![labels.text.clone(); creator + 1];
    labels.blocks.extend(texts);
    Some(labels)
}

/// The quoted-grant changes of `changes`, by key. A keyword grant never
/// competes for the block's quoted ability, so it is not a site.
fn change_sites<'a>(
    changes: &'a [Change],
    at: impl Fn(u32) -> ClauseAt,
) -> impl Iterator<Item = Option<Site<'a>>> {
    changes
        .iter()
        .enumerate()
        .filter_map(move |(c, change)| match change {
            Change::GrantAbility { ability } => Some(Some((at(c as u32), Gives::Ability(ability)))),
            _ => None,
        })
}

/// The paths of a block's outermost quoted abilities that an emblem has
/// (CR 114.4), or that a grant gives: neither an emblem's nor a token's
/// (CR 111.4).
fn quoted_abilities(tree: &ast::Ability, emblem: bool) -> Vec<String> {
    let mut effects: Vec<(String, bool)> = vec![];
    let mut quotes: Vec<String> = vec![];
    tree.visit_nodes(|path, node| match node {
        ast::AbilityNode::Step(e) | ast::AbilityNode::Effect(e) => effects.push((
            path.to_owned(),
            match e {
                ast::Effect::GetEmblem(_) => emblem,
                ast::Effect::CreateToken(_) => false,
                _ => !emblem,
            },
        )),
        ast::AbilityNode::Ability(_) if !path.is_empty() => {
            let owner = effects
                .iter()
                .filter(|(p, _)| within(path, p))
                .max_by_key(|(p, _)| p.len());
            if owner.map_or(!emblem, |(_, wanted)| *wanted) {
                quotes.push(path.to_owned());
            }
        }
        _ => {}
    });
    let outer = |q: &String| !quotes.iter().any(|o| within(q, o));
    quotes.iter().filter(|q| outer(q)).cloned().collect()
}

/// Whether `path` lies strictly beneath `ancestor`.
fn within(path: &str, ancestor: &str) -> bool {
    path.strip_prefix(ancestor)
        .is_some_and(|tail| tail.starts_with('/'))
}

/// The contents of each pair of double quotes in `text`.
fn quotes(text: &str) -> Vec<std::ops::Range<usize>> {
    let marks: Vec<usize> = text.match_indices('"').map(|(i, _)| i).collect();
    marks
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[open, close]| open + 1..*close)
        .collect()
}

/// CR 113.10: the range between the quote marks around `start..end`, when
/// the node spans all of it (up to its closing period).
fn quote_text(text: &str, start: usize, end: usize) -> Option<std::ops::Range<usize>> {
    let quote = quotes(text)
        .into_iter()
        .find(|q| q.start == start && end <= q.end)?;
    matches!(&text[end..quote.end], "" | ".").then_some(quote)
}

/// The sentences of `text` outside its quotes, trimmed.
fn sentences(text: &str) -> impl Iterator<Item = &str> {
    let mut from = 0;
    sentence_ends(text, 0..text.len())
        .into_iter()
        .map(|i| i + 1)
        .chain([text.len()])
        .map(move |to| {
            let sentence = text[from..to].trim();
            from = to;
            sentence
        })
        .filter(|s| !s.is_empty())
}

/// The periods in `region` of `text` that end a sentence: followed by a
/// space or the region's end, and in no quote other than `region` itself.
fn sentence_ends(text: &str, region: std::ops::Range<usize>) -> Vec<usize> {
    let quotes = quotes(text);
    text[region.clone()]
        .match_indices('.')
        .map(|(i, _)| region.start + i)
        .filter(|&i| i + 1 == region.end || text[i + 1..].starts_with(' '))
        .filter(|&i| !quotes.iter().any(|q| q != &region && q.contains(&i)))
        .collect()
}

/// CR 603.7: the range of the whole sentences holding `start..end`; widening stops at
/// an enclosing quote.
fn sentence(text: &str, start: usize, end: usize) -> Option<std::ops::Range<usize>> {
    let region = quotes(text)
        .into_iter()
        .find(|q| q.start <= start && end <= q.end)
        .unwrap_or(0..text.len());
    let ends = sentence_ends(text, region.clone());
    let from = ends
        .iter()
        .rev()
        .find(|&&i| i < start)
        .map_or(region.start, |i| i + 1);
    let to = ends
        .iter()
        .find(|&&i| i + 1 >= end)
        .map_or(region.end, |i| i + 1);
    let part = text.get(from..to)?;
    Some(from + part.len() - part.trim_start().len()..to - (part.len() - part.trim_end().len()))
}
