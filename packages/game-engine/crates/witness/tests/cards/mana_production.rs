//! CR 106.4, 605.1, 608.2h: fixed and counted production while resolving.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record;

mod chosen_counter_removal;

const DARK_RITUAL: &str = record!("53f7c868-b03e-4fc2-8dcf-a75bbfa3272b");
const SEETHING_SONG: &str = record!("64bf8929-f5f2-4d50-8667-13b1d007bcfc");
const CHANNEL_THE_SUNS: &str = record!("d1b1be96-b2aa-4386-97d2-eb0a8cc47210");
const BATTLE_HYMN: &str = record!("4b977117-741c-4157-8fcf-719e475a8a4c");
pub(super) const MANA_REFLECTION: &str = record!("a3a8a044-283d-443e-bc40-c2f826d70c22");
const NYXBLOOM_ANCIENT: &str = record!("8b610f8f-c8dd-4eeb-bc6e-3bc706d5f63e");

const P0: PlayerId = PlayerId(0);
const Q: u64 = u64::MAX;

fn pass_round(game: &mut Game) {
    for _ in game.live_players() {
        Driver::pass(game);
    }
}

fn advance_round(game: &mut Game, current: u64) {
    let mut turn = current;
    let mut seat = 0;
    for _ in 0..160 {
        let decision = Driver::request(game, Q);
        if game.turn().number != turn {
            turn += 1;
            seat = (seat + 1) % 4;
            assert_eq!(game.turn().number, turn);
        }
        assert_eq!(game.active_player(), Some(PlayerId(seat)));
        if turn == current + 4 && game.turn().step == TurnStep::PrecombatMain {
            assert_eq!(decision.reason, Reason::Priority);
            return;
        }
        let answer = match decision.reason {
            Reason::Priority => decision.pass(),
            Reason::Attackers => decision.attack(vec![]),
            Reason::Discard => decision.pick_one(&decision.candidates[0]).unwrap(),
            other => panic!("unexpected decision advancing round: {other:?}"),
        };
        game.reply(&decision, answer);
    }
    panic!("did not reach seat zero's next main phase");
}

fn mana(game: &Game, color: Color) -> Quantity {
    game.mana(P0, color).unwrap_or_default()
}

#[test]
fn spells_credit_the_printed_fixed_bundle() {
    for (raw, name, land, lands, expected) in [
        (DARK_RITUAL, "Dark Ritual", "Swamp", 1, &[(Color::B, 3)][..]),
        (
            SEETHING_SONG,
            "Seething Song",
            "Mountain",
            3,
            &[(Color::R, 5)],
        ),
        (
            CHANNEL_THE_SUNS,
            "Channel the Suns",
            "Forest",
            4,
            &[
                (Color::W, 1),
                (Color::U, 1),
                (Color::B, 1),
                (Color::R, 1),
                (Color::G, 1),
            ],
        ),
    ] {
        let mut prepared =
            Board::from_catalog(mtg_witness::catalog(&[raw]), "mana-production").hand(0, name);
        prepared = prepared.battlefield_n(0, land, lands as usize);
        let mut game = Game::new(prepared.libraries("Forest", 4).prepare());
        game.play_spell(0)
            .pay(&(1..=lands).collect::<Vec<_>>())
            .to_priority();
        assert_eq!(game.state.rules.stack.len(), 1);
        for &(color, _) in expected {
            assert_eq!(mana(&game, color), Quantity::zero());
        }
        pass_round(&mut game);
        // The complete bundle settles in one rule step even at quantum one.
        for _ in 0..32 {
            if mana(&game, expected[0].0) > Quantity::zero() {
                break;
            }
            assert!(matches!(
                game.advance(Budget::new(1)),
                Advance::Suspended { .. }
            ));
        }
        for &(color, amount) in expected {
            assert_eq!(mana(&game, color), Quantity::from(amount));
        }
        assert_recoverable((&game).into());
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        assert!(game.state.rules.stack.is_empty());
    }
}

#[test]
fn battle_hymn_reads_the_creature_count_on_resolution() {
    for destroy in [false, true] {
        let mut game = Game::new(
            Board::from_catalog(mtg_witness::catalog(&[BATTLE_HYMN]), "mana-production")
                .hand(0, "Battle Hymn")
                .battlefield(0, "Mountain")
                .battlefield(0, "Forest")
                .battlefield(0, "Llanowar Elves")
                .hand(1, "Lightning Bolt")
                .battlefield(1, "Mountain")
                .libraries("Forest", 4)
                .prepare(),
        );
        let creature = game.obj(3);
        game.play_spell(0).pay(&[1, 2]).to_priority();
        if destroy {
            Driver::pass(&mut game);
            game.play_spell(4)
                .target_obj(creature)
                .pay(&[5])
                .to_priority();
            pass_round(&mut game);
            assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
            assert!(game.zone(creature).is_none());
            assert_eq!(game.state.rules.stack.len(), 1);
        }
        pass_round(&mut game);
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        assert!(game.state.rules.stack.is_empty());
        assert_eq!(mana(&game, Color::R), Quantity::from(i64::from(!destroy)));
        assert_recoverable((&game).into());
    }
}

const MANABARBS: &str = record!("0f1afedd-c60f-454f-b84a-c8117aec0128");
const WILD_GROWTH: &str = record!("706ae742-1807-44b7-a4fa-f2e26f61519a");
const SIMIC_GROWTH_CHAMBER: &str = record!("046f5783-cc7b-416a-8cf6-2bcef9c2cc1a");
pub(super) const MANA_FLARE: &str = record!("97159138-c34b-416e-b079-5c952383a243");

fn activate_mana(game: &mut Game, q: u64, card: u32) {
    let object = game.obj(card);
    let decision = Driver::request(game, q);
    let answer = decision.activate_mana(object);
    game.reply(&decision, answer);
}

fn pick_color(game: &mut Game, q: u64, color: Color) {
    let decision = Driver::request(game, q);
    assert!(matches!(decision.reason, Reason::ManaColor { .. }));
    let answer = decision.pick_one(&Candidate::Color { color }).unwrap();
    game.reply(&decision, answer);
}

fn put_aura_on_land(game: &mut Game, aura: u32, land: u32, payment: &[u32]) {
    let land = game.obj(land);
    game.play_spell(aura)
        .target_obj(land)
        .pay(payment)
        .to_priority();
    pass_round(game);
    assert_eq!(Driver::request(game, Q).reason, Reason::Priority);
}

fn production_rows(game: &Game) -> Vec<&ManaProductionFacts> {
    game.trace()
        .occurrences()
        .filter_map(|row| row.actual.mana.as_ref()?.production.as_ref())
        .collect()
}

/// CR 106.1b, 605.4a, 608.2d, 734.1: the payer chooses a type the land
/// actually produced. Its parent's and child's credits reverse together.
#[test]
fn mana_flare_restores_the_frozen_choice_and_reverses_abandoned_payment() {
    const BURST_OF_ENERGY: &str = record!("b795ecfd-31ac-4a2a-9679-97b088932d93");
    for q in [1, Q] {
        for (color, keep) in [(Color::U, true), (Color::G, false)] {
            let mut game = Board::from_catalog(
                mtg_witness::catalog(&[
                    MANA_FLARE,
                    MANA_REFLECTION,
                    SIMIC_GROWTH_CHAMBER,
                    MANABARBS,
                    BURST_OF_ENERGY,
                ]),
                "mana-production",
            )
            .battlefield(0, "Simic Growth Chamber")
            .battlefield(1, "Mana Flare")
            .battlefield(0, "Mana Reflection")
            .battlefield(1, "Manabarbs")
            .battlefield(0, "Sol Ring")
            .hand(0, "Grizzly Bears")
            .hand(0, "Burst of Energy")
            .libraries("Forest", 4)
            .game(TraceMode::Detailed);
            let chamber = game.obj(0);
            let flare = game.obj(1);
            activate_mana(&mut game, q, 4);
            assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
            let before = game.state.rules.players[0].mana.clone();
            assert_eq!(mana(&game, Color::C), 4.into());
            assert_eq!(production_rows(&game).len(), 1, "Sol Ring is not a land");
            Driver::cast(&mut game, CardId(if keep { 5 } else { 6 }));
            if !keep {
                Driver::pick_object(&mut game, chamber);
            }
            activate_mana(&mut game, q, 0);
            let request = Driver::request(&mut game, q);
            assert_eq!(request.player, P0);
            assert_eq!(
                request.reason,
                Reason::ManaColor {
                    source: Some(flare)
                }
            );
            assert_eq!(
                request.candidates,
                [
                    Candidate::Color { color: Color::U },
                    Candidate::Color { color: Color::G }
                ]
            );
            assert_eq!(mana(&game, Color::U), 2.into());
            assert_eq!(mana(&game, Color::G), 2.into());
            let [casting] = game.state.rules.stack.as_slice() else {
                panic!("only the spell being cast belongs on the stack");
            };
            assert!(!matches!(casting.kind, StackKind::Triggered { .. }));
            assert_eq!(game.state.rules.pending_triggers.len(), 1);
            assert_recoverable((&game).into());

            let snapshot = game.snapshot().unwrap();
            let mut forged: Snapshot = strict_read(&snapshot).unwrap();
            let mut frame = serde_json::to_value(&forged.state.rules.frame).unwrap();
            let buckets = &mut frame["mana"]["ordered"][0]["witness"]["production"]["buckets"];
            assert_eq!(buckets.as_array().unwrap().len(), 2);
            buckets[0]["color"] = serde_json::json!("R");
            forged.state.rules.frame = serde_json::from_value(frame).unwrap();
            forged.state_sha256 = digest(&forged.state).unwrap();
            let error =
                Game::read_snapshot(game.prepared.as_ref().clone(), &canonical(&forged).unwrap())
                    .err()
                    .expect("different types in the witness and parent credit");
            assert!(
                error.contains("snapshot immediate mana continuation invariant"),
                "{error}"
            );

            let mut game = Game::restore(game.prepared.as_ref().clone(), &snapshot).unwrap();
            let restored = Driver::request(&mut game, q);
            assert_eq!(restored, request);
            assert!(
                game.respond(
                    P0,
                    restored.id,
                    Answer::Pick {
                        picks: vec![vec![2]]
                    }
                )
                .is_err()
            );
            pick_color(&mut game, q, color);
            assert!(matches!(
                Driver::request(&mut game, q).shape,
                Shape::Pay { .. }
            ));
            for kind in [Color::U, Color::G] {
                assert_eq!(mana(&game, kind), (2 + i64::from(kind == color)).into());
            }
            let rows = production_rows(&game);
            assert_eq!(rows.len(), 3);
            assert_eq!(rows[2].source, flare);
            assert!(rows[2].activation.is_none());
            assert_eq!(
                rows[2].buckets,
                [ManaBucket {
                    color,
                    amount: 1.into(),
                    restriction: None
                }]
            );

            Driver::pay(&mut game, &[]);
            assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
            assert_eq!(game.current(chamber).unwrap().tapped, keep);
            assert_eq!(game.state.rules.stack.len(), if keep { 2 } else { 0 });
            assert!(game.state.rules.pending_triggers.is_empty());
            if !keep {
                assert_eq!(game.state.rules.players[0].mana, before);
            }
            assert_recoverable((&game).into());
        }
    }
}

/// CR 614.5, 616.1f: both replacements apply to each base bucket once.
/// CR 106.12b: the settled bundle is one production for Manabarbs.
#[test]
fn mana_events_multiply_a_bundle_with_both_replacements() {
    for q in [1, Q] {
        let mut game = Board::from_catalog(
            mtg_witness::catalog(&[
                MANA_REFLECTION,
                NYXBLOOM_ANCIENT,
                SIMIC_GROWTH_CHAMBER,
                MANABARBS,
            ]),
            "mana-production",
        )
        .battlefield(0, "Simic Growth Chamber")
        .battlefield(0, "Mana Reflection")
        .battlefield(0, "Nyxbloom Ancient")
        .battlefield(1, "Manabarbs")
        .libraries("Forest", 4)
        .game(TraceMode::Detailed);
        activate_mana(&mut game, q, 0);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(mana(&game, Color::G), 6.into());
        assert_eq!(mana(&game, Color::U), 6.into());
        assert_eq!(game.state.rules.stack.len(), 1);
        assert_eq!(production_rows(&game).len(), 1);
        let row = game
            .trace()
            .occurrences()
            .find(|row| row.actual.mana.is_some())
            .unwrap();
        let ProposedEvent::AddMana { buckets, .. } = &row.proposed else {
            panic!("mana production proposal");
        };
        assert_eq!(buckets.len(), 2);
        assert_eq!(row.quantities.len(), 2);
        for (bucket, application) in buckets.iter().zip(&row.quantities) {
            assert_eq!(bucket.amount, 1.into());
            assert_eq!(application.original, bucket.amount);
            assert_eq!(application.amount, 6.into());
            assert_eq!(application.applied.len(), 2);
            assert_ne!(application.applied[0], application.applied[1]);
        }
        assert_recoverable((&game).into());
    }
}

/// CR 734.1: the dependent activation refunds both greens first. The
/// originating activation then reverses both credits, its tap, and its
/// pending Manabarbs trigger. A kept activation keeps the whole chain.
#[test]
fn mana_events_reverse_bundled_children_through_nested_payment() {
    use mtg_contracts::kir::{Node, PlayerExpr, Verb};
    use mtg_contracts::{CostTerm, ManaActivationRestriction, ManaProduction};

    for q in [1, Q] {
        for kept in [false, true] {
            let burst = record!("b795ecfd-31ac-4a2a-9679-97b088932d93");
            let mut catalog =
                mtg_witness::catalog(&[WILD_GROWTH, MANABARBS, MANA_REFLECTION, burst]);
            let signet = catalog
                .definitions
                .iter_mut()
                .find(|d| d.name == "Izzet Signet")
                .unwrap();
            let ability = &mut signet.mana_abilities[0];
            let cost = ability
                .costs
                .0
                .iter_mut()
                .find_map(|term| {
                    if let CostTerm::Mana { cost } = term {
                        Some(cost)
                    } else {
                        None
                    }
                })
                .unwrap();
            cost.generic = 0.into();
            cost.colored = vec![Color::G; 3];
            ability.restriction = Some(ManaActivationRestriction::OnceEachTurn);
            ability.production = ManaProduction::Fixed {
                symbols: vec![Color::U],
            };
            if kept {
                ability.riders = vec![Node::Do(Verb::GainLife {
                    player: PlayerExpr::you(mtg_contracts::kir::Context::Activated),
                    amount: Amount::Fixed { value: 1.into() },
                })];
            }
            signet.source_labels = None;
            signet.capabilities = signet.requirements();
            let mut game = Board::from_catalog(catalog, "mana-production-reversal")
                .hand(0, "Wild Growth")
                .battlefield_n(0, "Forest", 2)
                .battlefield(0, "Izzet Signet")
                .hand(0, "Grizzly Bears")
                .battlefield(0, "Sol Ring")
                .battlefield(1, "Manabarbs")
                .hand(0, "Burst of Energy")
                .battlefield(0, "Plains")
                .battlefield(0, "Mana Reflection")
                .libraries("Forest", 4)
                .game(TraceMode::Detailed);
            put_aura_on_land(&mut game, 0, 1, &[2]);
            pass_round(&mut game);
            // Leave the main phase where Wild Growth was paid for, so the
            // test starts with no vacant green entry left by that payment.
            for _ in 0..20 {
                let decision = Driver::request(&mut game, q);
                if game.state.rules.turn.step == TurnStep::PostcombatMain {
                    assert_eq!(decision.reason, Reason::Priority);
                    break;
                }
                let answer = match decision.reason {
                    Reason::Priority => decision.pass(),
                    Reason::Attackers => decision.attack(vec![]),
                    other => panic!("advance to main phase: {other:?}"),
                };
                game.reply(&decision, answer);
            }
            assert_eq!(game.state.rules.turn.step, TurnStep::PostcombatMain);

            activate_mana(&mut game, q, 5);
            assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
            Driver::cast(&mut game, CardId(4));
            activate_mana(&mut game, q, 3);
            activate_mana(&mut game, q, 1);
            assert_eq!(Driver::request(&mut game, q).player, P0);
            assert_eq!(mana(&game, Color::G), 3.into());
            assert_eq!(game.state.rules.pending_triggers.len(), 1);
            let manabarbs = game.state.rules.pending_triggers[0].id;
            Driver::pay(&mut game, &[]);
            assert_eq!(Driver::request(&mut game, q).player, P0);
            assert_eq!(mana(&game, Color::G), 0.into());
            assert_eq!(mana(&game, Color::U), 2.into());
            assert!(game.mana_ability_used(game.obj(3)));
            assert_recoverable((&game).into());

            // The spell still needs green.
            Driver::pay(&mut game, &[]);
            assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
            assert_eq!(mana(&game, Color::G), 0.into());
            assert_eq!(mana(&game, Color::U), (2 * i64::from(kept)).into());
            if !kept {
                let pool = &game.state.rules.players[0].mana;
                assert!(!pool.contains_key(&Color::G));
                assert!(!pool.contains_key(&Color::U));
            }
            assert_eq!(mana(&game, Color::C), 4.into());
            assert_eq!(game.current(game.obj(1)).unwrap().tapped, kept);
            assert_eq!(game.current(game.obj(3)).unwrap().tapped, kept);
            assert_eq!(game.mana_ability_used(game.obj(3)), kept);
            assert_eq!(game.state.rules.stack.len(), usize::from(kept));
            if kept {
                assert!(matches!(
                    &game.state.rules.stack[0].kind,
                    StackKind::Triggered { trigger_id, .. } if *trigger_id == manabarbs
                ));
            }
            assert_recoverable((&game).into());

            let signet = game.obj(3);
            if kept {
                game.play_spell(7)
                    .target_obj(signet)
                    .pay(&[8])
                    .to_priority();
                while !game.state.rules.stack.is_empty() {
                    pass_round(&mut game);
                    assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
                }
            }
            assert!(!game.current(signet).unwrap().tapped);
            let decision = Driver::request(&mut game, q);
            assert_eq!(
                decision
                    .index(&Candidate::Action {
                        action: Action::ActivateMana { object: signet },
                    })
                    .is_some(),
                !kept,
            );
            if !kept {
                activate_mana(&mut game, q, 3);
                assert!(matches!(
                    Driver::request(&mut game, q).shape,
                    Shape::Pay { .. }
                ));
            } else {
                assert!(
                    game.respond(decision.player, decision.id, decision.activate_mana(signet))
                        .is_err()
                );
            }
            assert_recoverable((&game).into());
        }
    }
}

/// CR 106.1b, 605.1b, 605.4a: Kinnan, Bonder Prodigy: "Whenever you tap a
/// nonland permanent for mana, add one mana of any type that permanent
/// produced." Sol Ring and Llanowar Elves each make one more of their own
/// type; a Forest makes nothing more.
#[test]
fn kinnan_adds_a_type_only_nonland_permanents_produced() {
    const KINNAN: &str = record!("8d11aa49-d4cd-48b1-aa0f-8548fa733416");
    for q in [1, Q] {
        let mut game = Game::new(
            Board::from_catalog(mtg_witness::catalog(&[KINNAN]), "mana-production")
                .battlefield(0, "Kinnan, Bonder Prodigy")
                .battlefield(0, "Sol Ring")
                .battlefield(0, "Llanowar Elves")
                .battlefield(0, "Forest")
                .libraries("Forest", 4)
                .prepare(),
        );
        for (card, color, total) in [(1, Color::C, 3), (2, Color::G, 2), (3, Color::G, 3)] {
            activate_mana(&mut game, q, card);
            assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
            assert_eq!(mana(&game, color), total.into(), "card {card}");
        }
        assert!(game.state.rules.stack.is_empty());
        assert_recoverable((&game).into());
    }
}
