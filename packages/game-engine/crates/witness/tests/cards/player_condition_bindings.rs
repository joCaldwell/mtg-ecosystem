//! Player bindings in the shared condition reader (CR 102, 603.4,
//! 608.2h, 611.3a, 614.12).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{self, Atom, Cond, Pred, ZoneExpr};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const CAMPGROUND: &str = record!("0eec9984-cd11-4a52-9234-469c6a5fb9aa");
const CULLBLADE: &str = record!("b7748ad6-a8cd-45e7-a4d6-4ee747722657");
const GIFT: &str = record!("1bd70be6-752c-4ecb-a3e8-2bacec4b94fc");
const FATED: &str = record!("6f85342b-b55b-461b-a3dc-17815e02d04d");
const GLADEMUSE: &str = record!("028f2c1d-9c1d-4ac3-adf4-644b5166502b");
const IMPACT: &str = record!("2bf65e7d-6d31-4ad6-93cd-623612d3175d");
const MAIDEN: &str = record!("e0351638-9224-4779-8f7c-f2b11d134a5f");
const MUSE: &str = record!("68d7f338-c6e7-4372-b41c-901e39e08bde");
const MOUTH: &str = record!("49e3396a-a125-4cca-b02a-4a96102bcb16");
const STONE: &str = record!("d0f06250-25a5-4003-8f3a-6d85ef32ea10");

fn lowered(raw: &str) -> Definition {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        result => panic!("condition witness failed to lower: {result:?}"),
    }
}

fn board(definitions: impl IntoIterator<Item = Definition>) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(definitions);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "player-condition-bindings")
        .step(TurnStep::PrecombatMain)
        .seed([18; 32])
}

fn resolve(g: &mut Game, mut choose: impl FnMut(&Decision<Rules>) -> Answer) {
    for _ in 0..40 {
        let d = Driver::request(g, 1);
        let answer = if d.reason == Reason::Priority {
            if g.state.rules.stack.is_empty() {
                assert_restorable(g);
                assert_recoverable((&*g).into());
                return;
            }
            mtg_witness::temporary::pass(&d)
        } else {
            choose(&d)
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("resolution did not finish");
}

fn no_choice(d: &Decision<Rules>) -> Answer {
    panic!("unexpected decision: {d:?}");
}

fn priority(g: &mut Game, seat: PlayerId) {
    for _ in 0..4 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority);
        if d.player == seat {
            return;
        }
        Driver::pass(g);
    }
    panic!("{seat:?} did not receive priority");
}

fn advance_from_end_step(g: &mut Game, next: PlayerId) {
    for _ in 0..5 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority);
        if g.state.rules.active == Some(next) {
            return;
        }
        g.respond(d.player, d.id, mtg_witness::temporary::pass(&d))
            .unwrap();
    }
    panic!("{next:?} did not start their turn");
}

fn pick_player(g: &mut Game, player: PlayerId) {
    let d = Driver::request(g, 1);
    assert!(matches!(d.reason, Reason::Targets { .. }));
    let answer = d.pick_one(&Candidate::Player { player }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

fn zone_size(g: &Game, zone: Zone) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == zone)
        .count()
}

#[test]
fn gift_compares_one_live_opponents_lands_to_yours() {
    // CR 305.1, 608.2h: each opponent's own lands, including unanimated
    // lands. Three opponents with one land apiece do not satisfy the test.
    for lands in [1, 3] {
        let mut b = board([lowered(GIFT)])
            .permanent_or_hand("Gift of Estates", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 3, 3, false);
        for _ in 0..lands {
            b = b.permanent_or_hand("Island", 2, 2, false);
        }
        let hand = Zone::Hand { owner: PlayerId(0) };
        let plains_id = 5 + lands;
        let mut g = Game::new(b.library_card("Plains", 0).empty_libraries().prepare());
        let plains = Driver::object(&g, plains_id);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2]);
        let mut searched = false;
        resolve(&mut g, |d| {
            assert_eq!(d.reason, Reason::SearchLibrary);
            assert!(!searched);
            searched = true;
            d.pick_one(&Candidate::Object { object: plains }).unwrap()
        });
        assert_eq!(searched, lands == 3);
        assert_eq!(zone_size(&g, hand), usize::from(searched));
    }
}

#[test]
fn entry_and_static_life_reads_use_the_eligible_live_players() {
    // CR 119.1, 611.3a, 614.12, 800.4a: the entrant's controller is
    // eligible for "a player" and is not an opponent of their Cullblade.
    for (low, life, damage, departs, tapped, power) in [
        (0, 10, false, false, false, 2),
        (2, 10, false, false, false, 4),
        (2, 13, false, false, false, 2),
        (2, 13, true, false, false, 4),
        (2, 14, false, false, true, 2),
        (2, 10, false, true, true, 2),
    ] {
        let mut g = Game::new(
            board([lowered(CAMPGROUND), lowered(CULLBLADE)])
                .permanent_or_hand("Abandoned Campground", 0, 0, true)
                .permanent_or_hand("Ruthless Cullblade", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .life(PlayerId(low), life.into())
                .empty_libraries()
                .prepare(),
        );
        if departs {
            g.concede(PlayerId(low)).unwrap();
        }
        if damage {
            assert_eq!(
                g.characteristics(Driver::object(&g, 1)).unwrap().power,
                Some(2.into())
            );
            Driver::cast(&mut g, CardId(2));
            pick_player(&mut g, PlayerId(low));
            Driver::pay(&mut g, &[3]);
            resolve(&mut g, no_choice);
        }
        let object = Driver::object(&g, 0);
        Driver::action(&mut g, Action::PlayLand { object });
        resolve(&mut g, no_choice);
        let land = g.state.rules.objects.get(&CardId(0)).unwrap();
        assert_eq!(land.zone, Zone::Battlefield);
        assert_eq!(land.tapped, tapped);
        let stats = g.characteristics(Driver::object(&g, 1)).unwrap();
        assert_eq!(stats.power, Some(power.into()));
    }
}

#[test]
fn fated_intervention_checks_the_resolving_spells_controller() {
    // CR 109.5, 505.1, 608.2c, 800.4j: an opponent can cast it on
    // someone else's turn, including a turn that loses its active player.
    for (caster, departs) in [(0, false), (1, false), (2, false), (1, true)] {
        let mut b =
            board([lowered(FATED)]).permanent_or_hand("Fated Intervention", caster, caster, true);
        for _ in 0..5 {
            b = b.permanent_or_hand("Forest", caster, caster, false);
        }
        let mut g = Game::new(b.libraries("Island", 3).prepare());
        priority(&mut g, PlayerId(caster));
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
        if departs {
            g.concede(PlayerId(0)).unwrap();
            Driver::request(&mut g, 1);
            assert_eq!(g.state.rules.active, None);
        }
        let mut scry = false;
        resolve(&mut g, |d| match d.reason {
            Reason::LibraryPartition { .. } => {
                assert_eq!(d.player, PlayerId(caster));
                assert_eq!(d.candidates.len(), 2);
                scry = true;
                Answer::Pick {
                    picks: vec![vec![]],
                }
            }
            Reason::OrderLibraryTop => Answer::Order { order: vec![0, 1] },
            _ => no_choice(d),
        });
        assert_eq!(scry, caster == 0);
    }
}

#[test]
fn resolution_compares_the_active_player_with_the_announced_player() {
    let mut spell = lowered(IMPACT);
    spell.spell.as_mut().unwrap().instructions = vec![Instruction::Kernel {
        node: kir::Node::If {
            condition: Cond::Among {
                player: PlayerExpr::active(),
                players: PlayerExpr::target(0),
            },
            then: Box::new(kir::Node::Do(Verb::GainLife {
                player: PlayerExpr::you(Context::Spell),
                amount: Amount::fixed(1),
            })),
            otherwise: None,
        },
        source_block: 0,
    }];
    spell.capabilities = spell.requirements();
    for (target, departs, life) in [
        (0, false, 20),
        (1, false, 21),
        (2, false, 20),
        (1, true, 20),
    ] {
        let mut g = Game::new(
            board([spell.clone()])
                .step(TurnStep::End)
                .permanent_or_hand("Sudden Impact", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .life(PlayerId(0), 20.into())
                .empty_libraries()
                .prepare(),
        );
        advance_from_end_step(&mut g, PlayerId(1));
        priority(&mut g, PlayerId(0));
        Driver::cast(&mut g, CardId(0));
        pick_player(&mut g, PlayerId(target));
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        if departs {
            g.concede(PlayerId(1)).unwrap();
        }
        resolve(&mut g, no_choice);
        assert_eq!(g.state.rules.players[0].life, life.into());
    }
}

#[test]
fn glademuse_compares_the_recorded_casters_turn() {
    // CR 601.2, 603.4: replay the intervening test at both match and
    // resolution. Neither the Muse's controller nor the spell's target
    // substitutes for its caster.
    for caster in 0..3 {
        let player = PlayerId(caster);
        let mut g = Game::new(
            board([lowered(GLADEMUSE)])
                .permanent_or_hand("Glademuse", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", caster, caster, true)
                .permanent_or_hand("Mountain", caster, caster, false)
                .libraries("Island", 3)
                .prepare(),
        );
        priority(&mut g, player);
        Driver::cast(&mut g, CardId(1));
        pick_player(&mut g, PlayerId(3));
        Driver::pay(&mut g, &[2]);
        resolve(&mut g, no_choice);
        assert_eq!(
            zone_size(&g, Zone::Hand { owner: player }),
            usize::from(caster != 0)
        );
    }
}

#[test]
fn sudden_impact_reads_the_announced_players_current_hand() {
    // CR 402.3, 608.2b, 608.2h: the spell names the target's hand.
    for departs in [false, true] {
        let target = PlayerId(2);
        let mut g = Game::new(
            board([lowered(IMPACT)])
                .permanent_or_hand("Sudden Impact", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Island", 2, 2, true)
                .permanent_or_hand("Island", 2, 2, true)
                .permanent_or_hand("Forest", 3, 3, true)
                .life(target, 20.into())
                .empty_libraries()
                .prepare(),
        );
        Driver::cast(&mut g, CardId(0));
        pick_player(&mut g, target);
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        if departs {
            g.concede(target).unwrap();
        }
        resolve(&mut g, no_choice);
        let expected = if departs { 20 } else { 18 };
        assert_eq!(g.state.rules.players[2].life, expected.into());
    }
}

#[test]
fn dreamborn_muse_reads_the_upkeep_players_hand() {
    let mut g = Game::new(
        board([lowered(MUSE)])
            .step(TurnStep::End)
            .permanent_or_hand("Dreamborn Muse", 3, 3, false)
            .permanent_or_hand("Island", 0, 0, true)
            .permanent_or_hand("Island", 1, 1, true)
            .permanent_or_hand("Forest", 1, 1, true)
            .permanent_or_hand("Forest", 3, 3, true)
            .libraries("Plains", 4)
            .prepare(),
    );
    advance_from_end_step(&mut g, PlayerId(1));
    resolve(&mut g, no_choice);
    assert_eq!(zone_size(&g, Zone::Graveyard { owner: PlayerId(1) }), 2);
    assert_eq!(zone_size(&g, Zone::Graveyard { owner: PlayerId(0) }), 0);
    assert_eq!(zone_size(&g, Zone::Graveyard { owner: PlayerId(3) }), 0);
}

#[test]
fn iron_maiden_reads_the_opponents_hand_in_arithmetic() {
    // CR 107.1b, 402.3, 608.2h: even with only three cards in hand,
    // the opponent is the damage recipient and the amount is zero.
    for (cards, life) in [(3, 20), (6, 18)] {
        let mut b = board([lowered(MAIDEN)])
            .step(TurnStep::End)
            .permanent_or_hand("Iron Maiden", 3, 3, false)
            .permanent_or_hand("Island", 3, 3, true)
            .life(PlayerId(1), 20.into());
        for _ in 0..cards {
            b = b.permanent_or_hand("Forest", 1, 1, true);
        }
        let mut g = Game::new(b.empty_libraries().prepare());
        advance_from_end_step(&mut g, PlayerId(1));
        resolve(&mut g, no_choice);
        assert_eq!(g.state.rules.players[1].life, life.into());
    }
}

#[test]
fn keening_stone_counts_the_target_graveyard_at_resolution() {
    // CR 404.1, 608.2h: the Bolt cast in response joins the target's
    // graveyard before the artifact ability reads the number of cards.
    let target = PlayerId(2);
    let graveyard = Zone::Graveyard { owner: target };
    let mut g = Game::new(
        board([lowered(STONE)])
            .permanent_or_hand("Keening Stone", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 2, 2, true)
            .permanent_or_hand("Mountain", 2, 2, false)
            .card("Forest", 2, 2, graveyard)
            .libraries("Plains", 3)
            .prepare(),
    );
    let object = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    pick_player(&mut g, target);
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    priority(&mut g, target);
    Driver::cast(&mut g, CardId(6));
    pick_player(&mut g, PlayerId(3));
    Driver::pay(&mut g, &[7]);
    resolve(&mut g, no_choice);
    assert_eq!(zone_size(&g, graveyard), 4);
}

#[test]
fn a_named_graveyard_counts_the_cards_after_the_mill() {
    // The Mouth of Sauron's variable Amass lowers through the step reader
    // (where_x.rs plays it). The checked quantity reader measures another
    // player's graveyard after the earlier step mills (CR 404.1, 608.2c,
    // 608.2h).
    let result = mtg_witness::compile_pinned(MOUTH);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Lowered { .. }),
        "{result:?}"
    );
    let mut spell = lowered(IMPACT);
    let target = PlayerExpr::target(0);
    spell.spell.as_mut().unwrap().instructions = vec![
        Instruction::act(
            Verb::Mill {
                player: target.clone(),
                amount: Amount::fixed(3),
            },
            0,
        ),
        Instruction::act(
            Verb::GainLife {
                player: PlayerExpr::you(Context::Spell),
                amount: Amount::Count {
                    set: SetExpr::Matching {
                        zone: ZoneExpr::Graveyard { of: target },
                        filter: Pred(vec![Atom::AnyType {
                            kinds: vec![CardKind::Instant, CardKind::Sorcery],
                        }]),
                    },
                },
            },
            0,
        ),
    ];
    spell.capabilities = spell.requirements();
    assert!(kir::definition_tiers(&spell).is_ok());
    let mut g = Game::new(
        board([spell])
            .permanent_or_hand("Sudden Impact", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .card(
                "Lightning Bolt",
                1,
                1,
                Zone::Graveyard { owner: PlayerId(1) },
            )
            .library_card("Lightning Bolt", 2)
            .library_card("Forest", 2)
            .library_card("Lightning Bolt", 2)
            .life(PlayerId(0), 20.into())
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    pick_player(&mut g, PlayerId(2));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    resolve(&mut g, no_choice);
    assert_eq!(g.state.rules.players[0].life, 22.into());
}

#[test]
fn nested_player_filters_read_both_lexical_members() {
    let bound = |id| PlayerExpr::Is {
        who: Ref::BoundVar { id },
    };
    let among = |player, players| Cond::Among { player, players };
    let you = PlayerExpr::you(Context::Spell);
    let inner = PlayerExpr::Where {
        players: Box::new(PlayerExpr::EachPlayer),
        var: 1,
        condition: Box::new(Cond::All {
            conditions: vec![
                among(bound(1), you.clone()),
                Cond::Not {
                    condition: Box::new(among(bound(1), bound(0))),
                },
            ],
        }),
    };
    let mut spell = lowered(GIFT);
    spell.spell.as_mut().unwrap().instructions = vec![Instruction::act(
        Verb::Draw {
            player: PlayerExpr::Where {
                players: Box::new(PlayerExpr::EachPlayer),
                var: 0,
                condition: Box::new(among(you, inner)),
            },
            amount: Amount::fixed(1),
        },
        0,
    )];
    spell.capabilities = spell.requirements();
    assert!(kir::definition_tiers(&spell).is_ok());
    let mut g = Game::new(
        board([spell])
            .permanent_or_hand("Gift of Estates", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .libraries("Island", 2)
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    resolve(&mut g, no_choice);
    for seat in 0..4 {
        assert_eq!(
            zone_size(
                &g,
                Zone::Hand {
                    owner: PlayerId(seat)
                }
            ),
            usize::from(seat != 0)
        );
    }
}
