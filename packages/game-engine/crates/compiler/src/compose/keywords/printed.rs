//! The source's own keyword list, and the token grammar of a keyword line (CR
//! 702.1).
use super::*;

/// Scryfall indexes a card's own abilities and some mentions elsewhere
/// in the text (https://scryfall.com/docs/api/cards#gameplay-fields).
/// Keep that distinction while the checked AST still has its printed roles.
#[derive(Default)]
pub(in crate::compose) struct Evidence {
    required: BTreeSet<&'static str>,
    mentioned: BTreeSet<&'static str>,
}

impl Evidence {
    fn record(&mut self, name: KeywordAbility, required: bool) {
        // CR 702.11d, 702.14a: named abilities can also index their family.
        for &family in KeywordAbility::ALL {
            if family.facts().whole && name.counts_as(family) {
                self.mentioned.insert(family.name());
                if required {
                    self.required.insert(family.name());
                }
            }
        }
    }

    fn word(&mut self, word: &str) {
        if word == "protection" {
            self.mentioned.insert("protection");
        } else if let Some(name) = held_keyword(word) {
            self.record(name, false);
        }
    }

    /// Only a successfully lowered block supplies evidence. Level bands
    /// are already split into their own printed blocks (CR 711.2).
    pub(in crate::compose) fn block(&mut self, ability: &ast::Ability, indexed: bool) {
        use ast::AbilityNode as N;
        ability.visit_tree(|_, event| match event {
            ast::TreeEvent::Node(N::Keyword(keyword)) => {
                let intrinsic = indexed
                    && matches!(ability, ast::Ability::Keywords(row)
                    if row.keywords.iter().any(|one| std::ptr::eq(one, keyword)));
                if keyword.keyword == "protection" {
                    self.mentioned.insert("protection");
                    if intrinsic {
                        self.required.insert("protection");
                    }
                } else if let Some(name) =
                    named(keyword).or_else(|| KeywordAbility::named(&keyword.keyword))
                {
                    // CR 702.14: a qualified snow walk has no consistent
                    // index entry. Its printed quality was proved by the recipe.
                    let qualified = name == KeywordAbility::Landwalk
                        && keyword.filter.as_deref().is_some_and(|filter| {
                            strings(&filter.supertypes).iter().any(|s| s == "snow")
                        });
                    self.record(name, intrinsic && !qualified);
                }
            }
            ast::TreeEvent::Node(N::Filter(filter)) => {
                for word in strings(&filter.with_ability)
                    .iter()
                    .chain(strings(&filter.without_ability))
                    .chain(&filter.ability_keyword)
                {
                    self.word(word);
                }
            }
            ast::TreeEvent::Node(N::CastFilter(filter)) => {
                for word in strings(&filter.with_ability)
                    .iter()
                    .chain(strings(&filter.without_ability))
                    .chain(&filter.ability_keyword)
                {
                    self.word(word);
                }
            }
            // CR 122.1b: a keyword counter mentions the ability it gives.
            ast::TreeEvent::Node(N::Counter(counter)) => self.word(&counter.r#type),
            _ => {}
        });
    }

    pub(in crate::compose) fn check(&self, source: &crate::ingest::Source) -> Result<(), Failure> {
        let mismatch = || unsupported("source.keywords", "keyword list differs from the AST");
        let listed: BTreeSet<_> = source
            .keywords()
            .ok_or_else(mismatch)?
            .iter()
            .map(|word| word.to_lowercase())
            .collect();
        if self.required.iter().any(|word| !listed.contains(*word))
            || listed.iter().any(|word| {
                (word == "protection"
                    || KeywordAbility::named(word).is_some_and(|k| k.facts().whole))
                    && !self.mentioned.contains(word.as_str())
            })
        {
            return Err(mismatch());
        }
        Ok(())
    }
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
