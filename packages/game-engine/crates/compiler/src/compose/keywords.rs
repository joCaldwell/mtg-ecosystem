//! Keyword table for complete printed keyword rules.
//!
//! CR 702 (pinned 2026-11-06). Entwine and escalate add checked cost terms for
//! the chosen modes. Overload switches one simple battlefield target to
//! a matching set. Affinity and escape share their existing lowerers'
//! printed operand proof. Devoid's all-zone color is part of the copiable
//! characteristics.
//! Spectacle (702.137) offers fixed alternative mana after an opponent's
//! settled life loss this turn. Extort (702.101) offers one hybrid mana
//! payment and links life gain to the resulting actual loss.
//!
//! Located gaps:
//! - Bestow (702.103) needs alternative stack characteristics, Aura entry
//!   and the fallback to the creature when attachment becomes illegal.
//! - Storm (702.40) with multiple or other target domains needs more
//!   retargeting shapes. Alternate and modal forms need frozen selections.
//! - Offspring (702.175) needs a copy with a power and toughness exception.
//! - Replicate (702.56) needs a cast trigger that expands a count of linked
//!   payments into spell copies with independent optional retargeting.
//! - Splice (702.47) needs a private hand reveal during announcement and
//!   rules-text composition before targets and the cost lock.
//! - Nonmana flashback beyond fixed life payment or sacrificing a fixed
//!   number of creatures or lands of one basic land type needs a broader
//!   graveyard-cast payment contract.
//! - Enchant player (702.5d) needs an attachment host that can retain a
//!   player through entry, state-based actions and multiplayer departure.
//! - Unproved enchant qualities need proof of the same predicate in the
//!   Aura's announcement target, entry attachment and state-based checks.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn missing_machinery(name: &str) -> Option<&'static str> {
    match name {
        "bestow" => Some("keyword:bestow:cast-characteristics-and-aura-fallback"),
        "offspring" => Some("keyword:offspring:entry-payment-and-copiable-base-stats"),
        "replicate" => Some("keyword:replicate:cast-payment-count-and-retargetable-copies"),
        "splice" => Some("keyword:splice:private-reveal-and-spell-text-composition"),
        _ => None,
    }
}

pub(super) fn unproved_form(keyword: &ast::KeywordInstance) -> Option<String> {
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

/// CR 702.41, 601.2f: each printed instance contributes its own generic
/// reduction using the existing stack-static cost lock.
pub(super) fn affinity(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<StaticAbility, Failure> {
    use kir::{Amount, Atom, PlayerExpr, Pred, SetExpr, ZoneExpr};

    let caster = PlayerExpr::static_controller();
    let mut filter = Pred(affinity_atoms(keyword, text)?);
    filter.0.push(Atom::ControlledBy {
        player: caster.clone(),
    });
    Ok(reduce_generic_cast_cost(Amount::Count {
        set: SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        },
    }))
}

/// CR 607.2a: the triggered keyword's own exile is linked to its source
/// ([`triggered`] lowers it so), the one exile "the exiled card" reads.
pub(super) fn exiles_linked(keyword: &ast::KeywordInstance) -> bool {
    keyword.keyword == "hideaway"
}

/// The static ability a triggered keyword defines beside its [`triggered`]
/// row, once per instance (CR 702.43b, 702.58b).
pub(super) fn triggered_static(keyword: &ast::KeywordInstance) -> Option<StaticAbility> {
    match keyword.keyword.as_str() {
        // CR 702.43a, 702.58a: this permanent enters with N +1/+1 counters.
        "modular" | "graft" => Some(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: kir::StaticEffect::EntersWithCounters {
                affects: kir::Scope::Source,
                kind: kir::CounterKind::PlusOnePlusOne,
                amount: Amount::fixed(i64::from(amount(keyword)?)),
                condition: None,
            },
        }),
        "ravenous" => Some(ravenous()),
        // CR 702.75a: "The player who controls the permanent that exiled
        // this card may look at this card in the exile zone."
        "hideaway" => Some(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: kir::StaticEffect::Rule {
                rule: kir::StaticRule::LinkedExileLook,
                condition: None,
            },
        }),
        _ => None,
    }
}

/// CR 702.156a: ravenous's "enters with X +1/+1 counters"; its draw
/// trigger is a [`triggered`] row.
fn ravenous() -> StaticAbility {
    StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: kir::StaticEffect::EntersWithAnnouncedXCounters {
            kind: kir::CounterKind::PlusOnePlusOne,
        },
    }
}

/// CR 702.125a–c: each instance reduces the spell's cost by its live
/// opponents as the common cost lock runs.
pub(super) fn undaunted() -> StaticAbility {
    reduce_generic_cast_cost(kir::Amount::CountPlayers {
        players: kir::PlayerExpr::opponents_of(kir::PlayerExpr::static_controller()),
    })
}

fn reduce_generic_cast_cost(multiplier: kir::Amount) -> StaticAbility {
    use kir::{PlayerExpr, Scope, SpellCostChange, StaticRule};
    StaticAbility {
        functioning_zone: FunctioningZone::Stack,
        effect: kir::StaticEffect::Rule {
            rule: StaticRule::SpellCost {
                affects: Scope::Source,
                caster: PlayerExpr::static_controller(),
                change: SpellCostChange::Reduce {
                    mana: ManaCost {
                        generic: 1.into(),
                        colored: vec![],
                    },
                    floor: false,
                },
                multiplier: Some(multiplier),
                targets: None,
            },
            condition: None,
        },
    }
}

/// The reviewed correspondence between one printed affinity quality and its
/// typed predicate (CR 702.41a). Used by the printed proof and lowering.
pub(super) fn affinity_atoms(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<Vec<kir::Atom>, Failure> {
    use kir::{Atom, Pred};
    let quality = text
        .strip_prefix("Affinity for ")
        .ok_or_else(|| unsupported("keyword", "keyword:affinity:parameters"))?;
    let reject = || unsupported("keyword", format!("keyword:affinity:parameters:{quality}"));
    let filter = keyword.filter.as_deref().ok_or_else(reject)?;
    let types = |kinds: &[&str]| only(filter, "types", &filter.types, kinds);
    let union = permanent_union(filter);
    Ok(match quality {
        "artifacts" if types(&["artifact"]) => {
            vec![Atom::Type {
                kind: CardKind::Artifact,
            }]
        }
        "creatures" if types(&["creature"]) => {
            vec![Atom::Type {
                kind: CardKind::Creature,
            }]
        }
        "artifact creatures" if types(&["artifact", "creature"]) => {
            vec![
                Atom::Type {
                    kind: CardKind::Artifact,
                },
                Atom::Type {
                    kind: CardKind::Creature,
                },
            ]
        }
        "enchantments" if types(&["enchantment"]) => {
            vec![Atom::Type {
                kind: CardKind::Enchantment,
            }]
        }
        "tokens"
            if present_fields(filter) == ["cls"]
                && filter.cls == Some(ast::ObjectFilterCls::Token) =>
        {
            vec![Atom::Token]
        }
        "historic permanents"
            if matches!(union, Some([legendary, artifact, saga])
                if only(legendary, "supertypes", &legendary.supertypes, &["legendary"])
                    && only(artifact, "types", &artifact.types, &["artifact"])
                    && only(saga, "subtypes", &saga.subtypes, &["Saga"])) =>
        {
            vec![Atom::AnyOf {
                alternatives: vec![
                    Pred(vec![Atom::Legendary]),
                    Pred(vec![Atom::Type {
                        kind: CardKind::Artifact,
                    }]),
                    Pred(vec![Atom::Subtype {
                        subtype: "Saga".into(),
                    }]),
                ],
            }]
        }
        "outlaws"
            if union.is_some_and(|union| {
                union.len() == OUTLAWS.len()
                    && union
                        .iter()
                        .zip(OUTLAWS)
                        .all(|(f, subtype)| only(f, "subtypes", &f.subtypes, &[subtype]))
            }) =>
        {
            vec![Atom::AnyOf {
                alternatives: OUTLAWS
                    .into_iter()
                    .map(|subtype| {
                        Pred(vec![Atom::Subtype {
                            subtype: subtype.into(),
                        }])
                    })
                    .collect(),
            }]
        }
        _ => {
            let subtype = match quality {
                "Equipment" => quality,
                "Allies" => "Ally",
                "Elves" => "Elf",
                "Swamps" => "Swamp",
                "Forests" => "Forest",
                "Mountains" => "Mountain",
                "Islands" => "Island",
                "Plains" => "Plains",
                "Gates" => "Gate",
                "Towns" => "Town",
                "Foods" => "Food",
                _ => quality
                    .strip_suffix('s')
                    .filter(|s| kir::is_creature_subtype(s))
                    .ok_or_else(reject)?,
            };
            if !only(filter, "subtypes", &filter.subtypes, &[subtype]) {
                return Err(reject());
            }
            vec![Atom::Subtype {
                subtype: subtype.into(),
            }]
        }
    })
}

pub(super) fn proves_complex_keyword(keyword: &ast::KeywordInstance, text: &str) -> bool {
    match keyword.keyword.as_str() {
        "affinity" if parameters(keyword) == ["filter"] => affinity_atoms(keyword, text).is_ok(),
        "escape" if parameters(keyword) == ["cost"] => escape(keyword, text).is_ok(),
        "flashback" if parameters(keyword) == ["cost"] => flashback(keyword, text).is_ok(),
        "suspend" if parameters(keyword) == ["amount", "cost"] => suspend(keyword, 0, text).is_ok(),
        "enchant" if parameters(keyword) == ["filter"] => enchant(keyword, text).is_ok(),
        "equip" if parameters(keyword) == ["cost", "filter"] => equip_filter(keyword, text).is_ok(),
        _ => false,
    }
}

/// The outlaw creature types of "affinity for outlaws", in printed order.
const OUTLAWS: [&str; 5] = ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"];

/// Whether `filter` prints only the string list `name`, exactly `values`
/// (`{"types": ["artifact"]}`).
fn only(
    filter: &ast::ObjectFilter,
    name: &str,
    list: &Option<Vec<String>>,
    values: &[&str],
) -> bool {
    present_fields(filter) == [name] && strings(list) == values
}

/// "[quality] permanents": a permanent class over one union of
/// alternatives, which are returned in printed order.
fn permanent_union(filter: &ast::ObjectFilter) -> Option<&[ast::ObjectFilter]> {
    if present_fields(filter) != ["all_of", "cls"]
        || filter.cls != Some(ast::ObjectFilterCls::Permanent)
    {
        return None;
    }
    let [union] = filter.all_of.as_deref()? else {
        return None;
    };
    if present_fields(union) != ["any_of"] {
        return None;
    }
    union.any_of.as_deref()
}

const TABLE: &[(&str, KeywordAbility)] = &[
    ("ascend", KeywordAbility::Ascend),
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
const LANDWALK: &[(&str, KeywordAbility)] = &[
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
    "foretell",
    "enchant",
    "devoid",
    "entwine",
    "escalate",
    "overload",
    "spectacle",
    "disturb",
    "split second",
    "outlast",
    "living weapon",
    "for mirrodin!",
    "job select",
    "kicker",
    "multikicker",
    "squad",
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
    "protection",
    "changeling",
    "landwalk",
    "prowess",
    "extort",
    "storm",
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
pub(super) fn deck_construction(keyword: &ast::KeywordInstance) -> bool {
    DECK_CONSTRUCTION.contains(&keyword.keyword.as_str())
}

/// CR 702.124a: a partner ability's line is its name and, for "partner
/// with", the paired name (CR 702.124j), which the normalized line quotes,
/// as printed: case and the apostrophe's form aside.
pub(super) fn deck_construction_line(keyword: &ast::KeywordInstance, text: &str) -> bool {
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
pub(super) fn admit(keyword: &mut ast::KeywordInstance) -> Result<(), Failure> {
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
        "kicker" | "multikicker" | "squad" | "buyback" | "evoke" | "echo" | "entwine"
        | "escalate" | "overload" | "unearth" | "encore" | "embalm" | "eternalize" | "dash"
        | "escape" | "cycling" | "ninjutsu" | "flashback" | "morph" | "megamorph" | "outlast"
        | "spectacle" | "disturb" | "foretell" | "madness" | "miracle" => &["cost"],
        "enchant" if keyword.enchant_player.is_some() => &["enchantPlayer"],
        "enchant" | "affinity" | "landwalk" => &["filter"],
        "equip" if keyword.filter.is_none() => &["cost"],
        "equip" | "typecycling" => &["cost", "filter"],
        "protection" => &["from"],
        "partner with" => &["pairedWith"],
        "suspend" => &["amount", "cost"],
        "crew" | "bushido" | "afterlife" | "soulshift" | "afflict" | "rampage" | "annihilator"
        | "hideaway" | "graft" | "fabricate" | "modular" => &["amount"],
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
fn amount(keyword: &ast::KeywordInstance) -> Option<u32> {
    match keyword.amount.as_deref()? {
        ast::KeywordInstanceAmount::Number(n) => u32::try_from(*n).ok().filter(|n| *n >= 1),
        ast::KeywordInstanceAmount::X => None,
    }
}

pub(super) fn lower(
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

mod protection;
pub(crate) use protection::protection;

/// The source's keyword list (Scryfall `keywords`) and the lowered intrinsic
/// keywords must name the same evergreen keywords. A source that lists Flash
/// while its AST has no flash block, or the reverse, is rejected rather than
/// given the wrong timing or combat abilities (CR 702.8, 702.9, 702.19).
pub(super) fn printed(
    source: &crate::ingest::Source,
    lowered: &[KeywordAbility],
    has_qualities: bool,
) -> Result<(), Failure> {
    check_printed(source, lowered, has_qualities, |_| false)
}

pub(super) fn printed_with_grants(
    source: &crate::ingest::Source,
    definition: &Definition,
) -> Result<(), Failure> {
    check_printed(
        source,
        &definition.keywords,
        !definition.protection_qualities.is_empty(),
        |ability| {
            matches!(
            definition.characteristics.kind,
            CardKind::Instant | CardKind::Sorcery
        ) && definition
            .spell_programs()
            .flat_map(|program| &program.instructions)
            .any(|instruction| {
                matches!(instruction.verb(), Some(kir::Verb::Continuous { changes, .. })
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

fn target(domain: TargetDomain, filter: Option<PermanentFilter>) -> TargetSpec {
    TargetSpec {
        slot: 0,
        selection_id: "attachment-host".into(),
        chooser: Chooser::Controller,
        stage: EvaluationStage::Announcement,
        domain,
        announcement: Default::default(),
        filter,
    }
}

/// CR 702.122a: crew uses the stack and adds artifact and creature types
/// until cleanup. CR 301.7b supplies printed stats independently in layer 7.
/// "This permanent becomes an artifact creature" holds of any holder; that
/// a printed crew is a Vehicle's is the printed composer's check.
pub(super) fn crew(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    let amount = amount(keyword)
        .filter(|n| *n > 0 && text == format!("Crew {n}"))
        .ok_or_else(|| unsupported("keyword", "keyword:crew:parameters"))?;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(Instruction::Kernel {
        source_block: block,
        node: kir::Node::Do(kir::Verb::Continuous {
            what: kir::SetExpr::One {
                object: kir::Ref::Source,
            },
            // CR 702.122a, 205.1b: an artifact creature, keeping its types.
            changes: vec![kir::Change::AddTypes {
                kinds: vec![CardKind::Artifact, CardKind::Creature],
            }],
            until: kir::Until::EndOfTurn,
        }),
    });
    Ok(ActivatedAbility {
        keyword: Some(ActivationKeyword::Crew),
        name: None,
        x_mana: 0,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Battlefield,
        restriction: None,
        cost: ActivationCost(vec![CostTerm::Object {
            cost: ObjectCost::Chosen(ChosenObjectCost {
                action: ChosenCostAction::Tap,
                filter: Pred::creatures(),
                count: CostQuantity::fixed(1),
                minimum_power: Some(amount),
                another: true,
            }),
        }]),
        program,
    })
}

// CR 702.6a: the implicit target and timing belong to the equip activation.
pub(super) fn equip(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    let filter = equip_filter(keyword, text)?;
    let cost = costs::lower(keyword.cost.as_deref().unwrap_or_default())?;
    let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
    program.targets.push(target(
        TargetDomain::ControlledBattlefieldPermanent,
        Some(filter),
    ));
    program.instructions.push(Instruction::Kernel {
        source_block: block,
        node: kir::Node::Do(kir::Verb::Attach {
            what: kir::Ref::Source,
            to: kir::Ref::Target { slot: 0 },
        }),
    });
    Ok(ActivatedAbility {
        keyword: Some(ActivationKeyword::Equip),
        name: None,
        x_mana: 0,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Battlefield,
        restriction: None,
        cost,
        program,
    })
}

/// CR 702.107a: pay mana and tap this permanent to put a +1/+1
/// counter on it. The activation has sorcery timing.
pub(super) fn outlast(
    holder: Holder,
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    if !holder.permanent {
        return Err(unsupported("keyword", "keyword:outlast:source"));
    }
    let mana = keyword_mana(keyword, "Outlast", text)?;
    let mut program = SpellProgram::instructions(SpellTiming::MainPhase);
    program.instructions.push(kernel(
        kir::Node::Do(kir::Verb::put_counters(
            kir::SetExpr::One {
                object: kir::Ref::Source,
            },
            kir::CounterKind::PlusOnePlusOne,
            kir::Amount::fixed(1),
        )),
        block,
    ));
    Ok(ActivatedAbility {
        keyword: None,
        name: None,
        x_mana: 0,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Battlefield,
        restriction: None,
        cost: ActivationCost(vec![CostTerm::Mana { cost: mana }, CostTerm::TapSource]),
        program,
    })
}

/// CR 702.92a, 702.163a, 702.182a: each creates its own token and then
/// attaches this Equipment to a creature from that creation.
pub(super) fn token_equipment(
    card: &Card<'_>,
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
    source: &crate::ingest::Source,
) -> Result<TriggeredAbility, Failure> {
    use kir::{Node, Verb};

    let (printed, colors, subtypes, size) = match keyword.keyword.as_str() {
        "living weapon" => (
            "Living weapon",
            vec![Color::B],
            vec!["Phyrexian", "Germ"],
            0,
        ),
        "for mirrodin!" => ("For Mirrodin!", vec![Color::R], vec!["Rebel"], 2),
        "job select" => ("Job select", vec![], vec!["Hero"], 1),
        _ => unreachable!("only reviewed Equipment token keywords reach this lowerer"),
    };
    if !card.has_type(CardKind::Artifact) || card.subtypes != ["Equipment"] {
        return Err(unsupported(
            "keyword",
            format!("keyword:{}:source", keyword.keyword),
        ));
    }
    if text != printed
        || !source
            .keywords()
            .is_some_and(|names| names.iter().any(|name| name.eq_ignore_ascii_case(printed)))
    {
        return Err(unsupported(
            "keyword",
            format!("keyword:{}:printed", keyword.keyword),
        ));
    }
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    // CR 701.3a, 608.2c: "attach this Equipment to it" names the token
    // the first step created; a replacement that created more leaves a
    // choice among them (core reads the live result as the choice).
    let host = 0;
    program.instructions = vec![kernel(
        Node::Seq(vec![
            Node::Do(Verb::CreateTokens {
                controller: PlayerExpr::you(Context::Triggered),
                parts: vec![kir::TokenPart {
                    count: kir::Amount::fixed(1),
                    token: kir::TokenSpec::Recipe(TokenRecipe::creature(
                        colors,
                        subtypes.into_iter().map(str::to_owned).collect(),
                        Quantity::from(size),
                        Quantity::from(size),
                    )),
                }],
                tapped: false,
                attacking: None,
            }),
            crate::rules::attach_to_result(kir::Ref::Source, host, 0),
        ]),
        block,
    )];
    Ok(TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::on(EventPattern::self_enters()),
        modal: None,
        program,
    })
}

/// CR 702.124j: "Partner with [name]" also means "When this permanent
/// enters, target player may search their library for a card named [name],
/// reveal it, put it into their hand, then shuffle." The rule's text, not
/// the printed reminder. The search may find nothing (CR 701.23b).
pub(super) fn partner_with(
    keyword: &ast::KeywordInstance,
    block: u32,
) -> Result<TriggeredAbility, Failure> {
    use kir::{Node, Verb};

    let name = keyword
        .paired_with
        .clone()
        .ok_or_else(|| unsupported("keyword", "keyword:partner with:field:missing_parameter"))?;
    let player = PlayerExpr::target(0);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.targets = vec![TargetSpec {
        selection_id: "partner-with-player".into(),
        ..target(TargetDomain::AnyPlayer, None)
    }];
    program.instructions = vec![kernel(
        Node::Optional {
            chooser: player.clone(),
            up_to: false,
            node: Box::new(Node::Seq(vec![
                Node::Do(Verb::Search {
                    player: player.clone(),
                    search: kir::SearchSpec {
                        group: None,
                        filter: Pred(vec![Atom::Named { name }]),
                        maximum: kir::Amount::fixed(1),
                        to: Destination::OwnerHand,
                        reveal: true,
                        from: kir::SelectionZone::Library,
                        optional: false,
                    },
                }),
                Node::Do(Verb::Shuffle { player }),
            ])),
        },
        block,
    )];
    Ok(TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition: TriggerCondition::on(EventPattern::self_enters()),
        modal: None,
        program,
    })
}

// CR 702.6c: the quality constrains the activation's target alone.
fn equip_filter(keyword: &ast::KeywordInstance, text: &str) -> Result<PermanentFilter, Failure> {
    let (spelling, filter) = equip_spelling(keyword)?;
    if text != spelling {
        return Err(unsupported("keyword", "keyword:equip:qualification"));
    }
    Ok(filter)
}

/// An equip keyword's printed spelling, "Equip [quality] [cost]", and the
/// filter its quality puts on the target (CR 702.6a, 702.6c).
fn equip_spelling(keyword: &ast::KeywordInstance) -> Result<(String, PermanentFilter), Failure> {
    let costs = keyword.cost.as_deref().unwrap_or_default();
    let [ast::Cost::Mana(mana)] = costs else {
        return Err(unsupported("keyword", "keyword:equip:cost"));
    };
    let ast::CostMana {
        symbols,
        multiplier: None,
    } = &**mana
    else {
        return Err(unsupported("keyword", "keyword:equip:cost"));
    };
    let reject = || unsupported("keyword", "keyword:equip:qualification");
    let (phrase, atom) = match keyword.filter.as_deref() {
        None => ("Equip".into(), None),
        Some(filter) if present_fields(filter) == ["commander"] => (
            "Equip commander".into(),
            Some(kir::Atom::CommanderOf {
                player: kir::PlayerExpr::EachPlayer,
            }),
        ),
        Some(filter)
            if present_fields(filter) == ["types", "supertypes"]
                && strings(&filter.supertypes) == ["legendary"]
                && strings(&filter.types) == ["creature"] =>
        {
            (
                "Equip legendary creature".into(),
                Some(kir::Atom::Legendary),
            )
        }
        Some(filter) if present_fields(filter) == ["subtypes"] => {
            let [subtype] = strings(&filter.subtypes) else {
                return Err(reject());
            };
            if !kir::is_creature_subtype(subtype) {
                return Err(reject());
            }
            (
                format!("Equip {subtype}"),
                Some(kir::Atom::Subtype {
                    subtype: subtype.clone(),
                }),
            )
        }
        Some(_) => return Err(reject()),
    };
    Ok((
        format!("{phrase} {}", printed_mana(symbols)),
        PermanentFilter {
            predicate: atom.map(|atom| kir::Pred(vec![atom])),
            ..PermanentFilter::any().with_types([CardKind::Creature])
        },
    ))
}

/// The printed mana symbols of a keyword cost, as written.
fn printed_mana(symbols: &[String]) -> String {
    symbols.iter().map(|s| format!("{{{s}}}")).collect()
}

/// A keyword's single fixed mana cost, printed exactly as `"{Name} {cost}"`
/// (CR 702.29a, 702.33a, 702.34a). Hybrid, X, Phyrexian and nonmana costs
/// reject under `keyword:{name}:cost`.
fn keyword_mana(
    keyword: &ast::KeywordInstance,
    name: &str,
    text: &str,
) -> Result<ManaCost, Failure> {
    spelled_keyword_mana(keyword, &format!("{name} "), text)
}

/// The keyword's one fixed mana cost, printed as `text` = `prefix` + cost.
fn spelled_keyword_mana(
    keyword: &ast::KeywordInstance,
    prefix: &str,
    text: &str,
) -> Result<ManaCost, Failure> {
    let costs = keyword.cost.as_deref().unwrap_or_default();
    let reject = || unsupported("keyword", format!("keyword:{}:cost", keyword.keyword));
    let [ast::Cost::Mana(mana)] = costs else {
        return Err(reject());
    };
    let ast::CostMana {
        symbols,
        multiplier: None,
    } = &**mana
    else {
        return Err(reject());
    };
    if (keyword.keyword != "typecycling" && keyword.filter.is_some())
        || symbols.is_empty()
        || symbols
            .iter()
            .any(|s| s.is_empty() || s.contains(['{', '}']))
        || text != format!("{prefix}{}", printed_mana(symbols))
    {
        return Err(reject());
    }
    let mana = mana_cost(&printed_mana(symbols)).map_err(|_| reject())?;
    if mana.colored.contains(&Color::C) {
        return Err(reject());
    }
    Ok(mana)
}

/// CR 702.35a: "Madness [cost]"'s one fixed mana cost.
pub(super) fn madness(keyword: &ast::KeywordInstance, text: &str) -> Result<ManaCost, Failure> {
    keyword_mana(keyword, "Madness", text)
}

/// CR 702.94a: "Miracle [cost]"'s one fixed mana cost.
pub(super) fn miracle(keyword: &ast::KeywordInstance, text: &str) -> Result<ManaCost, Failure> {
    keyword_mana(keyword, "Miracle", text)
}

/// CR 702.143a: "Foretell [cost]" means "During your turn, you may pay {2}
/// and exile this card from your hand face down. Cast it on a later turn for
/// [cost] rather than its mana cost."
pub(super) fn foretell(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<HandExileAction, Failure> {
    Ok(HandExileAction {
        cost: ManaCost {
            generic: Quantity::from(2),
            colored: vec![],
        },
        timing: HandExileTiming::OwnersTurn,
        exiled: HandExiled::Foretold {
            cast_cost: keyword_mana(keyword, "Foretell", text)?,
        },
    })
}

/// CR 702.62a: "Suspend N—[cost]" exiles this card from its owner's hand
/// face up with N time counters ([`HandExileTiming::CouldBeginToCast`]),
/// and is the two exile triggers counting them down to a free play.
pub(super) fn suspend(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<(HandExileAction, [TriggeredAbility; 2]), Failure> {
    let amount = amount(keyword).ok_or_else(|| unsupported("keyword", "keyword:suspend:amount"))?;
    let cost = spelled_keyword_mana(keyword, &format!("Suspend {amount}—"), text)?;
    Ok((
        HandExileAction {
            cost,
            timing: HandExileTiming::CouldBeginToCast,
            exiled: HandExiled::WithCounters {
                counter: kir::CounterKind::Time,
                amount,
            },
        },
        [
            TriggeredAbility::suspend_upkeep(block),
            TriggeredAbility::suspend_last_counter(block),
        ],
    ))
}

/// CR 702.29a: "Cycling [cost]" means "[Cost], Discard this card: Draw a
/// card." It functions only while the card is in its owner's hand
/// (CR 113.6, 602.2a) and is activated at instant speed.
pub(super) fn cycling(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    let mana = keyword_mana(keyword, "Cycling", text)?;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(Instruction::act(
        kir::Verb::Draw {
            player: kir::PlayerExpr::you(Context::Activated),
            amount: kir::Amount::fixed(1),
        },
        block,
    ));
    Ok(ActivatedAbility {
        keyword: Some(ActivationKeyword::Cycling),
        name: Some("Cycling".into()),
        x_mana: 0,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Hand,
        restriction: None,
        cost: ActivationCost(vec![
            CostTerm::Mana { cost: mana },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Discard,
                },
            },
        ]),
        program,
    })
}

/// CR 702.49a: "Ninjutsu [cost]" means "[Cost], Reveal this card from your
/// hand, Return an unblocked attacking creature you control to its owner's
/// hand: Put this card onto the battlefield from your hand tapped and
/// attacking." CR 702.49c: it attacks what the returned creature attacked.
/// It functions only from hand (CR 113.6) at instant speed (CR 602.5).
pub(super) fn ninjutsu(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    use kir::{Atom, Destination, Pred, Ref, SetExpr, StepRole, Verb};
    let mana = keyword_mana(keyword, "Ninjutsu", text)?;
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(Instruction::act(
        Verb::Move {
            what: SetExpr::One {
                object: Ref::Source,
            },
            to: Destination::Battlefield {
                face_down: false,
                controller: kir::PlayerExpr::you(Context::Activated),
                tapped: true,
                counters: vec![],
                attacking: Some(kir::AttackEntry::SameAs {
                    object: Ref::CostResult {
                        role: StepRole::Objects,
                    },
                }),
            },
        },
        block,
    ));
    Ok(ActivatedAbility {
        keyword: None,
        name: Some("Ninjutsu".into()),
        x_mana: 0,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Hand,
        restriction: None,
        cost: ActivationCost(vec![
            CostTerm::Mana { cost: mana },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Reveal,
                },
            },
            CostTerm::Object {
                cost: ObjectCost::Chosen(mtg_contracts::ChosenObjectCost {
                    action: ChosenCostAction::ReturnToHand,
                    filter: Pred(vec![
                        Atom::Type {
                            kind: CardKind::Creature,
                        },
                        Atom::Attacking { defender: None },
                        Atom::Unblocked,
                    ]),
                    count: CostQuantity::fixed(1),
                    minimum_power: None,
                    another: false,
                }),
            },
        ]),
        program,
    })
}

/// CR 702.29e-f: typecycling uses the same hand cost as cycling. A
/// successful search reveals the card, then the library is always shuffled.
pub(super) fn typecycling(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    use kir::{Amount, Atom, Destination, Pred, SearchSpec, Verb};
    let reject = || unsupported("keyword", "keyword:typecycling:filter");
    let filter = keyword.filter.as_deref().ok_or_else(reject)?;
    // "Basic landcycling": `{"types": ["land"], "supertypes": ["basic"]}`.
    let basic = present_fields(filter) == ["types", "supertypes"]
        && strings(&filter.types) == ["land"]
        && strings(&filter.supertypes) == ["basic"];
    let (name, atoms) = if basic {
        (
            "Basic landcycling".into(),
            vec![
                Atom::Type {
                    kind: CardKind::Land,
                },
                Atom::Basic,
            ],
        )
    } else {
        let subtype = [
            "Plains", "Island", "Swamp", "Mountain", "Forest", "Halfling", "Sliver", "Wizard",
        ]
        .into_iter()
        .find(|subtype| only(filter, "subtypes", &filter.subtypes, &[subtype]))
        .ok_or_else(reject)?;
        (
            format!("{subtype}cycling"),
            vec![Atom::Subtype {
                subtype: subtype.into(),
            }],
        )
    };
    let mana = keyword_mana(keyword, &name, text)?;
    let player = kir::PlayerExpr::you(Context::Activated);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions = vec![
        Instruction::act(
            Verb::Search {
                player: player.clone(),
                search: SearchSpec {
                    group: None,
                    filter: Pred(atoms),
                    maximum: Amount::Fixed { value: 1.into() },
                    to: Destination::OwnerHand,
                    reveal: true,
                    from: mtg_contracts::kir::SelectionZone::Library,
                    optional: false,
                },
            },
            block,
        ),
        Instruction::act(Verb::Shuffle { player }, block),
    ];
    Ok(ActivatedAbility {
        keyword: Some(ActivationKeyword::Cycling),
        name: Some(name),
        x_mana: 0,
        hybrid_mana: vec![],
        modal: None,
        cost_changes: vec![],
        functioning_zone: FunctioningZone::Hand,
        restriction: None,
        cost: ActivationCost(vec![
            CostTerm::Mana { cost: mana },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Discard,
                },
            },
        ]),
        program,
    })
}

/// CR 702.74a: "Evoke [cost]" is an alternative cost of this permanent
/// spell; its sacrifice trigger is [`TriggeredAbility::evoke_sacrifice`].
pub(super) fn evoke(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    Ok(OptionalCostDeclaration {
        identity: mtg_contracts::EVOKE_COST.into(),
        source_block: block,
        terms: vec![CostTerm::Mana {
            cost: keyword_mana(keyword, "Evoke", text)?,
        }],
        repeatable: false,
        permanent_completion: None,
        condition: None,
    })
}

/// CR 702.109a: "Dash [cost]" is an alternative cost of this creature
/// spell; its haste and end-step return follow from paying it.
pub(super) fn dash(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    Ok(OptionalCostDeclaration {
        identity: mtg_contracts::DASH_COST.into(),
        source_block: block,
        terms: vec![CostTerm::Mana {
            cost: keyword_mana(keyword, "Dash", text)?,
        }],
        repeatable: false,
        permanent_completion: Some(mtg_contracts::PermanentCompletion {
            grant_haste: true,
            delayed: mtg_contracts::kir::Node::delayed_permanent_move(
                block,
                mtg_contracts::kir::DelayedEvent::step(
                    mtg_contracts::BeginningStep::End,
                    mtg_contracts::kir::PlayerExpr::EachPlayer,
                    false,
                ),
                mtg_contracts::kir::Destination::OwnerHand,
            ),
        }),
        condition: None,
    })
}

/// CR 702.30a: "Echo [cost]" is the upkeep trigger
/// [`TriggeredAbility::echo`] paying one fixed mana cost.
pub(super) fn echo(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<TriggeredAbility, Failure> {
    Ok(TriggeredAbility::echo(
        block,
        keyword_mana(keyword, "Echo", text)?,
    ))
}

/// CR 702.84a: "Unearth [cost]" is the graveyard ability
/// [`ActivatedAbility::unearth`] paying one fixed mana cost.
pub(super) fn unearth(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    Ok(ActivatedAbility::unearth(
        block,
        keyword_mana(keyword, "Unearth", text)?,
    ))
}

/// CR 702.138a: "Escape—[mana], Exile [N] other cards from your
/// graveyard.", printed exactly; other escape costs reject.
pub(super) fn escape(keyword: &ast::KeywordInstance, text: &str) -> Result<EscapeCost, Failure> {
    let reject = || unsupported("keyword", "keyword:escape:cost");
    let [ast::Cost::Mana(mana), ast::Cost::Exile(exile)] =
        keyword.cost.as_deref().unwrap_or_default()
    else {
        return Err(reject());
    };
    let (
        ast::CostMana {
            symbols,
            multiplier: None,
        },
        ast::CostExile { what, from: None },
    ) = (&**mana, &**exile)
    else {
        return Err(reject());
    };
    let words = [
        "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let (filter, count) = costs::chosen_objects(what)
        .filter(|(_, n)| (2..=10).contains(n))
        .ok_or_else(reject)?;
    // "N other cards from your graveyard" (CR 109.1, 404.1).
    if present_fields(filter) != ["cls", "other", "zone"]
        || filter.cls != Some(ast::ObjectFilterCls::Card)
        || filter.other != Some(true)
        || !filter.zone.as_deref().is_some_and(costs::your_graveyard)
        || keyword.filter.is_some()
        || symbols.is_empty()
        || symbols
            .iter()
            .any(|s| s.is_empty() || s.contains(['{', '}']))
        || text
            != format!(
                "Escape\u{2014}{}, Exile {} other cards from your graveyard.",
                printed_mana(symbols),
                words[count as usize - 2]
            )
    {
        return Err(reject());
    }
    let mana = mana_cost(&printed_mana(symbols)).map_err(|_| reject())?;
    if mana.colored.contains(&Color::C) {
        return Err(reject());
    }
    Ok(EscapeCost {
        mana,
        exile_other: count,
    })
}

/// CR 702.34a: flashback substitutes its exact printed alternative cost.
pub(super) fn flashback(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<(ManaCost, Option<CostTerm>), Failure> {
    let reject = || {
        unsupported(
            "keyword",
            "keyword:flashback:compound-graveyard-cast-payment",
        )
    };
    let costs = keyword.cost.as_deref().unwrap_or_default();
    let (mana, printed, rest) = match costs {
        [ast::Cost::Mana(_)] => return Ok((keyword_mana(keyword, "Flashback", text)?, None)),
        [ast::Cost::Mana(mana), rest @ ..]
            if mana.multiplier.is_none()
                && !mana.symbols.is_empty()
                && mana
                    .symbols
                    .iter()
                    .all(|s| !s.is_empty() && !s.contains(['{', '}'])) =>
        {
            let printed = printed_mana(&mana.symbols);
            let mana = mana_cost(&printed).map_err(|_| reject())?;
            if mana.colored.contains(&Color::C) {
                return Err(reject());
            }
            (mana, format!("{printed}, "), rest)
        }
        rest => (
            ManaCost {
                generic: Quantity::zero(),
                colored: vec![],
            },
            String::new(),
            rest,
        ),
    };
    let (phrase, payment) = match rest {
        [ast::Cost::PayLife(life)] if life.multiplier.is_none() => {
            let ast::Amount::Fixed(fixed) = life.amount.as_ref() else {
                return Err(reject());
            };
            if fixed.value <= 0 {
                return Err(reject());
            }
            (
                format!("Pay {} life", fixed.value),
                CostTerm::PayLife {
                    amount: fixed.value.into(),
                },
            )
        }
        [ast::Cost::Sacrifice(sacrifice)] => {
            let (filter, count) = costs::chosen_objects(&sacrifice.what).ok_or_else(reject)?;
            let (noun, kind, subtypes) = if only(filter, "types", &filter.types, &["creature"]) {
                ("creature", CardKind::Creature, vec![])
            } else if present_fields(filter) == ["subtypes"]
                && let [land] = strings(&filter.subtypes)
                && kir::is_basic_land_type(land)
            {
                (land.as_str(), CardKind::Land, vec![land.clone()])
            } else {
                return Err(reject());
            };
            let objects = match count {
                1 if noun == "Island" => format!("an {noun}"),
                1 => format!("a {noun}"),
                2..=10 => {
                    let words = [
                        "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
                    ];
                    format!("{} {noun}s", words[count as usize - 2])
                }
                _ => return Err(reject()),
            };
            (
                format!("Sacrifice {objects}"),
                CostTerm::Object {
                    cost: ObjectCost::Chosen(ChosenObjectCost {
                        action: ChosenCostAction::Sacrifice,
                        filter: Pred(
                            [Atom::Type { kind }]
                                .into_iter()
                                .chain(
                                    subtypes
                                        .into_iter()
                                        .map(|subtype| Atom::Subtype { subtype }),
                                )
                                .collect(),
                        ),
                        count: CostQuantity::fixed(count),
                        minimum_power: None,
                        another: false,
                    }),
                },
            )
        }
        _ => return Err(reject()),
    };
    if text != format!("Flashback\u{2014}{printed}{phrase}.") {
        return Err(reject());
    }
    Ok((mana, Some(payment)))
}

pub(super) fn overload(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    Ok(OptionalCostDeclaration {
        identity: mtg_contracts::OVERLOAD_COST.into(),
        source_block: block,
        terms: vec![CostTerm::Mana {
            cost: keyword_mana(keyword, "Overload", text)?,
        }],
        repeatable: false,
        permanent_completion: None,
        condition: None,
    })
}

pub(super) fn alternative_mana(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    use mtg_contracts::kir::{
        Cmp, HistoryAggregate, HistoryEvent, HistoryPlayer, HistoryQuery, HistoryWindow,
    };
    let (name, condition) = match keyword.keyword.as_str() {
        // CR 702.137a: "if an opponent lost life this turn", counting an
        // opponent who has since left the game (CR 800.4).
        mtg_contracts::SPECTACLE_COST => (
            "Spectacle",
            Some(
                HistoryQuery {
                    aggregate: HistoryAggregate::Exists {},
                    ..HistoryQuery::count(
                        HistoryWindow::Turn,
                        HistoryEvent::Life { gain: false },
                        HistoryPlayer::Opponents,
                    )
                }
                .compare(Cmp::AtLeast, 1.into()),
            ),
        ),
        mtg_contracts::DISTURB_COST => ("Disturb", None),
        _ => return Err(invalid("keyword", "missing alternative mana keyword name")),
    };
    Ok(OptionalCostDeclaration {
        identity: keyword.keyword.clone(),
        source_block: block,
        terms: vec![CostTerm::Mana {
            cost: keyword_mana(keyword, name, text)?,
        }],
        repeatable: false,
        permanent_completion: None,
        condition,
    })
}

/// CR 702.42a, 702.120a: one qualified cost applies to the selected modes.
pub(super) fn mode_cost(
    blocks: &[ast::Ability],
    lines: &[crate::ingest::SourceLine],
) -> Result<Option<mtg_contracts::ModeCost>, Failure> {
    let mut found = None;
    for (block, line) in blocks.iter().zip(lines) {
        let ast::Ability::Keywords(block) = block else {
            continue;
        };
        let Some(keyword) = block
            .keywords
            .iter()
            .find(|keyword| matches!(keyword.keyword.as_str(), "entwine" | "escalate"))
        else {
            continue;
        };
        if found.is_some() || block.keywords.len() != 1 {
            return Err(unsupported("keyword", "keyword:mode-cost:multiple"));
        }
        found = mode_cost_instance(keyword, line)?;
    }
    Ok(found)
}

pub(super) fn mode_cost_instance(
    keyword: &ast::KeywordInstance,
    line: &SourceLine,
) -> Result<Option<mtg_contracts::ModeCost>, Failure> {
    use mtg_contracts::ModeCost;
    let name = match keyword.keyword.as_str() {
        "entwine" => "Entwine",
        "escalate" => "Escalate",
        _ => return Ok(None),
    };
    let path = "keywords[0].cost";
    let refuse = |kind: &str| unsupported(path, format!("cell:modal:mode_cost_term:{kind}"));
    let [printed] = keyword.cost.as_deref().unwrap_or_default() else {
        return Err(refuse(if keyword.cost.as_ref().is_none_or(Vec::is_empty) {
            "empty"
        } else {
            "multiple"
        }));
    };
    if parameters(keyword) != ["cost"] {
        return Err(unsupported(path, "keyword:mode-cost:printed"));
    }
    let term = match printed {
        ast::Cost::Mana(_) => CostTerm::Mana {
            cost: keyword_mana(keyword, name, &line.text).map_err(|_| refuse("mana"))?,
        },
        ast::Cost::Sacrifice(_) | ast::Cost::TapObjects(_) => {
            let prefix = format!("{name}—");
            let (action, what) = match printed {
                ast::Cost::TapObjects(cost) => ("Tap ", cost.what.as_ref()),
                ast::Cost::Sacrifice(cost) => ("Sacrifice ", cost.what.as_ref()),
                _ => unreachable!(),
            };
            let end = line.text.strip_suffix('.').map(str::len);
            if !line
                .text
                .strip_prefix(&prefix)
                .is_some_and(|text| text.starts_with(action))
                || !line
                    .recorded_costs
                    .get("/keywords/0/cost/0")
                    .is_some_and(|span| span.start == prefix.len() && Some(span.end) == end)
            {
                return Err(unsupported(path, "keyword:mode-cost:printed"));
            }
            let ast::ObjectRef::Filter(cohort) = what else {
                return Err(refuse(if matches!(what, ast::ObjectRef::SelfObject(_)) {
                    "object_source"
                } else {
                    "filter"
                }));
            };
            if cohort.group_constraints.iter().flatten().any(|constraint| {
                matches!(constraint, ast::GroupConstraint::AttributeSum(sum)
                    if sum.attribute == ast::ObjectFilterImplicitComparisonAttribute::Power)
            }) {
                return Err(refuse("minimum_power"));
            }
            if cohort.filter.other == Some(true) {
                return Err(refuse("another"));
            }
            if cohort.up_to.is_some() || fixed_count(&cohort.count).is_none_or(|count| count == 0) {
                return Err(refuse("count"));
            }
            CostTerm::Object {
                cost: ObjectCost::Chosen(
                    costs::chosen::lower(printed).map_err(|_| refuse("filter"))?,
                ),
            }
        }
        ast::Cost::TapSelf(_) => return Err(refuse("tap_source")),
        ast::Cost::RemoveCounters(_) => return Err(refuse("remove_source_counters")),
        ast::Cost::Exile(cost) => {
            return Err(refuse(
                if matches!(*cost.what, ast::ObjectRef::SelfObject(_)) {
                    "object_source"
                } else {
                    "exile"
                },
            ));
        }
        other => return Err(refuse(&variant(other))),
    };
    let terms = vec![term];
    ModeCost::validate_terms(&terms).map_err(|reason| unsupported(path, reason))?;
    Ok(Some(match name {
        "Entwine" => ModeCost::All { terms },
        _ => ModeCost::EachBeyondFirst { terms },
    }))
}

/// CR 702.37a-b: "Morph [cost]" or "Megamorph [cost]" with one fixed mana
/// cost. Nonmana morph costs (reveal, discard, life, return, sacrifice)
/// reject under `keyword:{name}:cost`.
pub(super) fn face_down(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<FaceDownCast, Failure> {
    let (kind, name) = match keyword.keyword.as_str() {
        "morph" => (FaceDownKind::Morph, "Morph"),
        "megamorph" => (FaceDownKind::Megamorph, "Megamorph"),
        other => return Err(unsupported("keyword", format!("keyword:{other}"))),
    };
    Ok(FaceDownCast {
        kind,
        cost: keyword_mana(keyword, name, text)?,
    })
}

/// CR 702.33a/c, 702.157a: one linked optional mana declaration per keyword.
pub(super) fn linked_cost(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    let (identity, name, repeatable) = match keyword.keyword.as_str() {
        "kicker" => (mtg_contracts::KICKER_COST, "Kicker", false),
        "multikicker" => (mtg_contracts::KICKER_COST, "Multikicker", true),
        "squad" => (mtg_contracts::SQUAD_COST, "Squad", true),
        other => return Err(unsupported("keyword", format!("keyword:{other}"))),
    };
    Ok(OptionalCostDeclaration {
        identity: identity.into(),
        source_block: block,
        terms: vec![CostTerm::Mana {
            cost: keyword_mana(keyword, name, text)?,
        }],
        repeatable,
        permanent_completion: None,
        condition: None,
    })
}

/// CR 702.157a, 603.4: each payment creates a copy. CR 113.7a, 608.2h:
/// the source-copy recipe reads last known copiable values after departure.
pub(super) fn squad(block: u32) -> TriggeredAbility {
    let mut condition = TriggerCondition::on(EventPattern::self_enters());
    let TriggerCondition::Event { intervening_if, .. } = &mut condition;
    *intervening_if = Some(
        kir::HistoryQuery::paid_cost(mtg_contracts::SQUAD_COST)
            .compare(kir::Cmp::AtLeast, 1.into()),
    );
    let count = Amount::CostPayments {
        identity: mtg_contracts::SQUAD_COST.into(),
    };
    TriggeredAbility {
        chapter: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition,
        modal: None,
        program: SpellProgram::instructions(SpellTiming::Instant).with_instructions([kernel(
            source_copy(Context::Triggered, count, false, None, vec![]),
            block,
        )]),
    }
}

/// CR 702.27a: "Buyback [cost]" is an optional additional cost of this spell.
pub(super) fn buyback(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<OptionalCostDeclaration, Failure> {
    Ok(OptionalCostDeclaration {
        identity: mtg_contracts::BUYBACK_COST.into(),
        source_block: block,
        terms: vec![CostTerm::Mana {
            cost: keyword_mana(keyword, "Buyback", text)?,
        }],
        repeatable: false,
        permanent_completion: None,
        condition: None,
    })
}

// CR 303.4a, 702.5a: the spell target also records the ongoing enchant
// restriction. It lowers as any permanent target's criteria do, and the
// printed line is that restriction's one rendering ([`enchant_phrase`]).
pub(super) fn enchant(keyword: &ast::KeywordInstance, text: &str) -> Result<TargetSpec, Failure> {
    if let Some(player) = keyword.enchant_player {
        if player == ast::KeywordInstanceEnchantPlayer::Player
            && text == "Enchant player"
            && parameters(keyword) == ["enchantPlayer"]
        {
            return Ok(target(TargetDomain::AnyPlayer, None));
        }
        return Err(unsupported(
            "keyword",
            "keyword:enchant:player-qualification",
        ));
    }
    let (domain, filter) = enchant_restriction(keyword)?;
    if enchant_phrase(&domain, &filter).as_deref() != Some(text) {
        return Err(unsupported("keyword", "keyword:enchant:printed"));
    }
    let spec = target(domain, Some(filter));
    if !spec.is_enchant_restriction() {
        return Err(unsupported("keyword", "keyword:enchant:filter"));
    }
    Ok(spec)
}

/// CR 702.5a, 303.4c: the terms an enchant restriction admits, each read
/// from the permanent's current characteristics and its controller as long
/// as the Aura is attached. Statuses, counters, abilities, stats and
/// history are not admitted.
const ENCHANT_TERMS: [&str; 12] = [
    "cls",
    "types",
    "all_of",
    "any_of",
    "non_types",
    "supertypes",
    "non_supertypes",
    "subtypes",
    "non_subtypes",
    "colors",
    "non_colors",
    "control",
];

/// The lowered restriction of a printed "Enchant [quality]" (CR 702.5a):
/// the permanent target criteria of [`crate::operands::lower_target_filter`].
fn enchant_restriction(
    keyword: &ast::KeywordInstance,
) -> Result<(TargetDomain, PermanentFilter), Failure> {
    let reject = |what: &str| unsupported("keyword", format!("keyword:enchant:{what}"));
    let f = keyword.filter.as_deref().ok_or_else(|| reject("filter"))?;
    if parameters(keyword) != ["filter"] {
        return Err(reject("filter"));
    }
    if let Some(term) = present_fields(f)
        .into_iter()
        .find(|term| !ENCHANT_TERMS.contains(term))
    {
        return Err(reject(&format!("filter:{term}")));
    }
    if f.cls
        .is_some_and(|cls| cls != ast::ObjectFilterCls::Permanent)
    {
        return Err(reject("filter:cls"));
    }
    crate::operands::lower_target_filter(f, &TargetReads::new(Context::Spell, false))
        .map_err(|_| reject("filter"))
}

/// The printed keyword form of a permanent enchant restriction, as the
/// keyword proof spells it; `None` when it has none.
pub(super) fn enchant_form(keyword: &ast::KeywordInstance) -> Option<String> {
    let (domain, filter) = enchant_restriction(keyword).ok()?;
    let phrase = enchant_phrase(&domain, &filter)?;
    Some(format!("e{}", phrase.strip_prefix('E')?))
}

/// CR 702.5a: the one printed form of a lowered enchant restriction,
/// "Enchant [supertype] [color] [non-quality] [type] [nouns] [controller]";
/// `None` for criteria this rendering doesn't spell.
fn enchant_phrase(domain: &TargetDomain, filter: &PermanentFilter) -> Option<String> {
    let PermanentFilter {
        types,
        non_types,
        non_colors,
        opponent,
        tapped: false,
        power: None,
        predicate,
    } = filter
    else {
        return None;
    };
    let kind = |kind: &CardKind| -> Option<String> {
        Some(
            match kind {
                CardKind::Creature => "creature",
                CardKind::Artifact => "artifact",
                CardKind::Enchantment => "enchantment",
                CardKind::Land => "land",
                CardKind::Planeswalker => "planeswalker",
                CardKind::Kindred => "kindred",
                CardKind::Instant | CardKind::Sorcery => return None,
            }
            .to_owned(),
        )
    };
    let color = |color: &Color| -> Option<String> {
        Some(
            match color {
                Color::W => "white",
                Color::U => "blue",
                Color::B => "black",
                Color::R => "red",
                Color::G => "green",
                Color::C => return None,
            }
            .to_owned(),
        )
    };
    // CR 608.2b: "A, B, or C".
    let either = |words: Vec<String>| -> Option<String> {
        Some(match words.as_slice() {
            [] => return None,
            [one] => one.clone(),
            [first, last] => format!("{first} or {last}"),
            [first @ .., last] => format!("{}, or {last}", first.join(", ")),
        })
    };
    // One printed alternative: a single type, subtype or color.
    let alternative = |pred: &kir::Pred| match pred.0.as_slice() {
        [kir::Atom::Type { kind: k }] => kind(k).map(|k| (k, false)),
        [kir::Atom::Subtype { subtype }] => Some((subtype.clone(), false)),
        [kir::Atom::Color { color: c }] => color(c).map(|c| (c, true)),
        _ => None,
    };
    let (mut supertypes, mut colors, mut qualities, mut kinds) = (vec![], vec![], vec![], vec![]);
    let mut nouns: Vec<String> = types.iter().map(kind).collect::<Option<_>>()?;
    let mut subtypes = vec![];
    for atom in predicate.iter().flat_map(|p| &p.0) {
        match atom {
            kir::Atom::Legendary => supertypes.push("legendary".to_owned()),
            kir::Atom::NotLegendary => supertypes.push("nonlegendary".to_owned()),
            kir::Atom::Basic => supertypes.push("basic".to_owned()),
            kir::Atom::NotBasic => supertypes.push("nonbasic".to_owned()),
            kir::Atom::Color { color: c } => colors.push(color(c)?),
            kir::Atom::NotSubtype { subtype } => qualities.push(format!("non-{subtype}")),
            // CR 205.2b: a second card type conjoins ("artifact creature").
            kir::Atom::Type { kind: k } => kinds.push(kind(k)?),
            kir::Atom::Subtype { subtype } => subtypes.push(subtype.clone()),
            kir::Atom::AnyOf { alternatives } => {
                let words: Vec<(String, bool)> = alternatives
                    .iter()
                    .map(alternative)
                    .collect::<Option<_>>()?;
                let words_only = words.iter().map(|(w, _)| w.clone()).collect();
                if words.iter().all(|(_, is_color)| *is_color) {
                    colors.push(either(words_only)?);
                } else if nouns.is_empty() && words.iter().all(|(_, is_color)| !is_color) {
                    nouns = words_only;
                } else {
                    return None;
                }
            }
            _ => return None,
        }
    }
    qualities.extend(
        non_types
            .iter()
            .map(|k| kind(k).map(|k| format!("non{k}")))
            .collect::<Option<Vec<_>>>()?,
    );
    qualities.extend(
        non_colors
            .iter()
            .map(|c| color(c).map(|c| format!("non{c}")))
            .collect::<Option<Vec<_>>>()?,
    );
    // CR 109.2, 308.2: “Giant” and “Giant creature” have different scopes.
    match (subtypes.as_slice(), nouns.as_slice()) {
        ([], _) => {}
        ([subtype], [creature]) if creature == "creature" && kir::is_creature_subtype(subtype) => {
            nouns = vec![format!("{subtype} {creature}")];
        }
        ([subtype], []) => nouns = vec![subtype.clone()],
        _ => return None,
    }
    let noun = if nouns.is_empty() {
        "permanent".to_owned()
    } else {
        either(nouns)?
    };
    let controller = match (domain, opponent) {
        (TargetDomain::BattlefieldPermanent, false) => "",
        (TargetDomain::BattlefieldPermanent, true) => " an opponent controls",
        (TargetDomain::ControlledBattlefieldPermanent, false) => " you control",
        _ => return None,
    };
    let adjectives: String = [supertypes, colors, qualities, kinds]
        .concat()
        .iter()
        .map(|word| format!("{word} "))
        .collect();
    Some(format!("Enchant {adjectives}{noun}{controller}"))
}

/// Printed keyword abilities that are triggered abilities. Each instance
/// lowers to the complete trigger its rule defines and triggers separately
/// (CR 702.108b, 702.45b, 702.135b, 702.46b, 702.83b, 702.116b, 702.105b,
/// 702.149b, 702.130b, 702.23c, 702.121b, 702.91b, 702.25b, 702.86b,
/// 702.134b). The `bool` states
/// whether the keyword prints a fixed N.
const TRIGGERED: &[(&str, bool)] = &[
    ("prowess", false),
    ("extort", false),
    ("storm", false),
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
    ("annihilator", true),
    ("mentor", false),
    ("ravenous", false),
    ("hideaway", true),
    ("demonstrate", false),
];

pub(super) fn is_triggered(keyword: &ast::KeywordInstance) -> bool {
    TRIGGERED.iter().any(|(name, _)| *name == keyword.keyword)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LineToken {
    Word { value: String, possessive: bool },
    Number(String),
    Symbol,
    Punct(char),
}

/// Tokenize a normalized Oracle line using the same word/number/symbol
/// boundaries, horizontal-whitespace handling, and possessive flags as
/// `packages/oracle-parser/src/lexer.ts`. Notably letters and ASCII digits never
/// merge (`"afterlife1"` lexes to `afterlife`, `1`).
pub(super) fn lex_line(line: &str) -> Vec<LineToken> {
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
        tokens.push(LineToken::Punct(c));
        i += 1;
    }
    tokens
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
pub(super) fn triggered_printed(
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
pub(super) fn triggered_instances_printed(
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

/// CR 702.21a: "Ward [cost]" means "Whenever this permanent becomes the
/// target of a spell or ability an opponent controls, counter that spell or
/// ability unless that player pays [cost]." One fixed mana cost or "Pay N
/// life" lowers; any other cost rejects under `keyword:ward:cost`.
pub(super) fn ward(
    holder: Holder,
    keyword: &ast::KeywordInstance,
    block: u32,
) -> Result<TriggeredAbility, Failure> {
    use kir::{Node, PlayerExpr, Pred, Ref, TargetingKind, Verb};
    if !holder.permanent {
        return Err(unsupported("keyword", "keyword:ward:source"));
    }
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(kernel(
        Node::UnlessPays {
            payer: PlayerExpr::ControllerOf {
                object: Ref::EventStackObject,
            },
            payment: ward_payment(keyword)?,
            node: Box::new(Node::Do(Verb::Counter {
                what: Ref::EventStackObject,
            })),
        },
        block,
    ));
    Ok(trigger_on(
        EventPattern::BecomesTarget {
            object: Pred::source(),
            by: PlayerExpr::opponents(Context::Triggered),
            kind: TargetingKind::SpellOrAbility,
        },
        program,
    ))
}

/// The single printed ward cost and its spelling after "ward".
fn ward_cost(keyword: &ast::KeywordInstance) -> Result<(kir::ResolutionCost, String), Failure> {
    let reject = || unsupported("keyword", "keyword:ward:cost");
    let ast::KeywordInstance {
        keyword: _,
        cost: Some(cost),
        cost_modifications: None,
        restriction: None,
        amount: None,
        bindings: None,
        variable_constraints: None,
        from: None,
        filter: None,
        materials: None,
        companion: None,
        paired_with: None,
        enchant_player: None,
        prototype: None,
        additional_costs: None,
        gift: None,
    } = keyword
    else {
        return Err(reject());
    };
    match cost.as_slice() {
        [ast::Cost::Mana(mana)] if mana.multiplier.is_none() => {
            let symbols = &mana.symbols;
            if symbols.is_empty()
                || symbols
                    .iter()
                    .any(|s| s.is_empty() || s.contains(['{', '}']))
            {
                return Err(reject());
            }
            let printed = printed_mana(symbols);
            let cost = mana_cost(&printed).map_err(|_| reject())?;
            if cost.colored.contains(&Color::C) || cost.generic.is_negative() {
                return Err(reject());
            }
            Ok((kir::ResolutionCost::mana(cost), format!(" {printed}")))
        }
        [ast::Cost::PayLife(life)] if life.multiplier.is_none() => {
            let ast::Amount::Fixed(n) = &*life.amount else {
                return Err(reject());
            };
            if n.value <= 0 {
                return Err(reject());
            }
            Ok((
                kir::ResolutionCost::PayLife {
                    amount: kir::Amount::fixed(n.value),
                },
                format!("\u{2014}pay {} life", n.value),
            ))
        }
        _ => Err(reject()),
    }
}

fn ward_payment(keyword: &ast::KeywordInstance) -> Result<kir::ResolutionCost, Failure> {
    ward_cost(keyword).map(|(payment, _)| payment)
}

/// The keyword line prints its keywords left to right, separated by
/// commas, each ward instance as "ward {cost}" or "ward—Pay N life" (alone
/// on its line), with at most one terminal period (CR 702.1, 702.21a).
/// `names` lists every keyword of the block in order, `None` for ward.
pub(super) fn ward_printed(
    names: &[Option<String>],
    wards: &[ast::KeywordInstance],
    text: &str,
) -> Result<(), Failure> {
    let reject = || unsupported("keyword", "keyword:ward:printed");
    let mut wards = wards.iter();
    let mut expected = String::new();
    for (index, name) in names.iter().enumerate() {
        let item = match name {
            Some(name) => name.clone(),
            None => {
                let (payment, spelling) = ward_cost(wards.next().ok_or_else(reject)?)?;
                if matches!(payment, kir::ResolutionCost::PayLife { .. }) && names.len() != 1 {
                    return Err(reject());
                }
                format!("ward{spelling}")
            }
        };
        if index > 0 {
            expected.push_str(", ");
        }
        expected.push_str(&item);
    }
    if wards.next().is_some() {
        return Err(reject());
    }
    let body = text.strip_suffix('.').unwrap_or(text);
    let mut chars = expected.chars();
    let expected: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => return Err(reject()),
    };
    if body.to_lowercase() != expected.to_lowercase()
        || body.chars().next() != expected.chars().next()
    {
        return Err(reject());
    }
    Ok(())
}

/// What a keyword's lowering asks of the permanent that has the ability
/// (CR 113.10): the printed card's own kinds, or what a static's scope
/// says of every recipient. A recipient on the battlefield is a permanent,
/// so "this permanent" holds of it (CR 110.1); "this creature" holds only
/// when the scope also names creatures alone. A scope over spells or cards
/// off the battlefield names no permanent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Holder {
    pub creature: bool,
    pub permanent: bool,
}

impl Holder {
    pub(super) fn of(card: &Card<'_>) -> Self {
        Self {
            creature: card.has_type(CardKind::Creature),
            permanent: !matches!(card.kind, CardKind::Instant | CardKind::Sorcery),
        }
    }

    /// The recipients of a static whose source is `card`.
    pub(super) fn recipients(scope: &kir::Scope, card: &Card<'_>) -> Self {
        match scope {
            kir::Scope::Source => Self::of(card),
            kir::Scope::Matching { zone, .. } => {
                let permanent = zone.is_battlefield();
                Self {
                    creature: permanent && scope.filter().is_some_and(|f| f.only_creatures()),
                    permanent,
                }
            }
        }
    }
}

/// CR 113.10, 702.1: the triggered or activated ability a keyword of a
/// permanent is, and the keyword's spelling, for a static that grants it:
/// the same lowering a printed instance uses (ward CR 702.21a, equip
/// 702.6a, outlast 702.107a, crew 702.122a). `None` when the keyword is no
/// such ability.
pub(super) fn granted(
    holder: Holder,
    keyword: &ast::KeywordInstance,
    block: u32,
) -> Result<Option<(kir::GrantedAbility, String)>, Failure> {
    use kir::GrantedAbility::{Activated, Triggered};
    let lowered = match keyword.keyword.as_str() {
        "ward" => {
            let (_, spelling) = ward_cost(keyword)?;
            (
                Triggered(ward(holder, keyword, block)?),
                format!("Ward{spelling}"),
            )
        }
        "crew" => {
            let spelling = format!("Crew {}", amount(keyword).unwrap_or_default());
            (Activated(crew(keyword, block, &spelling)?), spelling)
        }
        "equip" => {
            let (spelling, _) = equip_spelling(keyword)?;
            (Activated(equip(keyword, block, &spelling)?), spelling)
        }
        "outlast" => {
            let spelling = format!("Outlast {}", single_mana(keyword).unwrap_or_default());
            (
                Activated(outlast(holder, keyword, block, &spelling)?),
                spelling,
            )
        }
        // Only printed instances lower, never a grant.
        "persist" | "undying" | "graft" | "fabricate" | "modular" => {
            return Err(unsupported(
                "keyword",
                format!("keyword:{}:granted", keyword.keyword),
            ));
        }
        _ if is_triggered(keyword) => {
            let spelling = match amount(keyword) {
                Some(n) => format!("{} {n}", keyword.keyword),
                None => keyword.keyword.clone(),
            };
            (Triggered(triggered(holder, keyword, block)?), spelling)
        }
        _ => return Ok(None),
    };
    Ok(Some(lowered))
}

/// A keyword's single mana cost as printed, when it has exactly one.
fn single_mana(keyword: &ast::KeywordInstance) -> Option<String> {
    match keyword.cost.as_deref()? {
        [ast::Cost::Mana(mana)] if mana.multiplier.is_none() => Some(printed_mana(&mana.symbols)),
        _ => None,
    }
}

fn trigger_on(pattern: EventPattern, program: SpellProgram) -> TriggeredAbility {
    TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: if pattern.casts_source() {
            FunctioningZone::Stack
        } else {
            FunctioningZone::Battlefield
        },
        condition: TriggerCondition::Event {
            pattern,
            intervening_if: None,
            match_if: None,
            once_each_turn: false,
            action_once_each_turn: false,
            your_turn: false,
        },
        program,
    }
}

/// CR 707.2: copies of the source for the resolving ability’s controller.
fn source_copy(
    context: Context,
    count: Amount,
    tapped: bool,
    attacking: Option<kir::AttackEntry>,
    exceptions: Vec<kir::CopyException>,
) -> kir::Node {
    kir::Node::Do(Verb::CreateTokens {
        controller: PlayerExpr::you(context),
        parts: vec![kir::TokenPart {
            count,
            token: kir::TokenSpec::Copy {
                original: Ref::Source,
                exceptions,
            },
        }],
        tapped,
        attacking,
    })
}

/// CR 603.7c: capture all the tokens actually made by the first instruction.
fn delayed_created(block: u32, step: BeginningStep, verb: Verb) -> Instruction {
    kernel(
        kir::Node::Delayed {
            event: kir::DelayedEvent::step(step, PlayerExpr::EachPlayer, false),
            capture_from: Some(0),
            capture_event_object: None,
            capture_target: None,
            program: Box::new(
                SpellProgram::instructions(SpellTiming::Instant)
                    .with_instructions([Instruction::act(verb, block)]),
            ),
        },
        block,
    )
}

/// CR 702.141a, 611.2a: the attack obligation expires at cleanup. Haste has no duration.
pub(super) fn encore(
    keyword: &ast::KeywordInstance,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    use kir::{Change, CombatProhibitionScope, CombatRequirement, Domain, Node, StepRole, Until};
    let tokens = SetExpr::Pool {
        pool: Ref::StepResult {
            step: 0,
            role: StepRole::Objects,
        },
    };
    let copies = Node::ForEach {
        var: 0,
        over: Domain::Players {
            players: PlayerExpr::opponents(Context::Activated),
        },
        body: Box::new(Node::Seq(vec![
            source_copy(Context::Activated, Amount::fixed(1), false, None, vec![]),
            Node::Do(Verb::RestrictCombat {
                affects: CombatProhibitionScope::Target {
                    target: tokens.clone(),
                },
                restriction: CombatRequirement::AttackPlayer {
                    player: Ref::BoundVar { id: 0 },
                },
                until: Until::EndOfTurn,
            }),
            Node::Do(Verb::Continuous {
                what: tokens,
                changes: vec![Change::AddKeywords {
                    keywords: vec![KeywordAbility::Haste],
                }],
                until: Until::Indefinite,
            }),
        ])),
    };
    let delayed = delayed_created(
        block,
        BeginningStep::End,
        Verb::Sacrifice {
            player: PlayerExpr::you(Context::Triggered),
            what: SetExpr::Captured {},
            count: None,
        },
    );
    Ok(ActivatedAbility {
        functioning_zone: FunctioningZone::Graveyard,
        cost: ActivationCost(vec![
            CostTerm::Mana {
                cost: keyword_mana(keyword, "Encore", text)?,
            },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::EXILE_FROM_GRAVEYARD,
                },
            },
        ]),
        program: SpellProgram::instructions(SpellTiming::MainPhase)
            .with_instructions([kernel(copies, block), delayed]),
        x_mana: 0,
        hybrid_mana: vec![],
        restriction: None,
        modal: None,
        cost_changes: vec![],
        keyword: None,
        name: None,
    })
}

/// CR 702.128a, 702.129a: a graveyard copy keyword's printed name, the
/// color its token copy is, and the base power and toughness it sets.
pub(super) type GraveyardCopy = (&'static str, Color, Option<i64>);
const GRAVEYARD_COPIES: [GraveyardCopy; 2] = [
    ("Embalm", Color::W, None),
    ("Eternalize", Color::B, Some(4)),
];

/// The graveyard copy entry `keyword` names, if any.
pub(super) fn graveyard_copy_kind(keyword: &str) -> Option<GraveyardCopy> {
    GRAVEYARD_COPIES
        .into_iter()
        .find(|(name, ..)| name.eq_ignore_ascii_case(keyword))
}

/// CR 702.128a, 702.129a: "[Cost], Exile this card from your graveyard:
/// Create a token that's a copy of this card, except it's [color], [4/4,]
/// it has no mana cost, and it's a Zombie in addition to its other types.
/// Activate only as a sorcery."
pub(super) fn graveyard_copy(
    keyword: &ast::KeywordInstance,
    (name, color, size): GraveyardCopy,
    block: u32,
    text: &str,
) -> Result<ActivatedAbility, Failure> {
    let mut exceptions = vec![
        kir::CopyException::Colors {
            colors: vec![color],
        },
        kir::CopyException::NoManaCost {},
        kir::CopyException::Subtypes {
            add: vec!["Zombie".into()],
        },
    ];
    if let Some(size) = size {
        exceptions.push(kir::CopyException::BasePowerToughness {
            power: Quantity::from(size),
            toughness: Quantity::from(size),
        });
    }
    let copy = source_copy(
        Context::Activated,
        Amount::fixed(1),
        false,
        None,
        exceptions,
    );
    Ok(ActivatedAbility {
        functioning_zone: FunctioningZone::Graveyard,
        cost: ActivationCost(vec![
            CostTerm::Mana {
                cost: keyword_mana(keyword, name, text)?,
            },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::EXILE_FROM_GRAVEYARD,
                },
            },
        ]),
        program: SpellProgram::instructions(SpellTiming::MainPhase)
            .with_instructions([kernel(copy, block)]),
        x_mana: 0,
        hybrid_mana: vec![],
        restriction: None,
        modal: None,
        cost_changes: vec![],
        keyword: None,
        name: None,
    })
}

/// One kernel step of a triggered program, labelled with its printed block.
fn kernel(node: kir::Node, block: u32) -> Instruction {
    Instruction::Kernel {
        source_block: block,
        node,
    }
}

/// "[What] gets +P/+T until end of turn" (CR 611.2a, 613.4c).
fn pump(what: kir::SetExpr, power: u32, toughness: u32) -> kir::Node {
    kir::Node::Do(kir::Verb::Continuous {
        what,
        changes: vec![kir::Change::PowerToughness {
            power: kir::Amount::fixed(i64::from(power)),
            toughness: kir::Amount::fixed(i64::from(toughness)),
        }],
        until: kir::Until::EndOfTurn,
    })
}

/// CR 608.2h, 611.2c: "[what] gets +X/+X until end of turn", X counted once.
fn counted_pump(what: kir::SetExpr, amount: kir::Amount) -> kir::Node {
    kir::Node::Do(kir::Verb::Continuous {
        what,
        changes: vec![kir::Change::PowerToughness {
            power: amount.clone(),
            toughness: amount,
        }],
        until: kir::Until::EndOfTurn,
    })
}

/// "N for each [counted thing]" (CR 608.2h).
fn times(n: u32, of: kir::Amount) -> kir::Amount {
    if n == 1 {
        of
    } else {
        kir::Amount::Times {
            factor: Quantity::from(i64::from(n)),
            of: Box::new(of),
        }
    }
}

/// CR 702.40a: copy the frozen source spell for each spell cast before it.
fn storm_copies() -> kir::Node {
    let casts = kir::HistoryQuery::casts(
        kir::HistoryWindow::EventPrefix,
        kir::HistoryPlayer::Any,
        kir::HistoryCast::default(),
    )
    .amount();
    kir::Node::Do(kir::Verb::CopyStackObject {
        what: kir::Ref::EventStackObject,
        copier: PlayerExpr::you(Context::Triggered),
        count: kir::Amount::Difference {
            minuend: Box::new(casts),
            subtrahend: Box::new(kir::Amount::fixed(1)),
        },
        may_retarget: true,
    })
}

/// CR 107.1b: one more than the source's signed power or toughness, the
/// bound of a strict "greater than this creature's" comparison.
fn source_stat_plus_one(stat: kir::Stat) -> kir::Amount {
    kir::Amount::Sum {
        terms: vec![
            kir::Amount::SignedStatOf {
                object: kir::Ref::Source,
                stat,
            },
            kir::Amount::fixed(1),
        ],
    }
}

/// CR 601.2i, 702.40a, 702.85a: the spell's own cast trigger of a cast
/// keyword, printed or granted (CR 113.10), which functions on the stack.
/// Storm is defined for instant and sorcery spells only; `None` for any
/// other keyword or a permanent spell's storm.
pub(crate) fn cast_keyword_trigger(
    keyword: &str,
    permanent: bool,
    block: u32,
) -> Option<TriggeredAbility> {
    use kir::{Atom, Pred, Ref};
    let you = PlayerExpr::you(Context::Triggered);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    match keyword {
        "storm" if !permanent => program.instructions.push(kernel(storm_copies(), block)),
        // CR 702.144a: "When you cast this spell, you may copy it and you may
        // choose new targets for the copy. If you copy the spell, choose an
        // opponent. That player copies the spell and may choose new targets
        // for that copy."
        "demonstrate" if !permanent => {
            let copy = |copier| {
                kir::Node::Do(kir::Verb::CopyStackObject {
                    what: Ref::EventStackObject,
                    copier,
                    count: kir::Amount::fixed(1),
                    may_retarget: true,
                })
            };
            // "If you copy the spell" reads the optional's recorded decision
            // (CR 118.12); the opponent's copy is a separate choice.
            program.instructions.push(kernel(
                kir::Node::Seq(vec![
                    kir::Node::Optional {
                        chooser: you.clone(),
                        up_to: false,
                        node: Box::new(copy(you.clone())),
                    },
                    kir::Node::If {
                        condition: kir::Cond::Decision {
                            step: 0,
                            is: kir::StepDecision::Accepted,
                        },
                        then: Box::new(kir::Node::Choose {
                            var: 0,
                            chooser: kir::ChoiceBy::decision(you.clone()),
                            domain: kir::ChoiceDomain::Players {
                                minimum: kir::Amount::fixed(1),
                                maximum: kir::Amount::fixed(1),
                                players: PlayerExpr::opponents(Context::Triggered),
                            },
                            body: Box::new(kir::Node::ForEach {
                                var: 1,
                                over: kir::Domain::Players {
                                    players: PlayerExpr::Is {
                                        who: Ref::BoundVar { id: 0 },
                                    },
                                },
                                body: Box::new(copy(PlayerExpr::Is {
                                    who: Ref::BoundVar { id: 1 },
                                })),
                            }),
                        }),
                        otherwise: None,
                    },
                ]),
                block,
            ));
        }
        // CR 702.85a, 202.3e: exile until a nonland card with lesser mana
        // value than the cast spell; it may be cast free while the trigger
        // resolves (only its front face, so the resulting spell has that
        // card's mana value). Every card still exiled this way then goes to
        // the bottom in a random order. Each instance triggers (702.85c).
        "cascade" => {
            let found = Pred(vec![
                Atom::NotType {
                    kind: CardKind::Land,
                },
                Atom::ManaValue {
                    cmp: kir::Cmp::AtMost,
                    value: kir::Amount::Difference {
                        minuend: Box::new(kir::Amount::StatOf {
                            object: Ref::EventObject {
                                role: kir::EventObjectRole::CastSpell,
                            },
                            stat: kir::Stat::ManaValue,
                        }),
                        subtrahend: Box::new(kir::Amount::fixed(1)),
                    },
                },
            ]);
            program.instructions.push(kernel(
                crate::rules::exile_until_cast(you.clone(), found, false),
                block,
            ));
        }
        _ => return None,
    }
    Some(trigger_on(
        EventPattern::Cast {
            caster: you,
            spell: Pred::source(),
            targets_source: false,
            target: Pred::default(),
            from: None,
            not_from: None,
        },
        program,
    ))
}

/// The complete defining trigger of one printed triggered keyword.
/// "This creature" forms apply to creature cards only; "this permanent"
/// forms to permanent cards. Pinned rules text:
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn triggered(
    holder: Holder,
    keyword: &ast::KeywordInstance,
    block: u32,
) -> Result<TriggeredAbility, Failure> {
    use kir::{Atom, Node, Pred, Ref, SetExpr, Verb};
    let source = || unsupported("keyword", format!("keyword:{}:source", keyword.keyword));
    let Holder {
        creature,
        permanent,
    } = holder;
    let n = amount(keyword).unwrap_or(1);
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    let this = SetExpr::One {
        object: Ref::Source,
    };
    if let Some(trigger) = cast_keyword_trigger(&keyword.keyword, permanent, block) {
        return Ok(trigger);
    }
    let mut intervening = None;
    let pattern = match keyword.keyword.as_str() {
        // CR 702.101a–b: one white or black mana per trigger, followed by
        // simultaneous loss and gain from the amount actually lost.
        "extort" if permanent => {
            let you = PlayerExpr::you(Context::Triggered);
            program.instructions.push(kernel(
                Node::IfPays {
                    payer: you.clone(),
                    payment: kir::ResolutionCost::mana(kir::ManaRequirement {
                        generic: kir::Amount::fixed(0),
                        colored: vec![],
                        hybrid_mana: vec![mtg_contracts::ColorHybridSymbol {
                            colors: [
                                mtg_contracts::HybridPayment::Mana(Color::W),
                                mtg_contracts::HybridPayment::Mana(Color::B),
                            ],
                        }],
                        contains_x: false,
                    }),
                    required: false,
                    x: None,
                    node: Box::new(Node::Seq(vec![
                        Node::Do(Verb::LoseLife {
                            player: PlayerExpr::opponents(Context::Triggered),
                            amount: kir::Amount::fixed(1),
                        }),
                        Node::Do(Verb::GainLife {
                            player: you.clone(),
                            amount: kir::Amount::Var {
                                of: Ref::StepResult {
                                    step: 0,
                                    role: kir::StepRole::Amount,
                                },
                            },
                        }),
                    ])),
                },
                block,
            ));
            EventPattern::Cast {
                caster: you,
                spell: Pred::default(),
                targets_source: false,
                target: Pred::default(),
                from: None,
                not_from: None,
            }
        }
        // CR 702.108a: "Whenever you cast a noncreature spell, this
        // creature gets +1/+1 until end of turn."
        "prowess" if creature => {
            program.instructions.push(kernel(pump(this, 1, 1), block));
            EventPattern::Cast {
                caster: PlayerExpr::you(Context::Triggered),
                spell: Pred(vec![Atom::NotType {
                    kind: CardKind::Creature,
                }]),
                targets_source: false,
                target: Pred::default(),
                from: None,
                not_from: None,
            }
        }
        // CR 702.45a: "Whenever this creature blocks or becomes blocked, it
        // gets +N/+N until end of turn"; "it" is this creature.
        "bushido" if creature => {
            program.instructions.push(kernel(pump(this, n, n), block));
            EventPattern::AnyOf {
                first: Box::new(EventPattern::Blocks {
                    blocker: Pred::source(),
                }),
                second: Box::new(EventPattern::BecomesBlocked {
                    attacker: Pred::source(),
                }),
            }
        }
        // CR 702.135a: "When this permanent is put into a graveyard from the
        // battlefield, create N 1/1 white and black Spirit creature tokens
        // with flying."
        "afterlife" if permanent => {
            program.instructions.push(kernel(
                Node::Do(Verb::CreateTokens {
                    controller: PlayerExpr::you(Context::Triggered),
                    parts: vec![kir::TokenPart {
                        count: kir::Amount::fixed(i64::from(n)),
                        token: kir::TokenSpec::Recipe(TokenRecipe {
                            abilities: PrintedAbilities {
                                keywords: vec![KeywordAbility::Flying],
                                ..PrintedAbilities::default()
                            },
                            ..TokenRecipe::creature(
                                vec![Color::W, Color::B],
                                vec!["Spirit".into()],
                                Quantity::from(1),
                                Quantity::from(1),
                            )
                        }),
                    }],
                    tapped: false,
                    attacking: None,
                }),
                block,
            ));
            EventPattern::Dies {
                object: Pred::source(),
            }
        }
        // CR 702.75a, 406.3, 607.2a: "When this permanent enters, look at the
        // top N cards of your library. Exile one of them face down and put
        // the rest on the bottom of your library in a random order." The
        // exile is linked to this permanent; its look grant is
        // [`triggered_static`].
        "hideaway" if permanent => {
            let you = PlayerExpr::you(Context::Triggered);
            let (looked, chosen) = (0, 1);
            let revealed = |var, except| SetExpr::Revealed {
                var,
                filter: Pred::default(),
                except,
            };
            program.instructions.push(kernel(
                Node::Inspect {
                    var: looked,
                    viewer: you.clone(),
                    source: kir::InspectSource::LibraryTop {
                        player: you.clone(),
                        count: n,
                        until: None,
                    },
                    visibility: kir::InspectVisibility::Private,
                    body: Box::new(Node::Choose {
                        var: chosen,
                        chooser: kir::ChoiceBy::decision(you),
                        domain: kir::ChoiceDomain::Objects {
                            set: revealed(looked, None),
                            minimum: Amount::fixed(1),
                            maximum: Amount::fixed(1),
                        },
                        body: Box::new(Node::Seq(vec![
                            Node::Do(Verb::Move {
                                what: revealed(chosen, None),
                                to: kir::Destination::ExileLinkedToSource { face_down: true },
                            }),
                            Node::Do(Verb::Move {
                                what: revealed(looked, Some(chosen)),
                                to: kir::Destination::OwnerLibraryBottomRandom,
                            }),
                        ])),
                    }),
                },
                block,
            ));
            EventPattern::self_enters()
        }
        // CR 702.156a, 107.3m, 603.4: "When this permanent enters, if X is
        // 5 or more, draw a card", X being the X of the spell that became
        // it. Its "enters with X +1/+1 counters" half is [`ravenous`].
        "ravenous" if permanent => {
            program.instructions.push(kernel(
                Node::Do(Verb::Draw {
                    player: PlayerExpr::you(Context::Triggered),
                    amount: kir::Amount::fixed(1),
                }),
                block,
            ));
            intervening = Some(kir::Cond::Compare {
                left: kir::Amount::announced_x(),
                cmp: kir::Cmp::AtLeast,
                right: kir::Amount::fixed(5),
            });
            EventPattern::self_enters()
        }
        // CR 702.79a, 702.93a: "When this permanent is put into a graveyard
        // from the battlefield, if it had no -1/-1 [+1/+1] counters on it,
        // return it to the battlefield under its owner's control with a
        // -1/-1 [+1/+1] counter on it." The counts are read as it died
        // (CR 603.4, 603.10a).
        "persist" | "undying" if permanent => {
            let counter = if keyword.keyword == "persist" {
                kir::CounterKind::MinusOneMinusOne
            } else {
                kir::CounterKind::PlusOnePlusOne
            };
            intervening = Some(kir::Cond::Compare {
                left: kir::Amount::CountersOn {
                    object: Ref::EventObject {
                        role: kir::EventObjectRole::Died,
                    },
                    counter: Some(counter.clone()),
                },
                cmp: kir::Cmp::Exactly,
                right: kir::Amount::fixed(0),
            });
            let card = Ref::EventObject {
                role: kir::EventObjectRole::ZoneChangeSuccessor,
            };
            program.instructions.push(kernel(
                Node::Do(Verb::Move {
                    what: SetExpr::One { object: card },
                    to: kir::Destination::Battlefield {
                        face_down: false,
                        controller: PlayerExpr::OwnerOf { object: card },
                        tapped: false,
                        counters: vec![kir::EntryCounter {
                            counter,
                            amount: kir::Amount::fixed(1),
                        }],
                        attacking: None,
                    },
                }),
                block,
            ));
            EventPattern::Dies {
                object: Pred::source(),
            }
        }
        // CR 702.58a, 603.4: check the source at both trigger and resolution.
        // CR 122.5 separately requires both endpoints to still be present.
        "graft" if permanent => {
            intervening = Some(kir::Cond::Compare {
                left: Amount::CountersOn {
                    object: Ref::Source,
                    counter: Some(kir::CounterKind::PlusOnePlusOne),
                },
                cmp: kir::Cmp::AtLeast,
                right: Amount::fixed(1),
            });
            program.instructions.push(kernel(
                control::optional(
                    PlayerExpr::you(Context::Triggered),
                    Box::new(Node::Do(Verb::TransferCounters {
                        from: Ref::Source,
                        to: SetExpr::One {
                            object: Ref::EventObject {
                                role: kir::EventObjectRole::Entered,
                            },
                        },
                        counter: kir::CounterSelection::Named(kir::CounterKind::PlusOnePlusOne),
                        amount: Amount::fixed(1),
                    })),
                )?,
                block,
            ));
            EventPattern::Enters {
                from: None,
                created: false,
                object: Pred(vec![
                    Atom::Type {
                        kind: CardKind::Creature,
                    },
                    Atom::IsNot {
                        object: Ref::Source,
                    },
                ]),
            }
        }
        // CR 702.123a-b: each instance has its own decision and fallback.
        "fabricate" if permanent => {
            let count = Amount::fixed(i64::from(n));
            let controller = PlayerExpr::you(Context::Triggered);
            let counters = Node::Do(Verb::put_counters(
                this,
                kir::CounterKind::PlusOnePlusOne,
                count.clone(),
            ));
            let tokens = Node::Do(Verb::CreateTokens {
                controller: controller.clone(),
                parts: vec![kir::TokenPart {
                    count,
                    token: kir::TokenSpec::Recipe(TokenRecipe {
                        additional_types: vec![CardKind::Artifact],
                        ..TokenRecipe::creature(
                            vec![],
                            vec!["Servo".into()],
                            Quantity::from(1),
                            Quantity::from(1),
                        )
                    }),
                }],
                tapped: false,
                attacking: None,
            });
            program.instructions.push(kernel(
                control::optional_or(controller, counters, tokens)?,
                block,
            ));
            EventPattern::self_enters()
        }
        // CR 702.43a, 608.2h: measure the departed battlefield incarnation.
        "modular" if permanent => {
            program.targets.push(
                TargetSpec::new(0, "artifact-creature", TargetDomain::BattlefieldPermanent)
                    .with_filter(
                        PermanentFilter {
                            predicate: Some(Pred(vec![Atom::Type {
                                kind: CardKind::Artifact,
                            }])),
                            ..PermanentFilter::any()
                        }
                        .with_types([CardKind::Creature]),
                    ),
            );
            let count = Amount::CountersOn {
                object: Ref::EventObject {
                    role: kir::EventObjectRole::Died,
                },
                counter: Some(kir::CounterKind::PlusOnePlusOne),
            };
            program.instructions.push(kernel(
                control::optional(
                    PlayerExpr::you(Context::Triggered),
                    Box::new(Node::Do(Verb::put_counters(
                        SetExpr::target(0),
                        kir::CounterKind::PlusOnePlusOne,
                        count,
                    ))),
                )?,
                block,
            ));
            EventPattern::Dies {
                object: Pred::source(),
            }
        }
        // CR 702.46a: "When this permanent is put into a graveyard from the
        // battlefield, you may return target Spirit card with mana value N
        // or less from your graveyard to your hand."
        "soulshift" if permanent => {
            program.targets.push(
                TargetSpec::new(0, "soulshift-card", TargetDomain::OwnGraveyardCard).with_filter(
                    PermanentFilter {
                        predicate: Some(Pred(vec![
                            Atom::Subtype {
                                subtype: "Spirit".into(),
                            },
                            Atom::ManaValue {
                                cmp: kir::Cmp::AtMost,
                                value: kir::Amount::fixed(i64::from(n)),
                            },
                        ])),
                        ..PermanentFilter::any()
                    },
                ),
            );
            program.instructions.push(kernel(
                Node::Optional {
                    chooser: PlayerExpr::you(Context::Triggered),
                    up_to: false,
                    node: Box::new(Node::Do(Verb::Move {
                        what: SetExpr::One {
                            object: Ref::Target { slot: 0 },
                        },
                        to: kir::Destination::OwnerHand,
                    })),
                },
                block,
            ));
            EventPattern::Dies {
                object: Pred::source(),
            }
        }
        // CR 702.83a: "Whenever a creature you control attacks alone, that
        // creature gets +1/+1 until end of turn." CR 506.5: it attacks alone
        // when it is the only creature declared as an attacker.
        "exalted" if permanent => {
            program.instructions.push(kernel(
                pump(
                    SetExpr::One {
                        object: Ref::EventObject {
                            role: kir::EventObjectRole::Attacked,
                        },
                    },
                    1,
                    1,
                ),
                block,
            ));
            EventPattern::AttacksAlone {
                attacker: Pred(vec![
                    Atom::Type {
                        kind: CardKind::Creature,
                    },
                    Atom::ControlledBy {
                        player: PlayerExpr::you(Context::Triggered),
                    },
                ]),
            }
        }
        // CR 702.105a: "Whenever this creature attacks the player with the
        // most life or tied for most life, put a +1/+1 counter on this
        // creature." CR 702.149a: "Whenever this creature and at least one
        // other creature with power greater than this creature's power
        // attack, put a +1/+1 counter on this creature."
        "dethrone" | "training" if creature => {
            program.instructions.push(kernel(
                Node::Do(Verb::put_counters(
                    this,
                    kir::CounterKind::PlusOnePlusOne,
                    kir::Amount::fixed(1),
                )),
                block,
            ));
            let attacker = Pred::source();
            if keyword.keyword == "dethrone" {
                EventPattern::Attacks {
                    attacker,
                    defender: Some(kir::AttackDefenderTest {
                        player: Some(kir::AttackPlayerTest::MostLife),
                        planeswalker_controller: None,
                    }),
                }
            } else {
                EventPattern::AttacksWithGreaterPower { attacker }
            }
        }
        // CR 702.100a, 603.4: "Whenever a creature you control enters, if
        // that creature's power is greater than this creature's power and/or
        // that creature's toughness is greater than this creature's
        // toughness, put a +1/+1 counter on this creature." CR 702.100c: a
        // noncreature permanent is never exceeded, so the source must be a
        // creature at both checks.
        "evolve" if permanent => {
            let creature = || Atom::Type {
                kind: CardKind::Creature,
            };
            let greater = |stat| {
                Pred(vec![match stat {
                    kir::Stat::Power => Atom::Power {
                        cmp: kir::Cmp::AtLeast,
                        value: source_stat_plus_one(stat),
                    },
                    _ => Atom::Toughness {
                        cmp: kir::Cmp::AtLeast,
                        value: source_stat_plus_one(stat),
                    },
                }])
            };
            intervening = Some(kir::Cond::All {
                conditions: vec![
                    kir::Cond::Satisfies {
                        object: Ref::Source,
                        filter: Pred(vec![creature()]),
                    },
                    kir::Cond::Satisfies {
                        object: Ref::EventObject {
                            role: kir::EventObjectRole::Entered,
                        },
                        filter: Pred(vec![Atom::AnyOf {
                            alternatives: vec![
                                greater(kir::Stat::Power),
                                greater(kir::Stat::Toughness),
                            ],
                        }]),
                    },
                ],
            });
            program.instructions.push(kernel(
                Node::Do(Verb::put_counters(
                    this,
                    kir::CounterKind::PlusOnePlusOne,
                    kir::Amount::fixed(1),
                )),
                block,
            ));
            EventPattern::Enters {
                from: None,
                created: false,
                object: Pred(vec![
                    creature(),
                    Atom::ControlledBy {
                        player: PlayerExpr::you(Context::Triggered),
                    },
                ]),
            }
        }
        // CR 702.23a-b: "Whenever this creature becomes blocked, it gets
        // +N/+N until end of turn for each creature blocking it beyond the
        // first", counted once as the ability resolves.
        "rampage" if creature => {
            let beyond = kir::Amount::BlockersOf {
                object: Ref::Source,
                beyond: 1,
            };
            program
                .instructions
                .push(kernel(counted_pump(this, times(n, beyond)), block));
            EventPattern::BecomesBlocked {
                attacker: Pred::source(),
            }
        }
        // CR 702.91a: "Whenever this creature attacks, each other attacking
        // creature gets +1/+0 until end of turn"; the set is read as the
        // ability resolves (CR 608.2h, 611.2c).
        "battle cry" if creature => {
            program.instructions.push(kernel(
                Node::Do(Verb::Continuous {
                    what: SetExpr::battlefield(Pred(vec![
                        Atom::Type {
                            kind: CardKind::Creature,
                        },
                        Atom::Attacking { defender: None },
                        Atom::IsNot {
                            object: Ref::Source,
                        },
                    ])),
                    changes: vec![kir::Change::PowerToughness {
                        power: kir::Amount::fixed(1),
                        toughness: kir::Amount::fixed(0),
                    }],
                    until: kir::Until::EndOfTurn,
                }),
                block,
            ));
            EventPattern::Attacks {
                attacker: Pred::source(),
                defender: None,
            }
        }
        // CR 702.116a-b, 802.2a: one independent choice of opponents per trigger.
        "myriad" if creature => {
            let players = PlayerExpr::Where {
                players: Box::new(PlayerExpr::opponents(Context::Triggered)),
                var: 0,
                condition: Box::new(kir::Cond::Not {
                    condition: Box::new(kir::Cond::Among {
                        player: PlayerExpr::Is {
                            who: Ref::BoundVar { id: 0 },
                        },
                        players: PlayerExpr::event(kir::EventPlayerRole::DefendingPlayer),
                    }),
                }),
            };
            let choose = Node::Choose {
                var: 1,
                chooser: kir::ChoiceBy::decision(PlayerExpr::you(Context::Triggered)),
                domain: kir::ChoiceDomain::Players {
                    minimum: Amount::fixed(0),
                    maximum: Amount::CountPlayers {
                        players: players.clone(),
                    },
                    players,
                },
                body: Box::new(Node::ForEach {
                    var: 2,
                    over: kir::Domain::Players {
                        players: PlayerExpr::Is {
                            who: Ref::BoundVar { id: 1 },
                        },
                    },
                    body: Box::new(source_copy(
                        Context::Triggered,
                        Amount::fixed(1),
                        true,
                        Some(kir::AttackEntry::Chosen {
                            player: Some(Ref::BoundVar { id: 2 }),
                        }),
                        vec![],
                    )),
                }),
            };
            program.instructions = vec![
                kernel(choose, block),
                delayed_created(
                    block,
                    BeginningStep::EndOfCombat,
                    Verb::Move {
                        what: SetExpr::Captured {},
                        to: Destination::Exile { counters: vec![] },
                    },
                ),
            ];
            EventPattern::Attacks {
                attacker: Pred::source(),
                defender: None,
            }
        }
        // CR 702.121a: "Whenever this creature attacks, it gets +1/+1 until
        // end of turn for each opponent you attacked with a creature this
        // combat", counted as the ability resolves.
        "melee" if creature => {
            program.instructions.push(kernel(
                counted_pump(
                    this,
                    kir::HistoryQuery {
                        window: kir::HistoryWindow::Combat,
                        player: kir::HistoryPlayer::Controller,
                        event: kir::HistoryEvent::CombatDeclaration {
                            role: kir::HistoryCombatRole::Attacker,
                            participant: Pred::default(),
                            defender: Some(kir::HistoryPlayer::Opponents),
                            counterpart: None,
                            candidate: false,
                        },
                        aggregate: kir::HistoryAggregate::DistinctDefenders {},
                    }
                    .amount(),
                ),
                block,
            ));
            EventPattern::Attacks {
                attacker: Pred::source(),
                defender: None,
            }
        }
        // CR 702.130a: "Whenever this creature becomes blocked, defending
        // player loses N life."
        "afflict" if creature => {
            program.instructions.push(kernel(
                Node::Do(Verb::LoseLife {
                    player: PlayerExpr::event(kir::EventPlayerRole::DefendingPlayer),
                    amount: kir::Amount::fixed(i64::from(n)),
                }),
                block,
            ));
            EventPattern::BecomesBlocked {
                attacker: Pred::source(),
            }
        }
        // CR 702.86a: "Whenever this creature attacks, defending player
        // sacrifices N permanents"; they choose, and sacrifice every
        // permanent they control if they control fewer (CR 609.3). The
        // defending player is the one it attacks (CR 508.5).
        "annihilator" if creature => {
            program.instructions.push(kernel(
                Node::Do(Verb::Sacrifice {
                    player: PlayerExpr::event(kir::EventPlayerRole::DefendingPlayer),
                    count: Some(kir::Amount::fixed(i64::from(n))),
                    what: SetExpr::battlefield(Pred::default()),
                }),
                block,
            ));
            EventPattern::Attacks {
                attacker: Pred::source(),
                defender: None,
            }
        }
        // CR 702.134a: "Whenever this creature attacks, put a +1/+1 counter
        // on target attacking creature with power less than this creature's
        // power." The bound is read at announcement and again at resolution,
        // from last known information once the source has left (CR 608.2b).
        "mentor" if creature => {
            program.targets.push(
                TargetSpec::new(0, "mentor-creature", TargetDomain::BattlefieldPermanent)
                    .with_filter(
                        PermanentFilter {
                            predicate: Some(Pred(vec![
                                Atom::Attacking { defender: None },
                                Atom::Power {
                                    cmp: kir::Cmp::AtMost,
                                    value: kir::Amount::Difference {
                                        minuend: Box::new(kir::Amount::StatOf {
                                            object: kir::Ref::Source,
                                            stat: kir::Stat::Power,
                                        }),
                                        subtrahend: Box::new(kir::Amount::fixed(1)),
                                    },
                                },
                            ])),
                            ..PermanentFilter::any()
                        }
                        .with_types([CardKind::Creature]),
                    ),
            );
            program.instructions.push(kernel(
                Node::Do(Verb::put_counters(
                    SetExpr::target(0),
                    kir::CounterKind::PlusOnePlusOne,
                    kir::Amount::fixed(1),
                )),
                block,
            ));
            EventPattern::Attacks {
                attacker: Pred::source(),
                defender: None,
            }
        }
        // CR 702.25a: the reviewed whole ability; its keyword marker is
        // added with it (`compose_face`).
        "flanking" if creature => return Ok(TriggeredAbility::flanking(block)),
        // CR 702.116a: the reviewed whole ability (tokens copy the card).
        _ => return Err(source()),
    };
    let mut ability = trigger_on(pattern, program);
    let TriggerCondition::Event { intervening_if, .. } = &mut ability.condition;
    *intervening_if = intervening;
    Ok(ability)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kw(kind: &str, flt: &str) -> ast::KeywordInstance {
        ast::decode_keyword_instance_str(&format!(r#"{{"keyword":"{kind}","filter":{flt}}}"#))
            .unwrap()
    }

    #[test]
    fn enchant_and_affinity_parameters_and_rejections() {
        for (line, flt, types) in [
            (
                "Enchant creature",
                r#"{"types":["creature"]}"#,
                vec![CardKind::Creature],
            ),
            (
                "Enchant artifact",
                r#"{"types":["artifact"]}"#,
                vec![CardKind::Artifact],
            ),
            (
                "Enchant land",
                r#"{"types":["land"]}"#,
                vec![CardKind::Land],
            ),
            ("Enchant permanent", r#"{"cls":"permanent"}"#, vec![]),
        ] {
            let k = kw("enchant", flt);
            let spec = enchant(&k, line).unwrap();
            assert!(
                spec.domain == TargetDomain::BattlefieldPermanent
                    && spec.filter.map(|f| f.types) == Some(types)
            );
            assert!(enchant(&k, "Enchant player").is_err());
        }
        for row in [
            r#"Enchant creature you control|{"types":["creature"],"control":"you"}"#,
            r#"Enchant artifact an opponent controls|{"types":["artifact"],"control":"opponent"}"#,
            r#"Enchant basic land you control|{"types":["land"],"supertypes":["basic"],"control":"you"}"#,
            r#"Enchant nonbasic land|{"types":["land"],"nonSupertypes":["basic"]}"#,
            r#"Enchant legendary creature|{"types":["creature"],"supertypes":["legendary"]}"#,
            r#"Enchant nonland permanent|{"cls":"permanent","nonTypes":["land"]}"#,
            r#"Enchant nonblack creature|{"types":["creature"],"nonColors":["black"]}"#,
            r#"Enchant green creature|{"types":["creature"],"colors":["green"]}"#,
            r#"Enchant non-Wall creature|{"types":["creature"],"nonSubtypes":["Wall"]}"#,
            r#"Enchant artifact creature|{"types":["artifact","creature"]}"#,
            r#"Enchant Giant you control|{"subtypes":["Giant"],"control":"you"}"#,
            r#"Enchant creature, planeswalker, or Clue|{"allOf":[{"anyOf":[{"types":["creature"]},{"types":["planeswalker"]},{"subtypes":["Clue"]}]}]}"#,
            r#"Enchant red or green creature|{"types":["creature"],"allOf":[{"anyOf":[{"colors":["red"]},{"colors":["green"]}]}]}"#,
        ] {
            let (line, flt) = row.split_once('|').unwrap();
            let k = kw("enchant", flt);
            assert!(enchant(&k, line).unwrap().filter.is_some());
            assert!(enchant_form(&k).as_deref() == Some(format!("e{}", &line[1..]).as_str()));
            assert!(enchant(&k, "Enchant creature").unwrap_err().unsupported);
        }
        for row in [
            r#"Enchant tapped creature|{"types":["creature"],"status":["tapped"]}|keyword:enchant:filter:status"#,
            r#"Enchant creature without flying|{"types":["creature"],"withoutAbility":["flying"]}|keyword:enchant:filter:without_ability"#,
            r#"Enchant creature card in a graveyard|{"cls":"card","types":["creature"]}|keyword:enchant:filter:cls"#,
            r#"Enchant snow land you control|{"types":["land"],"supertypes":["snow"],"control":"you"}|keyword:enchant:filter"#,
            r#"Enchant creature you don't control|{"types":["creature"],"control":"not-you"}|keyword:enchant:printed"#,
            r#"Enchant creature|{"types":["creature"],"control":"you"}|keyword:enchant:printed"#,
        ] {
            let p: Vec<_> = row.split('|').collect();
            assert!(enchant(&kw("enchant", p[1]), p[0]).unwrap_err().reason == p[2]);
        }
        for row in [
            r#"snow lands|{"supertypes":["snow"],"types":["land"]}"#,
            r#"planeswalkers|{"types":["planeswalker"]}"#,
            r#"Affinity|{"types":["artifact"]}"#,
        ] {
            let (q, flt) = row.split_once('|').unwrap();
            let e = affinity(&kw("affinity", flt), &format!("Affinity for {q}")).unwrap_err();
            assert!(e.unsupported && e.reason == format!("keyword:affinity:parameters:{q}"));
        }
    }
}
