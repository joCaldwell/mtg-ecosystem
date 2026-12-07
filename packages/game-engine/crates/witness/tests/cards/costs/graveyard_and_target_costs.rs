//! CR 118.3, 303.4, 601.2c/f–h, 702.5, 702.6, 702.34, 702.125 and 702.133.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const MOON: &str = r7!("339a7418-9a29-4eae-a3c2-ea590d175936");
const STARS: &str = r7!("0ab43fc3-53ec-4686-873d-8dbeee2634f4");
const BLACKBLADE: &str = r7!("dca51281-fb21-45b6-beb4-1f13397caee2");
const ARMOR: &str = r7!("abc3f55e-5fc6-44b3-a2f5-b8f49d93249f");
const HERO: &str = r7!("fc8ee6e1-a2e1-4033-a164-7968fc79dd27");
const ANALYSIS: &str = r7!("579cbd92-797f-4cdf-91ed-fca7a523eae5");
const HARVEST: &str = r7!("6aeba615-2d37-4eb8-a377-41a517e95aa3");
const RETURN: &str = r7!("352b64d2-2ae5-44ee-a64f-94932ef545d3");
const DART: &str = r7!("e48891e3-30a2-4fc8-a858-cec33c6e4ab5");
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

fn lands(board: Board, name: &str, count: usize) -> Board {
    (0..count).fold(board, |b, _| b.permanent_or_hand(name, 0, 0, false))
}

fn graveyard(owner: u8) -> Zone {
    Zone::Graveyard {
        owner: PlayerId(owner),
    }
}

fn targets(g: &mut Game, candidates: &[Candidate<Rules>]) {
    let d = Driver::request(g, u64::MAX);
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
                .card(name, 0, 0, graveyard(0));
            let mut g = Game::with_trace(
                lands(board, land, 2).libraries("Island", 4).prepare(),
                TraceMode::Detailed,
            );
            expect(&mut g, 0, Reason::Priority);
            let handle = observation(&g, 0)
                .view
                .objects
                .into_iter()
                .find(|o| o.zone == graveyard(0))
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
            let mana = Driver::request(&mut g, u64::MAX);
            assert!(matches!(mana.reason, Reason::Mana { .. }));
            checked(&g);
            assert_eq!(life(&g, 0), starting_life.into());
            Driver::pay(&mut g, &[1, 2]);
            if starting_life < 3 {
                assert!(g.state.rules.stack.is_empty());
                assert_eq!(zone(&g, 0), Some(graveyard(0)));
                assert_eq!(life(&g, 0), starting_life.into());
                assert!(!g.current(Driver::object(&g, 1)).unwrap().tapped);
                assert!(!g.current(Driver::object(&g, 2)).unwrap().tapped);
            } else {
                assert_eq!(life(&g, 0), 2.into());
                settle(&mut g);
                assert_eq!(zone(&g, 0), Some(Zone::Exile));
                if is_analysis {
                    assert_eq!(hand_size(&g, 0), 2);
                } else {
                    assert_eq!(
                        observation(&g, 0)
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
            checked(&g);
        }
    }
}

#[test]
fn flashback_sacrifice_selects_three_controlled_creatures_after_its_target() {
    let b = fixture(&[RETURN])
        .card("Dread Return", 0, 0, graveyard(0))
        .card("Colossal Dreadmaw", 0, 0, graveyard(0))
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Sol Ring", 0, 0, false);
    let mut g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
    let [target, first, second, third] = [1, 2, 3, 4].map(|id| Driver::object(&g, id));
    Driver::cast(&mut g, CardId(0));
    targets(&mut g, &[Candidate::Object { object: target }]);
    Driver::pay(&mut g, &[]);
    for object in [first, second, third] {
        let d = expect(&mut g, 0, Reason::SacrificeCost);
        assert_eq!(offered_objects(&d), [object]);
        Driver::pick_object(&mut g, object);
    }
    expect(&mut g, 0, Reason::Priority);
    for card in [2, 3, 4] {
        assert_eq!(zone(&g, card), Some(graveyard(0)));
    }
    assert_eq!(zone(&g, 1), Some(graveyard(0)));
    settle(&mut g);
    assert_eq!(zone(&g, 0), Some(Zone::Exile));
    assert_eq!(zone(&g, 1), Some(Zone::Battlefield));
    assert_eq!(zone(&g, 5), Some(Zone::Battlefield));
}

#[test]
fn dread_return_rejects_when_only_two_controlled_creatures_can_pay() {
    let mut g = Game::new(
        fixture(&[RETURN])
            .card("Dread Return", 0, 0, graveyard(0))
            .card("Colossal Dreadmaw", 0, 0, graveyard(0))
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .empty_libraries()
            .prepare(),
    );
    let card = Driver::object(&g, 0);
    assert!(!actions(&mut g).contains(&Action::Cast { card }));
    assert_recoverable((&g).into());
}

#[test]
fn checked_flashback_sacrifice_uses_the_audited_predicate() {
    use mtg_contracts::kir::{Atom, Pred};

    // Checked synthetic: Dread Return's printed flashback still requires
    // creatures. This isolates the shared predicate at the flashback site.
    let mtg_compiler::CompileResult::Lowered { mut definition } =
        mtg_witness::compile_pinned(RETURN)
    else {
        panic!("Dread Return lowers");
    };
    let mut unaudited = definition.as_ref().clone();
    let [
        CostTerm::Object {
            cost: ObjectCost::Chosen(unread),
        },
    ] = unaudited.graveyard_costs.as_mut_slice()
    else {
        panic!("expected the flashback sacrifice");
    };
    unread.filter = Pred(vec![Atom::Keyword {
        keyword: KeywordAbility::Flying,
    }]);
    assert!(
        definition_tiers(&unaudited)
            .unwrap_err()
            .to_string()
            .contains("graveyard-cast-payment")
    );
    let [
        CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        },
    ] = definition.graveyard_costs.as_mut_slice()
    else {
        unreachable!();
    };
    cost.filter = Pred(vec![Atom::NotType {
        kind: CardKind::Land,
    }]);
    definition.source_labels = None;
    definition.validate().unwrap();
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(*definition);
    let mut g = Game::new(
        board_with_catalog(&[], catalog)
            .card("Dread Return", 0, 0, graveyard(0))
            .card("Colossal Dreadmaw", 0, 0, graveyard(0))
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let target = Driver::object(&g, 1);
    Driver::cast(&mut g, CardId(0));
    targets(&mut g, &[Candidate::Object { object: target }]);
    Driver::pay(&mut g, &[]);
    for card in [2, 3, 4] {
        let choice = expect(&mut g, 0, Reason::SacrificeCost);
        let object = Driver::object(&g, card);
        assert_eq!(offered_objects(&choice), [object]);
        assert_recoverable((&g).into());
        Driver::pick_object(&mut g, object);
    }
    expect(&mut g, 0, Reason::Priority);
    assert_recoverable((&g).into());
    settle(&mut g);
    assert_eq!(zone(&g, 0), Some(Zone::Exile));
    assert_eq!(zone(&g, 1), Some(Zone::Battlefield));
    assert_eq!(zone(&g, 3), Some(graveyard(0)));
    assert_eq!(zone(&g, 5), Some(Zone::Battlefield));
}

#[test]
fn jump_start_discard_cannot_be_declared_on_a_flashback_route() {
    let mtg_compiler::CompileResult::Lowered { mut definition } = mtg_witness::compile_pinned(IDEA)
    else {
        panic!("Radical Idea lowers");
    };
    assert!(definition.has_graveyard_discard());
    definition.flashback = Some(definition.characteristics.mana_cost.clone());
    assert!(!definition.has_graveyard_discard());
    assert!(definition_tiers(&definition).is_err());
}

#[test]
fn flashback_sacrifice_uses_the_printed_land_subtype_without_paying_printed_mana() {
    let b = fixture(&[DART])
        .card("Lava Dart", 0, 0, graveyard(0))
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 1, 1, false)
        .permanent_or_hand("Forest", 0, 0, false);
    let mut g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    targets(
        &mut g,
        &[Candidate::Player {
            player: PlayerId(1),
        }],
    );
    let mountain = Driver::object(&g, 1);
    let mana = Driver::request(&mut g, u64::MAX);
    assert!(matches!(mana.reason, Reason::Mana { .. }));
    checked(&g);
    Driver::pay(&mut g, &[]);
    let d = expect(&mut g, 0, Reason::SacrificeCost);
    assert_eq!(offered_objects(&d), [mountain]);
    Driver::pick_object(&mut g, mountain);
    expect(&mut g, 0, Reason::Priority);
    let paid = g.state.rules.stack.last().unwrap();
    assert!(paid.sacrificed.is_none());
    assert_eq!(paid.sacrificed_set, [mountain]);
    checked(&g);
    let opponent = life(&g, 1);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Some(Zone::Exile));
    assert_eq!(zone(&g, 1), Some(graveyard(0)));
    assert_eq!(zone(&g, 2), Some(Zone::Battlefield));
    assert_eq!(zone(&g, 3), Some(Zone::Battlefield));
    assert_eq!(life(&g, 1), plus(&opponent, -1));
}

#[test]
fn jump_start_pays_printed_mana_and_discards_privately_before_exile() {
    for (record, name, mana, draws) in [
        (INSIGHT, "Chemister's Insight", 4, 2),
        (IDEA, "Radical Idea", 2, 1),
    ] {
        for has_discard in [false, true] {
            let b = fixture(&[record])
                .card(name, 0, 0, graveyard(0))
                .permanent_or_hand("Grizzly Bears", 1, 1, true);
            let b = if has_discard {
                b.permanent_or_hand("Colossal Dreadmaw", 0, 0, true)
            } else {
                b
            };
            let mut g = Game::with_trace(
                lands(b, "Island", mana).libraries("Island", 4).prepare(),
                TraceMode::Detailed,
            );
            let card = Driver::object(&g, 0);
            assert_eq!(
                actions(&mut g).contains(&Action::Cast { card }),
                has_discard
            );
            if !has_discard {
                continue;
            }
            let discard = Driver::object(&g, 2);
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &(3..3 + mana as u32).collect::<Vec<_>>());
            let d = expect(
                &mut g,
                0,
                Reason::ChosenObjectCost {
                    action: ChosenCostAction::Discard,
                },
            );
            assert_eq!(offered_objects(&d), [discard]);
            assert_eq!(observation(&g, 1).decision, None);
            Driver::pick_object(&mut g, discard);
            expect(&mut g, 0, Reason::Priority);
            assert_eq!(zone(&g, 2), Some(graveyard(0)));
            settle(&mut g);
            assert_eq!(hand_size(&g, 0), draws);
            assert_eq!(zone(&g, 0), Some(Zone::Exile));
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
            .permanent_or_hand(name, 0, 0, false)
            .permanent_or_hand(host, 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand(host, 1, 1, false);
        let mana = lands(b, "Plains", qualified_mana + plain_mana)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(mana, TraceMode::Detailed);
        let [equipment, qualified, ordinary] = [0, 1, 2].map(|id| Driver::object(&g, id));
        Driver::action(&mut g, activate(equipment, 0));
        assert_eq!(
            offered_objects(&Driver::request(&mut g, u64::MAX)),
            [qualified]
        );
        Driver::pick_object(&mut g, qualified);
        Driver::pay(&mut g, &(4..4 + qualified_mana as u32).collect::<Vec<_>>());
        settle(&mut g);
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
        settle(&mut g);
        assert_eq!(
            g.current(equipment).unwrap().attached_to,
            Some(AttachmentHost::Object(ordinary))
        );
    }
}

#[test]
fn enchant_unions_apply_to_both_targeting_and_ongoing_attachment() {
    use mtg_contracts::CardKind;
    for (record, name, added_host, result_kind, mana) in [
        (MOON, "Imprisoned in the Moon", "Forest", CardKind::Land, 3),
        (
            STARS,
            "One with the Stars",
            "Glorious Anthem",
            CardKind::Enchantment,
            4,
        ),
    ] {
        let b = fixture(&[record])
            .permanent_or_hand(name, 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand(added_host, 1, 1, false)
            .permanent_or_hand("Sol Ring", 1, 1, false);
        let mut g = Game::with_trace(
            lands(b, "Island", mana).empty_libraries().prepare(),
            TraceMode::Detailed,
        );
        let [creature, added_host, artifact] = [1, 2, 3].map(|id| Driver::object(&g, id));
        Driver::cast(&mut g, CardId(0));
        let offers = offered_objects(&Driver::request(&mut g, u64::MAX));
        assert!(offers.contains(&creature));
        assert!(offers.contains(&added_host));
        assert!(!offers.contains(&artifact));
        Driver::pick_object(&mut g, creature);
        Driver::pay(&mut g, &(4..4 + mana as u32).collect::<Vec<_>>());
        settle(&mut g);
        assert_eq!(
            g.derived_characteristics(creature).unwrap().kind,
            result_kind
        );
        assert_eq!(
            g.current(Driver::object(&g, 0)).unwrap().attached_to,
            Some(AttachmentHost::Object(creature))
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
                .permanent_or_hand(name, 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false);
            let mut g = Game::with_trace(
                lands(b, land, 7).empty_libraries().prepare(),
                TraceMode::Detailed,
            );
            if leaves {
                g.concede(PlayerId(3)).unwrap();
            }
            expect(&mut g, 0, Reason::Priority);
            assert_eq!(g.live_players().len(), if leaves { 3 } else { 4 });
            let obs = observation(&g, 0);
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
                let objects = [1, 2].map(|id| Candidate::Object {
                    object: Driver::object(&g, id),
                });
                targets(&mut g, &objects);
            }
            Driver::request(&mut g, u64::MAX);
            assert_eq!(g.state.rules.stack.last().unwrap().total_cost, quote);
            Driver::pay(&mut g, &(3..4 + expected as u32).collect::<Vec<_>>());
            settle(&mut g);
            assert_eq!(zone(&g, 1), Some(graveyard(0)));
            assert_eq!(zone(&g, 2), Some(graveyard(1)));
        }
    }
}

#[test]
fn adjacent_keyword_forms_reject_at_their_specific_boundary() {
    for (raw, expected) in [
        (
            r7!("e73131cd-b454-405b-9539-9d777e232b9e"),
            "keyword:flashback:compound-graveyard-cast-payment",
        ),
        (
            r7!("cdfa9de4-7d7d-4638-8ac4-793ece6372dd"),
            "keyword:replicate:cast-payment-count-and-retargetable-copies",
        ),
    ] {
        let result = mtg_witness::compile_pinned(raw);
        assert!(
            matches!(
                &result,
                mtg_compiler::CompileResult::Unsupported { path, reason }
                    if !path.is_empty() && reason.strip_prefix("account:").unwrap_or(reason) == expected
            ),
            "{result:?}"
        );
    }
}
