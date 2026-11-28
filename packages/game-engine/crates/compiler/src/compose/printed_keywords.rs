//! Rust account of vanilla and parameterless-keyword cards.
//!
//! **Supported.** A single face whose printed blocks are all keyword lines
//! with no ability word, or that prints no blocks at all (a vanilla card,
//! CR 207.2c leaves reminder text to normalization). Each keyword is one of:
//!
//! | Form | Printed | Example |
//! | --- | --- | --- |
//! | no parameter | its name | "Flying", "Prowess", "Myriad" |
//! | a printed number | name and number | "Bushido 1", "Crew 2" |
//! | landwalk for one land subtype (CR 702.14a) | "[subtype]walk" | "Mountainwalk" |
//! | protection from one or two colors (CR 702.16a) | "protection from [color]" | "Protection from black and from red" |
//!
//! A keyword with a cost (its payer is a reference), any other quality, or
//! any further field keeps the binder. Which keywords the card's rules
//! support is the keyword lowerer's question, not this account's.
//!
//! **Proof.** From the exact printed text, on R5 and R6 alike: each line
//! spells exactly its block's keywords, in order, as the keyword lexer reads
//! them: words and numbers compare, while list separators (",", ";", ".") and
//! the joining "and" do not (the frozen Oracle text prints comma lists and
//! Giant Solifuge's "Trample; haste; shroud" alike); any other token
//! rejects, and the first word is capitalized (CR 702.1a). The line is the
//! normalized Oracle text the parser read the keyword list from, so the
//! separators carry no meaning. A keyword line names no object or player,
//! so its account has no reference and no step, and its one span is the
//! whole line.
//!
//! **Use.** Composition takes this account in place of the archive's
//! resolution and never reads the binder for a claimed card. A claimed card
//! whose text differs from its keywords rejects; it never falls back.
use super::*;
use serde_json::json;

/// The account Rust proves for `card`, if it claims the card.
pub(super) fn account(
    archive: &AcceptedArchive,
    card: &CardSource,
) -> Result<Option<resolution::Resolution>, Failure> {
    let (ArchiveCut::R5 | ArchiveCut::R6) = archive.cut else {
        return Ok(None);
    };
    let [(_, face)] = card.faces.as_slice() else {
        return Ok(None);
    };
    let Ok(abilities) = decode::<Vec<ast::Ability>>(face.abilities.get(), "abilities") else {
        return Ok(None);
    };
    let mut printed = Vec::with_capacity(abilities.len());
    for ability in &abilities {
        let ast::Ability::Keywords(block) = ability else {
            return Ok(None);
        };
        let ast::AbilityKeywords {
            ability_word: None,
            keywords,
        } = &**block
        else {
            return Ok(None);
        };
        let mut phrases = Vec::with_capacity(keywords.len());
        for keyword in keywords {
            let Some(phrase) = phrase(keyword) else {
                return Ok(None);
            };
            phrases.push(phrase);
        }
        printed.push(phrases);
    }
    if face.lines.len() != printed.len() {
        return Err(invalid("lines", "unaccounted archived ability block"));
    }
    let mut blocks = Vec::with_capacity(printed.len());
    for (line, phrases) in face.lines.iter().zip(&printed) {
        if !spells(&line.text, phrases) {
            return Err(unsupported(
                "compose.printed_keywords",
                "printed keyword line differs from its keywords",
            ));
        }
        blocks.push(json!({
            "refs": [],
            "steps": [],
            "spans": {"certificate": {
                "bytes": line.text.len(),
                "segments": [{"start": 0, "end": line.text.len(), "fields": [""]}],
            }},
            "engineFeatures": [],
            "residuals": [],
        }));
    }
    let account = json!({
        "artifactKind": "oracle-resolution",
        "schemaVersion": 1,
        "faces": [{"sourceFaceIndex": 0, "blocks": blocks}],
        "residuals": [],
        "complete": true,
    });
    crate::reference_trace::record_proved_account(|| account.clone());
    let account = serde_json::from_value(account)
        .map_err(|e| invalid("compose.printed_keywords", e.to_string()))?;
    Ok(Some(resolution::Resolution::proved(account)))
}

/// The printed form of one keyword instance this account claims, or `None`
/// for any other instance (a cost, a quality outside the forms below, or
/// any further field), which keeps the binder. A claimed card's account has
/// no references, so keyword lowerers must never consume resolution refs.
fn phrase(keyword: &ast::KeywordInstance) -> Option<String> {
    let ast::KeywordInstance {
        keyword: name,
        cost: None,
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
    match (amount, from, filter) {
        (None, None, None) => Some(name.clone()),
        // A keyword with a printed number: "Bushido 1", "Crew 2".
        (Some(amount), None, None) => {
            let count = archived(amount).as_u64()?;
            Some(format!("{name} {count}"))
        }
        // CR 702.14a: "[land type]walk" for one land subtype.
        (None, None, Some(filter)) if name == "landwalk" => {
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
                .filter(|walk| walk.len() > "walk".len())
        }
        // CR 702.16a: protection from one color, or from two printed as
        // "from [color] and from [color]".
        (None, Some(from), None) if name == "protection" && matches!(from.len(), 1 | 2) => {
            let colors = from
                .iter()
                .map(|scope| {
                    let scope = archived(scope);
                    (scope.as_object()?.len() == 2 && scope["scope"] == "color")
                        .then(|| scope["color"].as_str().map(str::to_owned))
                        .flatten()
                })
                .collect::<Option<Vec<_>>>()?;
            Some(format!("protection from {}", colors.join(" and from ")))
        }
        _ => None,
    }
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
        // Neighbours keep the binder: a cost (its payer is a reference), a
        // landwalk quality past one subtype, protection from three colors or
        // from a non-color quality.
        for instance in [
            json!({"keyword": "cycling", "cost": [{"cost": "mana", "symbols": ["2"]}]}),
            json!({"keyword": "landwalk", "filter": {"types": ["land"], "supertypes": ["legendary"]}}),
            json!({"keyword": "protection", "from": [
                {"scope": "color", "color": "white"}, {"scope": "color", "color": "blue"},
                {"scope": "color", "color": "black"}]}),
            json!({"keyword": "protection", "from": [{"scope": "everything"}]}),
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
