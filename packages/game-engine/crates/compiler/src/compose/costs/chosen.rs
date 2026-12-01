//! Fixed chosen-object terms (CR 302.6, 602.2b, 701.9, 701.13, 701.26).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use ChosenCostAction::{Discard, ExileFromGraveyard, Tap};

pub(crate) fn lower(cost: &ast::Cost) -> Result<ChosenObjectCost, Failure> {
    use ast::ObjectFilterCls::{Card, Permanent};
    let (action, what) = match cost {
        // CR 601.2h: this cost belongs after the other terms. This
        // activation path only orders terms in the first payment phase.
        ast::Cost::Discard(discard) if discard.random == Some(true) => {
            return Err(unsupported(
                "compose.cost",
                "random discard requires the later cost-payment phase",
            ));
        }
        ast::Cost::Discard(discard) => match (&*discard.what, discard.random) {
            (ast::CostDiscardWhat::ObjectRef(what), None) => (Discard, &**what),
            _ => return Err(gap()),
        },
        ast::Cost::TapObjects(tap) => (Tap, &*tap.what),
        ast::Cost::Exile(exile) if exile.from.is_none() => (ExileFromGraveyard, &*exile.what),
        _ => return Err(gap()),
    };
    let (quality, count) = chosen_objects(what).ok_or_else(gap)?;
    // The fields each action fixes: a card, a card in your graveyard, or an
    // untapped permanent you control.
    let fixed: &[&str] = match action {
        Discard if quality.cls == Some(Card) => &["cls"],
        ExileFromGraveyard
            if quality.cls == Some(Card) && quality.zone.as_deref().is_some_and(your_graveyard) =>
        {
            &["cls", "zone"]
        }
        Tap if quality.control == Some(ast::ObjectFilterControl::You)
            && strings(&quality.status) == ["untapped"] =>
        {
            &["status", "control"]
        }
        _ => return Err(gap()),
    };
    let another = match quality.other {
        None => false,
        Some(true) if action != Discard => true,
        _ => return Err(gap()),
    };
    let keys: Vec<_> = present_fields(quality)
        .into_iter()
        .filter(|field| *field != "other" && !fixed.contains(field))
        .collect();
    let (types, subtypes) = match keys.as_slice() {
        [] if action != Tap => (vec![], vec![]),
        ["cls"] if action == Tap && quality.cls == Some(Permanent) => (vec![], vec![]),
        ["types"] => {
            let [kind] = strings(&quality.types) else {
                return Err(gap());
            };
            let kind = card_kind(kind, "chosen").map_err(|_| gap())?;
            if action == Tap && matches!(kind, CardKind::Instant | CardKind::Sorcery) {
                return Err(gap());
            }
            (vec![kind], vec![])
        }
        ["subtypes"] if action != Discard => {
            let [subtype] = strings(&quality.subtypes) else {
                return Err(gap());
            };
            if subtype.is_empty() {
                return Err(gap());
            }
            (vec![], vec![subtype.clone()])
        }
        ["all_of"]
            if action == Tap
                && quality
                    .all_of
                    .as_deref()
                    .and_then(type_union)
                    .is_some_and(|kinds| {
                        kinds == ["artifact", "creature"] || kinds == ["creature", "artifact"]
                    }) =>
        {
            (vec![CardKind::Artifact, CardKind::Creature], vec![])
        }
        _ => return Err(gap()),
    };
    Ok(ChosenObjectCost {
        minimum_power: None,
        action,
        filter: SacrificeFilter {
            types,
            subtypes,
            ..Default::default()
        },
        count,
        another,
    })
}

fn gap() -> Failure {
    unsupported("compose.cost", "unsupported complete chosen-object cost")
}

fn plural(noun: &str) -> String {
    match noun {
        "Elf" => "Elves".into(),
        "Dwarf" => "Dwarves".into(),
        "Wolf" => "Wolves".into(),
        "Merfolk" | "Mouse" => {
            if noun == "Mouse" {
                "Mice".into()
            } else {
                noun.into()
            }
        }
        _ if noun.ends_with(['s', 'x']) || noun.ends_with("ch") || noun.ends_with("sh") => {
            format!("{noun}es")
        }
        _ => format!("{noun}s"),
    }
}

pub(super) fn matches_printed(cost: &ChosenObjectCost, term: &str) -> bool {
    let (verb, suffix) = match cost.action {
        Discard => ("Discard ", ""),
        Tap => ("Tap ", " you control"),
        ExileFromGraveyard => ("Exile ", " from your graveyard"),
        ChosenCostAction::Sacrifice => return false,
    };
    let Some(words) = term.strip_prefix(verb).and_then(|t| t.strip_suffix(suffix)) else {
        return false;
    };
    let (quantity, noun) = match words.split_once(' ') {
        Some(parts) => parts,
        None => return false,
    };
    let number = match quantity {
        "a" | "an" | "one" | "another" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        digits => digits.parse().unwrap_or(0),
    };
    if number != cost.count {
        return false;
    }
    // "Another" may precede the noun or follow the number ("seven other cards").
    let (other, noun) = if let Some(rest) = noun.strip_prefix("other ") {
        (true, rest)
    } else {
        (quantity == "another", noun)
    };
    if other != cost.another {
        return false;
    }
    let compound = match cost.action {
        Tap => match noun.strip_prefix("untapped ") {
            Some(noun) => noun,
            None => return false,
        },
        _ => noun,
    };
    let plural_count = cost.count > 1;
    let name = |noun: &str| {
        if plural_count {
            plural(noun)
        } else {
            noun.to_owned()
        }
    };
    let quality = match (
        cost.filter.types.as_slice(),
        cost.filter.subtypes.as_slice(),
    ) {
        ([], []) => {
            return compound
                == name(if cost.action == Tap {
                    "permanent"
                } else {
                    "card"
                });
        }
        ([kind], []) => match kind {
            CardKind::Artifact => "artifact",
            CardKind::Creature => "creature",
            CardKind::Planeswalker => "planeswalker",
            CardKind::Enchantment => "enchantment",
            CardKind::Instant => "instant",
            CardKind::Land => "land",
            CardKind::Sorcery => "sorcery",
        },
        ([], [subtype]) => subtype,
        ([CardKind::Artifact, CardKind::Creature], []) => {
            let (artifact, creature) = (name("artifact"), name("creature"));
            return [" or ", " and/or "].iter().any(|join| {
                compound == format!("{artifact}{join}{creature}")
                    || compound == format!("{creature}{join}{artifact}")
            });
        }
        _ => return false,
    };
    if cost.action == Tap {
        compound == name(quality)
    } else {
        compound == format!("{quality} {}", name("card"))
    }
}
