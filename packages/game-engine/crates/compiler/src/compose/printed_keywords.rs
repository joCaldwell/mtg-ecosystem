//! Printed proof of keyword lines, for the
//! [`block_account`](super::block_account).
//!
//! **Supported.** A keyword block, with a printed ability word on equip
//! allowed by CR 207.2c/207.2d, each keyword one of:
//!
//! | Form | Printed | Example |
//! | --- | --- | --- |
//! | no parameter | its name | "Flying", "Prowess", "Myriad" |
//! | a printed number | name and number | "Bushido 1", "Crew 2" |
//! | landwalk for one land subtype (CR 702.14a) | "[subtype]walk" | "Mountainwalk" |
//! | protection from one or two colors (CR 702.16a) | "protection from [color]" | "Protection from black and from red" |
//! | protection from each color (CR 702.16a, 105.1) | "protection from each color" | "Flying, protection from each color" |
//! | a mana cost (CR 702.29a, 702.30a, 702.84a, 702.141a) | name and cost | "Cycling {2}", "Echo {1}{G}" |
//! | ward with one life or discard cost (CR 702.21a, 118.1) | "Ward—[cost]." | "Ward—Pay 3 life.", "Ward—Discard a card." |
//! | typecycling for one subtype or basic lands (CR 702.29e) | "[subtype]cycling" and cost | "Plainscycling {2}", "Basic landcycling {1}" |
//! | affinity for one card type (CR 702.41a) | "affinity for [type]s" | "Affinity for artifacts" |
//! | affinity for a basic land type (CR 702.41a, 205.3i) | "affinity for [type]s" | "Affinity for Islands" |
//! | affinity for a supported compound quality (CR 702.41a) | "Affinity for [quality]" | "Affinity for tokens" |
//! | escape for mana and exiling other cards (CR 702.138a) | exact compound cost | "Escape—{3}{B}{B}, Exile four other cards from your graveyard." |
//! | suspend for a number and a mana cost (CR 702.62a) | "Suspend N—[cost]" | "Suspend 2—{G}" |
//! | flashback for fixed life or a sacrifice, optionally with mana (CR 702.34a) | exact cost | "Flashback—Sacrifice three creatures." |
//! | equip a supported quality (CR 702.6c) | "equip [quality] [cost]" | "Equip legendary creature {3}" |
//! | enchant a lowered permanent restriction (CR 702.5a), its one rendering | "enchant [quality]" | "Enchant creature you control" |
//! | nonbasic landwalk (CR 702.14c) | "nonbasic landwalk" | "Nonbasic landwalk" |
//!
//! Any other cost, quality or further field is declined. Which
//! keywords the card's rules support is the keyword lowerer's question, not
//! this proof's.
//!
//! **Proof.** From the exact printed text, on R5 and R6 alike: each line
//! spells exactly its block's keywords, in order, as the keyword lexer reads
//! them: words and numbers compare, while list separators (",", ";", ".") and
//! the joining "and" do not (the frozen Oracle text prints comma lists and
//! Giant Solifuge's "Trample; haste; shroud" alike); any other token
//! rejects, and the first word is capitalized (CR 702.1a). The line is the
//! normalized Oracle text the parser read the keyword list from, so the
//! separators carry no meaning. A line with a mana cost is exactly its
//! keywords and costs, comma separated, the first capitalized.
//!
//! **Use.** A claimed card whose text differs from its keywords rejects; it
//! never falls back.
use super::*;

/// Whether `block`'s printed `text` spells its keywords: `Ok(false)` for a
/// keyword with no form above, which the account declines as unspelled,
/// and a rejection for a line that differs.
pub(super) fn proved(block: &ast::AbilityKeywords, line: &SourceLine) -> Result<bool, Failure> {
    let ast::AbilityKeywords {
        ability_word,
        keywords,
    } = block;
    let text = line.text.as_str();
    if ability_word.is_none()
        && let [keyword] = keywords.as_slice()
        && keywords::mode_cost_instance(keyword, line)?.is_some()
    {
        return Ok(true);
    }
    if ability_word.is_none()
        && let [keyword] = keywords.as_slice()
        && keywords::deck_construction(keyword)
    {
        if !keywords::deck_construction_line(keyword, text) {
            return Err(unsupported(
                "compose.printed_keywords",
                "printed keyword line differs from its keywords",
            ));
        }
        return Ok(true);
    }
    let text = if ability_word.is_some() {
        if !matches!(keywords.as_slice(), [keyword] if keyword.keyword == "equip") {
            return Ok(false);
        }
        super::ability_word(ability_word, text)?
    } else {
        text
    };
    if matches!(keywords.as_slice(), [keyword] if keyword.keyword == "for mirrodin!"
        && keywords::bare(keyword))
    {
        return Ok(text == "For Mirrodin!");
    }
    let Some(phrases) = keywords.iter().map(phrase).collect::<Option<Vec<_>>>() else {
        return Ok(matches!(keywords.as_slice(), [keyword]
            if keywords::proves_complex_keyword(keyword, text)));
    };
    let spelled = if keywords.iter().any(|k| k.cost.is_some()) {
        let line = phrases.join(", ");
        let mut chars = line.chars();
        chars
            .next()
            .is_some_and(|first| first.to_uppercase().chain(chars).collect::<String>() == text)
    } else {
        spells(text, &phrases)
    };
    if !spelled {
        return Err(unsupported(
            "compose.printed_keywords",
            "printed keyword line differs from its keywords",
        ));
    }
    Ok(true)
}

/// The printed form of one keyword instance this proof reads, or `None`
/// for any other instance (a non-mana cost, a quality outside the forms
/// below, or any further field), which is declined.
fn phrase(keyword: &ast::KeywordInstance) -> Option<String> {
    if keyword.enchant_player == Some(ast::KeywordInstanceEnchantPlayer::Player) {
        return super::keywords::enchant(keyword, "Enchant player")
            .ok()
            .map(|_| "enchant player".into());
    }
    // CR 702.5a: the lowered restriction's one rendering.
    if keyword.keyword == "enchant" && keyword.enchant_player.is_none() {
        return super::keywords::enchant_form(keyword);
    }
    let ast::KeywordInstance {
        keyword: name,
        cost,
        cost_modifications: None,
        restriction: None,
        amount,
        bindings: None,
        variable_constraints: None,
        from,
        filter,
        materials: None,
        companion: None,
        paired_with: None,
        enchant_player: None,
        prototype: None,
        additional_costs: None,
        gift: None,
    } = keyword
    else {
        return None;
    };
    if let (Some(cost), None, None, None) = (cost, amount, from, filter)
        && let Some(printed) = ward_cost(name, cost)
    {
        return Some(printed);
    }
    let mana = match cost {
        None => None,
        Some(cost) => Some(mana_cost(cost)?),
    };
    let fields = filter.as_deref().map(present_fields);
    let fields = fields.as_deref();
    let printed = match (amount.as_deref(), from, filter.as_deref(), &mana) {
        (None, None, None, _) => name.clone(),
        // A keyword with a printed number: "Bushido 1", "Crew 2".
        (Some(ast::KeywordInstanceAmount::Number(count @ 0..)), None, None, None) => {
            format!("{name} {count}")
        }
        // CR 702.14a: "[land type]walk" for one land subtype.
        // CR 702.14c: "nonbasic landwalk".
        (None, None, Some(filter), None)
            if name == "landwalk"
                && fields == Some(&["types", "non_supertypes"])
                && strings(&filter.types) == ["land"]
                && strings(&filter.non_supertypes) == ["basic"] =>
        {
            "nonbasic landwalk".to_owned()
        }
        (None, None, Some(filter), None) if name == "landwalk" => {
            let [subtype] = strings(&filter.subtypes) else {
                return None;
            };
            (fields == Some(&["types", "subtypes"])
                && strings(&filter.types) == ["land"]
                && !subtype.is_empty())
            .then(|| format!("{}walk", subtype.to_lowercase()))?
        }
        // CR 702.29e: "[subtype]cycling" for one subtype, and "basic
        // landcycling".
        (None, None, Some(filter), Some(_)) if name == "typecycling" => {
            if fields == Some(&["types", "supertypes"])
                && strings(&filter.types) == ["land"]
                && strings(&filter.supertypes) == ["basic"]
            {
                "basic landcycling".to_owned()
            } else {
                let [subtype] = strings(&filter.subtypes) else {
                    return None;
                };
                (fields == Some(&["subtypes"]) && !subtype.is_empty())
                    .then(|| format!("{}cycling", subtype.to_lowercase()))?
            }
        }
        // CR 702.41a, 205.3i: "affinity for [basic land type]s"; Plains is
        // its own plural.
        (None, None, Some(filter), None) if name == "affinity" && fields == Some(&["subtypes"]) => {
            let [subtype] = strings(&filter.subtypes) else {
                return None;
            };
            match subtype.as_str() {
                "Plains" => "affinity for plains".to_owned(),
                land @ ("Island" | "Swamp" | "Mountain" | "Forest") => {
                    format!("affinity for {}s", land.to_lowercase())
                }
                _ => return None,
            }
        }
        // CR 702.41a: "affinity for [card type]s".
        (None, None, Some(filter), None) if name == "affinity" => {
            let [kind] = strings(&filter.types) else {
                return None;
            };
            if fields != Some(&["types"]) || kind.is_empty() {
                return None;
            }
            format!("affinity for {kind}s")
        }
        // CR 702.16a, 105.1: protection from each of the five colors.
        (None, Some(from), None, None)
            if name == "protection"
                && matches!(from.as_slice(), [ast::ProtectionScope::AllColors(_)]) =>
        {
            "protection from each color".to_owned()
        }
        // CR 702.16a: protection from one color, or from two printed as
        // "from [color] and from [color]".
        (None, Some(from), None, None) if name == "protection" && matches!(from.len(), 1 | 2) => {
            let colors = from
                .iter()
                .map(|scope| match scope {
                    ast::ProtectionScope::Color(scope) => Some(scope.color.as_str()),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?;
            format!("protection from {}", colors.join(" and from "))
        }
        _ => return None,
    };
    Some(match mana {
        Some(mana) => format!("{printed} {mana}"),
        None => printed,
    })
}

/// CR 702.21a, 118.1: ward with one non-mana cost is printed after a dash,
/// as the sentence "Ward—Pay 3 life." or "Ward—Discard a card."
fn ward_cost(name: &str, cost: &[ast::Cost]) -> Option<String> {
    let printed = match cost {
        [ast::Cost::PayLife(life)] => match (&*life.amount, &life.multiplier) {
            (ast::Amount::Fixed(n), None) if n.value >= 0 => format!("Pay {} life", n.value),
            _ => return None,
        },
        [ast::Cost::Discard(discard)] => {
            let ast::CostDiscard { what, random: None } = &**discard else {
                return None;
            };
            let ast::CostDiscardWhat::ObjectRef(what) = &**what else {
                return None;
            };
            let (filter, 1) = costs::chosen_objects(what)? else {
                return None;
            };
            (present_fields(filter) == ["cls"] && filter.cls == Some(ast::ObjectFilterCls::Card))
                .then(|| "Discard a card".to_owned())?
        }
        _ => return None,
    };
    (name == "ward").then(|| format!("ward—{printed}."))
}

/// A cost of only mana symbols, printed as "{2}{W}".
fn mana_cost(cost: &[ast::Cost]) -> Option<String> {
    let mut printed = String::new();
    for part in cost {
        let ast::Cost::Mana(mana) = part else {
            return None;
        };
        if mana.multiplier.is_some() {
            return None;
        }
        for symbol in &mana.symbols {
            printed.push_str(&format!("{{{symbol}}}"));
        }
    }
    (!printed.is_empty()).then_some(printed)
}

/// CR 702.1a: `text` lists exactly `phrases`, in order, the first
/// capitalized. It is read with the keyword lowerer's lexer (the grammar's
/// own token boundaries): list separators (",", ";", a final "." and the
/// joining "and") are not compared, so every keyword-list form the grammar
/// reads holds, and any other token (a possessive, a symbol, a parenthesis,
/// a further word) differs.
fn spells(text: &str, phrases: &[String]) -> bool {
    use keywords::LineToken;
    let words = |text: &str| -> Option<Vec<String>> {
        keywords::lex_line(text)
            .into_iter()
            .filter_map(|token| match token {
                LineToken::Punct(',' | ';' | '.') => None,
                LineToken::Word {
                    value,
                    possessive: false,
                } if value == "and" => None,
                LineToken::Word {
                    value,
                    possessive: false,
                }
                | LineToken::Number(value) => Some(Some(value)),
                _ => Some(None),
            })
            .collect()
    };
    !phrases.is_empty()
        && text.starts_with(|c: char| c.is_ascii_uppercase())
        && words(text).is_some_and(|printed| words(&phrases.join(" ")) == Some(printed))
}

#[cfg(test)]
mod tests {
    use super::phrase;
    use crate::ast;

    #[test]
    fn keyword_instance_phrases_and_declines() {
        for row in [
            r#"{"keyword":"prowess"}|prowess"#,
            r#"{"keyword":"crew","amount":2}|crew 2"#,
            r#"{"keyword":"landwalk","filter":{"types":["land"],"subtypes":["Mountain"]}}|mountainwalk"#,
            r#"{"keyword":"landwalk","filter":{"types":["land"],"nonSupertypes":["basic"]}}|nonbasic landwalk"#,
            r#"{"keyword":"protection","from":[{"scope":"color","color":"black"},{"scope":"color","color":"red"}]}|protection from black and from red"#,
            r#"{"keyword":"protection","from":[{"scope":"all-colors"}]}|protection from each color"#,
            r#"{"keyword":"echo","cost":[{"cost":"mana","symbols":["1","G"]}]}|echo {1}{G}"#,
            r#"{"keyword":"typecycling","filter":{"subtypes":["Plains"]},"cost":[{"cost":"mana","symbols":["2"]}]}|plainscycling {2}"#,
            r#"{"keyword":"typecycling","filter":{"types":["land"],"supertypes":["basic"]},"cost":[{"cost":"mana","symbols":["1","G"]}]}|basic landcycling {1}{G}"#,
            r#"{"keyword":"affinity","filter":{"types":["artifact"]}}|affinity for artifacts"#,
            r#"{"keyword":"affinity","filter":{"subtypes":["Island"]}}|affinity for islands"#,
            r#"{"keyword":"affinity","filter":{"subtypes":["Plains"]}}|affinity for plains"#,
            r#"{"keyword":"enchant","filter":{"cls":"permanent"}}|enchant permanent"#,
            r#"{"keyword":"enchant","filter":{"cls":"permanent","types":["land"]}}|enchant land"#,
            r#"{"keyword":"enchant","filter":{"types":["creature"],"control":"you"}}|enchant creature you control"#,
            r#"{"keyword":"ward","cost":[{"cost":"pay-life","amount":{"amount":"fixed","value":3}}]}|ward—Pay 3 life."#,
            r#"{"keyword":"ward","cost":[{"cost":"discard","what":{"ref":"filter","count":{"amount":"fixed","value":1},"filter":{"cls":"card"}}}]}|ward—Discard a card."#,
            r#"{"keyword":"affinity","filter":{"subtypes":["Faerie"]}}|"#,
            r#"{"keyword":"affinity","filter":{"subtypes":["Island"],"supertypes":["snow"]}}|"#,
            r#"{"keyword":"cycling","cost":[{"cost":"pay-life","amount":{"amount":"fixed","value":2}}]}|"#,
            r#"{"keyword":"enchant","filter":{"cls":"card","types":["creature"]}}|"#,
            r#"{"keyword":"reinforce","amount":1,"cost":[{"cost":"mana","symbols":["W"]}]}|"#,
            r#"{"keyword":"landwalk","filter":{"types":["land"],"supertypes":["legendary"]}}|"#,
            r#"{"keyword":"protection","from":[{"scope":"color","color":"white"},{"scope":"color","color":"blue"},{"scope":"color","color":"black"}]}|"#,
            r#"{"keyword":"protection","from":[{"scope":"everything"}]}|"#,
            r#"{"keyword":"ward","cost":[{"cost":"mana","symbols":["1"]},{"cost":"pay-life","amount":{"amount":"fixed","value":1}}]}|"#,
            r#"{"keyword":"ward","cost":[{"cost":"discard","what":{"ref":"filter","count":{"amount":"fixed","value":2},"filter":{"cls":"card"}}}]}|"#,
        ] {
            let (raw, exp) = row.split_once('|').unwrap();
            let got = phrase(&serde_json::from_str::<ast::KeywordInstance>(raw).unwrap());
            assert_eq!(got.as_deref(), (!exp.is_empty()).then_some(exp), "{raw}");
        }
    }
}
