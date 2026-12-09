//! CR 120.3, 120.4, 614.16, 616.1, 702.80, 702.90 and 704.5c.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::costs::add_creature_counter_replacement;
use mtg_core::SnapshotVerifier;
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
const PYROMANCER: &str = record!("29b3cb3e-aeb1-43eb-8095-9f7881aa34bd");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const SCRAPPER: &str = record!("508c673c-2b11-4b7d-8f4b-ff3a364eb4fe");
const NEST: &str = record!("1f21cf59-6390-44b4-ab2e-ef290dfd8c85");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const MINUS: CounterKind = CounterKind::MinusOneMinusOne;

fn damage_board(records: &[&str]) -> Board {
    Board::from_catalog(mtg_witness::catalog(records), "damage-placements")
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
                    _ => default_answer(&request),
                };
                game.reply(&request, answer);
            }
            other => panic!("expected damage settlement, got {other:?}"),
        }
    }
    panic!("no damage settlement");
}

fn main_of(game: &mut Game, seat: PlayerId) {
    for _ in 0..180 {
        let request = game.req();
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
            _ => default_answer(&request),
        };
        game.reply(&request, answer);
    }
    panic!("did not reach {seat:?}'s main phase");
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
                .battlefield_n(0, "Mountain", 3)
                .battlefield(1, "Colossal Dreadmaw")
                .battlefield(0, "Flourishing Defenses");
            if season {
                scenario = scenario.battlefield(1, "Doubling Season");
            }
            if vizier {
                scenario = scenario.battlefield(1, "Vizier of Remedies");
            }
            let mut game = Game::new(scenario.libraries("Forest", 3).prepare());
            let dealer = game.obj(0);
            let holder = game.obj(4);
            let row = if combat {
                damage_receipt(&mut game, &[(dealer, P1)], &[(holder, dealer)])
            } else {
                game.play_spell(0)
                    .targets(vec![TargetEntity::Object { object: holder }])
                    .pay(&[1, 2, 3])
                    .to_priority();
                damage_receipt(&mut game, &[], &[])
            };
            assert_eq!(game.counters(holder, MINUS), placed.into());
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
fn glistener_elf_places_the_tenth_poison_counter_on_an_opponent() {
    let board = damage_board(&[ELF]).battlefield_n(0, "Glistener Elf", 10);
    let mut game = Game::new(board.libraries("Forest", 3).prepare());
    let attacks: Vec<_> = (0..10).map(|id| (game.obj(id), P1)).collect();
    let row = damage_receipt(&mut game, &attacks, &[]);
    assert_eq!(row.actual.damage.unwrap().placements.len(), 10);
    assert_eq!(game.state.rules.players[1].poison_counters, 10.into());
    assert_eq!(game.state.rules.players[1].life, 40.into());
    assert_eq!(game.live_players(), [P0, P1, P2, P3]);
    game.req();
    assert_eq!(game.live_players(), [P0, P2, P3]);
    assert_eq!(
        game.trace()
            .batches()
            .flat_map(CommittedBatch::player_losses)
            .collect::<Vec<_>>(),
        [(P1, PlayerLossReason::Poison)]
    );
}

fn redirect_board(watchers: &[&str]) -> Board {
    let mut records = vec![FLENSERMITE, RAM_GANG, PARIAH, OX];
    records.extend_from_slice(watchers);
    damage_board(&records)
        .battlefield(0, "Flensermite")
        .battlefield(0, "Grizzly Bears")
        .battlefield(0, "Yoked Ox")
        .battlefield(1, "Boggart Ram-Gang")
        .hand(1, "Pariah")
        .battlefield_n(1, "Plains", 3)
}

fn redirected_hits(game: &mut Game) -> (ObjectId, OccurrenceResult) {
    let [flenser, ordinary, holder, ram] = [0, 1, 2, 3].map(|id| game.obj(id));
    main_of(game, P1);
    game.play_spell(4)
        .targets(vec![TargetEntity::Object { object: holder }])
        .pay(&[5, 6, 7])
        .to_priority();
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
fn nest_of_scarabs_binds_only_its_controllers_damage_counter_share() {
    let mut game = Game::new(
        redirect_board(&[NEST])
            .battlefield(0, "Nest of Scarabs")
            .battlefield(1, "Nest of Scarabs")
            .libraries("Forest", 3)
            .prepare(),
    );
    let (holder, receipt) = redirected_hits(&mut game);
    assert_eq!(game.counters(holder, MINUS), 4.into());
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

    let [first, second] = [8, 9].map(|id| game.obj(id));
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
        let request = game.req();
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
            _ => default_answer(&request),
        };
        game.reply(&request, answer);
    }
}

fn choose_replacement(game: &mut Game, request: &Decision<Rules>, source: ObjectId) {
    let answer = request
        .pick_one(&Candidate::Replacement {
            choice: ReplacementOption::Source { object: source },
        })
        .unwrap();
    game.reply(request, answer);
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
    let mut catalog = mtg_witness::catalog(&[SCRAPPER, OX, PARIAH, VIZIER]);
    add_creature_counter_replacement(&mut catalog);
    let mut board = Board::from_catalog(catalog, "damage-counter-apnap").battlefield_n(
        2,
        "Scuzzback Scrapper",
        4,
    );
    for seat in [3, 1] {
        board = board
            .battlefield(seat, "Yoked Ox")
            .battlefield(seat, "Vizier of Remedies")
            .battlefield(seat, "Sol Ring")
            .hand(seat, "Pariah")
            .battlefield_n(seat, "Plains", 2)
            .battlefield(seat, "Plains");
    }
    let prepared = board.libraries("Forest", 3).prepare();
    let mode = TraceMode::Detailed;
    let mut game = Game::with_trace(prepared, mode);
    let [a, b, c, d] = [0, 1, 2, 3].map(|id| game.obj(id));
    let [left, subtract_left, add_left, right, add_right] =
        [4, 5, 6, 11, 13].map(|id| game.obj(id));
    for (seat, aura, holder, mana) in [(P1, 14, right, [15, 16, 17]), (P3, 7, left, [8, 9, 10])] {
        main_of(&mut game, seat);
        game.play_spell(aura)
            .targets(vec![TargetEntity::Object { object: holder }])
            .pay(&mana)
            .to_priority();
        settle(&mut game);
    }
    // Seat 3 is first after the active seat 2, before seat 1.
    main_of(&mut game, P2);
    let attacks = [(a, P1), (b, P3), (c, P1), (d, P3)];
    let first = counter_order(&mut game, &attacks, P3, left, b);
    choose_replacement(&mut game, &first, subtract_left);
    let second = counter_order(&mut game, &attacks, P3, left, d);
    reject_forged_order(
        &game,
        mode,
        |order| {
            *order.pointer_mut("/request/choice/damage_source").unwrap() = json!(a);
        },
        "snapshot is not reachable",
    );
    reject_forged_order(
        &game,
        mode,
        |order| {
            order["request"]["choice"]["damage_source"] = json!(b);
        },
        "duplicate replacement request",
    );
    let mut both_subtract = game.fork();
    choose_replacement(&mut game, &second, add_left);
    choose_replacement(&mut both_subtract, &second, subtract_left);
    for (idx, (mut branch, expected)) in [(game, 1), (both_subtract, 0)].into_iter().enumerate() {
        for source in [a, c] {
            let request = counter_order(&mut branch, &attacks, P1, right, source);
            choose_replacement(&mut branch, &request, add_right);
        }
        assert_eq!(branch.req().reason, Reason::Priority);
        assert_eq!(branch.counters(left, MINUS), expected.into());
        assert_eq!(branch.counters(right, MINUS), 2.into());
        if idx == 0 {
            assert_recoverable((&branch).into());
        }
    }
}

fn jace_damage_game(spell: &str, raw: &str, animate: bool) -> Game {
    const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
    const COATING: &str = record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af");
    const ENSOUL: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
    let mut game = Game::new(
        damage_board(&[raw, JACE, COATING, ENSOUL])
            .hand(0, spell)
            .battlefield(1, "Jace Beleren")
            .battlefield(0, "Liquimetal Coating")
            .hand(0, "Ensoul Artifact")
            .battlefield_n(0, "Island", 2)
            .battlefield_n(0, "Mountain", 3)
            .libraries("Forest", 3)
            .prepare(),
    );
    let holder = game.obj(1);
    if animate {
        let coating = game.obj(2);
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: coating,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pick_object(&mut game, holder);
        settle(&mut game);
        game.play_spell(3)
            .targets(vec![TargetEntity::Object { object: holder }])
            .pay(&[4, 5])
            .to_priority();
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
        let holder = game.obj(1);
        game.play_spell(0)
            .targets(vec![TargetEntity::Object { object: holder }])
            .pay(&[6, 7, 8])
            .to_priority();
        let receipt = damage_receipt(&mut game, &[], &[]);
        let jace = game.current(holder).unwrap();
        assert_eq!(jace.counter_count(&CounterKind::Loyalty), 0.into());
        assert_eq!(jace.marked_damage, 0.into());
        assert_eq!(
            game.counters(holder, MINUS),
            (if creature { 3 } else { 0 }).into()
        );
        assert_eq!(
            receipt.actual.damage.unwrap().placements.len(),
            usize::from(creature)
        );
        assert_recoverable((&game).into());
    }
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
                .battlefield(0, "Prodigal Pyromancer")
                .hand(0, "Tainted Strike")
                .battlefield(0, "Swamp")
                .hand(1, response)
                .battlefield_n(1, "Mountain", 5)
                .battlefield(1, "Island")
                .libraries("Forest", 2)
                .prepare(),
        );
        let dealer = game.obj(0);
        let source = TargetEntity::Object { object: dealer };
        game.play_spell(1)
            .targets(vec![source])
            .pay(&[2])
            .to_priority();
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
        game.reply(&target, answer);
        let request = Driver::request(&mut game, 1);
        assert_eq!(request.player, P0);
        Driver::pass(&mut game);
        let request = Driver::request(&mut game, 1);
        assert_eq!(request.player, P1);
        game.play_spell(3)
            .targets(vec![source])
            .pay(mana)
            .to_priority();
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
