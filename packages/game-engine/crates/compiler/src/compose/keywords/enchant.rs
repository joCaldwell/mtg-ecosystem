//! Aura enchant keyword restriction and printed phrasing (CR 303.4a, 702.5a).
use super::*;

// CR 303.4a, 702.5a: the spell target also records the ongoing enchant
// restriction. It lowers as any permanent target's criteria do, and the
// printed line is that restriction's one rendering ([`enchant_phrase`]).
pub(in crate::compose) fn enchant(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<TargetSpec, Failure> {
    if let Some(player) = keyword.enchant_player {
        if player == ast::KeywordInstanceEnchantPlayer::Player
            && text == "Enchant player"
            && parameters(keyword) == ["enchantPlayer"]
        {
            return Ok(TargetSpec::enchant(kir::TargetKind::player(
                kir::PlayerExpr::EachPlayer,
            )));
        }
        return Err(unsupported(
            "keyword",
            "keyword:enchant:player-qualification",
        ));
    }
    let filter = enchant_restriction(keyword)?;
    if enchant_phrase(&filter).as_deref() != Some(text) {
        return Err(unsupported("keyword", "keyword:enchant:printed"));
    }
    let spec = TargetSpec::enchant(kir::TargetKind::permanent(filter));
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
pub(super) fn enchant_restriction(keyword: &ast::KeywordInstance) -> Result<kir::Pred, Failure> {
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
pub(in crate::compose) fn enchant_form(keyword: &ast::KeywordInstance) -> Option<String> {
    let filter = enchant_restriction(keyword).ok()?;
    let phrase = enchant_phrase(&filter)?;
    Some(format!("e{}", phrase.strip_prefix('E')?))
}

/// CR 702.5a: the one printed form of a lowered enchant restriction,
/// "Enchant [supertype] [color] [non-quality] [type] [nouns] [controller]";
/// `None` for criteria this rendering doesn't spell.
fn enchant_phrase(filter: &kir::Pred) -> Option<String> {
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
    let mut nouns: Vec<String> = vec![];
    let mut subtypes = vec![];
    let mut controller = "";
    for atom in &filter.0 {
        match atom {
            kir::Atom::Legendary => supertypes.push("legendary".to_owned()),
            kir::Atom::NotLegendary => supertypes.push("nonlegendary".to_owned()),
            kir::Atom::Basic => supertypes.push("basic".to_owned()),
            kir::Atom::NotBasic => supertypes.push("nonbasic".to_owned()),
            kir::Atom::Color { color: c } => colors.push(color(c)?),
            kir::Atom::NotSubtype { subtype } => qualities.push(format!("non-{subtype}")),
            kir::Atom::NotType { kind: k } => qualities.push(format!("non{}", kind(k)?)),
            kir::Atom::NotColor { color: c } => qualities.push(format!("non{}", color(c)?)),
            kir::Atom::ControlledBy { player } if player.is_you() => controller = " you control",
            kir::Atom::ControlledBy { player } if player.is_opponents_of_you() => {
                controller = " an opponent controls";
            }
            // CR 205.2b: a second card type conjoins ("artifact creature").
            kir::Atom::Type { kind: k } if nouns.is_empty() => nouns.push(kind(k)?),
            kir::Atom::Type { kind: k } => kinds.push(kind(k)?),
            kir::Atom::AnyType { kinds } if nouns.is_empty() => {
                nouns = kinds.iter().map(kind).collect::<Option<_>>()?;
            }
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
    let adjectives: String = [supertypes, colors, qualities, kinds]
        .concat()
        .iter()
        .map(|word| format!("{word} "))
        .collect();
    Some(format!("Enchant {adjectives}{noun}{controller}"))
}
