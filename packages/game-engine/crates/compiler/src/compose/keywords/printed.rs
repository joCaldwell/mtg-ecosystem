//! Printed keyword line verification and token grammar (CR 702.1).
use super::*;

/// The source's keyword list (Scryfall `keywords`) and the lowered intrinsic
/// keywords must name the same evergreen keywords. A source that lists Flash
/// while its AST has no flash block, or the reverse, is rejected rather than
/// given the wrong timing or combat abilities (CR 702.8, 702.9, 702.19).
pub(in crate::compose) fn printed(
    source: &crate::ingest::Source,
    lowered: &[KeywordAbility],
    has_qualities: bool,
) -> Result<(), Failure> {
    check_printed(source, lowered, has_qualities, |_| false)
}

pub(in crate::compose) fn printed_with_grants(
    source: &crate::ingest::Source,
    definition: &Definition,
) -> Result<(), Failure> {
    // CR 711.2: Scryfall also lists keywords printed under a level symbol.
    let mut printed = std::borrow::Cow::Borrowed(&definition.keywords);
    if source.is_leveler() {
        for ability in &definition.static_abilities {
            if let StaticEffect::Continuous(kir::Lasting {
                hold:
                    kir::Open {
                        scope: kir::Scope::Source,
                        condition: Some(_),
                    },
                changes,
            }) = &ability.effect
            {
                for change in changes {
                    if let kir::Change::AddKeywords { keywords } = change {
                        printed.to_mut().extend(keywords);
                    }
                }
            }
        }
    }
    check_printed(
        source,
        &printed,
        !definition.protection_qualities.is_empty(),
        |ability| {
            matches!(
            definition.characteristics.kind,
            CardKind::Instant | CardKind::Sorcery
        ) && definition
            .spell_programs()
            .flat_map(|program| &program.instructions)
            .any(|instruction| {
                matches!(instruction.verb(), Some(kir::Verb::Continuous(kir::Lasting { changes, .. }))
                    if changes.iter().any(|change| match ability {
                        Some(k) => change.grants_keywords() && change.possible_keywords().contains(k),
                        None => matches!(change, kir::Change::ColorProtection { .. } | kir::Change::QualityProtection { .. }),
                    }))
            })
        },
    )
}

fn check_printed(
    source: &crate::ingest::Source,
    lowered: &[KeywordAbility],
    has_qualities: bool,
    also_granted: impl Fn(Option<&KeywordAbility>) -> bool,
) -> Result<(), Failure> {
    let mismatch = || unsupported("source.keywords", "keyword list differs from the AST");
    // An absent list cannot witness the AST's keywords; an empty one can.
    let listed: BTreeSet<String> = source
        .keywords()
        .ok_or_else(mismatch)?
        .iter()
        .map(|k| k.to_lowercase())
        .collect();
    for (name, ability) in TABLE {
        let observed = listed.contains(*name);
        if observed == lowered.contains(ability) {
            continue;
        }
        // A spell's metadata can index a combat keyword its effect grants
        // (CR 113.10a, 611.2c). The exact lowered grant accounts for this
        // extra tag. A missing intrinsic keyword still fails the test.
        if observed && also_granted(Some(ability)) {
            continue;
        }
        return Err(mismatch());
    }
    let intrinsic = has_qualities || lowered.iter().any(|k| k.is_color_protection());
    if listed.contains("protection") != intrinsic && (intrinsic || !also_granted(None)) {
        return Err(mismatch());
    }
    // Scryfall lists both "Landwalk" and the exact "[type]walk" keyword.
    let landwalks: BTreeSet<String> = lowered
        .iter()
        .filter_map(|k| LANDWALK.iter().find(|(_, a)| a == k))
        .map(|(name, _)| format!("{}walk", name.to_lowercase()))
        .collect();
    let listed_landwalks: BTreeSet<String> = listed
        .iter()
        .filter(|k| k.ends_with("walk") && *k != "landwalk")
        .cloned()
        .collect();
    if listed.contains("landwalk") != !landwalks.is_empty() || listed_landwalks != landwalks {
        return Err(mismatch());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::compose) enum LineToken {
    Word {
        value: String,
        possessive: bool,
    },
    Number(String),
    Symbol,
    /// A quoted literal name in a name slot. Its words are not rules text.
    Name,
    Punct(char),
}

/// Tokenize a normalized Oracle line using the same word/number/symbol
/// boundaries, horizontal-whitespace handling, and possessive flags as
/// `packages/oracle-parser/src/lexer.ts`. Notably letters and ASCII digits never
/// merge (`"afterlife1"` lexes to `afterlife`, `1`).
pub(in crate::compose) fn lex_line(line: &str) -> Vec<LineToken> {
    const CONTRACTIONS: &[&str] = &[
        "can't",
        "don't",
        "doesn't",
        "isn't",
        "aren't",
        "won't",
        "wasn't",
        "weren't",
        "hasn't",
        "haven't",
        "hadn't",
        "didn't",
        "couldn't",
        "shouldn't",
        "wouldn't",
        "it's",
        "that's",
        "there's",
        "they're",
        "you're",
        "you've",
        "he's",
        "she's",
        "what's",
        "who's",
        "let's",
    ];
    let chars: Vec<char> = line.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == ' ' || c == '\t' {
            i += 1;
            continue;
        }
        if c == '{'
            && let Some(rel) = chars[i + 1..].iter().position(|&d| d == '}')
        {
            tokens.push(LineToken::Symbol);
            i += rel + 2;
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            tokens.push(LineToken::Number(chars[start..i].iter().collect()));
            continue;
        }
        if c.is_alphabetic() {
            let start = i;
            while i < chars.len() {
                let d = chars[i];
                if d.is_alphabetic()
                    || ((d == '\'' || d == '-')
                        && chars.get(i + 1).is_some_and(|n| n.is_alphabetic()))
                {
                    i += 1;
                } else {
                    break;
                }
            }
            let mut value: String = chars[start..i].iter().collect::<String>().to_lowercase();
            let mut possessive = false;
            if !CONTRACTIONS.contains(&value.as_str()) {
                if let Some(stem) = value.strip_suffix("'s") {
                    value = stem.to_owned();
                    possessive = true;
                } else if chars.get(i) == Some(&'\'') && value.ends_with('s') {
                    i += 1;
                    possessive = true;
                }
            }
            tokens.push(LineToken::Word { value, possessive });
            continue;
        }
        if c == '"'
            && let Some(LineToken::Word {
                value,
                possessive: false,
            }) = tokens.last()
            && ["named", "create", "creates"].contains(&value.as_str())
            && let Some(width) = quoted_width(&chars[i..])
        {
            tokens.push(LineToken::Name);
            i += width;
            continue;
        }
        tokens.push(LineToken::Punct(c));
        i += 1;
    }
    tokens
}

/// Characters of the JSON string literal that opens `chars`, quotes included.
fn quoted_width(chars: &[char]) -> Option<usize> {
    let mut end = 1;
    while *chars.get(end)? != '"' {
        end += if chars[end] == '\\' { 2 } else { 1 };
    }
    Some(end + 1)
}

fn consume_word<'a>(tokens: &'a [LineToken], expected: &str) -> Option<&'a [LineToken]> {
    match tokens {
        [
            LineToken::Word {
                value,
                possessive: false,
            },
            tail @ ..,
        ] if value == expected => Some(tail),
        _ => None,
    }
}

fn consume_words<'a>(mut tokens: &'a [LineToken], words: &[&str]) -> Option<&'a [LineToken]> {
    for word in words {
        tokens = consume_word(tokens, word)?;
    }
    Some(tokens)
}

/// Consume one inter-keyword separator matching `parseKeywordLine`
/// (`packages/oracle-parser/src/parser/keywords.ts:524-533`): `,`, `;`, `, and`,
/// `; and`, or bare non-possessive `and`.
fn consume_separator(tokens: &[LineToken]) -> Option<&[LineToken]> {
    match tokens {
        [
            LineToken::Punct(',' | ';'),
            LineToken::Word {
                value,
                possessive: false,
            },
            tail @ ..,
        ] if value == "and" => Some(tail),
        [LineToken::Punct(',' | ';'), tail @ ..] => Some(tail),
        [
            LineToken::Word {
                value,
                possessive: false,
            },
            tail @ ..,
        ] if value == "and" => Some(tail),
        _ => None,
    }
}

/// Consume one repeated protection separator matching `parseProtectionScopes`
/// (`packages/oracle-parser/src/parser/keywords.ts:248-252`): `, from`,
/// `, and from`, or `and from`.
fn consume_protection_separator(tokens: &[LineToken]) -> Option<&[LineToken]> {
    let after_sep = match tokens {
        [
            LineToken::Punct(','),
            LineToken::Word {
                value,
                possessive: false,
            },
            tail @ ..,
        ] if value == "and" => tail,
        [LineToken::Punct(','), tail @ ..] => tail,
        [
            LineToken::Word {
                value,
                possessive: false,
            },
            tail @ ..,
        ] if value == "and" => tail,
        _ => return None,
    };
    consume_word(after_sep, "from")
}

/// Consume one supported keyword token-for-token using the non-possessive
/// word/number rules of `packages/oracle-parser/src/parser/keywords.ts`.
fn consume_keyword<'a>(
    keyword: &ast::KeywordInstance,
    tokens: &'a [LineToken],
) -> Option<&'a [LineToken]> {
    if is_triggered(keyword) {
        if keyword.cost.is_some() || keyword.filter.is_some() || keyword.from.is_some() {
            return None;
        }
        let (name, parameterized) = TRIGGERED.iter().find(|(n, _)| *n == keyword.keyword)?;
        let words: Vec<&str> = name.split(' ').collect();
        let rest = consume_words(tokens, &words)?;
        return match (parameterized, amount(keyword)) {
            (false, None) => Some(rest),
            (true, Some(n)) => match rest {
                [LineToken::Number(digits), tail @ ..] if *digits == n.to_string() => Some(tail),
                _ => None,
            },
            _ => None,
        };
    }
    if keyword.cost.is_some() || keyword.amount.is_some() {
        return None;
    }
    if keyword.keyword == "landwalk" {
        if keyword.from.is_some() {
            return None;
        }
        let ability = basic_landwalk(keyword.filter.as_deref()?)?;
        let name = LANDWALK
            .iter()
            .find(|(_, a)| *a == ability)
            .map(|(name, _)| format!("{}walk", name.to_ascii_lowercase()))?;
        return consume_word(tokens, &name);
    }
    if keyword.filter.is_some() {
        return None;
    }
    if let Some(from) = &keyword.from {
        if keyword.keyword != "protection" {
            return None;
        }
        let p = protection(from).ok()?;
        let mut rest = consume_words(tokens, &["protection", "from"])?;
        for (i, name) in p.names.iter().enumerate() {
            if i > 0 {
                rest = consume_protection_separator(rest)?;
            }
            for word in name.to_lowercase().split_whitespace() {
                rest = consume_word(rest, word)?;
            }
        }
        return Some(rest);
    }
    let (name, _) = TABLE.iter().find(|(name, _)| *name == keyword.keyword)?;
    let mut rest = tokens;
    for part in name.split(' ') {
        rest = consume_word(rest, part)?;
    }
    Some(rest)
}

/// The keyword line prints each listed keyword left-to-right under the parser
/// token grammar (`lexer.ts` + `parseKeywordLine`) with at most one terminal
/// period, and every triggered instance matches its rule spelling and
/// source `keywords` entry (CR 702.1); an absent list lists none.
pub(in crate::compose) fn triggered_printed(
    keywords: &[ast::KeywordInstance],
    text: &str,
    source: &crate::ingest::Source,
) -> Result<(), Failure> {
    let tokens = lex_line(text);
    let body = tokens
        .strip_suffix(&[LineToken::Punct('.')])
        .unwrap_or(tokens.as_slice());
    let listed: BTreeSet<String> = source
        .keywords()
        .into_iter()
        .flatten()
        .map(|k| k.to_lowercase())
        .collect();
    let mut rest = body;
    for (index, keyword) in keywords.iter().enumerate() {
        let triggered = is_triggered(keyword);
        let reject = || {
            if triggered {
                unsupported("keyword", format!("keyword:{}:printed", keyword.keyword))
            } else {
                unsupported("keyword", "keyword:triggered:printed")
            }
        };
        if index > 0 {
            rest = consume_separator(rest)
                .ok_or_else(|| unsupported("keyword", "keyword:triggered:printed"))?;
        }
        rest = consume_keyword(keyword, rest).ok_or_else(reject)?;
        if triggered && !listed.contains(&keyword.keyword) {
            return Err(reject());
        }
    }
    if !rest.is_empty() {
        return Err(unsupported("keyword", "keyword:triggered:printed"));
    }
    Ok(())
}

/// CR 702.1, 113.2c: every occurrence of a reviewed triggered keyword anywhere
/// on a face's normalized lines (parser-aligned token scan across every block
/// kind) must be accounted for by the exact lowered AST keyword instance at the
/// same block, in order, with the same spelling.
pub(in crate::compose) fn triggered_instances_printed(
    lines: &[String],
    abilities: &[ast::Ability],
) -> Result<(), Failure> {
    let mismatch = || unsupported("keyword", "keyword:triggered:printed_instances");
    if abilities.len() != lines.len() {
        return Err(mismatch());
    }
    let mut printed = Vec::new();
    for (block, line) in lines.iter().enumerate() {
        let tokens = lex_line(line);
        let mut i = 0;
        while i < tokens.len() {
            // A name of several words ("battle cry") matches them in order.
            let found = TRIGGERED.iter().find_map(|(name, parameterized)| {
                let words: Vec<&str> = name.split(' ').collect();
                words
                    .iter()
                    .enumerate()
                    .all(|(k, w)| {
                        matches!(tokens.get(i + k), Some(LineToken::Word { value, .. }) if value == w)
                    })
                    .then_some((name, parameterized, words.len()))
            });
            if let Some((name, parameterized, width)) = found {
                let next = i + width;
                if *parameterized {
                    if let Some(LineToken::Number(n)) = tokens.get(next) {
                        printed.push((block, format!("{name} {n}")));
                        i = next + 1;
                        continue;
                    }
                    if let Some(LineToken::Word { value: w, .. }) = tokens.get(next)
                        && w == "x"
                    {
                        printed.push((block, format!("{name} x")));
                        i = next + 1;
                        continue;
                    }
                }
                printed.push((block, (*name).to_owned()));
                i = next;
                continue;
            }
            i += 1;
        }
    }
    let mut parsed = Vec::new();
    for (block, ability) in abilities.iter().enumerate() {
        // CR 111.4, 113.2c: a marker may be read by a filter and
        // printed on a created token in the same block. Each mention
        // accounts for one word, but only the token gains the trigger.
        ability.visit_operands(|_, node| {
            let mut mention = |name: &str| {
                if TRIGGERED.contains(&(name, false)) {
                    parsed.push((block, name.to_owned()));
                }
            };
            match node {
                ast::AbilityNode::Filter(filter) => {
                    for name in filter
                        .with_ability
                        .iter()
                        .chain(&filter.without_ability)
                        .flatten()
                    {
                        mention(name);
                    }
                }
                ast::AbilityNode::Step(ast::Effect::CreateToken(effect)) => {
                    if let ast::TokenSpec::SpecifiedTokenSpec(token) = &*effect.token {
                        for keyword in &token.keywords {
                            mention(&keyword.keyword);
                        }
                    }
                }
                _ => {}
            }
        });
        let keywords: Vec<&ast::KeywordInstance> = match ability {
            ast::Ability::Keywords(ability) => ability.keywords.iter().collect(),
            // CR 113.10: a keyword a static grants to permanents, or to
            // spells as they are cast.
            ast::Ability::Static(ability) => crate::rules::static_grant_keywords(&ability.effect),
            // CR 113.10, 611.2a, 611.2f: a keyword a resolving instruction
            // grants to spells as they are cast, or to the next spell cast.
            ast::Ability::Triggered(ability) => {
                instruction_grant_keywords(block, &ability.effects, &mut parsed);
                continue;
            }
            ast::Ability::Activated(ability) => {
                instruction_grant_keywords(block, &ability.effects, &mut parsed);
                continue;
            }
            _ => continue,
        };
        for keyword in keywords {
            let name = keyword.keyword.as_str();
            if let Some((name, parameterized)) = TRIGGERED.iter().find(|(n, _)| *n == name) {
                let item = match (parameterized, keyword.amount.as_deref()) {
                    (false, None) => (*name).to_owned(),
                    (true, Some(ast::KeywordInstanceAmount::Number(n @ 0..))) => {
                        format!("{name} {n}")
                    }
                    _ => return Err(mismatch()),
                };
                parsed.push((block, item));
            }
        }
    }
    if printed != parsed {
        return Err(mismatch());
    }
    Ok(())
}

/// The triggered cast keywords a resolving instruction of block `block`
/// grants to spells as they are cast, or to the next spell cast.
fn instruction_grant_keywords(
    block: usize,
    effects: &[ast::Sentence],
    parsed: &mut Vec<(usize, String)>,
) {
    let mut push = |name: &str| {
        if TRIGGERED.iter().any(|(n, _)| *n == name) {
            parsed.push((block, name.to_owned()));
        }
    };
    for step in effects.iter().flat_map(|body| &body.steps) {
        match step {
            ast::Effect::GrantCastKeyword(grant) => push(crate::rules::cast_keyword_name(grant)),
            ast::Effect::ModifySpellsCast(e) => {
                for modifier in &e.modifiers {
                    let ast::EffectModifySpellsCastModifiersItem::Abilities(m) = modifier else {
                        continue;
                    };
                    for grant in &m.abilities {
                        if let ast::GainedAbility::Keyword(g) = grant {
                            push(g.keyword.keyword.as_str());
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
