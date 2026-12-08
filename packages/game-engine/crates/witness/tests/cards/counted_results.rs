//! "That many" after a discard counts the cards that instruction actually
//! discarded (CR 608.2c): the count is the immediately preceding
//! instruction's result, never a later or guessed one. A bare
//! mandatory sacrifice followed by "If you do" gates the rest on whether a
//! permanent was sacrificed (CR 608.2c, 701.21a), and "the chosen cards"
//! names the declared targets (CR 115.1, 608.2b). Witnessed from frozen R7-2
//! source; every resolution replays in all trace modes at quanta 1 and
//! u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const TOLARIAN_WINDS: &str = r7!("686cce6e-18ec-45b0-8d2e-74fa353a905e");
const HEARTWARMING_REDEMPTION: &str = r7!("011af4c1-e8ed-44bf-b7b5-dfdc18524cd0");
const VICTIMIZE: &str = r7!("240e85d3-e495-4877-8609-4b4056c402f7");
const DARK_DEAL: &str = r7!("c527eb80-ccac-40b8-8377-c31121613128");

const VITO: &str = r7!("7336a541-3ae9-4ab2-acb8-f574c0a5b3a9");
const AWAKEN: &str = r7!("06fa6719-aa4f-4857-8029-e42d01232645");
const DOUBLING_SEASON: &str = r7!("01546b7d-a233-4176-8843-d732074dc5b6");
const PLAGUECRAFTER: &str = r7!("2e3ee458-fa3f-4452-ab95-5a7fb5a0483b");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const START: i64 = 20;
fn board(card: &str) -> Board {
    boards(&[card])
}

fn boards(cards: &[&str]) -> Board {
    board_with(cards.iter().map(|raw| lowered(raw)))
}

fn lowered(card: &str) -> Definition {
    let result = mtg_witness::compile_pinned(card);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("counted-result witness failed to lower: {result:?}");
    };
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    *definition
}

fn board_with(definitions: impl IntoIterator<Item = Definition>) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(definitions);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board = Board::new(catalog, "counted-results")
        .step(TurnStep::PrecombatMain)
        .seed([23; 32]);
    for seat in 0..2 {
        board = board.life(PlayerId(seat), START.into());
    }
    board
}

fn checked(g: &Game) {
    assert_restorable(g);
}

/// Resolve to an empty stack, answering each sacrifice with `sacrifice`;
/// replay is proven at the empty stack and at a pending decision
/// (`assert_recoverable_pending`; every decision under `MTG_RECOVERY=full`).
fn resolve(g: &mut Game, sacrifice: &[ObjectId]) {
    for _ in 0..32 {
        let d = Driver::request(g, u64::MAX);
        let answer = match &d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => {
                checked(g);
                assert_recoverable((&*g).into());
                return;
            }
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Sacrifice => d.pick_objects(sacrifice.to_vec()),
            reason => panic!("unexpected decision {reason:?}"),
        };
        assert_recoverable_pending(g);
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("no empty-stack priority");
}

fn in_hand(g: &Game) -> usize {
    hand(g, P0)
}

fn hand(g: &Game, owner: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner })
        .count()
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

fn life(g: &Game, seat: usize) -> Quantity {
    g.state.rules.players[seat].life.clone()
}

/// Tolarian Winds: "Discard all the cards in your hand, then draw that many
/// cards." The draw counts the cards actually discarded: three cards give
/// three draws, and an otherwise empty hand draws none.
#[test]
fn tolarian_winds_draws_as_many_cards_as_it_discarded() {
    for held in [3u32, 0] {
        let mut board = board(TOLARIAN_WINDS)
            .permanent_or_hand("Tolarian Winds", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false);
        for _ in 0..held {
            board = board.permanent_or_hand("Grizzly Bears", 0, 0, true);
        }
        let mut g = Game::new(board.libraries("Swamp", 6).prepare());
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2]);
        resolve(&mut g, &[]);
        for card in 3..3 + held {
            assert_eq!(zone(&g, card), Zone::Graveyard { owner: P0 });
        }
        assert_eq!(in_hand(&g), held as usize);
    }
}

/// Victimize: "Choose two target creature cards in your graveyard.
/// Sacrifice a creature. If you do, return the chosen cards to the
/// battlefield tapped." The chosen cards are the two targets, not the
/// sacrificed creature or an untargeted graveyard card; with no creature to
/// sacrifice, nothing returns.
#[test]
fn victimize_returns_its_targets_only_if_a_creature_was_sacrificed() {
    for fodder in [true, false] {
        let mut board = board(VICTIMIZE)
            .permanent_or_hand("Victimize", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
            .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
            .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 });
        if fodder {
            board = board.permanent_or_hand("Grizzly Bears", 0, 0, false);
        }
        let mut g = Game::new(board.libraries("Swamp", 3).prepare());
        let chosen = [Driver::object(&g, 4), Driver::object(&g, 5)];
        Driver::cast(&mut g, CardId(0));
        let d = Driver::request(&mut g, u64::MAX);
        let answer = d.pick_objects(chosen.to_vec());
        g.respond(d.player, d.id, answer).unwrap();
        Driver::pay(&mut g, &[1, 2, 3]);
        let sacrifice: Vec<_> = if fodder {
            vec![Driver::object(&g, 7)]
        } else {
            vec![]
        };
        resolve(&mut g, &sacrifice);
        assert_eq!(zone(&g, 6), Zone::Graveyard { owner: P0 });
        for card in [4, 5] {
            let object = g.current(Driver::object(&g, card)).unwrap();
            if fodder {
                assert_eq!((object.zone, object.tapped), (Zone::Battlefield, true));
            } else {
                assert_eq!(object.zone, Zone::Graveyard { owner: P0 });
            }
        }
        if fodder {
            assert_eq!(zone(&g, 7), Zone::Graveyard { owner: P0 });
        }
    }
}

/// Heartwarming Redemption gains one life after drawing into an empty
/// hand. Vito's targeted trigger carries that amount through recovery.
#[test]
fn vito_reads_the_life_gain_occurrence_at_resolution() {
    let prepared = boards(&[VITO, HEARTWARMING_REDEMPTION])
        .permanent_or_hand("Vito, Thorn of the Dusk Rose", 0, 0, false)
        .permanent_or_hand("Heartwarming Redemption", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .libraries("Swamp", 6)
        .prepare();
    let mut g = Game::new(prepared);
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    for _ in 0..g.live_players().len() {
        Driver::pass(&mut g);
    }
    let d = Driver::request(&mut g, 1);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    assert_recoverable((&g).into());
    let answer = d.player_targets(vec![P1]);
    g.respond(d.player, d.id, answer).unwrap();
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.reason, Reason::Priority);
    assert!(matches!(&g.top().unwrap().kind, StackKind::Triggered {
        witness: TriggerEventWitness::LifeGained { amount, .. }, ..
    } if *amount == 1.into()));
    assert_recoverable((&g).into());

    resolve(&mut g, &[]);
    assert_eq!(life(&g, 0), (START + 1).into());
    assert_eq!(life(&g, 1), (START - 1).into());
}

fn group_discard_board(board: Board, name: &str, lands: u32, hands: [u32; 4]) -> Board {
    let mut board = board.permanent_or_hand(name, 0, 0, true);
    for _ in 0..lands {
        board = board.permanent_or_hand("Swamp", 0, 0, false);
    }
    for (seat, count) in (0..4).zip(hands) {
        for _ in 0..count {
            board = board.permanent_or_hand("Grizzly Bears", seat, seat, true);
        }
    }
    board.libraries("Swamp", 8)
}

#[test]
fn awaken_counts_each_members_discards_before_creating_their_tokens() {
    let prepared = group_discard_board(
        boards(&[AWAKEN, DOUBLING_SEASON]),
        "Awaken the Erstwhile",
        5,
        [2, 3, 0, 1],
    )
    .permanent_or_hand("Doubling Season", 1, 1, false)
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    resolve(&mut g, &[]);

    for (seat, count) in (0..4).zip([2, 6, 0, 1]) {
        let player = PlayerId(seat);
        assert_eq!(hand(&g, player), 0);
        let tokens = g.state.rules.objects.values().filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == player
                && g.state.rules.cards[&o.id.card].owner == player
                && g.state.rules.tokens.contains_key(&o.id.card)
        });
        assert_eq!(tokens.count(), count, "seat {seat}");
    }
    let action_batches = g
        .trace()
        .batches()
        .filter_map(|batch| {
            let discards = batch
                .occurrences
                .iter()
                .filter(|row| matches!(row.proposed, ProposedEvent::DiscardCard { .. }))
                .count();
            let creates = batch
                .occurrences
                .iter()
                .filter(|row| matches!(row.proposed, ProposedEvent::CreateTokens { .. }))
                .count();
            (discards + creates != 0).then_some((discards, creates))
        })
        .collect::<Vec<_>>();
    assert_eq!(action_batches, [(6, 0), (0, 3)]);
}

#[test]
fn dark_deal_draws_for_each_member_in_apnap_order() {
    let prepared = group_discard_board(board(DARK_DEAL), "Dark Deal", 3, [3, 2, 0, 4]).prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    for _ in 0..g.live_players().len() {
        Driver::pass(&mut g);
    }
    let checkpoint = (0..64)
        .find_map(|_| {
            assert!(matches!(
                g.advance(Budget::new(1)),
                Advance::Suspended { .. }
            ));
            if !(0..4).all(|seat| hand(&g, PlayerId(seat)) == 0) {
                return None;
            }
            let snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
            snapshot["state"]["frames"][1]["task"]["stage"]["results"][0][1]["amount"]
                .is_string()
                .then_some(snapshot)
        })
        .expect("no checkpoint after the discard batch");
    assert_recoverable((&g).into());
    for (remove_result, expected) in [
        (false, "invalid member discard receipts"),
        (true, "missing member discard result"),
    ] {
        let mut forged = checkpoint.clone();
        let results = forged["state"]["frames"][1]["task"]["stage"]["results"]
            .as_array_mut()
            .unwrap();
        if remove_result {
            results.remove(0);
        } else {
            results[0][1]["amount"] = serde_json::to_value(Quantity::from(4)).unwrap();
        }
        forged["state_sha256"] = digest(&forged["state"]).unwrap().into();
        let error = Game::restore(g.prepared.as_ref().clone(), &forged.to_string())
            .err()
            .expect("forged member count restored");
        assert!(error.contains(expected), "{error}");
    }

    let mut departed = g.fork();
    departed.concede(P1).unwrap();
    resolve(&mut departed, &[]);
    assert_eq!(hand(&departed, P1), 0);
    assert_eq!(hand(&departed, PlayerId(3)), 3);
    resolve(&mut g, &[]);

    for (seat, count) in (0..4).zip([2, 1, 0, 3]) {
        assert_eq!(hand(&g, PlayerId(seat)), count);
    }
    let draws = g
        .trace()
        .batches()
        .filter_map(|batch| match batch.cause {
            BatchCause::InstructionDraw { player, .. }
                if batch
                    .occurrences
                    .iter()
                    .any(|row| matches!(row.proposed, ProposedEvent::DrawAttempt { .. })) =>
            {
                Some(player.0)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(draws, [0, 0, 1, 3, 3, 3]);
}

fn enter_and_pass_trigger(g: &mut Game, lands: &[u32]) {
    Driver::cast(g, CardId(0));
    Driver::pay(g, lands);
    for _ in 0..2 * g.live_players().len() {
        Driver::pass(g);
    }
}

/// Plaguecrafter (CR 701.21a, 101.4): the player who controls the
/// planeswalker can sacrifice it, including under a destination redirect.
/// A player who controls only an artifact must instead discard.
#[test]
fn plaguecrafter_reports_the_actual_sacrificing_players() {
    use mtg_contracts::kir::{
        Destination, ReplacementRule, Scope, StaticEffect, StaticRule, ZoneExpr,
    };
    use mtg_contracts::{FunctioningZone, StaticAbility};

    let mut jace = lowered(super::planeswalker::JACE);
    jace.source_labels = None;
    jace.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Any,
        effect: StaticEffect::Rule {
            rule: StaticRule::Replacement {
                effect: ReplacementRule::Move {
                    affects: Scope::Source,
                    from: Some(ZoneExpr::Battlefield),
                    to: ZoneExpr::Graveyards,
                    instead: Destination::Exile,
                },
            },
            condition: None,
        },
    });
    jace.capabilities = jace.requirements();
    let prepared = group_discard_board(
        board_with([lowered(PLAGUECRAFTER), jace]),
        "Plaguecrafter",
        3,
        [1, 1, 1, 1],
    )
    .permanent_or_hand("Jace Beleren", 2, 1, false)
    .permanent_or_hand("Sol Ring", 2, 2, false)
    .prepare();
    let mut g = Game::new(prepared);
    enter_and_pass_trigger(&mut g, &[1, 2, 3]);
    for (seat, card) in [(P0, 0), (P1, 40)] {
        let object = Driver::object(&g, card);
        let pick = Driver::request(&mut g, 1);
        assert_eq!(pick.player, seat);
        assert!(matches!(pick.reason, Reason::ForcedSacrifice { .. }));
        assert_eq!(pick.objects_offered(), [object]);
        assert_eq!(zone(&g, 0), Zone::Battlefield);
        Driver::pick_object(&mut g, object);
    }
    for (seat, card) in [(PlayerId(2), 6), (PlayerId(3), 7)] {
        let pick = Driver::request(&mut g, 1);
        assert_eq!((pick.player, pick.reason), (seat, Reason::ResolveDiscard));
        assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
        assert_eq!(zone(&g, 40), Zone::Exile);
        assert_eq!(zone(&g, 41), Zone::Battlefield);
        assert_recoverable_pending(&g);
        let object = Driver::object(&g, card);
        Driver::pick_object(&mut g, object);
    }
    resolve(&mut g, &[]);
    assert_eq!(
        (0..4)
            .map(|seat| hand(&g, PlayerId(seat)))
            .collect::<Vec<_>>(),
        [1, 1, 0, 0]
    );
}
