//! CR 118.3, 303.4, 601.2c/f–h, 702.5, 702.6, 702.34, 702.125 and 702.133.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

use mtg_witness::record as r7;

const BLACKBLADE: &str = r7!("dca51281-fb21-45b6-beb4-1f13397caee2");
const ARMOR: &str = r7!("abc3f55e-5fc6-44b3-a2f5-b8f49d93249f");
const HERO: &str = r7!("fc8ee6e1-a2e1-4033-a164-7968fc79dd27");
const ANALYSIS: &str = r7!("579cbd92-797f-4cdf-91ed-fca7a523eae5");
const HARVEST: &str = r7!("6aeba615-2d37-4eb8-a377-41a517e95aa3");
const RETURN: &str = r7!("352b64d2-2ae5-44ee-a64f-94932ef545d3");
const INSIGHT: &str = r7!("a2cb30d7-c0a9-4f79-bc19-fc88c4986725");
const IDEA: &str = r7!("fd51dce2-8e8a-4686-910e-1bbc2825d190");
const CALL: &str = r7!("cfb1b64b-bf78-4015-ac29-cdcdf2adaa02");
const EXHALATION: &str = r7!("9e0c66e9-7d2b-46bd-890e-886d0c029d1d");

fn fixture(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen cost witness failed: {result:?}");
        };
        assert!(definition_tiers(&definition).is_ok());
        catalog.definitions.push(*definition);
    }
    board_with_catalog(&[], catalog)
}

fn targets(g: &mut Game, candidates: &[Candidate<Rules>]) {
    let d = g.req();
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    pick(g, 0, d.reason, candidates);
}

#[test]
fn flashback_life_and_mana_are_paid_together() {
    for (record, name, land, is_analysis) in [
        (ANALYSIS, "Deep Analysis", "Island", true),
        (HARVEST, "Acorn Harvest", "Forest", false),
    ] {
        for starting_life in [2, 5] {
            let board = fixture(&[record])
                .life(PlayerId(0), starting_life.into())
                .graveyard(0, name);
            let mut g = board
                .battlefield_n(0, land, 2)
                .libraries("Island", 4)
                .game(TraceMode::Detailed);
            g.expect_decision(0, Reason::Priority);
            let handle = g
                .observe_seat(0)
                .view
                .objects
                .into_iter()
                .find(|o| o.zone == Zone::Graveyard { owner: PlayerId(0) })
                .unwrap()
                .handle;
            assert_eq!(
                g.quote_cast_cost(PlayerId(0), &handle, None).is_ok(),
                starting_life >= 3
            );
            Driver::cast(&mut g, CardId(0));
            if is_analysis {
                targets(
                    &mut g,
                    &[Candidate::Player {
                        player: PlayerId(0),
                    }],
                );
            }
            let mana = g.req();
            assert!(matches!(mana.reason, Reason::Mana { .. }));
            assert_restorable(&g);
            assert_eq!(g.life(0), starting_life.into());
            Driver::pay(&mut g, &[1, 2]);
            if starting_life < 3 {
                assert!(g.state.rules.stack.is_empty());
                assert_eq!(g.card_zone(0), Some(Zone::Graveyard { owner: PlayerId(0) }));
                assert_eq!(g.life(0), starting_life.into());
                assert!(!g.current(g.obj(1)).unwrap().tapped);
                assert!(!g.current(g.obj(2)).unwrap().tapped);
            } else {
                assert_eq!(g.life(0), 2.into());
                g.settle_and_recover();
                assert_eq!(g.card_zone(0), Some(Zone::Exile));
                if is_analysis {
                    assert_eq!(g.hand_cards(0).len(), 2);
                } else {
                    assert_eq!(
                        g.observe_seat(0)
                            .view
                            .objects
                            .iter()
                            .filter(|o| {
                                o.characteristics
                                    .as_ref()
                                    .is_some_and(|c| c.has_subtype("Squirrel"))
                            })
                            .count(),
                        2
                    );
                }
            }
            assert_restorable(&g);
        }
    }
}

#[test]
fn flashback_sacrifice_selects_three_controlled_creatures_after_its_target() {
    let b = fixture(&[RETURN])
        .graveyard(0, "Dread Return")
        .graveyard(0, "Colossal Dreadmaw")
        .battlefield_n(0, "Grizzly Bears", 3)
        .battlefield(1, "Grizzly Bears")
        .battlefield(0, "Sol Ring");
    let mut g = b.empty_libraries().game(TraceMode::Detailed);
    let [target, first, second, third] = [1, 2, 3, 4].map(|id| g.obj(id));
    Driver::cast(&mut g, CardId(0));
    targets(&mut g, &[Candidate::Object { object: target }]);
    Driver::pay(&mut g, &[]);
    for object in [first, second, third] {
        let d = g.expect_decision(0, Reason::SacrificeCost);
        assert_eq!(offered_objects(&d), [object]);
        Driver::pick_object(&mut g, object);
    }
    g.expect_decision(0, Reason::Priority);
    for card in [2, 3, 4] {
        assert_eq!(
            g.card_zone(card),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
    }
    assert_eq!(g.card_zone(1), Some(Zone::Graveyard { owner: PlayerId(0) }));
    g.settle_and_recover();
    assert_eq!(g.card_zone(0), Some(Zone::Exile));
    assert_eq!(g.card_zone(1), Some(Zone::Battlefield));
    assert_eq!(g.card_zone(5), Some(Zone::Battlefield));
}

#[test]
fn jump_start_pays_printed_mana_and_discards_privately_before_exile() {
    for (record, name, mana, draws) in [
        (INSIGHT, "Chemister's Insight", 4, 2),
        (IDEA, "Radical Idea", 2, 1),
    ] {
        for has_discard in [false, true] {
            let b = fixture(&[record])
                .graveyard(0, name)
                .hand(1, "Grizzly Bears");
            let b = if has_discard {
                b.hand(0, "Colossal Dreadmaw")
            } else {
                b
            };
            let mut g = b
                .battlefield_n(0, "Island", mana)
                .libraries("Island", 4)
                .game(TraceMode::Detailed);
            let card = g.obj(0);
            assert_eq!(
                g.priority_actions().contains(&Action::Cast { card }),
                has_discard
            );
            if !has_discard {
                continue;
            }
            let discard = g.obj(2);
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &(3..3 + mana as u32).collect::<Vec<_>>());
            let d = g.expect_decision(
                0,
                Reason::ChosenObjectCost {
                    action: CostChoiceAction::Discard,
                },
            );
            assert_eq!(offered_objects(&d), [discard]);
            assert_eq!(g.observe_seat(1).decision, None);
            Driver::pick_object(&mut g, discard);
            g.expect_decision(0, Reason::Priority);
            assert_eq!(g.card_zone(2), Some(Zone::Graveyard { owner: PlayerId(0) }));
            g.settle_and_recover();
            assert_eq!(g.hand_cards(0).len(), draws);
            assert_eq!(g.card_zone(0), Some(Zone::Exile));
        }
    }
}

#[test]
fn equip_qualifiers_filter_current_hosts_but_plain_equip_can_move_the_attachment() {
    for (record, name, host, qualified_mana, plain_mana) in [
        (
            BLACKBLADE,
            "Blackblade Reforged",
            "Isamaru, Hound of Konda",
            3,
            7,
        ),
        (ARMOR, "Hulkbuster Armor", "Amateur Hero", 3, 6),
    ] {
        let b = fixture(&[record, HERO])
            .battlefield(0, name)
            .battlefield(0, host)
            .battlefield(0, "Grizzly Bears")
            .battlefield(1, host);
        let mana = b
            .battlefield_n(0, "Plains", qualified_mana + plain_mana)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(mana, TraceMode::Detailed);
        let [equipment, qualified, ordinary] = [0, 1, 2].map(|id| g.obj(id));
        Driver::action(&mut g, activate(equipment, 0));
        assert_eq!(offered_objects(&g.req()), [qualified]);
        Driver::pick_object(&mut g, qualified);
        Driver::pay(&mut g, &(4..4 + qualified_mana as u32).collect::<Vec<_>>());
        g.settle_and_recover();
        assert_eq!(
            g.current(equipment).unwrap().attached_to,
            Some(AttachmentHost::Object(qualified))
        );
        Driver::action(&mut g, activate(equipment, 1));
        Driver::pick_object(&mut g, ordinary);
        Driver::pay(
            &mut g,
            &(4 + qualified_mana as u32..4 + (qualified_mana + plain_mana) as u32)
                .collect::<Vec<_>>(),
        );
        g.settle_and_recover();
        assert_eq!(
            g.current(equipment).unwrap().attached_to,
            Some(AttachmentHost::Object(ordinary))
        );
    }
}

#[test]
fn undaunted_locks_a_reduction_for_each_remaining_opponent() {
    for (record, name, land, printed_generic) in [
        (EXHALATION, "Sublime Exhalation", "Plains", 6),
        (CALL, "Curtains' Call", "Swamp", 5),
    ] {
        for leaves in [false, true] {
            let b = fixture(&[record])
                .hand(0, name)
                .battlefield(0, "Grizzly Bears")
                .battlefield(1, "Grizzly Bears");
            let mut g = b
                .battlefield_n(0, land, 7)
                .empty_libraries()
                .game(TraceMode::Detailed);
            if leaves {
                g.concede(PlayerId(3)).unwrap();
            }
            g.expect_decision(0, Reason::Priority);
            assert_eq!(g.live_players().len(), if leaves { 3 } else { 4 });
            let obs = g.observe_seat(0);
            let handle = obs
                .view
                .objects
                .into_iter()
                .find(|o| o.zone == (Zone::Hand { owner: PlayerId(0) }))
                .unwrap()
                .handle;
            let expected = printed_generic - if leaves { 2 } else { 3 };
            let quote = g.quote_cast_cost(PlayerId(0), &handle, None).unwrap();
            assert_eq!(quote.generic, expected.into());
            Driver::cast(&mut g, CardId(0));
            if record == CALL {
                let objects = [1, 2].map(|id| Candidate::Object { object: g.obj(id) });
                targets(&mut g, &objects);
            }
            g.req();
            assert_eq!(g.state.rules.stack.last().unwrap().total_cost, quote);
            Driver::pay(&mut g, &(3..4 + expected as u32).collect::<Vec<_>>());
            g.settle_and_recover();
            assert_eq!(g.card_zone(1), Some(Zone::Graveyard { owner: PlayerId(0) }));
            assert_eq!(g.card_zone(2), Some(Zone::Graveyard { owner: PlayerId(1) }));
        }
    }
}
