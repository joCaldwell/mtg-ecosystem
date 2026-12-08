//! CR 118.9a, 601.2b: the printed alternative cost lowers to the one
//! alternative declaration, and each departure rejects by name: at
//! lowering, or at the tier for a shape the core does not pay.
use super::super::tests::{compile, edit_source};
use crate::CompileResult;
use crate::tests::CURRENT;
use mtg_contracts::{Definition, kir::definition_tiers};
use serde_json::json;

const FIERCE_GUARDIANSHIP: &str =
    include_str!("../../../../tests/fixtures/cards/d09c9cba-fdd2-479b-ad5d-d05181c3e3f9.json");
const SKEWER_THE_CRITICS: &str =
    include_str!("../../../../tests/fixtures/cards/c43b616e-ef87-4c12-810b-a1a3260168fa.json");
const SNUFF_OUT: &str =
    include_str!("../../../../tests/fixtures/cards/324824cb-f938-401c-b9b5-d8908b431ef0.json");
const FLARE_OF_CULTIVATION: &str =
    include_str!("../../../../tests/fixtures/cards/1766f1f4-0924-4436-8379-94030adcccc5.json");

fn lowered(raw: &str) -> Definition {
    match compile(CURRENT, raw) {
        CompileResult::Lowered { definition } => *definition,
        other => panic!("frozen source must lower: {other:?}"),
    }
}

#[test]
fn printed_alternative_departures_reject_by_name() {
    // Lowering: one alternative cost per card (CR 118.9a), in either
    // printed order, and only "you" casts it.
    let spectacle = json!({"kind": "keywords", "keywords": [
        {"keyword": "spectacle", "cost": [{"cost": "mana", "symbols": ["R"]}]}
    ]});
    for (edit, expected) in [
        (0, "static:alternative-cost:second"),
        (1, "keyword:spectacle:source"),
        (2, "static:alternative-cost:player"),
    ] {
        let edited = edit_source(FIERCE_GUARDIANSHIP, |row| {
            let line = json!({"text": "Spectacle {R}", "ok": true, "ability": spectacle});
            let text = row["source"]["oracle_text"].as_str().unwrap().to_owned();
            let text = match edit {
                0 => format!("Spectacle {{R}}\n{text}"),
                1 => format!("{text}\nSpectacle {{R}}"),
                _ => text,
            };
            row["source"]["oracle_text"] = json!(text);
            let result = &mut row["faces"][0]["result"];
            for (key, value) in [("abilities", spectacle.clone()), ("lines", line)] {
                let list = result[key].as_array_mut().unwrap();
                match edit {
                    0 => list.insert(0, value),
                    1 => list.push(value),
                    _ => {
                        let ability = if key == "lines" {
                            &mut list[0]["ability"]
                        } else {
                            &mut list[0]
                        };
                        ability["effect"]["permission"]["who"] = json!({"player": "each-opponent"});
                    }
                }
            }
        });
        let result = compile(CURRENT, &edited);
        let CompileResult::Unsupported { reason, .. } = result else {
            panic!("edit {edit}: {result:?}");
        };
        assert_eq!(reason, expected);
    }
    // "... rather than pay the mana cost for [other] spells you cast" is
    // another spell's alternative cost, not this spell's own.
    let others = edit_source(SNUFF_OUT, |row| {
        let result = &mut row["faces"][0]["result"];
        let spells = json!({"ref": "each", "filter": {"types": ["creature"], "cls": "spell", "cast": {"by": {"player": "you"}}}});
        result["abilities"][0]["effect"]["spells"] = spells.clone();
        result["lines"][0]["ability"]["effect"]["spells"] = spells;
    });
    let result = compile(CURRENT, &others);
    assert!(
        matches!(&result, CompileResult::Unsupported { reason, .. }
            if reason == "static:alternative-cost:spells"),
        "{result:?}"
    );
    // Tier: a condition only on the printed and spectacle alternatives, the
    // printed one has no X or hybrid mana (CR 107.3b), and spectacle carries
    // its condition as data.
    let guardianship = lowered(FIERCE_GUARDIANSHIP);
    let printed = guardianship.alternative_cost.clone().unwrap();
    assert_eq!(printed.identity, mtg_contracts::PRINTED_ALTERNATIVE_COST);
    assert!(printed.terms.is_empty() && printed.condition.is_some());
    assert!(definition_tiers(&guardianship).is_ok());
    let kicker = |condition: Option<mtg_contracts::kir::Cond>| {
        let mut d = guardianship.clone();
        d.spell.as_mut().unwrap().optional_additional_costs.push(
            mtg_contracts::OptionalCostDeclaration {
                identity: mtg_contracts::KICKER_COST.into(),
                condition,
                ..skewer_alternative()
            },
        );
        d
    };
    assert!(definition_tiers(&kicker(None)).is_ok());
    let mut skewer = lowered(SKEWER_THE_CRITICS);
    assert!(definition_tiers(&skewer).is_ok());
    skewer.alternative_cost.as_mut().unwrap().condition = None;
    let mut x = guardianship.clone();
    x.characteristics.mana_cost_x = 1;
    let mut hybrid = guardianship.clone();
    hybrid.characteristics.hybrid_mana = vec![mtg_contracts::ColorHybridSymbol {
        colors: [
            mtg_contracts::HybridPayment::Mana(mtg_contracts::Color::U),
            mtg_contracts::HybridPayment::Mana(mtg_contracts::Color::R),
        ],
    }];
    // A chosen-object alternative is the cast's only chosen objects (CR
    // 601.2h): the spell's own sacrifice cost would be a second.
    let mut flare = lowered(FLARE_OF_CULTIVATION);
    assert!(definition_tiers(&flare).is_ok());
    let sacrifice = flare.alternative_cost.as_ref().unwrap().terms.clone();
    flare.spell.as_mut().unwrap().additional_costs = sacrifice;
    for (row, refused) in [kicker(printed.condition.clone()), skewer, x, hybrid, flare]
        .iter()
        .enumerate()
    {
        assert!(definition_tiers(refused).is_err(), "tier row {row}");
    }
}

/// Skewer the Critics' spectacle declaration: one mana term.
fn skewer_alternative() -> mtg_contracts::OptionalCostDeclaration {
    lowered(SKEWER_THE_CRITICS).alternative_cost.unwrap()
}
