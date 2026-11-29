//! Printed proof of keyword lines, for the
//! [`block_account`](super::block_account).
//!
//! **Supported.** A keyword block with no ability word, each keyword one of:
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
//! | enchant one card type, or permanent (CR 702.5a) | "enchant [type]" | "Enchant creature", "Enchant permanent" |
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
use serde_json::json;

/// Whether `block`'s printed `text` spells its keywords: `Ok(false)` for a
/// keyword with no form above, which the account declines as unspelled,
/// and a rejection for a line that differs.
pub(super) fn proved(block: &ast::AbilityKeywords, text: &str) -> Result<bool, Failure> {
    let ast::AbilityKeywords {
        ability_word: None,
        keywords,
    } = block
    else {
        return Ok(false);
    };
    let Some(phrases) = keywords.iter().map(phrase).collect::<Option<Vec<_>>>() else {
        return Ok(false);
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
        && let Some(printed) = ward_cost(name, &archived(cost))
    {
        return Some(printed);
    }
    let mana = match cost {
        None => None,
        Some(cost) => Some(mana_cost(&archived(cost))?),
    };
    let printed = match (amount, from, filter, &mana) {
        (None, None, None, _) => name.clone(),
        // A keyword with a printed number: "Bushido 1", "Crew 2".
        (Some(amount), None, None, None) => {
            let count = archived(amount).as_u64()?;
            format!("{name} {count}")
        }
        // CR 702.14a: "[land type]walk" for one land subtype.
        // CR 702.14c: "nonbasic landwalk".
        (None, None, Some(filter), None)
            if name == "landwalk"
                && archived(filter) == json!({"types": ["land"], "nonSupertypes": ["basic"]}) =>
        {
            "nonbasic landwalk".to_owned()
        }
        (None, None, Some(filter), None) if name == "landwalk" => {
            let filter = archived(filter);
            let [subtype] = filter.get("subtypes")?.as_array()?.as_slice() else {
                return None;
            };
            (filter.as_object()?.len() == 2 && filter["types"] == json!(["land"]))
                .then(|| {
                    format!(
                        "{}walk",
                        subtype.as_str().unwrap_or_default().to_lowercase()
                    )
                })
                .filter(|walk| walk.len() > "walk".len())?
        }
        // CR 702.29e: "[subtype]cycling" for one subtype, and "basic
        // landcycling".
        (None, None, Some(filter), Some(_)) if name == "typecycling" => {
            let filter = archived(filter);
            if filter == json!({"types": ["land"], "supertypes": ["basic"]}) {
                "basic landcycling".to_owned()
            } else {
                let [subtype] = filter.get("subtypes")?.as_array()?.as_slice() else {
                    return None;
                };
                let subtype = subtype.as_str()?.to_lowercase();
                (filter.as_object()?.len() == 1 && !subtype.is_empty())
                    .then(|| format!("{subtype}cycling"))?
            }
        }
        // CR 702.41a: "affinity for [card type]s"; CR 702.5a: "enchant
        // [card type]".
        // CR 702.5a: "enchant permanent".
        (None, None, Some(filter), None)
            if name == "enchant" && archived(filter) == json!({"cls": "permanent"}) =>
        {
            "enchant permanent".to_owned()
        }
        // CR 702.41a, 205.3i: "affinity for [basic land type]s"; Plains is
        // its own plural.
        (None, None, Some(filter), None)
            if name == "affinity"
                && archived(filter)
                    .as_object()
                    .is_some_and(|f| f.len() == 1 && f.contains_key("subtypes")) =>
        {
            let filter = archived(filter);
            let [subtype] = filter.get("subtypes")?.as_array()?.as_slice() else {
                return None;
            };
            match subtype.as_str()? {
                "Plains" => "affinity for plains".to_owned(),
                land @ ("Island" | "Swamp" | "Mountain" | "Forest") => {
                    format!("affinity for {}s", land.to_lowercase())
                }
                _ => return None,
            }
        }
        (None, None, Some(filter), None) if matches!(name.as_str(), "affinity" | "enchant") => {
            let filter = archived(filter);
            let [kind] = filter.get("types")?.as_array()?.as_slice() else {
                return None;
            };
            let single = filter.as_object()?.len() == 1;
            let kind = kind.as_str().filter(|k| single && !k.is_empty())?;
            match name.as_str() {
                "affinity" => format!("affinity for {kind}s"),
                _ => format!("enchant {kind}"),
            }
        }
        // CR 702.16a, 105.1: protection from each of the five colors.
        (None, Some(from), None, None)
            if name == "protection"
                && matches!(from.as_slice(), [scope] if archived(scope) == serde_json::json!({"scope": "all-colors"})) =>
        {
            "protection from each color".to_owned()
        }
        // CR 702.16a: protection from one color, or from two printed as
        // "from [color] and from [color]".
        (None, Some(from), None, None) if name == "protection" && matches!(from.len(), 1 | 2) => {
            let colors = from
                .iter()
                .map(|scope| {
                    let scope = archived(scope);
                    (scope.as_object()?.len() == 2 && scope["scope"] == "color")
                        .then(|| scope["color"].as_str().map(str::to_owned))
                        .flatten()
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
fn ward_cost(name: &str, cost: &serde_json::Value) -> Option<String> {
    let [term] = cost.as_array()?.as_slice() else {
        return None;
    };
    let life = term["amount"]["value"].as_u64();
    let printed = if life.is_some_and(|n| {
        *term == serde_json::json!({"cost": "pay-life", "amount": {"amount": "fixed", "value": n}})
    }) {
        format!("Pay {} life", life?)
    } else if *term
        == serde_json::json!({"cost": "discard", "what": {"ref": "filter",
            "count": {"amount": "fixed", "value": 1}, "filter": {"cls": "card"}}})
    {
        "Discard a card".to_owned()
    } else {
        return None;
    };
    (name == "ward").then(|| format!("ward—{printed}."))
}

/// A cost of only mana symbols, printed as "{2}{W}".
fn mana_cost(cost: &serde_json::Value) -> Option<String> {
    let parts = cost.as_array()?;
    let mut printed = String::new();
    for part in parts {
        let symbols = (part.as_object()?.len() == 2 && part["cost"] == "mana")
            .then(|| part["symbols"].as_array())??;
        for symbol in symbols {
            printed.push_str(&format!("{{{}}}", symbol.as_str()?));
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
    use super::{phrase, spells};
    use crate::ast;
    use serde_json::json;

    #[test]
    fn a_keyword_instance_prints_its_name_number_landwalk_or_protection() {
        let read =
            |instance| phrase(&serde_json::from_value::<ast::KeywordInstance>(instance).unwrap());
        let one = |form: &str| Some(form.to_owned());
        assert_eq!(read(json!({"keyword": "prowess"})), one("prowess"));
        assert_eq!(read(json!({"keyword": "crew", "amount": 2})), one("crew 2"));
        assert_eq!(
            read(
                json!({"keyword": "landwalk", "filter": {"types": ["land"], "subtypes": ["Mountain"]}})
            ),
            one("mountainwalk")
        );
        assert_eq!(
            read(json!({"keyword": "protection", "from": [
                {"scope": "color", "color": "black"}, {"scope": "color", "color": "red"}]})),
            one("protection from black and from red")
        );
        assert_eq!(
            read(json!({"keyword": "echo", "cost": [{"cost": "mana", "symbols": ["1", "G"]}]})),
            one("echo {1}{G}")
        );
        assert_eq!(
            read(
                json!({"keyword": "typecycling", "filter": {"subtypes": ["Plains"]},
                "cost": [{"cost": "mana", "symbols": ["2"]}]})
            ),
            one("plainscycling {2}")
        );
        assert_eq!(
            read(json!({"keyword": "typecycling",
                "filter": {"types": ["land"], "supertypes": ["basic"]},
                "cost": [{"cost": "mana", "symbols": ["1", "G"]}]})),
            one("basic landcycling {1}{G}")
        );
        assert_eq!(
            read(json!({"keyword": "affinity", "filter": {"types": ["artifact"]}})),
            one("affinity for artifacts")
        );
        assert_eq!(
            read(json!({"keyword": "affinity", "filter": {"subtypes": ["Island"]}})),
            one("affinity for islands")
        );
        assert_eq!(
            read(json!({"keyword": "affinity", "filter": {"subtypes": ["Plains"]}})),
            one("affinity for plains")
        );
        // Not a basic land type, and a second quality.
        assert_eq!(
            read(json!({"keyword": "affinity", "filter": {"subtypes": ["Faerie"]}})),
            None
        );
        assert_eq!(
            read(
                json!({"keyword": "affinity", "filter": {"subtypes": ["Island"], "supertypes": ["snow"]}})
            ),
            None
        );
        assert_eq!(
            read(json!({"keyword": "enchant", "filter": {"cls": "permanent"}})),
            one("enchant permanent")
        );
        assert_eq!(
            read(json!({"keyword": "enchant", "filter": {"cls": "permanent", "types": ["land"]}})),
            None
        );
        assert_eq!(
            read(
                json!({"keyword": "landwalk", "filter": {"types": ["land"], "nonSupertypes": ["basic"]}})
            ),
            one("nonbasic landwalk")
        );
        assert_eq!(
            read(json!({"keyword": "enchant", "filter": {"types": ["creature"]}})),
            one("enchant creature")
        );
        assert_eq!(
            read(json!({"keyword": "protection", "from": [{"scope": "all-colors"}]})),
            one("protection from each color")
        );
        assert_eq!(
            read(json!({"keyword": "ward", "cost": [{"cost": "pay-life",
                "amount": {"amount": "fixed", "value": 3}}]})),
            one("ward—Pay 3 life.")
        );
        assert_eq!(
            read(
                json!({"keyword": "ward", "cost": [{"cost": "discard", "what": {"ref": "filter",
                "count": {"amount": "fixed", "value": 1}, "filter": {"cls": "card"}}}]})
            ),
            one("ward—Discard a card.")
        );
        // Neighbours decline: a non-mana cost, affinity for a subtype that is
        // not a basic land type, a number with a cost, a landwalk quality
        // past one subtype, protection from three colors or
        // from a non-color quality.
        for instance in [
            json!({"keyword": "cycling", "cost": [{"cost": "pay-life",
                "amount": {"amount": "fixed", "value": 2}}]}),
            json!({"keyword": "affinity", "filter": {"subtypes": ["Equipment"]}}),
            json!({"keyword": "enchant", "filter": {"types": ["creature"],
                "control": "you"}}),
            json!({"keyword": "reinforce", "amount": 1,
                "cost": [{"cost": "mana", "symbols": ["W"]}]}),
            json!({"keyword": "landwalk", "filter": {"types": ["land"], "supertypes": ["legendary"]}}),
            json!({"keyword": "protection", "from": [
                {"scope": "color", "color": "white"}, {"scope": "color", "color": "blue"},
                {"scope": "color", "color": "black"}]}),
            json!({"keyword": "protection", "from": [{"scope": "everything"}]}),
            json!({"keyword": "ward", "cost": [{"cost": "mana", "symbols": ["1"]},
                {"cost": "pay-life", "amount": {"amount": "fixed", "value": 1}}]}),
            json!({"keyword": "ward", "cost": [{"cost": "discard", "what": {"ref": "filter",
                "count": {"amount": "fixed", "value": 2}, "filter": {"cls": "card"}}}]}),
        ] {
            assert_eq!(read(instance.clone()), None, "{instance}");
        }
    }

    #[test]
    fn a_keyword_line_spells_its_keywords_in_order_with_one_separator() {
        let spells = |text: &str, names: &[&str]| {
            let phrases: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
            spells(text, &phrases)
        };
        assert!(spells("Flying", &["flying"]));
        assert!(spells("Flying, first strike", &["flying", "first strike"]));
        assert!(spells(
            "Trample; haste; shroud",
            &["trample", "haste", "shroud"]
        ));
        assert!(spells(
            "Flying, vigilance and prowess",
            &["flying", "vigilance", "prowess"]
        ));
        assert!(spells(
            "Flying, vigilance, prowess.",
            &["flying", "vigilance", "prowess"]
        ));
        assert!(!spells("First strike, flying", &["flying", "first strike"]));
        assert!(spells(
            "Flying , vigilance ; and prowess",
            &["flying", "vigilance", "prowess"]
        ));
        assert!(!spells("Flying, haste", &["flying", "haste", "shroud"]));
        assert!(!spells("Prowess's", &["prowess"]));
        assert!(!spells("flying", &["flying"]));
        assert!(!spells(
            "Flying (This creature can't be blocked.)",
            &["flying"]
        ));
        assert!(!spells("", &[]));
    }
}
