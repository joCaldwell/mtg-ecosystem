//! Keyword catalog tables, admission and evergreen keyword lowering (CR 702).
use super::*;

pub(in crate::compose) fn missing_machinery(name: &str) -> Option<&'static str> {
    match name {
        "splice" => Some("keyword:splice:private-reveal-and-spell-text-composition"),
        _ => None,
    }
}

pub(in crate::compose) fn unproved_form(keyword: &ast::KeywordInstance) -> Option<String> {
    let nonmana = keyword
        .cost
        .as_deref()
        .is_some_and(|cost| cost.iter().any(|part| !matches!(part, ast::Cost::Mana(_))));
    match keyword.keyword.as_str() {
        "protection" => keyword.from.as_deref().and_then(|from| {
            protection(from)
                .err()
                .map(|why| format!("keyword:protection:{why}"))
        }),
        "flashback" if nonmana => Some("keyword:flashback:compound-graveyard-cast-payment".into()),
        "madness" if nonmana => Some("keyword:madness:nonmana-cost".into()),
        "miracle" if nonmana => Some("keyword:miracle:nonmana-cost".into()),
        "enchant" if keyword.enchant_player.is_some() => {
            Some("keyword:enchant-player:attachment-host".into())
        }
        // The restriction's own located rejection, or a quality it lowers
        // but has no printed form for.
        "enchant" if keyword.filter.is_some() => Some(match enchant_restriction(keyword) {
            Err(failure) => failure.reason,
            Ok(_) => "keyword:enchant:printed".into(),
        }),
        _ => None,
    }
}

pub(in crate::compose) fn proves_complex_keyword(
    keyword: &ast::KeywordInstance,
    text: &str,
    line: &SourceLine,
) -> bool {
    match keyword.keyword.as_str() {
        "affinity" if parameters(keyword) == ["filter"] => affinity_atoms(keyword, text).is_ok(),
        "escape" if parameters(keyword) == ["cost"] => escape(keyword, text).is_ok(),
        "flashback" => flashback(keyword, line).is_ok(),
        _ if keyword
            .cost
            .as_deref()
            .is_some_and(|costs| costs.iter().any(|c| !matches!(c, ast::Cost::Mana(_)))) =>
        {
            costs::keyword(keyword, line).is_ok()
        }
        "casualty" => casualty(keyword, text).is_ok(),
        "gift" if parameters(keyword) == ["gift"] => super::gift(keyword, text).is_ok(),
        "suspend" if parameters(keyword) == ["amount", "cost"] => suspend(keyword, 0, text).is_ok(),
        "awaken" if parameters(keyword) == ["amount", "cost"] => {
            numbered_alternative(keyword, CastKeyword::Awaken, text).is_ok()
        }
        "impending" if parameters(keyword) == ["amount", "cost"] => {
            numbered_alternative(keyword, CastKeyword::Impending, text).is_ok()
        }
        "enchant" if parameters(keyword) == ["filter"] => enchant(keyword, text).is_ok(),
        "equip" if parameters(keyword) == ["cost", "filter"] => equip_filter(keyword, text).is_ok(),
        _ => false,
    }
}

pub(super) const TABLE: &[(&str, KeywordAbility)] = &[
    ("ascend", KeywordAbility::Ascend),
    ("daybound", KeywordAbility::Daybound),
    ("nightbound", KeywordAbility::Nightbound),
    ("flash", KeywordAbility::Flash),
    ("defender", KeywordAbility::Defender),
    ("trample", KeywordAbility::Trample),
    ("first strike", KeywordAbility::FirstStrike),
    ("double strike", KeywordAbility::DoubleStrike),
    ("menace", KeywordAbility::Menace),
    ("hexproof", KeywordAbility::Hexproof),
    ("shroud", KeywordAbility::Shroud),
    ("flying", KeywordAbility::Flying),
    ("reach", KeywordAbility::Reach),
    ("vigilance", KeywordAbility::Vigilance),
    ("haste", KeywordAbility::Haste),
    ("lifelink", KeywordAbility::Lifelink),
    ("deathtouch", KeywordAbility::Deathtouch),
    ("wither", KeywordAbility::Wither),
    ("infect", KeywordAbility::Infect),
    ("indestructible", KeywordAbility::Indestructible),
    // CR 702.13, 702.28, 702.31, 702.36, 702.118: evasion abilities.
    ("intimidate", KeywordAbility::Intimidate),
    ("shadow", KeywordAbility::Shadow),
    ("horsemanship", KeywordAbility::Horsemanship),
    ("fear", KeywordAbility::Fear),
    ("skulk", KeywordAbility::Skulk),
];

/// CR 702.14a,c, 305.6: "[basic land type]walk" is landwalk for one basic
/// land subtype. Other landwalk qualities (nonbasic, snow, legendary, a card
/// type) reject.
pub(super) const LANDWALK: &[(&str, KeywordAbility)] = &[
    ("Plains", KeywordAbility::Plainswalk),
    ("Island", KeywordAbility::Islandwalk),
    ("Swamp", KeywordAbility::Swampwalk),
    ("Mountain", KeywordAbility::Mountainwalk),
    ("Forest", KeywordAbility::Forestwalk),
];

pub(crate) fn landwalk(
    kind: CardKind,
    keyword: &ast::KeywordInstance,
) -> Result<KeywordAbility, Failure> {
    let reject = || unsupported("keyword", "keyword:landwalk:quality");
    if kind != CardKind::Creature || keyword.cost.is_some() || keyword.from.is_some() {
        return Err(reject());
    }
    let filter = keyword.filter.as_deref().ok_or_else(reject)?;
    basic_landwalk(filter).ok_or_else(reject)
}

/// CR 702.14a: a land with one basic land subtype, `{"types": ["land"],
/// "subtypes": [subtype]}`.
pub(crate) fn basic_landwalk(filter: &ast::ObjectFilter) -> Option<KeywordAbility> {
    if present_fields(filter) != ["types", "subtypes"] || strings(&filter.types) != ["land"] {
        return None;
    }
    let [subtype] = strings(&filter.subtypes) else {
        return None;
    };
    LANDWALK
        .iter()
        .find(|(name, _)| *name == subtype.as_str())
        .map(|(_, ability)| *ability)
}

/// Keywords a printed keyword block may name besides the
/// [`KeywordAbility`] names; any other keyword rejects by name.
const NAMED: &[&str] = &[
    "equip",
    "fuse",
    "foretell",
    "enchant",
    "devoid",
    "entwine",
    "escalate",
    "overload",
    "mutate",
    "bestow",
    "impending",
    "awaken",
    "cleave",
    "spectacle",
    "disturb",
    "prowl",
    "surge",
    "freerunning",
    "blitz",
    "plot",
    "warp",
    "web-slinging",
    "sneak",
    "mayhem",
    "emerge",
    "harmonize",
    "split second",
    "outlast",
    "level up",
    "living weapon",
    "for mirrodin!",
    "job select",
    "kicker",
    "multikicker",
    "squad",
    "offspring",
    "replicate",
    "casualty",
    "conspire",
    "gift",
    "buyback",
    "evoke",
    "echo",
    "unearth",
    "encore",
    "embalm",
    "eternalize",
    "retrace",
    "aftermath",
    "rebound",
    "madness",
    "umbra armor",
    "miracle",
    "jump-start",
    "undaunted",
    "dash",
    "escape",
    "affinity",
    "delve",
    "convoke",
    "improvise",
    "cycling",
    "typecycling",
    "ninjutsu",
    "flashback",
    "morph",
    "megamorph",
    "disguise",
    "protection",
    "changeling",
    "landwalk",
    "prowess",
    "increment",
    "extort",
    "storm",
    "gravestorm",
    "cascade",
    "crew",
    "bushido",
    "afterlife",
    "persist",
    "undying",
    "graft",
    "fabricate",
    "modular",
    "soulshift",
    "exalted",
    "myriad",
    "dethrone",
    "training",
    "evolve",
    "afflict",
    "rampage",
    "melee",
    "battle cry",
    "flanking",
    "annihilator",
    "mentor",
    "ravenous",
    "hideaway",
    "demonstrate",
    "sunburst",
    "vanishing",
    "transmute",
    "reinforce",
    "scavenge",
];

/// CR 702.124a: the partner abilities, by the parser's names. They modify
/// deck construction in the Commander variant and function before the game
/// begins, on any card type; pairing legality is admission's, not KIR's.
const DECK_CONSTRUCTION: &[&str] = &[
    "partner",
    "partner with",
    "partner\u{2014}friends forever",
    "partner\u{2014}character select",
    "partner\u{2014}survivors",
    "friends forever",
    "doctor's companion",
    "choose a background",
];

/// Whether `keyword` is a partner ability (CR 702.124a).
pub(in crate::compose) fn deck_construction(keyword: &ast::KeywordInstance) -> bool {
    DECK_CONSTRUCTION.contains(&keyword.keyword.as_str())
}

/// CR 702.124a: a partner ability's line is its name and, for "partner
/// with", the paired name (CR 702.124j), which the normalized line quotes,
/// as printed: case and the apostrophe's form aside.
pub(in crate::compose) fn deck_construction_line(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> bool {
    let printed = match &keyword.paired_with {
        Some(name) if keyword.keyword == "partner with" => format!("partner with \"{name}\""),
        None => keyword.keyword.clone(),
        Some(_) => return false,
    };
    let fold = |text: &str| text.replace('\u{2019}', "'").to_lowercase();
    text.starts_with(|c: char| c.is_uppercase()) && fold(text) == fold(&printed)
}

/// The parameters one keyword instance prints, by archived field name in
/// archived (sorted) order. Exhaustive over `ast::KeywordInstance`.
pub(crate) fn parameters(keyword: &ast::KeywordInstance) -> Vec<&'static str> {
    let ast::KeywordInstance {
        keyword: _,
        cost,
        cost_modifications,
        restriction,
        amount,
        bindings,
        variable_constraints,
        from,
        filter,
        materials,
        companion,
        paired_with,
        enchant_player,
        prototype,
        additional_costs,
        gift,
    } = keyword;
    [
        ("additionalCosts", additional_costs.is_some()),
        ("amount", amount.is_some()),
        ("bindings", bindings.is_some()),
        ("companion", companion.is_some()),
        ("cost", cost.is_some()),
        ("costModifications", cost_modifications.is_some()),
        ("enchantPlayer", enchant_player.is_some()),
        ("filter", filter.is_some()),
        ("from", from.is_some()),
        ("gift", gift.is_some()),
        ("materials", materials.is_some()),
        ("pairedWith", paired_with.is_some()),
        ("prototype", prototype.is_some()),
        ("restriction", restriction.is_some()),
        ("variableConstraints", variable_constraints.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, present)| present.then_some(name))
    .collect()
}

/// A keyword instance with no parameters, such as the bare printed
/// changeling (CR 702.73a).
pub(crate) fn bare(keyword: &ast::KeywordInstance) -> bool {
    parameters(keyword).is_empty()
}

/// Admits one non-ward instance of a printed keyword block: a known name
/// ("first-strike" read as "first strike"), exactly the parameters its row
/// reads, a fixed positive N and color qualities only. Anything else rejects
/// by name before any row reads the block.
pub(in crate::compose) fn admit(keyword: &mut ast::KeywordInstance) -> Result<(), Failure> {
    let gap = |reason: String| unsupported("keyword", reason);
    match keyword.keyword.as_str() {
        "first-strike" => keyword.keyword = "first strike".into(),
        "double-strike" => keyword.keyword = "double strike".into(),
        _ => {}
    }
    let name = keyword.keyword.as_str();
    if let Some(reason) = missing_machinery(name) {
        return Err(gap(reason.into()));
    }
    if !NAMED.contains(&name)
        && !DECK_CONSTRUCTION.contains(&name)
        && KeywordAbility::deserialize(
            serde::de::value::StrDeserializer::<serde::de::value::Error>::new(name),
        )
        .is_err()
    {
        return Err(gap(format!("keyword:{name}")));
    }
    let allowed: &[&str] = match name {
        "kicker" | "multikicker" | "squad" | "offspring" | "replicate" | "buyback" | "evoke"
        | "echo" | "entwine" | "escalate" | "overload" | "mutate" | "unearth" | "encore"
        | "embalm" | "eternalize" | "dash" | "escape" | "cycling" | "ninjutsu" | "flashback"
        | "morph" | "megamorph" | "disguise" | "outlast" | "level up" | "spectacle" | "disturb"
        | "foretell" | "madness" | "miracle" | "transmute" | "scavenge" | "prowl" | "surge"
        | "freerunning" | "blitz" | "plot" | "warp" | "web-slinging" | "sneak" | "mayhem"
        | "emerge" | "harmonize" | "bestow" | "cleave" => &["cost"],
        "enchant" if keyword.enchant_player.is_some() => &["enchantPlayer"],
        "enchant" | "affinity" | "landwalk" => &["filter"],
        "equip" if keyword.filter.is_none() => &["cost"],
        "equip" | "typecycling" => &["cost", "filter"],
        "protection" => &["from"],
        "gift" => &["gift"],
        "partner with" => &["pairedWith"],
        "suspend" | "reinforce" | "impending" | "awaken" => &["amount", "cost"],
        "crew" | "casualty" | "bushido" | "afterlife" | "soulshift" | "afflict" | "rampage"
        | "annihilator" | "hideaway" | "graft" | "fabricate" | "modular" | "vanishing" => {
            &["amount"]
        }
        _ => &[],
    };
    let present = parameters(keyword);
    if let Some(field) = present.iter().find(|field| !allowed.contains(field)) {
        return Err(gap(format!("keyword:{name}:field:{field}")));
    }
    if present.len() != allowed.len() {
        return Err(gap(format!("keyword:{name}:field:missing_parameter")));
    }
    // A fixed positive N; "X" and other amounts reject by name.
    if keyword.amount.is_some() && amount(keyword).is_none() {
        return Err(gap(format!("keyword:{name}:amount")));
    }
    if let Some(from) = &keyword.from {
        protection(from).map_err(|why| gap(format!("keyword:protection:{why}")))?;
    }
    Ok(())
}

/// The printed fixed positive N of a parameterized keyword ("Bushido 2",
/// CR 702.45a).
pub(super) fn amount(keyword: &ast::KeywordInstance) -> Option<u32> {
    match keyword.amount.as_deref()? {
        ast::KeywordInstanceAmount::Number(n) => u32::try_from(*n).ok().filter(|n| *n >= 1),
        ast::KeywordInstanceAmount::X => None,
    }
}

pub(in crate::compose) fn lower(
    definition: &mut Definition,
    keywords: &[ast::KeywordInstance],
    protection_text: Option<&str>,
) -> Result<(), Failure> {
    let kind = definition.characteristics.kind;
    if keywords.is_empty() {
        return Err(unsupported("abilities.keywords", "empty keyword block"));
    }
    let mut lowered = Vec::new();
    for keyword in keywords {
        if keyword.keyword == "ascend" && matches!(kind, CardKind::Instant | CardKind::Sorcery) {
            return Err(unsupported("keyword", "keyword:ascend:spell"));
        }
        if keyword.keyword == "landwalk" {
            lowered.push(landwalk(kind, keyword)?);
            continue;
        }
        if keyword.cost.is_some() || keyword.filter.is_some() {
            return Err(unsupported(
                "keyword",
                format!("keyword:{}:parameters", keyword.keyword),
            ));
        }
        if let Some(from) = &keyword.from {
            if keyword.keyword != "protection" {
                return Err(unsupported(
                    "keyword",
                    format!("keyword:{}:parameters", keyword.keyword),
                ));
            }
            let gap = |why: &str| unsupported("keyword", format!("keyword:protection:{why}"));
            if kind != CardKind::Creature {
                return Err(gap("source"));
            }
            let p = protection(from).map_err(|why| gap(&why))?;
            if let Some(text) = protection_text {
                let text = text.to_lowercase();
                let clause = p.phrase().to_lowercase();
                if text != clause && !text.ends_with(&format!(", {clause}")) {
                    return Err(gap("printed_quality"));
                }
            }
            if p.dynamic.is_some() {
                return Err(gap("static-grant-only"));
            }
            definition.protection_qualities.extend(p.qualities);
            lowered.extend(p.keywords);
        } else {
            let ability = TABLE
                .iter()
                .find(|(name, _)| *name == keyword.keyword)
                .map(|(_, ability)| *ability)
                .ok_or_else(|| {
                    unsupported("abilities.keywords", format!("keyword:{}", keyword.keyword))
                })?;
            lowered.push(ability);
        }
    }
    definition.keywords.extend(lowered);
    Ok(())
}

/// Printed keyword abilities that are triggered abilities. Each instance
/// lowers to the complete trigger its rule defines and triggers separately
/// (CR 702.108b, 702.45b, 702.135b, 702.46b, 702.83b, 702.116b, 702.105b,
/// 702.149b, 702.130b, 702.23c, 702.121b, 702.91b, 702.25b, 702.86b,
/// 702.134b). The `bool` states
/// whether the keyword prints a fixed N.
pub(super) const TRIGGERED: &[(&str, bool)] = &[
    ("prowess", false),
    ("increment", false),
    ("extort", false),
    ("storm", false),
    ("gravestorm", false),
    ("cascade", false),
    ("bushido", true),
    ("afterlife", true),
    ("persist", false),
    ("undying", false),
    ("graft", true),
    ("fabricate", true),
    ("modular", true),
    ("soulshift", true),
    ("exalted", false),
    ("dethrone", false),
    ("training", false),
    ("evolve", false),
    ("afflict", true),
    ("rampage", true),
    ("melee", false),
    ("myriad", false),
    ("battle cry", false),
    ("flanking", false),
    ("decayed", false),
    ("annihilator", true),
    ("mentor", false),
    ("ravenous", false),
    ("hideaway", true),
    ("demonstrate", false),
];

pub(in crate::compose) fn is_triggered(keyword: &ast::KeywordInstance) -> bool {
    TRIGGERED.iter().any(|(name, _)| *name == keyword.keyword)
}
