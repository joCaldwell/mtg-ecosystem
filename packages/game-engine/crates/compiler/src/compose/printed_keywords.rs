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
//! | X and what it is (CR 107.3) | name, X and its meaning | "Firebending X, where X is this creature's power." |
//! | landwalk for one land (CR 702.14a) | "[subtype]walk", "[quality] landwalk" | "Mountainwalk", "Nonbasic landwalk" |
//! | hexproof from fixed qualities (CR 702.11d) | "hexproof from [quality]" | "Hexproof from blue" |
//! | protection from fixed qualities (CR 702.16a) | "protection from [quality]" | "Protection from black and from red" |
//! | protection from each color (CR 702.16a, 105.1) | "protection from each color" | "Flying, protection from each color" |
//! | a mana cost (CR 702.29a, 702.30a, 702.84a, 702.141a) | name and cost | "Cycling {2}", "Echo {1}{G}" |
//! | typecycling for one subtype or basic lands (CR 702.29e) | "[subtype]cycling" and cost | "Plainscycling {2}", "Basic landcycling {1}" |
//! | affinity for one card type (CR 702.41a) | "affinity for [type]s" | "Affinity for artifacts" |
//! | affinity for a basic land type (CR 702.41a, 205.3i) | "affinity for [type]s" | "Affinity for Islands" |
//! | affinity for a supported compound quality (CR 702.41a) | "Affinity for [quality]" | "Affinity for tokens" |
//! | escape for mana and exiling other cards (CR 702.138a) | exact compound cost | "Escape—{3}{B}{B}, Exile four other cards from your graveyard." |
//! | craft with a number of one type or subtype (CR 702.167a) | "craft with [materials] [cost]" | "Craft with two creatures {5}{B}" |
//! | suspend for a number and a mana cost (CR 702.62a) | "Suspend N—[cost]" | "Suspend 2—{G}" |
//! | impending and awaken for a number and a mana cost (CR 702.113a, 702.176a) | "[name] N—[cost]" | "Impending 4—{2}{W}{W}" |
//! | reinforce for a number and a mana cost (CR 702.77a) | "Reinforce N—[cost]" | "Reinforce 3—{3}{G}" |
//! | fixed keyword payment (CR 702.6a, 702.21a, 702.27a, 702.33a, 702.84a) | recorded terms | "Equip—Sacrifice a creature.", "Unearth—Pay eight {E}." |
//! | flashback for fixed life or a sacrifice, optionally with mana (CR 702.34a) | exact cost | "Flashback—Sacrifice three creatures." |
//! | equip a supported quality (CR 702.6c) | "equip [quality] [cost]" | "Equip legendary creature {3}" |
//! | equip once each turn (CR 702.6a) | "equip [cost]. Activate only once each turn." | "Equip {0}. Activate only once each turn." |
//! | enchant a lowered permanent restriction (CR 702.5a), its one rendering | "enchant [quality]" | "Enchant creature you control" |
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
        && keywords::named(keyword).is_some_and(KeywordAbility::deck_construction)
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
    // Names the keyword lexer does not read whole.
    for (name, printed) in [
        ("for mirrodin!", "For Mirrodin!"),
        ("start your engines!", "Start your engines!"),
    ] {
        if matches!(keywords.as_slice(), [keyword] if keyword.keyword == name
            && keywords::alone(keyword).is_some())
        {
            return Ok(text == printed);
        }
    }
    // CR 107.3: what X is reads as in any other sentence.
    if let [keyword] = keywords.as_slice()
        && keywords::parameters(keyword) == ["amount", "bindings"]
    {
        let named = text.split_once(" X, where X is ");
        return Ok(
            named.is_some_and(|(name, _)| spells(name, std::slice::from_ref(&keyword.keyword)))
        );
    }
    // "Equip [cost]. This ability costs [mana] less to activate ...": the
    // account read the change's own sentence.
    if let [keyword] = keywords.as_slice()
        && keyword.keyword == "equip"
        && keyword.cost_modifications.is_some()
    {
        let plain = ast::KeywordInstance {
            cost_modifications: None,
            ..keyword.clone()
        };
        let printed = phrase(&plain).map(|phrase| phrase.replacen("equip", "Equip", 1));
        return Ok(text
            .split_once(". This ability costs ")
            .is_some_and(|(name, change)| {
                Some(name) == printed.as_deref() && change.find('.') == Some(change.len() - 1)
            }));
    }
    let Some(phrases) = keywords.iter().map(phrase).collect::<Option<Vec<_>>>() else {
        return Ok(matches!(keywords.as_slice(), [keyword]
            if keywords::proves_complex_keyword(keyword, text, line)));
    };
    let costed = |k: &ast::KeywordInstance| k.cost.is_some() || k.additional_costs.is_some();
    let spelled = if keywords.iter().any(costed) {
        let line = phrases.join(", ");
        let mut chars = line.chars();
        chars
            .next()
            .is_some_and(|first| first.to_uppercase().chain(chars).collect::<String>() == text)
    } else {
        spells(text, &phrases)
    };
    if !spelled {
        if keywords.iter().any(|k| k.keyword == "protection") {
            return Err(unsupported(
                "compose.printed_keywords",
                "keyword:protection:printed_quality",
            ));
        }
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
pub(super) fn phrase(keyword: &ast::KeywordInstance) -> Option<String> {
    if keyword.keyword == "prototype" {
        let printed = prototype(keyword, 0)?;
        return Some(printed.line().replacen("Prototype", "prototype", 1));
    }
    if keyword.enchant_player == Some(ast::KeywordInstanceEnchantPlayer::Player) {
        return super::keywords::enchant(keyword, "Enchant player")
            .ok()
            .map(|_| "enchant player".into());
    }
    // CR 702.5a: the lowered restriction's one rendering.
    if keyword.keyword == "enchant" && keyword.enchant_player.is_none() {
        return super::keywords::enchant_form(keyword);
    }
    // CR 702.167a: "craft with [materials] [cost]".
    if keyword.keyword == "craft" && keywords::parameters(keyword) == ["cost", "materials"] {
        let (materials, ..) = keywords::materials(keyword)?;
        let cost = mana_cost(keyword.cost.as_deref()?)?;
        return Some(format!("craft with {materials} {cost}"));
    }
    // CR 702.33b: "kicker [cost 1] and/or [cost 2]".
    if keyword.keyword == "kicker" && keywords::parameters(keyword) == ["additionalCosts"] {
        let costs = keyword.additional_costs.as_deref()?.iter();
        let costs: Vec<_> = costs.map(|cost| mana_cost(cost)).collect::<Option<_>>()?;
        return Some(format!("kicker {}", costs.join(" and/or ")));
    }
    let ast::KeywordInstance {
        keyword: name,
        cost,
        cost_modifications: None,
        restriction,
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
    let mana = match cost {
        None => None,
        Some(cost) => Some(mana_cost(cost)?),
    };
    // CR 702.6a: "Equip [cost]. Activate only once each turn."
    let after = match restriction.as_deref() {
        None => "",
        Some(ast::ActivationRestriction::OnceEachTurn(_)) if name == "equip" && mana.is_some() => {
            ". Activate only once each turn."
        }
        Some(_) => return None,
    };
    let fields = filter.as_deref().map(present_fields);
    let fields = fields.as_deref();
    let printed = match (amount.as_deref(), from, filter.as_deref(), &mana) {
        (None, None, None, _) => name.clone(),
        // A keyword with a printed number: "Bushido 1", "Crew 2".
        (Some(ast::KeywordInstanceAmount::Number(count @ 0..)), None, None, None) => {
            format!("{name} {count}")
        }
        // CR 702.54b: its own X.
        (Some(ast::KeywordInstanceAmount::X), None, None, None) if name == "bloodthirst" => {
            format!("{name} X")
        }
        // CR 702.82c: "devour [quality] N", for one type or subtype.
        (Some(ast::KeywordInstanceAmount::Number(count @ 0..)), None, Some(filter), None)
            if name == "devour" =>
        {
            let (types, subtypes) = (strings(&filter.types), strings(&filter.subtypes));
            match (fields, types, subtypes) {
                (Some(["types"]), [quality], _) | (Some(["subtypes"]), _, [quality]) => {
                    format!("{name} {quality} {count}")
                }
                _ => return None,
            }
        }
        // CR 702.72a: "champion a[n] [quality]", for one type or subtype.
        (None, None, Some(filter), None) if name == "champion" => {
            let one = |filter: &ast::ObjectFilter| {
                let fields = present_fields(filter);
                match (&*fields, strings(&filter.types), strings(&filter.subtypes)) {
                    (["types"], [quality], _) | (["subtypes"], _, [quality]) => {
                        Some(quality.clone())
                    }
                    _ => None,
                }
            };
            let quality = match (fields?, filter.all_of.as_deref()) {
                (["all_of"], Some([either])) if present_fields(either) == ["any_of"] => {
                    let of = either.any_of.as_deref()?.iter().map(one);
                    of.collect::<Option<Vec<_>>>()?.join(" or ")
                }
                _ => one(filter)?,
            };
            format!("{name} {} {quality}", kir::nouns::article(&quality))
        }
        // CR 702.77a: "Reinforce 3—{3}{G}".
        (Some(ast::KeywordInstanceAmount::Number(count @ 0..)), None, None, Some(mana))
            if name == "reinforce" =>
        {
            return Some(format!("{name} {count}—{mana}"));
        }
        (Some(ast::KeywordInstanceAmount::X), None, None, Some(mana)) if name == "reinforce" => {
            return Some(format!("{name} X—{mana}"));
        }
        // CR 702.14a: "[quality] landwalk" and "[land type]walk".
        (None, None, Some(_), None) if name == "landwalk" => keywords::quality_phrase(keyword)?,
        // CR 702.11d.
        (None, Some(_), None, None) if name == "hexproof" => keywords::quality_phrase(keyword)?,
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
        // CR 702.6c: "equip [quality]".
        (None, None, Some(filter), Some(_)) if name == "equip" => {
            format!("equip {}", keywords::equip_quality(filter)?.0)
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
        (None, Some(from), None, None) if name == "protection" => {
            keywords::protection(from, true).ok()?.phrase()
        }
        _ => return None,
    };
    Some(match mana {
        Some(mana) => format!("{printed} {mana}{after}"),
        None => printed,
    })
}

/// CR 719.2: exactly one mana cost followed by a fixed pair of stats.
pub(super) fn prototype(keyword: &ast::KeywordInstance, block: u32) -> Option<PrototypeBox> {
    if keywords::parameters(keyword) != ["cost", "prototype"] {
        return None;
    }
    let [ast::Cost::Mana(mana)] = keyword.cost.as_deref()? else {
        return None;
    };
    let stats = keyword.prototype.as_ref()?;
    let (ast::Amount::Fixed(power), ast::Amount::Fixed(toughness)) =
        (&*stats.power, &*stats.toughness)
    else {
        return None;
    };
    let text = mana_cost(keyword.cost.as_deref()?)?;
    let cost = crate::ingest::mana_cost(&text).ok()?;
    if cost.symbols() != text || mana.multiplier.is_some() {
        return None;
    }
    Some(PrototypeBox {
        block,
        cost,
        power: power.value,
        toughness: toughness.value,
    })
}

/// A cost of only mana symbols, printed as "{2}{W}", or a choice of such
/// costs, "{W} or {U}".
fn mana_cost(cost: &[ast::Cost]) -> Option<String> {
    if let [ast::Cost::Choice(choice)] = cost {
        let options = choice.options.iter().map(|option| mana_cost(option));
        return Some(options.collect::<Option<Vec<_>>>()?.join(" or "));
    }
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
