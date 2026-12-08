//! CR 120.3, 120.4, 614.16, 616.1, 702.80, 702.90 and 704.5c.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::costs::add_creature_counter_replacement;
use mtg_core::{HistoryFact, HistoryId, SnapshotVerifier};
use serde_json::{Value, json};

const BLAST: &str = record!("e296581d-01ac-43bf-898c-2edb4c81bcbe");
const RAM_GANG: &str = record!("30d2437a-87c9-4f88-8fb8-b686d6522677");
const ELF: &str = record!("9d95d173-5c7f-4e0c-bcdc-9b90fcd7339b");
const FLENSERMITE: &str = record!("4b63bf36-cd0e-41d8-b0ca-aac459d91f3f");
const STRIKE: &str = record!("95a53dd7-76dc-46f1-8833-fafd02ba49c4");
const VIZIER: &str = record!("79770e65-740a-44c7-bea2-a24e6a722c22");
const SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const DEFENSES: &str = record!("f1b26eb1-6337-42d6-a475-53ad6427f00f");
const PARIAH: &str = record!("2c5c8250-1860-42a1-a335-071f54830d37");
const COLLAR: &str = record!("f5f4dd28-f4ae-4d39-b9b8-6ebfd63c93fe");
const PYROMANCER: &str = record!("29b3cb3e-aeb1-43eb-8095-9f7881aa34bd");
const ISAMARU: &str = record!("cfb756dd-6fe1-430a-8f04-8b10cac62a86");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const HAPATRA: &str = record!("a8ddea1c-8d80-49c1-a5b4-630d5e51d66e");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const SCRAPPER: &str = record!("508c673c-2b11-4b7d-8f4b-ff3a364eb4fe");
const NEST: &str = record!("1f21cf59-6390-44b4-ab2e-ef290dfd8c85");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const MINUS: CounterKind = CounterKind::MinusOneMinusOne;

fn damage_catalog(records: &[&str]) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen damage witness failed: {result:?}");
        };
        catalog
            .definitions
            .retain(|entry| entry.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

fn damage_board(records: &[&str]) -> Board {
    Board::new(damage_catalog(records), "damage-placements").step(TurnStep::PrecombatMain)
}

fn cast_at(game: &mut Game, card: u32, target: TargetEntity, mana: &[u32]) {
    Driver::cast(game, CardId(card));
    let request = Driver::request(game, u64::MAX);
    game.respond(
        request.player,
        request.id,
        request.entity_targets(vec![target]),
    )
    .unwrap();
    Driver::pay(game, mana);
}

fn object(game: &Game, card: u32) -> TargetEntity {
    TargetEntity::Object {
        object: Driver::object(game, card),
    }
}

fn damage_receipt(
    game: &mut Game,
    attacks: &[(ObjectId, PlayerId)],
    blocks: &[(ObjectId, ObjectId)],
) -> OccurrenceResult {
    let batch = game.state.rules.next_batch_id;
    for _ in 0..1_000 {
        let advance = game.advance(Budget::new(1));
        if let Some(row) = game
            .trace()
            .occurrences()
            .rev()
            .find(|row| row.id.batch >= batch && row.actual.damage.is_some())
        {
            return row.clone();
        }
        match advance {
            Advance::Suspended { .. } => {}
            Advance::AwaitingDecision(request) => {
                let answer = match request.reason {
                    Reason::Attackers => request.attack(attacks.to_vec()),
                    Reason::Blockers => request.block(
                        blocks
                            .iter()
                            .copied()
                            .filter(|(blocker, _)| {
                                game.current(*blocker).unwrap().controller == request.player
                            })
                            .collect(),
                    ),
                    _ => mtg_witness::temporary::pass(&request),
                };
                game.respond(request.player, request.id, answer).unwrap();
            }
            other => panic!("expected damage settlement, got {other:?}"),
        }
    }
    panic!("no damage settlement");
}

fn main_of(game: &mut Game, seat: PlayerId) {
    for _ in 0..180 {
        let request = Driver::request(game, u64::MAX);
        if game.turn().step == TurnStep::PrecombatMain
            && game.state.rules.turn_owner == seat
            && request.player == seat
        {
            return;
        }
        let answer = match request.reason {
            Reason::OrderTriggers => Answer::Order {
                order: (0..request.candidates.len() as u32).collect(),
            },
            Reason::OptionalEffect => Answer::Pick {
                picks: vec![vec![]],
            },
            _ => mtg_witness::temporary::pass(&request),
        };
        game.respond(request.player, request.id, answer).unwrap();
    }
    panic!("did not reach {seat:?}'s main phase");
}

fn minus(game: &Game, holder: ObjectId) -> Quantity {
    game.current(holder).unwrap().counter_count(&MINUS)
}

#[test]
fn puncture_blast_and_ram_gang_use_the_same_counter_replacements() {
    for combat in [false, true] {
        for (season, vizier, placed) in [(true, false, 3), (false, true, 2), (true, true, 4)] {
            let card = if combat {
                "Boggart Ram-Gang"
            } else {
                "Puncture Blast"
            };
            let mut scenario = damage_board(&[BLAST, RAM_GANG, VIZIER, SEASON, DEFENSES])
                .permanent_or_hand(card, 0, 0, !combat)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
                .permanent_or_hand("Flourishing Defenses", 0, 0, false);
            if season {
                scenario = scenario.permanent_or_hand("Doubling Season", 1, 1, false);
            }
            if vizier {
                scenario = scenario.permanent_or_hand("Vizier of Remedies", 1, 1, false);
            }
            let mut game = Game::new(scenario.libraries("Forest", 3).prepare());
            let dealer = Driver::object(&game, 0);
            let holder = Driver::object(&game, 4);
            let row = if combat {
                damage_receipt(&mut game, &[(dealer, P1)], &[(holder, dealer)])
            } else {
                cast_at(
                    &mut game,
                    0,
                    TargetEntity::Object { object: holder },
                    &[1, 2, 3],
                );
                damage_receipt(&mut game, &[], &[])
            };
            assert_eq!(minus(&game, holder), placed.into());
            assert_eq!(game.current(holder).unwrap().marked_damage, 0.into());
            let settlement = row.actual.damage.unwrap();
            assert_eq!(settlement.placements.len(), 1);
            assert_eq!(settlement.placements[0].placer, P0);
            assert_eq!(row.quantities[0].original, 3.into());
            assert_eq!(row.quantities[0].amount, placed.into());
            assert_eq!(game.state.rules.pending_triggers.len(), placed as usize);
            assert_recoverable((&game).into());
        }
    }
}

#[test]
fn flensermite_lifelink_and_deathtouch_keep_zeroed_damage() {
    let mut game = Game::new(
        damage_board(&[FLENSERMITE, VIZIER, SEASON, DEFENSES, COLLAR])
            .permanent_or_hand("Flensermite", 0, 0, false)
            .permanent_or_hand("Basilisk Collar", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Vizier of Remedies", 1, 1, false)
            .permanent_or_hand("Doubling Season", 1, 1, false)
            .permanent_or_hand("Flourishing Defenses", 0, 0, false)
            .libraries("Forest", 2)
            .prepare(),
    );
    let dealer = Driver::object(&game, 0);
    let holder = Driver::object(&game, 4);
    let collar = Driver::object(&game, 1);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: collar,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut game, dealer);
    Driver::pay(&mut game, &[2, 3]);
    settle(&mut game);
    let receipt = damage_receipt(&mut game, &[(dealer, P1)], &[(holder, dealer)]);
    assert_eq!(minus(&game, holder), 0.into());
    assert!(game.current(holder).unwrap().deathtouch_damage);
    assert_eq!(game.state.rules.players[0].life, 41.into());
    assert_eq!(receipt.quantities[0].original, 1.into());
    assert_eq!(receipt.quantities[0].amount, 0.into());
    assert_eq!(receipt.quantities[0].applied.len(), 1);
    assert!(game.state.rules.pending_triggers.is_empty());
    assert_recoverable((&game).into());
    Driver::request(&mut game, u64::MAX);
    assert_eq!(
        game.zone(Driver::object(&game, 4)),
        Some(Zone::Graveyard { owner: P1 })
    );
}

#[test]
fn wither_and_infect_counters_survive_every_seats_cleanup() {
    let mut game = Game::new(
        damage_board(&[RAM_GANG, FLENSERMITE])
            .permanent_or_hand("Boggart Ram-Gang", 0, 0, false)
            .permanent_or_hand("Flensermite", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Colossal Dreadmaw", 2, 2, false)
            .libraries("Forest", 3)
            .prepare(),
    );
    let [ram, flenser, first, second] = [0, 1, 2, 3].map(|id| Driver::object(&game, id));
    damage_receipt(
        &mut game,
        &[(ram, P1), (flenser, P2)],
        &[(first, ram), (second, flenser)],
    );
    for seat in [P1, P2, P3, P0] {
        main_of(&mut game, seat);
        assert_eq!(
            [minus(&game, first), minus(&game, second)],
            [3.into(), 1.into()]
        );
        assert_eq!(
            [first, second].map(|id| game.current(id).unwrap().marked_damage.clone()),
            [0.into(), 0.into()]
        );
    }
    assert_recoverable((&game).into());
}

#[test]
fn glistener_elf_places_the_tenth_poison_counter_on_each_opponent() {
    let mut game = Game::new(
        damage_board(&[ELF])
            .permanent_or_hand("Glistener Elf", 0, 0, false)
            .permanent_or_hand("Glistener Elf", 0, 0, false)
            .permanent_or_hand("Glistener Elf", 0, 0, false)
            .libraries("Forest", 12)
            .prepare(),
    );
    let enemies = [P1, P2, P3];
    let attacks = [0, 1, 2].map(|id| (Driver::object(&game, id), enemies[id as usize]));
    for count in 1..=10 {
        let row = damage_receipt(&mut game, &attacks, &[]);
        assert_eq!(row.actual.damage.unwrap().placements.len(), 3);
        for player in enemies {
            assert_eq!(
                game.state.rules.players[player.0 as usize].poison_counters,
                count.into()
            );
            assert_eq!(game.state.rules.players[player.0 as usize].life, 40.into());
        }
        if count == 10 {
            break;
        }
        for seat in [P1, P2, P3, P0] {
            main_of(&mut game, seat);
            assert_eq!(game.live_players(), [P0, P1, P2, P3]);
            for enemy in enemies {
                assert_eq!(
                    game.state.rules.players[enemy.0 as usize].poison_counters,
                    count.into()
                );
            }
        }
    }
    assert_eq!(game.live_players(), [P0, P1, P2, P3]);
    assert_recoverable((&game).into());
    assert!(matches!(
        Driver::settle(&mut game, u64::MAX),
        Advance::Finished { winner: P0 }
    ));
    assert_eq!(game.live_players(), [P0]);
    assert_eq!(
        game.trace()
            .batches()
            .flat_map(CommittedBatch::player_losses)
            .collect::<Vec<_>>(),
        [
            (P1, PlayerLossReason::Poison),
            (P2, PlayerLossReason::Poison),
            (P3, PlayerLossReason::Poison),
        ]
    );
}

fn redirect_board(watchers: &[&str]) -> Board {
    let mut records = vec![FLENSERMITE, RAM_GANG, PARIAH, OX];
    records.extend_from_slice(watchers);
    damage_board(&records)
        .permanent_or_hand("Flensermite", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Yoked Ox", 0, 0, false)
        .permanent_or_hand("Boggart Ram-Gang", 1, 1, false)
        .permanent_or_hand("Pariah", 1, 1, true)
        .permanent_or_hand("Plains", 1, 1, false)
        .permanent_or_hand("Plains", 1, 1, false)
        .permanent_or_hand("Plains", 1, 1, false)
}

fn redirected_hits(game: &mut Game) -> (ObjectId, OccurrenceResult) {
    let [flenser, ordinary, holder, ram] = [0, 1, 2, 3].map(|id| Driver::object(game, id));
    main_of(game, P1);
    cast_at(game, 4, TargetEntity::Object { object: holder }, &[5, 6, 7]);
    settle(game);
    main_of(game, P0);
    let receipt = damage_receipt(
        game,
        &[(flenser, P1), (ordinary, P1), (holder, P1)],
        &[(ram, holder)],
    );
    (holder, receipt)
}

#[test]
fn redirect_joins_multiple_placers_and_ordinary_marks_on_one_creature() {
    for vizier in [false, true] {
        let mut scenario = redirect_board(&[HAPATRA, VIZIER])
            .permanent_or_hand("Hapatra, Vizier of Poisons", 0, 0, false)
            .permanent_or_hand("Hapatra, Vizier of Poisons", 1, 1, false);
        if vizier {
            scenario = scenario.permanent_or_hand("Vizier of Remedies", 0, 0, false);
        }
        let mut game = Game::new(scenario.libraries("Forest", 3).prepare());
        let (holder, receipt) = redirected_hits(&mut game);
        assert_eq!(game.current(holder).unwrap().marked_damage, 2.into());
        assert_eq!(minus(&game, holder), (if vizier { 2 } else { 4 }).into());
        assert_eq!(game.state.rules.players[1].life, 40.into());
        assert_eq!(game.state.rules.players[1].poison_counters, 0.into());
        assert_eq!(game.state.rules.players[0].life, 41.into());
        let expected = if vizier { vec![P1] } else { vec![P0, P1] };
        let damage = receipt.actual.damage.unwrap();
        assert_eq!(
            damage
                .placements
                .iter()
                .map(|p| p.placer)
                .collect::<Vec<_>>(),
            [P0, P1]
        );
        let placed = receipt
            .counter_changes
            .iter()
            .find(|row| row.counter == MINUS)
            .unwrap();
        assert_eq!(placed.placed_by, expected);
        let history: Vec<_> = game
            .state
            .rules
            .history
            .records
            .iter()
            .filter_map(|row| match (&row.id, &row.fact) {
                (HistoryId::Actual(id), HistoryFact::CountersPlaced { change, .. })
                    if id.occurrence == receipt.id && **change == *placed =>
                {
                    Some(row.player)
                }
                _ => None,
            })
            .collect();
        assert_eq!(history, expected);
        // CR 120.3d: each placer reads its own placement on the Ox; a seat
        // whose counters were all replaced away, and a bystander, read none.
        for seat in [P0, P1, P2] {
            assert_eq!(
                crate::placed_on_creature(&game, seat.0),
                expected.contains(&seat),
                "{seat:?}"
            );
        }
        assert_eq!(
            game.state
                .rules
                .pending_triggers
                .iter()
                .map(|row| row.controller)
                .collect::<Vec<_>>(),
            expected,
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn nest_of_scarabs_binds_only_its_controllers_damage_counter_share() {
    let mut game = Game::new(
        redirect_board(&[NEST])
            .permanent_or_hand("Nest of Scarabs", 0, 0, false)
            .permanent_or_hand("Nest of Scarabs", 1, 1, false)
            .libraries("Forest", 3)
            .prepare(),
    );
    let (holder, receipt) = redirected_hits(&mut game);
    assert_eq!(minus(&game, holder), 4.into());
    let placement = receipt
        .counter_changes
        .iter()
        .find(|row| row.counter == MINUS)
        .unwrap();
    assert_eq!(placement.placed_by, [P0, P1]);
    assert_recoverable((&game).into());

    // A smaller positive share fits the saved member's aggregate delta.
    // The accepted-input replay still proves the exact amount for this seat.
    let mut forged: Snapshot = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let mut state = serde_json::to_value(&forged.state).unwrap();
    let rows = state["pending_triggers"].as_array_mut().unwrap();
    let seat_one = rows
        .iter_mut()
        .find(|row| row["controller"] == json!(P1))
        .unwrap();
    let amount = &mut seat_one["binding"]["amounts"]["occurrence"];
    assert_eq!(*amount, json!(Quantity::from(3)));
    *amount = json!(Quantity::from(1));
    seat_one["order_reads"]["amount"]["value"] = amount.clone();
    forged.state = serde_json::from_value(state).unwrap();
    forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
    let raw = mtg_contracts::canonical(&forged).unwrap();
    let err = Game::restore(game.prepared.as_ref().clone(), &raw)
        .err()
        .unwrap();
    assert!(err.contains("snapshot is not reachable"), "{err}");

    let [first, second] = [8, 9].map(|id| Driver::object(&game, id));
    settle(&mut game);
    let mut insects: Vec<_> = game
        .trace()
        .occurrences()
        .filter_map(|row| match row.proposed {
            ProposedEvent::CreateTokens { source, count, .. } => Some((source, count)),
            _ => None,
        })
        .collect();
    insects.sort_unstable();
    assert_eq!(insects, [(first, 1), (second, 3)]);
}

fn counter_order(
    game: &mut Game,
    attacks: &[(ObjectId, PlayerId)],
    chooser: PlayerId,
    holder: ObjectId,
    source: ObjectId,
) -> Decision<Rules> {
    loop {
        let request = Driver::request(game, u64::MAX);
        if let Reason::Replacement { affected } = request.reason {
            assert_eq!(request.player, chooser);
            assert_eq!(affected, Some(TargetEntity::Object { object: holder }));
            let frame = serde_json::to_value(&game.state.rules.frame).unwrap();
            assert_eq!(
                frame["order"]["request"]["choice"]["damage_source"],
                json!(source)
            );
            assert_eq!(
                request
                    .candidates
                    .iter()
                    .filter(|row| matches!(row, Candidate::Replacement { .. }))
                    .count(),
                2
            );
            return request;
        }
        let answer = match request.reason {
            Reason::Attackers => request.attack(attacks.to_vec()),
            Reason::Blockers => request.block(vec![]),
            _ => mtg_witness::temporary::pass(&request),
        };
        game.respond(request.player, request.id, answer).unwrap();
    }
}

fn choose_replacement(game: &mut Game, request: &Decision<Rules>, source: ObjectId) {
    let answer = request
        .pick_one(&Candidate::Replacement {
            choice: ReplacementOption::Source { object: source },
        })
        .unwrap();
    game.respond(request.player, request.id, answer).unwrap();
}

fn reject_forged_order(game: &Game, mode: TraceMode, mutate: impl FnOnce(&mut Value), error: &str) {
    let mut snapshot: Snapshot = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let mut state = serde_json::to_value(&snapshot.state).unwrap();
    mutate(&mut state["frame"]["order"]);
    snapshot.state = serde_json::from_value(state).unwrap();
    snapshot.state_sha256 = mtg_contracts::digest(&snapshot.state).unwrap();
    let forged = mtg_contracts::canonical(&snapshot).unwrap();
    let prepared = game.prepared.as_ref().clone();
    for rejected in [
        Game::restore(prepared.clone(), &forged),
        SnapshotVerifier::new(prepared, mode).verify(&forged),
    ] {
        let rejected = rejected.err().expect("forged order was accepted");
        assert!(rejected.contains(error), "{rejected}");
    }
}

#[test]
fn damage_counter_orders_follow_apnap_then_source_and_survive_replay() {
    let mut catalog = damage_catalog(&[SCRAPPER, OX, PARIAH, VIZIER]);
    add_creature_counter_replacement(&mut catalog);
    let mut board = Board::new(catalog, "damage-counter-apnap").step(TurnStep::PrecombatMain);
    for _ in 0..4 {
        board = board.permanent_or_hand("Scuzzback Scrapper", 2, 2, false);
    }
    for seat in [3, 1] {
        board = board
            .permanent_or_hand("Yoked Ox", seat, seat, false)
            .permanent_or_hand("Vizier of Remedies", seat, seat, false)
            .permanent_or_hand("Sol Ring", seat, seat, false)
            .permanent_or_hand("Pariah", seat, seat, true)
            .permanent_or_hand("Plains", seat, seat, false)
            .permanent_or_hand("Plains", seat, seat, false)
            .permanent_or_hand("Plains", seat, seat, false);
    }
    let prepared = board.libraries("Forest", 3).prepare();
    for mode in [
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
        TraceMode::Detailed,
    ] {
        let mut game = Game::with_trace(prepared.clone(), mode);
        let [a, b, c, d] = [0, 1, 2, 3].map(|id| Driver::object(&game, id));
        let [left, subtract_left, add_left, right, add_right] =
            [4, 5, 6, 11, 13].map(|id| Driver::object(&game, id));
        for (seat, aura, holder, mana) in [(P1, 14, right, [15, 16, 17]), (P3, 7, left, [8, 9, 10])]
        {
            main_of(&mut game, seat);
            cast_at(
                &mut game,
                aura,
                TargetEntity::Object { object: holder },
                &mana,
            );
            settle(&mut game);
        }
        // Seat 3 is first after the active seat 2, before seat 1.
        main_of(&mut game, P2);
        let attacks = [(a, P1), (b, P3), (c, P1), (d, P3)];
        let first = counter_order(&mut game, &attacks, P3, left, b);
        choose_replacement(&mut game, &first, subtract_left);
        let second = counter_order(&mut game, &attacks, P3, left, d);
        for (path, error) in [
            ("/request/choice/damage_source", "snapshot is not reachable"),
            (
                "/answers/0/request/choice/damage_source",
                "snapshot is not reachable",
            ),
        ] {
            reject_forged_order(
                &game,
                mode,
                |order| {
                    *order.pointer_mut(path).unwrap() = json!(a);
                },
                error,
            );
        }
        reject_forged_order(
            &game,
            mode,
            |order| {
                order["request"]["choice"]["damage_source"] = json!(b);
            },
            "duplicate replacement request",
        );
        reject_forged_order(
            &game,
            mode,
            |order| {
                order["request"]["choice"]["counter"] = json!(CounterKind::PlusOnePlusOne);
            },
            "invalid or duplicate replacement request",
        );
        let mut both_subtract = game.fork();
        choose_replacement(&mut game, &second, add_left);
        choose_replacement(&mut both_subtract, &second, subtract_left);
        for (mut branch, expected) in [(game, 1), (both_subtract, 0)] {
            for source in [a, c] {
                let request = counter_order(&mut branch, &attacks, P1, right, source);
                choose_replacement(&mut branch, &request, add_right);
            }
            assert_eq!(
                Driver::request(&mut branch, u64::MAX).reason,
                Reason::Priority
            );
            assert_eq!(minus(&branch, left), expected.into());
            assert_eq!(minus(&branch, right), 2.into());
            if mode == TraceMode::Detailed {
                assert_recoverable((&branch).into());
            }
        }
    }
}

fn jace_damage_game(spell: &str, raw: &str, animate: bool) -> Game {
    const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
    const COATING: &str = record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af");
    const ENSOUL: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
    let mut game = Game::new(
        damage_board(&[raw, JACE, COATING, ENSOUL])
            .permanent_or_hand(spell, 0, 0, true)
            .permanent_or_hand("Jace Beleren", 1, 1, false)
            .permanent_or_hand("Liquimetal Coating", 0, 0, false)
            .permanent_or_hand("Ensoul Artifact", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .libraries("Forest", 3)
            .prepare(),
    );
    let holder = Driver::object(&game, 1);
    if animate {
        let coating = Driver::object(&game, 2);
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: coating,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pick_object(&mut game, holder);
        settle(&mut game);
        cast_at(
            &mut game,
            3,
            TargetEntity::Object { object: holder },
            &[4, 5],
        );
        settle(&mut game);
    }
    let characteristics = game.characteristics(holder).unwrap();
    assert!(characteristics.has_type(mtg_contracts::CardKind::Planeswalker));
    assert_eq!(
        characteristics.has_type(mtg_contracts::CardKind::Creature),
        animate
    );
    game
}

#[test]
fn wither_removes_loyalty_from_both_kinds_of_planeswalker() {
    for creature in [false, true] {
        let mut game = jace_damage_game("Puncture Blast", BLAST, creature);
        let holder = Driver::object(&game, 1);
        cast_at(
            &mut game,
            0,
            TargetEntity::Object { object: holder },
            &[6, 7, 8],
        );
        let receipt = damage_receipt(&mut game, &[], &[]);
        let jace = game.current(holder).unwrap();
        assert_eq!(jace.counter_count(&CounterKind::Loyalty), 0.into());
        assert_eq!(jace.marked_damage, 0.into());
        assert_eq!(minus(&game, holder), (if creature { 3 } else { 0 }).into());
        assert_eq!(
            receipt.actual.damage.unwrap().placements.len(),
            usize::from(creature)
        );
        assert_recoverable((&game).into());
    }
}

/// CR 120.3c and 120.3e both apply to the same ordinary damage event.
/// Reader test on a board constructed with Liquimetal Coating and Ensoul Artifact.
#[test]
fn ordinary_damage_removes_loyalty_and_marks_a_creature_planeswalker() {
    const BOLT: &str = record!("4457ed35-7c10-48c8-9776-456485fdf070");
    let mut game = jace_damage_game("Lightning Bolt", BOLT, true);
    let holder = Driver::object(&game, 1);
    let before = game.current(holder).unwrap();
    assert_eq!(before.counter_count(&CounterKind::Loyalty), 3.into());
    assert_eq!(before.marked_damage, 0.into());

    cast_at(&mut game, 0, TargetEntity::Object { object: holder }, &[6]);
    let receipt = damage_receipt(&mut game, &[], &[]);
    let after = game.current(holder).unwrap();
    assert_eq!(after.counter_count(&CounterKind::Loyalty), 0.into());
    assert_eq!(after.marked_damage, 3.into());
    assert!(receipt.actual.damage.unwrap().placements.is_empty());
    assert_recoverable((&game).into());
}

#[test]
fn prevented_wither_has_no_placement_or_counter_trigger() {
    const BLESSING: &str = record!("4ed55e9c-84ea-42a3-a32f-469da56b3eb5");
    let mut game = Game::new(
        damage_board(&[BLAST, BLESSING, DEFENSES])
            .permanent_or_hand("Puncture Blast", 0, 0, true)
            .permanent_or_hand("Shieldmate's Blessing", 0, 0, true)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Flourishing Defenses", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .libraries("Forest", 3)
            .prepare(),
    );
    let holder = Driver::object(&game, 2);
    let target = TargetEntity::Object { object: holder };
    cast_at(&mut game, 1, target, &[4]);
    settle(&mut game);
    cast_at(&mut game, 0, target, &[5, 6, 7]);
    let receipt = damage_receipt(&mut game, &[], &[]);
    let settlement = receipt.actual.damage.unwrap();
    assert!(settlement.hits.is_empty());
    assert!(settlement.placements.is_empty());
    assert!(receipt.counter_changes.is_empty());
    assert_eq!(minus(&game, holder), 0.into());
    assert_eq!(game.current(holder).unwrap().marked_damage, 0.into());
    assert!(game.state.rules.pending_triggers.is_empty());
    assert_recoverable((&game).into());
}

#[test]
fn ordinary_life_loss_and_infect_are_independent_on_the_same_player() {
    const EMPERION: &str = record!("bcd2f70c-36c2-44b2-9d4b-1000e9bb62b6");
    let mut game = Game::new(
        damage_board(&[ELF, EMPERION])
            .permanent_or_hand("Glistener Elf", 0, 0, false)
            .permanent_or_hand("Glistener Elf", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Platinum Emperion", 1, 1, false)
            .libraries("Forest", 2)
            .prepare(),
    );
    let attacks = [0, 1, 2, 3].map(|card| {
        (
            Driver::object(&game, card),
            if card % 2 == 0 { P1 } else { P2 },
        )
    });
    let receipt = damage_receipt(&mut game, &attacks, &[]);
    assert_eq!(receipt.actual.damage.unwrap().hits.len(), 4);
    for player in [P1, P2] {
        let row = &game.state.rules.players[player.0 as usize];
        assert_eq!(row.poison_counters, 1.into());
        assert_eq!(row.life, (if player == P1 { 40 } else { 38 }).into());
    }
    assert_recoverable((&game).into());
}

#[test]
fn granted_infect_reads_control_departure_and_ability_loss_at_damage_time() {
    const WORD: &str = record!("b80d2841-03b0-42d3-ac9b-51e793b1dc24");
    for (response, mana, placer) in [
        ("Word of Seizing", &[4, 5, 6, 7, 8][..], Some(P1)),
        ("Unsummon", &[9][..], Some(P0)),
        ("Turn to Frog", &[4, 9][..], None),
    ] {
        let mut game = Game::new(
            damage_board(&[STRIKE, PYROMANCER, WORD, TURN_TO_FROG])
                .permanent_or_hand("Prodigal Pyromancer", 0, 0, false)
                .permanent_or_hand("Tainted Strike", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand(response, 1, 1, true)
                .permanent_or_hand("Mountain", 1, 1, false)
                .permanent_or_hand("Mountain", 1, 1, false)
                .permanent_or_hand("Mountain", 1, 1, false)
                .permanent_or_hand("Mountain", 1, 1, false)
                .permanent_or_hand("Mountain", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false)
                .libraries("Forest", 2)
                .prepare(),
        );
        let dealer = Driver::object(&game, 0);
        let source = TargetEntity::Object { object: dealer };
        cast_at(&mut game, 1, source, &[2]);
        settle(&mut game);
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: dealer,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        let target = Driver::request(&mut game, 1);
        let answer = target.entity_targets(vec![TargetEntity::Player { player: P3 }]);
        game.respond(target.player, target.id, answer).unwrap();
        let request = Driver::request(&mut game, 1);
        assert_eq!(request.player, P0);
        Driver::pass(&mut game);
        let request = Driver::request(&mut game, 1);
        assert_eq!(request.player, P1);
        cast_at(&mut game, 3, source, mana);
        let receipt = damage_receipt(&mut game, &[], &[]);
        let settlement = receipt.actual.damage.unwrap();
        assert_eq!(settlement.hits[0].source.object, dealer);
        assert_eq!(settlement.hits[0].controller, P0);
        assert_eq!(
            settlement
                .placements
                .first()
                .map(|placement| placement.placer),
            placer
        );
        let victim = &game.state.rules.players[3];
        assert_eq!(victim.life, (if placer.is_some() { 40 } else { 39 }).into());
        assert_eq!(
            victim.poison_counters,
            (if placer.is_some() { 1 } else { 0 }).into()
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn infect_commander_hit_counts_the_full_hit_in_the_commander_ledger() {
    let mut game = Game::new(
        damage_board(&[ISAMARU, STRIKE])
            .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
            .commander(CardId(0))
            .permanent_or_hand("Tainted Strike", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .libraries("Forest", 2)
            .prepare(),
    );
    let commander = Driver::object(&game, 0);
    let target = object(&game, 0);
    cast_at(&mut game, 1, target, &[2]);
    settle(&mut game);
    let receipt = damage_receipt(&mut game, &[(commander, P2)], &[]);
    let damage = receipt.actual.damage.unwrap();
    assert_eq!(damage.commander_damage[0].commander, commander.card);
    assert_eq!(damage.commander_damage[0].recipient, P2);
    assert_eq!(damage.commander_damage[0].current, 3.into());
    assert_eq!(game.state.rules.players[2].poison_counters, 3.into());
    assert_eq!(game.state.rules.players[2].life, 40.into());
    assert_recoverable((&game).into());
}
