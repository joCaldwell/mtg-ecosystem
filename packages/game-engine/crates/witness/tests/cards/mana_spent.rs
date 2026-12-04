//! Frozen archive witnesses for mana-spent conditions (CR 601.2h) and
//! mana-ability delayed triggers (CR 106.6, 603.7a, 603.7e).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{ExecutionTier, LibraryPartitionDestination, definition_tiers};
use mtg_core::testkit::*;
use std::collections::BTreeMap;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const R7_MANIFEST: &str = mtg_witness::CURRENT_MANIFEST;
const PATH_OF_ANCESTRY: &str = r7!("b473e293-59e3-4e04-acf2-622604aeb25f");
const LAPIS_ORB: &str = r7!("c61ab8e1-ef23-465d-bcd3-f771434988b2");
const SCALED_NURTURER: &str = r7!("13b96709-0e88-476b-9485-956e682bb818");
const EZURI: &str = r7!("6734497c-16f0-4c4b-ba24-337333511fc6");
const UNIVERSAL_AUTOMATON: &str = r7!("d50b1d2e-1825-432a-ab73-068fdc356f50");
const DRAGON_HATCHLING: &str = r7!("3f48f6a7-906d-4287-8440-06bfabc93b89");
const TERROR: &str =
    include_str!("../../../../tests/fixtures/cards/b81f041d-98db-4408-9472-c483e4a502bc.json");
const RIBBONS: &str = r7!("f074c0d0-8455-484d-ae75-820fdfbc4740");
const SEED_SPARK: &str = r7!("fc2e441c-bc0b-439f-af71-daba3b033381");
const DRYADS_CARESS: &str = r7!("7df07d16-e5cf-4c58-980a-632909aa1357");

const P0: PlayerId = PlayerId(0);

fn board() -> Board {
    board_with(&[
        PATH_OF_ANCESTRY,
        LAPIS_ORB,
        SCALED_NURTURER,
        EZURI,
        UNIVERSAL_AUTOMATON,
        DRAGON_HATCHLING,
        TERROR,
        crate::token_controllers::ACT_OF_AGGRESSION,
    ])
}

fn board_with(rows: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in rows {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen mana-spent witness failed: {result:?}");
        };
        assert!(
            definition_tiers(&definition)
                .unwrap()
                .admits(ExecutionTier::Executes),
            "{}",
            definition.name
        );
        if catalog
            .definition_by_oracle_id(&definition.oracle_id)
            .is_none()
        {
            catalog.definitions.push(*definition);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "r4-mana-spent").step(TurnStep::PrecombatMain)
}

fn command(board: Board, name: &str) -> Board {
    board.card(name, 0, 0, Zone::Command { owner: P0 })
}

/// Activate `card`'s mana ability with priority, naming `color` if asked.
fn tap(game: &mut Game, q: u64, card: u32, color: Color) {
    Driver::action(
        game,
        Action::ActivateMana {
            object: Driver::object(game, card),
        },
    );
    let request = Driver::request(game, q);
    if let Ok(pick) = request.pick_one(&Candidate::Color { color }) {
        game.respond(request.player, request.id, pick).unwrap();
        Driver::request(game, q);
    }
}

/// Finish activating, then spend `unrestricted` and every restricted unit.
fn spend_all(game: &mut Game, q: u64, unrestricted: BTreeMap<Color, Quantity>) {
    Driver::answer(
        game,
        q,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    let decision = Driver::request(game, q);
    let Shape::Pay { pool, .. } = decision.shape else {
        panic!("expected a payment window: {decision:?}")
    };
    Driver::answer(
        game,
        q,
        Answer::Pay {
            pay: PayAnswer::SpendRestricted {
                unrestricted,
                restricted: pool.restricted,
            },
        },
    );
    Driver::request(game, q);
}

fn triggers_from(game: &Game, source: ObjectId) -> usize {
    let rules = &game.state.rules;
    rules
        .stack
        .iter()
        .filter(|s| s.source == Some(source) && matches!(s.kind, StackKind::Triggered { .. }))
        .count()
        + rules
            .pending_triggers
            .iter()
            .filter(|t| t.source == Some(source))
            .count()
}

/// Pass until the stack is empty, keeping every scried card on top. Returns
/// the scry partition sizes offered, in order.
fn settle(game: &mut Game) -> Vec<usize> {
    let mut scries = vec![];
    for _ in 0..32 {
        let request = Driver::request(game, 1);
        let answer = match &request.reason {
            Reason::Priority if game.state.rules.stack.is_empty() => {
                game.validate_state().unwrap();
                assert_recoverable((&*game).into());
                return scries;
            }
            Reason::Priority => mtg_witness::temporary::pass(&request),
            Reason::LibraryPartition {
                destination: LibraryPartitionDestination::Bottom,
            } => {
                assert_eq!(request.player, P0);
                scries.push(request.candidates.len());
                Answer::Pick {
                    picks: vec![vec![]],
                }
            }
            Reason::OrderTriggers | Reason::OrderLibraryTop => Answer::Order {
                order: (0..u32::try_from(request.candidates.len()).unwrap()).collect(),
            },
            reason => panic!("unexpected decision {reason:?}"),
        };
        game.respond(request.player, request.id, answer).unwrap();
    }
    panic!("no empty-stack priority");
}

/// CR 601.2h, 608.2c: Ribbons always deals 4 and gains 4 life. Having an
/// Island in play is insufficient unless blue mana paid for this spell.
#[test]
fn ribbons_of_night_draws_when_blue_mana_paid_for_it() {
    for spent_blue in [false, true] {
        let mut g = Game::new(
            board_with(&[RIBBONS])
                .seats(2)
                .permanent_or_hand("Ribbons of Night", 0, 0, true)
                .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        let target = Driver::object(&g, 1);
        let mut expected_life = g.state.rules.players[0].life.clone();
        expected_life.add(&4.into());
        Driver::cast(&mut g, CardId(0));
        Driver::pick_object(&mut g, target);
        Driver::pay(&mut g, &[2, 3, 4, 5, if spent_blue { 7 } else { 6 }]);
        assert_recoverable((&g).into());
        assert!(settle(&mut g).is_empty());
        assert_eq!(g.current(target).unwrap().marked_damage, 4.into());
        assert_eq!(g.state.rules.players[0].life, expected_life);
        let drawn = g
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == Zone::Hand { owner: P0 })
            .count();
        assert_eq!(drawn, usize::from(spent_blue));
    }
}

/// CR 601.2h, 608.2c: Seed Spark destroys the noncreature artifact in both
/// cases. Its conditional token creation checks the committed green payment.
#[test]
fn seed_spark_creates_saprolings_when_green_mana_paid_for_it() {
    let opponent = PlayerId(1);
    for spent_green in [false, true] {
        let mut g = Game::new(
            board_with(&[SEED_SPARK])
                .seats(2)
                .permanent_or_hand("Seed Spark", 0, 0, true)
                .permanent_or_hand("Sol Ring", 1, 1, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .libraries("Island", 4)
                .prepare(),
        );
        Driver::cast(&mut g, CardId(0));
        let ring = Driver::object(&g, 1);
        Driver::pick_object(&mut g, ring);
        Driver::pay(&mut g, &[2, 3, 4, if spent_green { 6 } else { 5 }]);
        assert_recoverable((&g).into());
        assert!(settle(&mut g).is_empty());
        assert_eq!(
            g.zone(Driver::object(&g, 1)),
            Some(Zone::Graveyard { owner: opponent })
        );
        assert_eq!(g.state.rules.tokens.len(), 2 * usize::from(spent_green));
        for card in g.state.rules.tokens.keys() {
            let object = &g.state.rules.objects[card];
            let facts = g.characteristics(object.id).unwrap();
            assert_eq!(object.zone, Zone::Battlefield);
            assert_eq!(object.controller, P0);
            assert_eq!(facts.kind, mtg_contracts::CardKind::Creature);
            assert_eq!(facts.subtypes, ["Saproling"]);
            assert_eq!(facts.colors, [Color::G]);
            assert_eq!(
                (facts.power, facts.toughness),
                (Some(1.into()), Some(1.into()))
            );
        }
    }
}

/// CR 601.2h, 608.2c: Dryad's Caress counts creatures on both sides and
/// untaps the Elf that paid for it only when the payment contained white.
#[test]
fn dryads_caress_untaps_creatures_when_white_mana_paid_for_it() {
    for spent_white in [false, true] {
        let mut g = Game::new(
            board_with(&[DRYADS_CARESS])
                .seats(2)
                .permanent_or_hand("Dryad's Caress", 0, 0, true)
                .permanent_or_hand("Llanowar Elves", 0, 0, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .libraries("Island", 4)
                .prepare(),
        );
        let elf = Driver::object(&g, 1);
        let ring = Driver::object(&g, 2);
        let mut expected_life = g.state.rules.players[0].life.clone();
        expected_life.add(&2.into());
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4, if spent_white { 6 } else { 5 }]);
        assert!(g.current(elf).unwrap().tapped);
        assert_recoverable((&g).into());
        assert!(settle(&mut g).is_empty());
        assert_eq!(g.state.rules.players[0].life, expected_life);
        assert_eq!(g.current(elf).unwrap().tapped, !spent_white);
        assert!(g.current(ring).unwrap().tapped);
    }
}

/// Path of Ancestry: "{T}: Add one mana of any color in your commander's
/// color identity. When that mana is spent to cast a creature spell that
/// shares a creature type with your commander, scry 1." Ezuri, the
/// commander, is an Elf Warrior; Universal Automaton is every creature type
/// (CR 702.73a). The game recovers with the unit pooled and with its
/// trigger pending.
#[test]
fn path_of_ancestry_scries_only_for_a_creature_spell_sharing_a_commander_type() {
    let q = u64::MAX;
    for (spell, forest, expected) in [
        ("Llanowar Elves", false, 1),
        ("Grizzly Bears", true, 0),
        ("Giant Growth", false, 0),
        ("Universal Automaton", false, 1),
    ] {
        let prepared = command(board(), "Ezuri, Renegade Leader")
            .commander(CardId(0))
            .permanent_or_hand("Path of Ancestry", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand(spell, 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .libraries("Forest", 4)
            .prepare();
        let mut game = Game::new(prepared);
        let path = Driver::object(&game, 1);
        tap(&mut game, q, 1, Color::G);
        assert_eq!(game.state.rules.players[0].restricted_mana.len(), 1);
        assert_recoverable((&game).into());
        let mut unrestricted = BTreeMap::new();
        if forest {
            tap(&mut game, q, 2, Color::G);
            unrestricted.insert(Color::G, 1.into());
        }
        Driver::cast(&mut game, CardId(3));
        if spell == "Giant Growth" {
            let target = Driver::object(&game, 4);
            Driver::pick_object(&mut game, target);
        }
        spend_all(&mut game, q, unrestricted);
        assert!(game.state.rules.players[0].restricted_mana.is_empty());
        assert_eq!(triggers_from(&game, path), expected, "{spell}");
        assert_recoverable((&game).into());
        assert_eq!(settle(&mut game), vec![1; expected], "{spell}");
    }
}

/// CR 106.6a: each additional unit carries the spend effect, and only the
/// units spent on the matching spell generate delayed triggers.
#[test]
fn mana_events_multiplied_path_of_ancestry_triggers_per_spent_unit() {
    const VISIONARY: &str = r7!("c6a3a882-a127-4590-93d7-679ef4313efe");
    for q in [1, u64::MAX] {
        for (spell, spent) in [("Llanowar Elves", 1), ("Elvish Visionary", 2)] {
            let mut game = Game::new(
                command(
                    board_with(&[
                        PATH_OF_ANCESTRY,
                        EZURI,
                        VISIONARY,
                        super::mana_production::MANA_REFLECTION,
                    ]),
                    "Ezuri, Renegade Leader",
                )
                .commander(CardId(0))
                .permanent_or_hand("Path of Ancestry", 0, 0, false)
                .permanent_or_hand("Mana Reflection", 0, 0, false)
                .permanent_or_hand(spell, 0, 0, true)
                .libraries("Forest", 5)
                .prepare(),
            );
            let path = Driver::object(&game, 1);
            tap(&mut game, q, 1, Color::G);
            let [unit] = game.state.rules.players[0].restricted_mana.as_slice() else {
                panic!("one pooled spend-trigger bucket");
            };
            assert_eq!(unit.amount, 2.into());
            assert_recoverable((&game).into());

            let mut payment = unit.clone();
            payment.amount = (spent as i64).into();
            Driver::cast(&mut game, CardId(3));
            Driver::answer(
                &mut game,
                q,
                Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: true,
                    },
                },
            );
            Driver::answer(
                &mut game,
                q,
                Answer::Pay {
                    pay: PayAnswer::SpendRestricted {
                        unrestricted: BTreeMap::new(),
                        restricted: vec![payment],
                    },
                },
            );
            Driver::request(&mut game, q);
            let pool = &game.state.rules.players[0].restricted_mana;
            if spent == 1 {
                assert_eq!(pool.len(), 1);
                assert_eq!(pool[0].amount, 1.into());
            } else {
                assert!(pool.is_empty());
            }
            assert_eq!(triggers_from(&game, path), spent);
            assert_recoverable((&game).into());
            assert_eq!(settle(&mut game), vec![1; spent]);
        }
    }
}

/// CR 106.6, 605.4a: Mana Flare chooses a type from the parent. Spending
/// the child's green unit does not fire Path of Ancestry's trigger.
#[test]
fn mana_flare_copies_the_type_without_copying_the_spend_effect() {
    use super::mana_production::MANA_FLARE;

    for q in [1, u64::MAX] {
        let mut game = Game::new(
            command(
                board_with(&[PATH_OF_ANCESTRY, EZURI, MANA_FLARE]),
                "Ezuri, Renegade Leader",
            )
            .commander(CardId(0))
            .permanent_or_hand("Path of Ancestry", 0, 0, false)
            .permanent_or_hand("Mana Flare", 1, 1, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
        );
        let path = Driver::object(&game, 1);
        tap(&mut game, q, 1, Color::G);
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        let pool = &game.state.rules.players[0];
        assert_eq!(pool.mana.get(&Color::G), Some(&1.into()));
        let [unit] = pool.restricted_mana.as_slice() else {
            panic!("expected only the parent's spend-trigger bucket");
        };
        assert_eq!(unit.amount, 1.into());
        let unit = unit.clone();

        Driver::cast(&mut game, CardId(3));
        Driver::answer(
            &mut game,
            q,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
        );
        Driver::answer(
            &mut game,
            q,
            Answer::Pay {
                pay: PayAnswer::Spend {
                    unrestricted: BTreeMap::from([(Color::G, 1.into())]),
                },
            },
        );
        assert_eq!(Driver::request(&mut game, q).reason, Reason::Priority);
        assert_eq!(game.state.rules.players[0].restricted_mana, [unit]);
        assert_eq!(triggers_from(&game, path), 0);
        assert_recoverable((&game).into());
    }
}

/// CR 601.2g, 605.3b, 603.7a: an immediate activation during payment
/// carries its restricted unit through a suspension and into the cast.
#[test]
fn path_of_ancestry_restores_its_unit_during_cast_payment() {
    let mut game = Game::new(
        command(board(), "Ezuri, Renegade Leader")
            .commander(CardId(0))
            .permanent_or_hand("Path of Ancestry", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    let path = Driver::object(&game, 1);
    Driver::cast(&mut game, CardId(2));
    let payment = Driver::request(&mut game, 1);
    let source = payment
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: path },
        })
        .unwrap();
    game.respond(
        payment.player,
        payment.id,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    )
    .unwrap();
    let next = Driver::request(&mut game, 1);
    if let Ok(answer) = next.pick_one(&Candidate::Color { color: Color::G }) {
        game.respond(next.player, next.id, answer).unwrap();
        Driver::request(&mut game, 1);
    }
    assert_eq!(game.state.rules.players[0].restricted_mana.len(), 1);
    assert_eq!(triggers_from(&game, path), 0);
    assert_recoverable((&game).into());
    spend_all(&mut game, 1, BTreeMap::new());
    assert_eq!(triggers_from(&game, path), 1);
    assert!(game.state.rules.players[0].restricted_mana.is_empty());
    assert_recoverable((&game).into());
    assert_eq!(settle(&mut game), vec![1]);
}

/// CR 702.26b and 903.3e: the same matching spell sees the commander in
/// hand and library and while phased in. Phasing is a private fixture action.
#[test]
fn path_of_ancestry_ignores_a_phased_out_commander() {
    for (zone, phase_out) in [
        (Zone::Hand { owner: P0 }, false),
        (Zone::Library { owner: P0 }, false),
        (Zone::Battlefield, false),
        (Zone::Battlefield, true),
    ] {
        let prepared = board()
            .card("Ezuri, Renegade Leader", 0, 0, zone)
            .commander(CardId(0))
            .permanent_or_hand("Path of Ancestry", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, true)
            .libraries("Forest", 4)
            .prepare();
        let mut game = Game::new(prepared);
        if phase_out {
            let commander = Driver::object(&game, 0);
            game.phase_out_permanents(phasing::PhaseSelection::Target(commander))
                .unwrap();
        }
        let path = Driver::object(&game, 1);
        tap(&mut game, 1, 1, Color::G);
        Driver::cast(&mut game, CardId(2));
        spend_all(&mut game, 1, BTreeMap::new());
        assert_eq!(
            triggers_from(&game, path),
            usize::from(!phase_out),
            "{zone:?}, phased out: {phase_out}"
        );
        game.validate_state().unwrap();
        if !phase_out {
            assert_recoverable((&game).into());
        }
    }
}

/// Lapis Orb of Dragonkind: "{T}: Add {U}. When you spend this mana to cast
/// a Dragon creature spell, scry 2." No commander is compared.
#[test]
fn lapis_orb_scries_two_only_for_a_dragon_creature_spell() {
    let q = u64::MAX;
    for (spell, land, expected) in [
        ("Dragon Hatchling", "Mountain", 1),
        ("Grizzly Bears", "Forest", 0),
    ] {
        let prepared = board()
            .permanent_or_hand("Lapis Orb of Dragonkind", 0, 0, false)
            .permanent_or_hand(land, 0, 0, false)
            .permanent_or_hand(spell, 0, 0, true)
            .libraries("Forest", 4)
            .prepare();
        let mut game = Game::new(prepared);
        let orb = Driver::object(&game, 0);
        let color = if land == "Mountain" {
            Color::R
        } else {
            Color::G
        };
        tap(&mut game, q, 0, Color::U);
        tap(&mut game, q, 1, color);
        Driver::cast(&mut game, CardId(2));
        spend_all(&mut game, q, BTreeMap::from([(color, 1.into())]));
        assert_eq!(triggers_from(&game, orb), expected, "{spell}");
        assert_recoverable((&game).into());
        assert_eq!(settle(&mut game), vec![2; expected], "{spell}");
    }
}

/// CR 106.6a, 603.7a: each unit carries its own delayed trigger, so two
/// Paths paying for one Elf scry twice. CR 603.7e, 608.2h: a Scaled
/// Nurturer destroyed after it made its mana still triggers when that mana
/// is spent, from its last known information, controlled by the player
/// who activated it. The game recovers with that unit pooled after its
/// producer left, and with both triggers pending.
#[test]
fn each_spent_unit_triggers_once_and_a_departed_producer_still_triggers() {
    // The forged-snapshot checks below read an Off-mode snapshot at quantum 1.
    let (mode, q) = (TraceMode::Off, 1);
    let prepared = command(board(), "Ezuri, Renegade Leader")
        .commander(CardId(0))
        .permanent_or_hand("Path of Ancestry", 0, 0, false)
        .permanent_or_hand("Path of Ancestry", 0, 0, false)
        .permanent_or_hand("Seeker of Skybreak", 0, 0, true)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, mode);
    tap(&mut game, q, 1, Color::G);
    tap(&mut game, q, 2, Color::G);
    Driver::cast(&mut game, CardId(3));
    spend_all(&mut game, q, BTreeMap::new());
    for path in [1, 2] {
        assert_eq!(triggers_from(&game, Driver::object(&game, path)), 1);
    }
    assert_recoverable((&game).into());
    let request = Driver::request(&mut game, q);
    assert_eq!(request.reason, Reason::OrderTriggers);
    let order = (0..u32::try_from(request.candidates.len()).unwrap()).collect();
    game.respond(request.player, request.id, Answer::Order { order })
        .unwrap();
    Driver::request(&mut game, q);
    let mut forged: Snapshot = strict_read(&game.snapshot().unwrap()).unwrap();
    let spent_id = forged
        .state
        .rules
        .stack
        .iter_mut()
        .find_map(|entry| match &mut entry.kind {
            StackKind::Triggered {
                event: TriggerOccurrenceId::ManaSpent(id),
                ..
            } => Some(id),
            _ => None,
        })
        .expect("expected a mana-spent trigger on the stack");
    spent_id.unit = u32::MAX;
    forged.state_sha256 = digest(&forged.state).unwrap();
    let invalid = canonical(&forged).unwrap();
    assert!(Game::read_snapshot(game.prepared.as_ref().clone(), &invalid).is_err());

    let mut forged: Snapshot = strict_read(&game.snapshot().unwrap()).unwrap();
    let cast = forged
        .state
        .rules
        .history
        .records
        .iter_mut()
        .find_map(|row| match &mut row.fact {
            history_query::HistoryFact::Cast { cast } => Some(cast),
            _ => None,
        })
        .unwrap();
    assert_eq!(cast.spend_triggers.last().unwrap().end, 2);
    cast.spend_triggers.last_mut().unwrap().end = 3;
    forged.state_sha256 = digest(&forged.state).unwrap();
    let invalid = canonical(&forged).unwrap();
    let result = Game::read_snapshot(game.prepared.as_ref().clone(), &invalid);
    assert!(matches!(result, Err(error) if error.contains("mana trigger units exceed")));
    assert_eq!(settle(&mut game), vec![1, 1]);

    let prepared = board()
        .permanent_or_hand("Scaled Nurturer", 0, 0, false)
        .permanent_or_hand("Terror", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Dragon Hatchling", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::with_trace(prepared, mode);
    let nurturer = Driver::object(&game, 0);
    tap(&mut game, q, 0, Color::G);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, nurturer);
    Driver::pay(&mut game, &[2, 3]);
    assert!(settle(&mut game).is_empty());
    assert_eq!(
        game.zone(nurturer),
        None,
        "Terror moved Scaled Nurturer to a new object"
    );
    assert_eq!(game.state.rules.players[0].restricted_mana.len(), 1);
    assert_recoverable((&game).into());
    let before = game.state.rules.players[0].life.clone();
    tap(&mut game, q, 5, Color::R);
    Driver::cast(&mut game, CardId(4));
    spend_all(&mut game, q, BTreeMap::from([(Color::R, 1.into())]));
    assert_eq!(triggers_from(&game, nurturer), 1);
    assert_recoverable((&game).into());
    assert!(settle(&mut game).is_empty());
    let mut expected = before;
    expected.add(&2.into());
    assert_eq!(game.state.rules.players[0].life, expected);
}

/// CR 603.3a, 603.7e, 106.6a: Scaled Nurturer's rider is a delayed
/// triggered ability its mana ability creates, so the player who activated
/// that ability controls it. Seat 0 pools the Nurturer's {G}. Seat 1 then
/// takes the Nurturer with Act of Aggression, and the {G} stays in seat 0's
/// pool. Spending it on Dragon Hatchling still triggers under seat 0, and
/// seat 0 gains 2 life.
#[test]
fn a_stolen_producers_mana_spent_trigger_stays_with_the_mana_spender() {
    for q in [1, u64::MAX] {
        let prepared = board()
            .seats(2)
            .permanent_or_hand("Scaled Nurturer", 0, 0, false)
            .permanent_or_hand("Dragon Hatchling", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Act of Aggression", 1, 1, true)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .libraries("Forest", 4)
            .prepare();
        let mut game = Game::with_trace(prepared, TraceMode::Detailed);
        let nurturer = Driver::object(&game, 0);
        tap(&mut game, q, 0, Color::G);
        Driver::pass(&mut game);
        crate::token_controllers::aggression(&mut game, 3, nurturer, &[4, 5, 6, 7, 8]);
        for _ in 0..8 {
            let request = Driver::request(&mut game, q);
            assert_eq!(request.reason, Reason::Priority, "{request:?}");
            if game.state.rules.stack.is_empty() {
                break;
            }
            Driver::pass(&mut game);
        }
        assert_eq!(game.current(nurturer).unwrap().controller, PlayerId(1));
        assert_eq!(game.state.rules.players[0].restricted_mana.len(), 1);
        assert_recoverable((&game).into());
        let before = game.state.rules.players[0].life.clone();
        tap(&mut game, q, 2, Color::R);
        Driver::cast(&mut game, CardId(1));
        spend_all(&mut game, q, BTreeMap::from([(Color::R, 1.into())]));
        assert_eq!(triggers_from(&game, nurturer), 1);
        let rules = &game.state.rules;
        let controllers: Vec<_> = rules
            .pending_triggers
            .iter()
            .filter(|t| t.source == Some(nurturer))
            .map(|t| t.controller)
            .chain(
                rules
                    .stack
                    .iter()
                    .filter(|s| s.source == Some(nurturer))
                    .map(|s| s.controller),
            )
            .collect();
        assert_eq!(controllers, [P0]);
        assert_recoverable((&game).into());
        assert!(settle(&mut game).is_empty());
        let mut expected = before;
        expected.add(&2.into());
        assert_eq!(game.state.rules.players[0].life, expected);
    }
}

/// CR 106.7, 903.4f: with no commander, Path of Ancestry's identity holds no
/// color, so the ability adds no mana and no unit carries its trigger. No
/// fault, no pooled mana, no trigger.
#[test]
fn path_of_ancestry_without_a_commander_adds_nothing_and_never_triggers() {
    let q = u64::MAX;
    let prepared = board()
        .permanent_or_hand("Path of Ancestry", 0, 0, false)
        .permanent_or_hand("Llanowar Elves", 0, 0, true)
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::new(prepared);
    let path = Driver::object(&game, 0);
    Driver::action(&mut game, Action::ActivateMana { object: path });
    let request = Driver::request(&mut game, q);
    assert_eq!(request.reason, Reason::Priority);
    game.validate_state().unwrap();
    assert!(game.state.rules.players[0].restricted_mana.is_empty());
    assert!(
        game.state.rules.players[0]
            .mana
            .values()
            .all(|amount| *amount == Quantity::from(0))
    );
    assert!(game.current(path).unwrap().tapped);
    assert_eq!(triggers_from(&game, path), 0);
    assert_recoverable((&game).into());
}

/// CR 106.6a, 603.7a, 603.7e: a mana-spent trigger is admitted only as the
/// one trigger of one mana ability that adds one unit and keeps its source.
#[test]
fn mana_spent_trigger_shapes_outside_the_admitted_one_reject() {
    let result = mtg_witness::compile(R7_MANIFEST, LAPIS_ORB);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen Lapis Orb witness failed: {result:?}");
    };
    let orb = serde_json::to_value(&*definition).unwrap();
    let edit = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut raw = orb.clone();
        change(&mut raw);
        let d: mtg_contracts::Definition = serde_json::from_value(raw).unwrap();
        d.validate().err()
    };
    assert_eq!(edit(&|_| {}), None);
    let rejected = |detail: &str, change: &dyn Fn(&mut serde_json::Value)| {
        assert_eq!(
            edit(change).as_deref(),
            Some(format!("cell:trigger:mana_spent:{detail}").as_str())
        );
    };
    rejected("units", &|d| {
        d["mana_abilities"][0]["production"] =
            serde_json::json!({"mana": "fixed", "symbols": ["U", "U"]});
    });
    rejected("missing", &|d| {
        d["mana_abilities"][0]["spend_restriction"]["on_spend"]["ability"] = 1.into();
    });
    rejected("creator", &|d| {
        let ability = d["mana_abilities"][0].clone();
        d["mana_abilities"].as_array_mut().unwrap().push(ability);
        let label = d["source_labels"]["mana"][0].clone();
        d["source_labels"]["mana"]
            .as_array_mut()
            .unwrap()
            .push(label);
    });
}
