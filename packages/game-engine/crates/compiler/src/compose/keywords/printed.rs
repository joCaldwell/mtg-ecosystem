//! The source's own keyword list, and the token grammar of a keyword line (CR
//! 702.1).
use super::*;

/// The source's keyword list (Scryfall `keywords`) and the lowered keywords
/// must name the same whole keywords. A source that lists flash while its
/// AST has no flash block, or the reverse, is rejected rather than given the
/// wrong timing or combat abilities (CR 702.8, 702.9, 702.19).
pub(in crate::compose) fn printed(
    source: &crate::ingest::Source,
    front: &Definition,
    back: Option<&Definition>,
) -> Result<(), Failure> {
    let faces = || std::iter::once(front).chain(back);
    let snow = Atom::Supertype {
        supertype: kir::Supertype::Snow,
    };
    let mut lowered: Vec<KeywordAbility> = faces()
        .flat_map(|face| &face.keywords)
        // It doesn't list snow landwalk.
        .filter(|k| !(k.quality.iter()).any(|quality| quality.0.contains(&snow)))
        .map(|k| k.name)
        .collect();
    // CR 711.2: Scryfall also lists keywords printed under a level symbol.
    if source.is_leveler() {
        for ability in &front.static_abilities {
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
                        lowered.extend(keywords.iter().map(|k| k.name));
                    }
                }
            }
        }
    }
    let mismatch = || unsupported("source.keywords", "keyword list differs from the AST");
    // An absent list cannot witness the AST's keywords; an empty one can.
    let listed: BTreeSet<String> = source
        .keywords()
        .ok_or_else(mismatch)?
        .iter()
        .map(|k| k.to_lowercase())
        .collect();
    // A spell's metadata can index a keyword its effect grants (CR 113.10a,
    // 611.2c). A missing printed keyword still fails.
    let given = |test: &dyn Fn(&kir::Change) -> bool| {
        back.is_none()
            && matches!(
                front.characteristics.kind,
                CardKind::Instant | CardKind::Sorcery
            )
            && front
                .spell_programs()
                .flat_map(|program| &program.instructions)
                .any(|instruction| {
                    matches!(instruction.verb(), Some(kir::Verb::Continuous(kir::Lasting { changes, .. }))
                        if changes.iter().any(test))
                })
    };
    // It lists keywords it names only as counters ("from among menace, ...").
    let counted = |name: KeywordAbility| {
        (faces().flat_map(|face| &face.static_abilities)).any(|ability| {
            matches!(&ability.effect, StaticEffect::EntersWithCounters {
                kind: kir::CounterKind::Keyword { keyword }, .. } if *keyword == name)
        })
    };
    // CR 702.131a: a spell's ascend is one of its steps.
    let ascends = (faces().flat_map(Definition::spell_programs))
        .flat_map(|program| &program.instructions)
        .any(
            |step| matches!(step, Instruction::Kernel { node, .. } if *node == kir::Node::ascend()),
        );
    let protection = |k: KeywordAbility| {
        k.is_color_protection() || k == KeywordAbility::ProtectionFromEverything
    };
    for name in KeywordAbility::ALL {
        if !name.facts().whole || protection(*name) {
            continue;
        }
        // CR 702.11d, 702.14a: the list names the family beside the keyword,
        // and a landwalk of another land by its words.
        let observed = listed.contains(name.name());
        if observed != lowered.iter().any(|k| k.counts_as(*name))
            && !(observed
                && (counted(*name)
                    || (*name == KeywordAbility::Ascend && ascends)
                    || given(&|change| {
                        change.grants_keywords() && change.possible_keywords().contains(name)
                    })))
        {
            return Err(mismatch());
        }
    }
    let intrinsic = faces().any(|face| !face.protection_qualities.is_empty())
        || lowered.iter().any(|k| k.is_color_protection());
    let observed = listed.contains("protection");
    if observed != intrinsic
        && !(observed
            && given(&|change| {
                matches!(
                    change,
                    kir::Change::ColorProtection { .. } | kir::Change::QualityProtection { .. }
                )
            }))
    {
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
