//! CR 118.11, 122.6, 601.2b/h, 602.2b, 614.16, 616.1, 701.68: counter placement costs & replacements.
use super::*;
use mtg_contracts::{
    QuantityModification, StaticEffect,
    kir::{CounterKind, StaticRule},
};
use mtg_core::HistoryFact;
use mtg_witness::{check, exec, reject_forged, setup};
use serde_json::json;

const DRUID: &str = record!("cb814e16-acf7-41d5-a357-1323dcc369f3");
const QUILL: &str = record!("79cf9c52-56e0-4237-a595-ec07824e5eed");
const STRIKE: &str = record!("5ea1d89c-8650-4373-9835-e369587020ef");
const HEX: &str = record!("eda16b31-33db-4ad2-901a-80fbe6273733");
const VIZIER: &str = record!("79770e65-740a-44c7-bea2-a24e6a722c22");
const BOLT: &str = record!("c8e53740-c633-42f8-9e02-3434d6dc0b30");
const SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");

fn placements(
    g: &Game,
    obj: ObjectId,
    kind: &CounterKind,
) -> Vec<(Quantity, Vec<PlayerId>, String)> {
    g.state
        .rules
        .history
        .records
        .iter()
        .filter_map(|r| {
            let HistoryFact::CountersPlaced { change, route, .. } = &r.fact else {
                return None;
            };
            (&change.counter == kind
                && matches!(change.holder, CounterHolder::Object { object, .. } if object == obj))
            .then(|| {
                (
                    change.delta(),
                    change.placed_by.clone(),
                    serde_json::to_value(route)
                        .unwrap()
                        .as_str()
                        .unwrap()
                        .to_owned(),
                )
            })
        })
        .collect()
}

/// Checked stand-in for the creature placement part of Winding Constrictor.
pub(crate) fn add_creature_counter_replacement(catalog: &mut Catalog) {
    let def = mtg_witness::lower(VIZIER);
    let mut repl = def.static_abilities[0].clone();
    let StaticEffect::Rule {
        rule: StaticRule::ModifyQuantity { change, .. },
        ..
    } = &mut repl.effect
    else {
        panic!("qty rule")
    };
    *change = QuantityModification::Add { amount: 1.into() };
    let ring = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Sol Ring")
        .unwrap();
    ring.static_abilities.push(repl);
    ring.source_labels = None;
    ring.capabilities = ring.requirements();
}

#[test]
fn counter_cost_replacements_bloodletter_quill_and_requiting_hex() {
    // Devoted Druid + Vizier*2: PayCounterCost replaced 1 -> 0, untaps, places nothing.
    let mut g = setup(
        &[DRUID, VIZIER],
        "any; profile=r4-cost-witness; unstarted; 0B Devoted Druid; 0B Vizier of Remedies*2; libs Forest*2",
    );
    let druid = g.obj(0);
    exec(
        &mut g,
        "mana 0; req; chk reason=0:Priority; chk tap 0=y; chk can_act 0=Put a −1/−1 counter on this: Untap=-; act 0; req; chk reason=0:Priority; chk tap 0=y",
    );
    assert!(
        g.state.rules.stack.last().unwrap().paid.is_some()
            && placements(&g, druid, &CounterKind::MinusOneMinusOne).is_empty()
    );
    let cost = g.trace().occurrences().find(|r| matches!(r.proposed, ProposedEvent::PayCounterCost { object, .. } if object == druid)).unwrap();
    assert!(
        cost.counter_changes.is_empty()
            && cost.quantities[0].original == 1.into()
            && cost.quantities[0].amount == 0.into()
            && cost.quantities[0].applied.len() == 1
    );
    exec(&mut g, "settle; chk zone 0=B; chk tap 0=n; chk ctr 0:-1=0");
    assert!(!crate::placed_on_creature(&g, 0));

    // Bloodletter Quill: blood counter cost + forged order & history holder rejections + removal ability.
    let mut g = setup(
        &[QUILL],
        "any; profile=r4-cost-witness; unstarted; 0B Bloodletter Quill; 0B Island; 0B Swamp; 0B Island; 0B Swamp; libs Forest*2",
    );
    let (quill, land1, blood) = (
        g.obj(0),
        g.obj(1),
        CounterKind::Named {
            name: "blood".into(),
        },
    );
    exec(&mut g, "act 0; pay 1,2; req; chk reason=0:OrderCosts");
    reject_forged(
        &g,
        |s| {
            assert!(s["frame"]["order"]["order"].is_null());
            s["frame"]["order"]["order"] = json!([0, 0]);
        },
        "",
    );
    exec(&mut g, "pick 0; settle; chk life 0=39; chk hand 0=1");
    assert_eq!(
        placements(&g, quill, &blood),
        [(1.into(), vec![PlayerId(0)], "cost".into())]
    );
    reject_forged(
        &g,
        |s| {
            let row = s["history"]["records"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| r["fact"]["route"] == "cost")
                .unwrap();
            assert_eq!(row["fact"]["change"]["holder"]["object"], json!(quill));
            row["fact"]["change"]["holder"]["object"] = json!(land1);
        },
        "",
    );
    exec(&mut g, "act 0.1; pay 3,4; settle; chk ctr 0:blood=0");

    // Requiting Hex + Vizier: "if the cost was paid" still triggers when Vizier reduces placement to 0.
    for paid in [false, true] {
        let mut g = setup(
            &[HEX, VIZIER],
            "any; profile=r4-cost-witness; unstarted; 0H Requiting Hex; 0B Swamp; 0B Vizier of Remedies; 1B Grizzly Bears; libs Forest*2",
        );
        let vizier = g.obj(2);
        exec(&mut g, "cast 0; req; chk reason=0:AdditionalCosts");
        let offer = crate::checked_decision_labels(&g, &g.next_test_decision())
            .decision_context
            .unwrap();
        assert!(offer.empty.is_some() && offer.candidates[0].mana.is_none());
        assert!(offer.candidates[0].source.is_none());
        exec(
            &mut g,
            if paid {
                "add_cost 0; t 3; pay 1; req; chk reason=0:ChosenObjectCost; recover; pickc 2; settle"
            } else {
                "add_cost -; t 3; pay 1; settle"
            },
        );
        check(
            &g,
            &format!("life 0={}; zone 3=G1", if paid { 42 } else { 40 }),
        );
        assert!(placements(&g, vizier, &CounterKind::MinusOneMinusOne).is_empty());
    }
}

#[test]
fn pyrrhic_strike_season_reversal_and_puncture_bolt_ordering() {
    // Pyrrhic Strike: modes 1/2 (decline blight) vs mode 3 (pay blight 2) with Season + optional Vizier.
    for (mask, vizier, mode_cmd, targets, want_zones) in [
        (1u8, false, "mode 0", "t 5", "zone 5=G1; zone 4=B"),
        (2, false, "mode 1", "t 4", "zone 5=B; zone 4=G0"),
        (
            3,
            false,
            "chk reason=0:Targets",
            "t 5 | 4",
            "zone 5=G1; zone 4=G0",
        ),
        (
            3,
            true,
            "chk reason=0:Targets",
            "t 5 | 4",
            "zone 5=G1; zone 4=G0",
        ),
    ] {
        let mut g = setup(
            &[STRIKE, VIZIER, SEASON],
            &format!(
                "any; 0H Pyrrhic Strike; 0B Plains; 0B Forest*2; 0B Colossal Dreadmaw; 1B Sol Ring; 0B Doubling Season{}; libs Forest*2",
                if vizier {
                    "; 0B Vizier of Remedies"
                } else {
                    ""
                }
            ),
        );
        let dreadmaw = g.obj(4);
        exec(
            &mut g,
            &format!(
                "cast 0; chk reason=0:AdditionalCosts; add_cost {}; {mode_cmd}; {targets}",
                if mask == 3 { "0" } else { "-" }
            ),
        );
        if mask == 3 {
            exec(&mut g, "req; chk reason=0:Mana");
            assert!(
                mtg_core::mana_advice::payment_advice(&g.prepared.catalog, &g.observe_seat(0))
                    .is_none()
            );
            exec(&mut g, "pay 1..=3");
            g.expect_decision(
                0,
                Reason::ChosenObjectCost {
                    action: CostChoiceAction::PlaceCounters {
                        counter: CounterKind::MinusOneMinusOne,
                        amount: 2.into(),
                    },
                },
            );
            exec(
                &mut g,
                "recover; pickc 4; req; chk reason=0:Priority; chk ctr 4:-1=2",
            );
            let apps = &g.trace().occurrences().find(|r| matches!(r.proposed, ProposedEvent::PayCounterCost { object, .. } if object == dreadmaw)).unwrap().quantities;
            if vizier {
                assert!(
                    apps[0].original == 2.into()
                        && apps[0].amount == 2.into()
                        && apps[0].applied.len() == 2
                );
            } else {
                assert!(apps.is_empty());
            }
        } else {
            exec(
                &mut g,
                "pay 1..=3; req; chk reason=0:Priority; chk ctr 4:-1=0",
            );
        }
        exec(&mut g, "settle");
        check(&g, want_zones);
        let placed = placements(&g, dreadmaw, &CounterKind::MinusOneMinusOne);
        if mask == 3 {
            assert_eq!(placed, [(2.into(), vec![PlayerId(0)], "cost".into())]);
        } else {
            assert!(placed.is_empty());
        }
    }

    // Losing last counter-cost recipient reverses cast and untaps mana.
    let mut g = setup(
        &[STRIKE],
        "any; profile=r4-cost-witness; unstarted; 0H Pyrrhic Strike; 0B Plains; 0B Forest*2; 1B Colossal Dreadmaw; 1B Sol Ring; 2>0B Llanowar Elves; libs Forest*2",
    );
    exec(
        &mut g,
        "cast 0; add_cost 0; t 5 | 4; pay 1..=3; req; chk reason=0:ChosenObjectCost; chk offer_objs=6; concede 2; req; chk reason=0:Priority; chk zone 0=H0; chk stack=0; chk mana 0=-; chk tap 1=n; chk tap 2=n; chk tap 3=n; recover",
    );

    // Puncture Bolt: stops at 0 vs affected controller's replacement order (add first -> 1, subtract first -> 0).
    for add_first in [None, Some(false), Some(true)] {
        let mut cat = mtg_witness::catalog(&[BOLT, VIZIER]);
        if add_first.is_some() {
            add_creature_counter_replacement(&mut cat);
        }
        let mut g = Board::from_catalog(cat, "r4-cost-witness")
            .hand(0, "Puncture Bolt")
            .battlefield(0, "Mountain")
            .battlefield(0, "Forest")
            .battlefield(1, "Colossal Dreadmaw")
            .battlefield(1, "Vizier of Remedies")
            .battlefield(1, "Sol Ring")
            .libraries("Forest", 2)
            .game(TraceMode::Detailed);
        let creature = g.obj(3);
        exec(&mut g, "cast 0; t 3; pay 1,2");
        if let Some(af) = add_first {
            let d = g.next_choice();
            assert_eq!(
                (d.player, &d.reason),
                (
                    PlayerId(1),
                    &Reason::Replacement {
                        affected: Some(TargetEntity::Object { object: creature })
                    }
                )
            );
            assert_recoverable((&g).into());
            let obj = g.obj(if af { 5 } else { 4 });
            g.reply(
                &d,
                d.pick_one(&Candidate::Replacement {
                    choice: ReplacementOption::Source { object: obj },
                })
                .unwrap(),
            );
        }
        exec(&mut g, "settle");
        let ch = placements(&g, creature, &CounterKind::MinusOneMinusOne);
        if add_first == Some(true) {
            assert_eq!(ch, [(1.into(), vec![PlayerId(0)], "instruction".into())]);
        } else {
            assert!(ch.is_empty());
        }
    }
}
