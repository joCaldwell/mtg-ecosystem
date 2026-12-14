use super::*;
use serde_json::{Value, json};

fn board(what: &Value, ctx: Context) -> Result<SetExpr, Failure> {
    lower_board_set(&object(what)?, ctx, true)
}

#[test]
fn battlefield_and_general_filter_terms_preserve_atoms_and_context() {
    let cr = Atom::Type {
        kind: CardKind::Creature,
    };
    let nl = Atom::NotType {
        kind: CardKind::Land,
    };
    for ctx in [Context::Spell, Context::Activated, Context::Triggered] {
        let you = Atom::ControlledBy {
            player: PlayerExpr::you(ctx),
        };
        let opp = Atom::ControlledBy {
            player: PlayerExpr::opponents(ctx),
        };
        for (flt, atoms) in [
            (r#"{"cls":"permanent","control":"you"}"#, vec![you.clone()]),
            (
                r#"{"types":["creature"],"control":"you"}"#,
                vec![cr.clone(), you],
            ),
            (
                r#"{"types":["creature"],"control":"opponent"}"#,
                vec![cr.clone(), opp.clone()],
            ),
            (
                r#"{"nonTypes":["land"],"cls":"permanent","control":"opponent"}"#,
                vec![nl.clone(), opp],
            ),
        ] {
            let v: Value = serde_json::from_str(flt).unwrap();
            for q in ["all", "each"] {
                assert!(
                    board(&json!({"ref":q,"filter":v}), ctx).unwrap()
                        == SetExpr::battlefield(Pred(atoms.clone()))
                );
            }
        }
    }

    for row in [
        r#"{"cls":"permanent"}|[]"#,
        r#"{"types":["planeswalker"]}|[{"atom":"type","kind":"planeswalker"}]"#,
        r#"{"types":["enchantment"]}|[{"atom":"type","kind":"enchantment"}]"#,
        r#"{"allOf":[{"anyOf":[{"types":["artifact"]},{"types":["enchantment"]}]}]}|[{"atom":"any_type","kinds":["artifact","enchantment"]}]"#,
        r#"{"types":["land"],"nonSupertypes":["basic"]}|[{"atom":"type","kind":"land"},{"atom":"not_basic"}]"#,
        r#"{"subtypes":["Island"]}|[{"atom":"subtype","subtype":"Island"}]"#,
        r#"{"types":["enchantment"],"nonSubtypes":["Aura"]}|[{"atom":"type","kind":"enchantment"},{"atom":"not_subtype","subtype":"Aura"}]"#,
        r#"{"types":["creature"],"nonColors":["blue"]}|[{"atom":"type","kind":"creature"},{"atom":"not_color","color":"U"}]"#,
        r#"{"cls":"permanent","colors":["green"]}|[{"atom":"color","color":"G"}]"#,
        r#"{"types":["creature"],"status":["attacking"]}|[{"atom":"type","kind":"creature"},{"atom":"attacking"}]"#,
        r#"{"types":["creature"],"status":["tapped"]}|[{"atom":"type","kind":"creature"},{"atom":"tapped"}]"#,
        r#"{"types":["creature"],"withAbility":["flying"]}|[{"atom":"type","kind":"creature"},{"atom":"keyword","keyword":"flying"}]"#,
        r#"{"types":["creature"],"withoutAbility":["flying"]}|[{"atom":"type","kind":"creature"},{"atom":"not_keyword","keyword":"flying"}]"#,
        r#"{"cls":"token","types":["creature"]}|[{"atom":"token"},{"atom":"type","kind":"creature"}]"#,
        r#"{"types":["creature"],"nonToken":true}|[{"atom":"type","kind":"creature"},{"atom":"not_token"}]"#,
        r#"{"cls":"permanent","nonTypes":["land"],"properties":[{"property":"mana-value","comparison":{"op":"le","value":{"amount":"fixed","value":1}}}]}|[{"atom":"not_type","kind":"land"},{"atom":"mana_value","cmp":"at_most","value":{"amount":"fixed","value":"1"}}]"#,
        r#"{"types":["creature"],"properties":[{"property":"toughness","comparison":{"op":"ge","value":{"amount":"fixed","value":4}}}]}|[{"atom":"type","kind":"creature"},{"atom":"toughness","cmp":"at_least","value":{"amount":"fixed","value":"4"}}]"#,
        r#"{"types":["creature"],"properties":[{"property":"power","comparison":{"op":"gt","value":{"amount":"fixed","value":3}}},{"property":"power","comparison":{"op":"lt","value":{"amount":"fixed","value":7}}}]}|[{"atom":"type","kind":"creature"},{"atom":"power","cmp":"at_least","value":{"amount":"fixed","value":"4"}},{"atom":"power","cmp":"at_most","value":{"amount":"fixed","value":"6"}}]"#,
    ] {
        let (flt, exp) = row.split_once('|').unwrap();
        let got = board(
            &json!({"ref":"all","filter":serde_json::from_str::<Value>(flt).unwrap()}),
            Context::Spell,
        )
        .unwrap();
        let SetExpr::Matching {
            zone: kir::ZoneExpr::Battlefield,
            filter,
        } = got
        else {
            panic!()
        };
        assert_eq!(
            serde_json::to_value(&filter).unwrap(),
            serde_json::from_str::<Value>(exp).unwrap(),
            "{flt}"
        );
    }
}
