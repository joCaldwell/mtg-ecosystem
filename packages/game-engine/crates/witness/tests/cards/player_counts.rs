//! Amounts counting the players who pass a test or who drew in a linked
//! draw (CR 102.3, 121.1, 608.2h), and "for each [object], create a token"
//! read once as the token count (CR 608.2f, 608.2h), from frozen R7-2
//! source. Every finished resolution replays in all trace modes at quanta 1
//! and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const VOICE_OF_MANY: &str = r7!("9b40faad-1b96-4461-89d8-9a207b58e832");
const WOLFCALLERS_HOWL: &str = r7!("e4383685-04e2-4516-b089-863c8d309250");
const CUT_A_DEAL: &str = r7!("8b5cffd5-5db3-4151-9275-d91387554412");
const BRASS_BOUNTY: &str = r7!("63b0538e-aa94-4e23-adf1-704cbf5bc3e5");
const MOOGLES_VALOR: &str = r7!("9627ed9a-5ade-412d-bf8d-f0705b1c9405");

const SECRET_RENDEZVOUS: &str = r7!("34b90d3e-f48c-41ff-b3e4-5cab7a9cd597");
const FARSIGHT_ADEPT: &str = r7!("72b10cba-0f46-4b99-9634-e7173ac4c259");
const OATH_OF_THE_GREY_HOST: &str = r7!("228fe7f0-54ad-411b-bedb-65a1bc2a099b");

const P0: PlayerId = PlayerId(0);

/// Four seats, each with a library from `libraries` (CR 103.1).
fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        VOICE_OF_MANY,
        WOLFCALLERS_HOWL,
        CUT_A_DEAL,
        BRASS_BOUNTY,
        MOOGLES_VALOR,
        SECRET_RENDEZVOUS,
        FARSIGHT_ADEPT,
        OATH_OF_THE_GREY_HOST,
    ] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("count witness failed to lower: {result:?}");
        };
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "player-counts")
        .step(TurnStep::PrecombatMain)
        .seed([17; 32])
}

fn lands(mut board: Board, name: &str, count: usize) -> Board {
    for _ in 0..count {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    board
}

/// State validation and an exact snapshot round trip.
fn checked(g: &Game) {
    assert_restorable(g);
}

/// Resolve to an empty stack, then prove replay from the journal.
fn settle(g: &mut Game) {
    for _ in 0..24 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            checked(g);
            assert_recoverable((&*g).into());
            return;
        }
        Driver::pass(g);
    }
    panic!("no empty-stack priority");
}

fn hand_size(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone
                == Zone::Hand {
                    owner: PlayerId(seat),
                }
        })
        .count()
}

/// Voice of Many draws for each opponent who controls fewer creatures than
/// its controller as the trigger resolves, itself included (CR 608.2h).
/// Opponents control zero, one and two creatures.
#[test]
fn voice_of_many_counts_opponents_with_fewer_creatures() {
    for (with_bears, draws) in [(false, 1), (true, 2)] {
        // Cards: 0 Voice of Many, 1-4 Forest, 5 P2's and 6-7 P3's Grizzly
        // Bears, then P0's Grizzly Bears when present.
        let mut b = lands(
            board().permanent_or_hand("Voice of Many", 0, 0, true),
            "Forest",
            4,
        )
        .permanent_or_hand("Grizzly Bears", 2, 2, false)
        .permanent_or_hand("Grizzly Bears", 3, 3, false)
        .permanent_or_hand("Grizzly Bears", 3, 3, false);
        if with_bears {
            b = b.permanent_or_hand("Grizzly Bears", 0, 0, false);
        }
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        let hand = hand_size(&g, 0);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        settle(&mut g);
        assert_eq!(hand_size(&g, 0), hand - 1 + draws);
    }
}

/// Cut a Deal: each opponent draws, then its controller draws for each
/// opponent who drew a card this way; one with an empty library did not
/// (CR 121.1, 121.3).
#[test]
fn cut_a_deal_counts_the_opponents_who_drew() {
    for (empty, draws) in [(false, 3), (true, 2)] {
        // Cards: 0 Cut a Deal, 1-3 Plains, then the libraries; P3's is
        // empty in the second case.
        let mut b = lands(
            board().permanent_or_hand("Cut a Deal", 0, 0, true),
            "Plains",
            3,
        );
        for seat in 0..4 {
            if !(empty && seat == 3) {
                for _ in 0..3 {
                    b = b.library_card("Island", seat);
                }
            }
        }
        let mut g = Game::new(b.empty_libraries().prepare());
        let hands: Vec<_> = (0..4).map(|seat| hand_size(&g, seat)).collect();
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        settle(&mut g);
        assert_eq!(hand_size(&g, 0), hands[0] - 1 + draws);
        assert_eq!(hand_size(&g, 1), hands[1] + 1);
        assert_eq!(hand_size(&g, 2), hands[2] + 1);
        assert_eq!(hand_size(&g, 3), hands[3] + usize::from(!empty));
    }
}

fn pick_player(g: &mut Game, player: PlayerId) {
    let decision = Driver::request(g, 1);
    assert!(
        matches!(decision.reason, Reason::Targets { .. }),
        "{decision:?}"
    );
    let answer = decision.pick_one(&Candidate::Player { player }).unwrap();
    g.respond(decision.player, decision.id, answer).unwrap();
}

/// CR 121.2c, 603.3d, 608.2b: a spell and an entry trigger both produce the
/// listed group. Only the effect controller and the announced opponent
/// draw, with the active player drawing their whole allocation first.
#[test]
fn listed_players_draw_in_apnap_order() {
    for (name, draws) in [("Secret Rendezvous", 3), ("Farsight Adept", 1)] {
        let mut g = Game::with_trace(
            lands(board().permanent_or_hand(name, 0, 0, true), "Plains", 3)
                .libraries("Island", 5)
                .prepare(),
            TraceMode::Detailed,
        );
        Driver::cast(&mut g, CardId(0));
        if draws == 3 {
            pick_player(&mut g, PlayerId(2));
        }
        Driver::pay(&mut g, &[1, 2, 3]);
        if draws == 1 {
            choose_trigger_target(&mut g, PlayerId(2));
        }
        settle(&mut g);
        let attempts: Vec<_> = g
            .trace()
            .occurrences()
            .filter_map(|row| match row.proposed {
                ProposedEvent::DrawAttempt { player, .. } => Some(player),
                _ => None,
            })
            .collect();
        let mut expected = vec![P0; draws];
        expected.extend(vec![PlayerId(2); draws]);
        assert_eq!(attempts, expected, "{name}");
        assert_eq!((hand_size(&g, 1), hand_size(&g, 3)), (0, 0));
    }
}

/// CR 111.2, 608.2f, 715.2a: Chapter I creates one Food for each of its
/// two distinct players, in the same batch.
#[test]
fn oath_of_the_grey_host_creates_two_foods_together() {
    let mut g = Game::with_trace(
        lands(
            board().permanent_or_hand("Oath of the Grey Host", 0, 0, true),
            "Swamp",
            4,
        )
        .libraries("Island", 5)
        .prepare(),
        TraceMode::Detailed,
    );
    let opponent = PlayerId(2);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    choose_trigger_target(&mut g, opponent);
    settle(&mut g);
    assert_food_batch(&g, &[P0, opponent]);
}

fn choose_trigger_target(g: &mut Game, player: PlayerId) {
    for _ in 0..12 {
        let d = Driver::request(g, 1);
        if matches!(d.reason, Reason::Targets { .. }) {
            pick_player(g, player);
            return;
        }
        Driver::pass(g);
    }
    panic!("trigger did not request a target");
}

fn assert_food_batch(g: &Game, expected: &[PlayerId]) {
    let mut batches = g.trace().batches().filter(|batch| {
        batch
            .occurrences
            .iter()
            .any(|row| row.actual.creation.is_some())
    });
    if expected.is_empty() {
        assert!(batches.next().is_none());
        return;
    }
    let batch = batches.next().unwrap();
    assert!(batches.next().is_none());
    if expected.len() == 2 {
        assert!(matches!(batch.group, EventGroup::Simultaneous { .. }));
    }
    assert_eq!(batch.occurrences.len(), expected.len());
    for (index, (event, &creator)) in batch.occurrences.iter().zip(expected).enumerate() {
        if batch.occurrences.len() > 1 {
            assert_eq!(event.id.path, [index as u32]);
        }
        let creation = event.actual.creation.as_ref().unwrap();
        assert_eq!(creation.controller, creator);
        assert_eq!(creation.predefined, Some(PredefinedToken::Food));
        let [id] = creation.objects.as_slice() else {
            panic!("{creation:?}")
        };
        let token = g.current(*id).unwrap();
        assert_eq!(g.state.rules.cards[&id.card].owner, creator);
        assert_eq!(token.controller, creator);
        assert_eq!(
            g.copiable_definition(*id).unwrap().characteristics.kind,
            CardKind::Artifact
        );
    }
}
