use super::super::tests::{
    card_fixture as fx, edit_source, lowered_fixture as lowered, reject_reason as reason,
};
use mtg_contracts::{
    Color, ColorHybridSymbol, HybridPayment, OptionalCostDeclaration, kir::definition_tiers,
};
use serde_json::json;

#[test]
fn printed_alternative_departures_reject_by_name() {
    let guard = fx!("d09c9cba-fdd2-479b-ad5d-d05181c3e3f9");
    let spec = json!({"kind":"keywords","keywords":[{"keyword":"spectacle","cost":[{"cost":"mana","symbols":["R"]}]}]});
    for (edit, exp) in [
        (0, "static:alternative-cost:second"),
        (1, "keyword:spectacle:source"),
        (2, "static:alternative-cost:player"),
    ] {
        let ed = edit_source(guard, |r| {
            let line = json!({"text":"Spectacle {R}","ok":true,"ability":spec});
            let t = r["source"]["oracle_text"].as_str().unwrap().to_owned();
            r["source"]["oracle_text"] = json!(match edit {
                0 => format!("Spectacle {{R}}\n{t}"),
                1 => format!("{t}\nSpectacle {{R}}"),
                _ => t,
            });
            let res = &mut r["faces"][0]["result"];
            for (k, v) in [("abilities", spec.clone()), ("lines", line)] {
                let list = res[k].as_array_mut().unwrap();
                match edit {
                    0 => list.insert(0, v),
                    1 => list.push(v),
                    _ => {
                        (if k == "lines" {
                            &mut list[0]["ability"]
                        } else {
                            &mut list[0]
                        })["effect"]["permission"]["who"] = json!({"player":"each-opponent"})
                    }
                }
            }
        });
        assert!(reason(&ed) == exp);
    }

    let others = edit_source(fx!("324824cb-f938-401c-b9b5-d8908b431ef0"), |r| {
        let sp = json!({"ref":"each","filter":{"types":["creature"],"cls":"spell","cast":{"by":{"player":"you"}}}});
        let res = &mut r["faces"][0]["result"];
        (
            res["abilities"][0]["effect"]["spells"],
            res["lines"][0]["ability"]["effect"]["spells"],
        ) = (sp.clone(), sp);
    });
    assert!(reason(&others) == "static:alternative-cost:spells");

    let g_def = lowered(guard);
    let printed = g_def.alternative_cost.clone().unwrap();
    assert!(
        printed.identity == mtg_contracts::PRINTED_ALTERNATIVE_COST && printed.terms.is_empty()
    );
    assert!(printed.condition.is_some() && definition_tiers(&g_def).is_ok());

    let mut skewer = lowered(fx!("c43b616e-ef87-4c12-810b-a1a3260168fa"));
    assert!(definition_tiers(&skewer).is_ok());
    let sk_alt = skewer.alternative_cost.clone().unwrap();
    let with_kicker = |condition| {
        let mut d = g_def.clone();
        d.spell
            .as_mut()
            .unwrap()
            .optional_additional_costs
            .push(OptionalCostDeclaration {
                identity: mtg_contracts::KICKER_COST.into(),
                condition,
                ..sk_alt.clone()
            });
        d
    };
    assert!(definition_tiers(&with_kicker(None)).is_ok());
    skewer.alternative_cost.as_mut().unwrap().condition = None;
    let (mut x, mut hyb) = (g_def.clone(), g_def.clone());
    x.characteristics.mana_cost_x = 1;
    hyb.characteristics.hybrid_mana = vec![ColorHybridSymbol {
        colors: [HybridPayment::Mana(Color::U), HybridPayment::Mana(Color::R)],
    }];
    let mut flare = lowered(fx!("1766f1f4-0924-4436-8379-94030adcccc5"));
    assert!(definition_tiers(&flare).is_ok());
    flare.spell.as_mut().unwrap().additional_costs = flare
        .alternative_cost
        .as_ref()
        .unwrap()
        .terms
        .iter()
        .map(|t| t.map_life(|n| mtg_contracts::CostQuantity::Fixed(n.clone())))
        .collect();
    assert!(
        [with_kicker(printed.condition), skewer, x, hyb, flare]
            .iter()
            .all(|b| definition_tiers(b).is_err())
    );
}
