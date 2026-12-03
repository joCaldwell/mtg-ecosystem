//! "That many" after a discard counts the cards that instruction actually
//! discarded (CR 608.2c): the count is the immediately preceding
//! instruction's result, never a later or guessed one. A bare
//! mandatory sacrifice followed by "If you do" gates the rest on whether a
//! permanent was sacrificed (CR 608.2c, 701.21a), and "the chosen cards"
//! names the declared targets (CR 115.1, 608.2b). Witnessed from frozen R7-2
//! source; every resolution replays in all trace modes at quanta 1 and
//! u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Amount, CounterKind, Node, SetExpr, Tiers, Verb, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const TOLARIAN_WINDS: &str = r7!("686cce6e-18ec-45b0-8d2e-74fa353a905e");
const FATEFUL_SHOWDOWN: &str = r7!("729b7ce8-7e7f-4db9-b3ce-67aba46a7b0d");
const HEARTWARMING_REDEMPTION: &str = r7!("011af4c1-e8ed-44bf-b7b5-dfdc18524cd0");
const VICTIMIZE: &str = r7!("240e85d3-e495-4877-8609-4b4056c402f7");
const DARK_DEAL: &str = r7!("c527eb80-ccac-40b8-8377-c31121613128");
const DARETTI: &str = r7!("ea9f4de3-fc35-435a-8dff-a5657d14a9bd");
const REVEILLARK: &str = r7!("1be13ede-98f8-497e-800c-03e5802932b3");
const CREMATE: &str =
    include_str!("../../../../tests/fixtures/cards/c6a2e410-b182-48d1-aeb2-bc8de27e9cd2.json");

const SHOCKER: &str = r7!("8981d1d1-e102-4a3d-96ad-3904c83d1611");
const APRIL: &str = r7!("1c371003-e4f0-4d7c-b021-273176772f97");
const VITO: &str = r7!("7336a541-3ae9-4ab2-acb8-f574c0a5b3a9");
const AWAKEN: &str = r7!("06fa6719-aa4f-4857-8029-e42d01232645");
const ARMOR: &str = r7!("e5fa232a-c8f2-4532-88bf-60d1223181b0");
const DOUBLING_SEASON: &str = r7!("01546b7d-a233-4176-8843-d732074dc5b6");
const FAMILIAR: &str = r7!("009e1638-9055-4872-93e1-85841bce4648");
const PLAGUECRAFTER: &str = r7!("2e3ee458-fa3f-4452-ab95-5a7fb5a0483b");
const GRIMNARCH: &str = r7!("4c27b7cd-dcbf-45a7-9e15-a6d8dfd3a087");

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
        .seats(2)
        .seed([23; 32]);
    for seat in 0..2 {
        board = board.life(PlayerId(seat), START.into());
    }
    board
}

fn rejected(card: &str) -> (String, String) {
    match mtg_witness::compile_pinned(card) {
        mtg_compiler::CompileResult::Unsupported { path, reason } => (path, reason),
        other => panic!("expected an explicit rejection: {other:?}"),
    }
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

/// Fateful Showdown: "Fateful Showdown deals damage to any target equal to
/// the number of cards in your hand. Discard all the cards in your hand,
/// then draw that many cards." The damage reads the hand before the
/// discard, and the draw counts the two cards discarded.
#[test]
fn fateful_showdown_draws_the_cards_it_discarded_after_its_damage() {
    let mut board = board(FATEFUL_SHOWDOWN).permanent_or_hand("Fateful Showdown", 0, 0, true);
    for _ in 0..4 {
        board = board.permanent_or_hand("Mountain", 0, 0, false);
    }
    let prepared = board
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .libraries("Swamp", 6)
        .prepare();
    let mut g = Game::new(prepared);
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, u64::MAX);
    let answer = d.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    resolve(&mut g, &[]);
    assert_eq!(life(&g, 1), (START - 2).into());
    for card in [5, 6] {
        assert_eq!(zone(&g, card), Zone::Graveyard { owner: P0 });
    }
    assert_eq!(in_hand(&g), 2);
}

/// Heartwarming Redemption: "Discard all the cards in your hand, then draw
/// that many cards plus one. You gain life equal to the number of cards in
/// your hand." The counted result composes with arithmetic, and the later
/// hand count reads the hand after the draw: three discarded, four drawn,
/// four life.
#[test]
fn heartwarming_redemption_draws_one_more_than_it_discarded_then_gains_the_hand() {
    let prepared = board(HEARTWARMING_REDEMPTION)
        .permanent_or_hand("Heartwarming Redemption", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .libraries("Swamp", 6)
        .prepare();
    let mut g = Game::new(prepared);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    resolve(&mut g, &[]);
    for card in [5, 6, 7] {
        assert_eq!(zone(&g, card), Zone::Graveyard { owner: P0 });
    }
    assert_eq!(in_hand(&g), 4);
    assert_eq!(life(&g, 0), (START + 4).into());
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

/// Reveillark: "When this creature leaves the battlefield, return up to two
/// target creature cards with power 2 or less from your graveyard to the
/// battlefield." Up to two targets may be one (CR 115.1, 601.2c): only the
/// chosen card enters. With two chosen, a target that left the graveyard
/// before resolution is illegal (CR 608.2b) and the other still enters, in
/// the one simultaneous move.
#[test]
fn reveillark_returns_only_its_chosen_legal_targets() {
    for exiled in [false, true] {
        let mut board = boards(&[REVEILLARK, CREMATE])
            .permanent_or_hand("Reveillark", 0, 0, false)
            .permanent_or_hand("Murder", 0, 0, true);
        for _ in 0..3 {
            board = board.permanent_or_hand("Swamp", 0, 0, false);
        }
        let prepared = board
            .permanent_or_hand("Cremate", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
            .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
            .libraries("Island", 3)
            .prepare();
        let mut g = Game::new(prepared);
        Driver::cast(&mut g, CardId(1));
        let picked = Driver::object(&g, 0);
        Driver::pick_object(&mut g, picked);
        Driver::pay(&mut g, &[2, 3, 4]);
        let d = (0..8)
            .map(|_| {
                let d = Driver::request(&mut g, u64::MAX);
                if d.reason == Reason::Priority {
                    g.respond(d.player, d.id, mtg_witness::temporary::pass(&d))
                        .unwrap();
                }
                d
            })
            .find(|d| d.reason != Reason::Priority)
            .expect("no Reveillark targets");
        assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
        let chosen: &[u32] = if exiled { &[7, 8] } else { &[7] };
        assert_recoverable((&g).into());
        let answer = d.pick_objects(
            chosen
                .iter()
                .map(|&card| Driver::object(&g, card))
                .collect(),
        );
        g.respond(d.player, d.id, answer).unwrap();
        if exiled {
            Driver::cast(&mut g, CardId(5));
            let picked = Driver::object(&g, 8);
            Driver::pick_object(&mut g, picked);
            Driver::pay(&mut g, &[6]);
        }
        resolve(&mut g, &[]);
        assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
        let bear = g.current(Driver::object(&g, 7)).unwrap();
        assert_eq!((bear.zone, bear.tapped), (Zone::Battlefield, false));
        let other = if exiled {
            Zone::Exile
        } else {
            Zone::Graveyard { owner: P0 }
        };
        assert_eq!(zone(&g, 8), other);
    }
}

/// Shocker's damaged player draws the actual discard count, even
/// when that differs from the damage (CR 608.2c, 701.9). A private
/// activation lets Shocker deal noncombat damage. Armor prevents one
/// of its three points (CR 120.8).
#[test]
fn shocker_counts_the_damaged_players_discard_instead_of_damage() {
    for held in [0, 1, 3] {
        let mut shocker = lowered(SHOCKER);
        Driver::add_damage_activation(&mut shocker, 3.into());
        let mut b = board_with([shocker, lowered(ARMOR)])
            .permanent_or_hand("Shocker", 0, 0, false)
            .permanent_or_hand("Urza's Armor", 1, 1, false);
        for _ in 0..held {
            b = b.permanent_or_hand("Grizzly Bears", 1, 1, true);
        }
        let mut g = Game::new(b.libraries("Swamp", 6).prepare());
        let source = Driver::object(&g, 0);
        Driver::prepare_damage_activation(
            &mut g,
            source,
            mtg_core::ActivatedAbilityIdentity::Printed { index: 0 },
            DamageRecipient::Player { player: P1 },
        );
        let first = Driver::request(&mut g, 1);
        assert_eq!(first.reason, Reason::Priority);
        assert!(matches!(&g.top().unwrap().kind, StackKind::Triggered {
            witness: TriggerEventWitness::DamageDealt { damage, .. }, ..
        } if damage.amount == 2.into()));
        assert_recoverable((&g).into());

        for _ in 0..g.live_players().len() {
            Driver::pass(&mut g);
        }
        if held > 0 {
            // At quantum one, the joined draw is still pending after the
            // discard has committed. Replay from this exact boundary.
            for _ in 0..64 {
                let advance = g.advance(Budget::new(1));
                if zone(&g, 2) == (Zone::Graveyard { owner: P1 }) && hand(&g, P1) == 0 {
                    assert!(
                        matches!(advance, Advance::Suspended { .. }),
                        "{advance:?}, held {held}, hand {}, stack {:?}",
                        hand(&g, P1),
                        g.top().ok().map(|entry| &entry.kind)
                    );
                    assert_recoverable((&g).into());
                    break;
                }
                assert!(matches!(advance, Advance::Suspended { .. }), "{advance:?}");
            }
            assert_eq!(hand(&g, P1), 0);
        }
        resolve(&mut g, &[]);
        assert_eq!(life(&g, 1), (START - 2).into());
        for card in 2..2 + held {
            assert_eq!(zone(&g, card), Zone::Graveyard { owner: P1 });
        }
        assert_eq!(hand(&g, P1), held as usize);
        assert_eq!(hand(&g, P0), 0);
    }
}

/// April draws the damage that got through prevention. The mandatory
/// discard happens after that draw and may discard the drawn card.
#[test]
fn april_draws_the_committed_combat_damage_then_discards() {
    let prepared = boards(&[APRIL, ARMOR])
        .step(TurnStep::BeginningCombat)
        .permanent_or_hand("April, Reporter of the Weird", 0, 0, false)
        .permanent_or_hand("Urza's Armor", 1, 1, false)
        .libraries("Swamp", 6)
        .prepare();
    let mut g = Game::new(prepared);
    resolve_april_combat(&mut g, 1);
}

/// Checked synthetic continuation for the compiler's repeated-mention
/// proof. The first reader places four counters after replacement, but
/// the second still draws the two cards measured by the trigger.
#[test]
fn the_second_event_read_is_independent_of_a_replaced_counter_count() {
    let mut april = lowered(APRIL);
    let program = &mut april.triggered[0].program;
    let draw = &program.instructions[0];
    let Some(Verb::Draw { amount, .. }) = draw.verb() else {
        panic!("expected the compiled event draw");
    };
    program.instructions.insert(
        0,
        Instruction::act(
            Verb::PutCounters {
                on: SetExpr::source(),
                counter: CounterKind::PlusOnePlusOne,
                amount: amount.clone(),
            },
            draw.source_block(),
        ),
    );
    april.source_labels = None;
    april.capabilities = april.requirements();
    let prepared = board_with([april, lowered(DOUBLING_SEASON)])
        .step(TurnStep::BeginningCombat)
        .permanent_or_hand("April, Reporter of the Weird", 0, 0, false)
        .permanent_or_hand("Doubling Season", 0, 0, false)
        .libraries("Swamp", 6)
        .prepare();
    let mut g = Game::new(prepared);
    resolve_april_combat(&mut g, 2);
    let april = Driver::object(&g, 0);
    assert_eq!(g.current(april).unwrap().plus_one_counters, 4.into());
}

fn resolve_april_combat(g: &mut Game, dealt: i64) {
    let april = Driver::object(g, 0);
    let mut discarded = false;
    for _ in 0..48 {
        let d = Driver::request(g, 1);
        let answer = match d.reason {
            Reason::Attackers => d.attack(vec![(april, P1)]),
            Reason::Blockers => d.block(vec![]),
            Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => {
                checked(g);
                assert_recoverable((&*g).into());
                assert_eq!(life(g, 1), (START - dealt).into());
                assert_eq!(hand(g, P0), dealt as usize - 1);
                assert!(discarded);
                return;
            }
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Discard | Reason::ResolveDiscard => {
                assert!(!discarded);
                discarded = true;
                assert_eq!(d.player, P0);
                assert_eq!(hand(g, P0), dealt as usize);
                assert_eq!(d.candidates.len(), dealt as usize);
                assert_recoverable((&*g).into());
                d.pick_one(&d.candidates[0]).unwrap()
            }
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("combat did not finish");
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
    let mut board = board.seats(4).permanent_or_hand(name, 0, 0, true);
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

/// Exercise the same member-scoped producer with a private choice
/// (CR 101.4a, 608.2e). Awaken's printed all-hand discard needs no pick.
#[test]
fn member_discard_choices_stay_private_through_recovery() {
    let mut awaken = lowered(AWAKEN);
    let [
        Instruction::Kernel {
            node: Node::ForEach { body, .. },
            ..
        },
    ] = awaken.spell.as_mut().unwrap().instructions.as_mut_slice()
    else {
        panic!("expected a member-scoped sequence");
    };
    let Node::Seq(actions) = &mut **body else {
        panic!("expected a sequence");
    };
    let Node::Do(Verb::Discard { amount, .. }) = &mut actions[0] else {
        panic!("expected discard");
    };
    *amount = Some(Amount::fixed(1));
    awaken.capabilities = awaken.requirements();
    let prepared = group_discard_board(
        board_with([awaken]),
        "Awaken the Erstwhile",
        5,
        [2, 2, 0, 1],
    )
    .prepare();
    let mut left = Game::new(prepared);
    Driver::cast(&mut left, CardId(0));
    Driver::pay(&mut left, &[1, 2, 3, 4, 5]);
    for _ in 0..left.live_players().len() {
        Driver::pass(&mut left);
    }
    let pick = Driver::request(&mut left, 1);
    assert_eq!((pick.player, pick.reason), (P0, Reason::ResolveDiscard));
    let mut right = left.fork();
    let answer = |g: &mut Game, card| Driver::pick_object(g, Driver::object(g, card));
    answer(&mut left, 6);
    answer(&mut right, 7);
    let pending_left = Driver::request(&mut left, 1);
    let pending_right = Driver::request(&mut right, 1);
    for d in [pending_left, pending_right] {
        assert_eq!((d.player, d.reason), (P1, Reason::ResolveDiscard));
    }
    let observe = |g: &Game, seat| {
        let QueryResult::Complete(QueryValue::Observation(view)) =
            g.observe(PlayerId(seat), Budget::unlimited())
        else {
            panic!("missing observation");
        };
        view
    };
    for seat in [1, 2, 3] {
        assert_eq!(observe(&left, seat), observe(&right, seat));
    }
    for (g, first) in [(&mut left, 6), (&mut right, 7)] {
        assert_eq!(zone(g, first), Zone::Hand { owner: P0 });
        assert_eq!(zone(g, 8), Zone::Hand { owner: P1 });
        assert_recoverable((&*g).into());
        answer(g, 8);
        let pick = Driver::request(g, 1);
        assert_eq!(
            (pick.player, pick.reason),
            (PlayerId(3), Reason::ResolveDiscard)
        );
        assert_eq!(zone(g, first), Zone::Hand { owner: P0 });
        assert_eq!(zone(g, 8), Zone::Hand { owner: P1 });
        answer(g, 10);
        resolve(g, &[]);
        assert_eq!(zone(g, first), Zone::Graveyard { owner: P0 });
        assert_eq!(zone(g, 8), Zone::Graveyard { owner: P1 });
        assert_eq!(zone(g, 10), Zone::Graveyard { owner: PlayerId(3) });
        assert_eq!(g.state.rules.tokens.len(), 3);
    }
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

#[test]
fn up_to_discard_stays_a_located_rejection() {
    assert_eq!(
        rejected(DARETTI),
        (
            "account".to_owned(),
            "account:printed:count:/effects/0/steps/0".to_owned()
        ),
    );
}

fn enter_and_pass_trigger(g: &mut Game, lands: &[u32]) {
    Driver::cast(g, CardId(0));
    Driver::pay(g, lands);
    for _ in 0..2 * g.live_players().len() {
        Driver::pass(g);
    }
}

/// Refurbished Familiar. Hidden choices remain private until the common
/// discard round commits (CR 101.4a, 608.2e). Only then can the next
/// instruction count the live opponents who could not discard (CR 609.3).
#[test]
fn familiar_counts_only_opponents_unable_to_discard() {
    let start = |hands| {
        let prepared =
            group_discard_board(board(FAMILIAR), "Refurbished Familiar", 4, hands).prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        enter_and_pass_trigger(&mut g, &[1, 2, 3, 4]);
        g
    };
    let mut empty = start([0, 0, 0, 0]);
    resolve(&mut empty, &[]);
    assert_eq!(in_hand(&empty), 3);

    let mut able = start([0, 1, 1, 1]);
    for (seat, card) in (1..4).zip(5..8) {
        let pick = Driver::request(&mut able, 1);
        assert_eq!(
            (pick.player, pick.reason),
            (PlayerId(seat), Reason::ResolveDiscard)
        );
        let object = Driver::object(&able, card);
        Driver::pick_object(&mut able, object);
    }
    resolve(&mut able, &[]);
    assert_eq!(in_hand(&able), 0);

    let mut left = start([0, 2, 0, 2]);
    let first = Driver::request(&mut left, 1);
    assert_eq!((first.player, first.reason), (P1, Reason::ResolveDiscard));
    let mut right = left.fork();
    for (g, card) in [(&mut left, 5), (&mut right, 6)] {
        let object = Driver::object(g, card);
        Driver::pick_object(g, object);
        let pending = Driver::request(g, 1);
        assert_eq!(
            (pending.player, pending.reason),
            (PlayerId(3), Reason::ResolveDiscard)
        );
        assert_eq!(zone(g, card), Zone::Hand { owner: P1 });
        assert_recoverable_pending(g);
    }
    for seat in [P0, PlayerId(2), PlayerId(3)] {
        let observed = |g: &Game| {
            let QueryResult::Complete(QueryValue::Observation(view)) =
                g.observe(seat, Budget::unlimited())
            else {
                panic!("missing observation");
            };
            view
        };
        assert_eq!(observed(&left), observed(&right));
    }
    for (g, card) in [(&mut left, 5), (&mut right, 6)] {
        let second = Driver::object(g, 7);
        Driver::pick_object(g, second);
        let checkpoint = (0..32)
            .find_map(|_| {
                assert!(matches!(
                    g.advance(Budget::new(1)),
                    Advance::Suspended { .. }
                ));
                let snapshot: serde_json::Value =
                    serde_json::from_str(&g.snapshot().unwrap()).unwrap();
                snapshot["state"]["frames"][1]["task"]["stage"]["results"][0][1]["players"]
                    .is_array()
                    .then_some(snapshot)
            })
            .expect("no checkpoint between the discard and the draw");
        assert_eq!(zone(g, card), Zone::Graveyard { owner: P1 });
        assert_eq!(zone(g, 7), Zone::Graveyard { owner: PlayerId(3) });
        assert_eq!(in_hand(g), 0);
        assert_recoverable((&*g).into());
        for (remove_result, expected) in [
            (false, "invalid reported player receipts"),
            (true, "missing settled group movement result"),
        ] {
            let mut forged = checkpoint.clone();
            let results = forged["state"]["frames"][1]["task"]["stage"]["results"]
                .as_array_mut()
                .unwrap();
            if remove_result {
                results.clear();
            } else {
                results[0][1]["players"][0] = serde_json::json!(2);
            }
            forged["state_sha256"] = digest(&forged["state"]).unwrap().into();
            let error = Game::restore(g.prepared.as_ref().clone(), &forged.to_string())
                .err()
                .expect("forged player projection restored");
            assert!(error.contains(expected), "{error}");
        }
        let mut departed = g.fork();
        departed.concede(PlayerId(2)).unwrap();
        resolve(&mut departed, &[]);
        assert_eq!(in_hand(&departed), 0);
        resolve(g, &[]);
        assert_eq!(in_hand(g), 1);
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

#[test]
fn per_opponent_life_gain_stays_a_located_rejection() {
    let (path, reason) = rejected(GRIMNARCH);
    assert!(!path.is_empty());
    assert!(
        reason.contains("for_each_body") && reason.contains("gain-life"),
        "{reason}"
    );
}
