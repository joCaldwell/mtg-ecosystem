//! Amounts counting the players who pass a test or who drew in a linked
//! draw (CR 102.3, 121.1, 608.2h), and "for each [object], create a token"
//! read once as the token count (CR 608.2f, 608.2h), from frozen R7-2
//! source. Every finished resolution replays in all trace modes at quanta 1
//! and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../tests/fixtures/phase1-r7/",
            "27397f31e793801f18cf4354e1a0aca53d75aaa8ffaa7bd9c635b104cb9ab3f8/",
            $id,
            ".json"
        ))
    };
}

const VOICE_OF_MANY: &str = r7!("9b40faad-1b96-4461-89d8-9a207b58e832");
const WOLFCALLERS_HOWL: &str = r7!("e4383685-04e2-4516-b089-863c8d309250");
const CUT_A_DEAL: &str = r7!("8b5cffd5-5db3-4151-9275-d91387554412");
const BRASS_BOUNTY: &str = r7!("63b0538e-aa94-4e23-adf1-704cbf5bc3e5");
const MOOGLES_VALOR: &str = r7!("9627ed9a-5ade-412d-bf8d-f0705b1c9405");
const CULMINATION: &str = r7!("d4e124af-d335-4c42-b60a-fe578f69f7ed");
const SPINESPLITTER: &str = r7!("f4964f74-07c0-4edc-984d-57722fb16961");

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
        .seats(4)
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
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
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

fn permanents(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && o.controller == P0)
        .count()
}

/// Pass every decision until P0's precombat main phase of its next turn,
/// then prove replay from the journal.
fn next_own_turn(g: &mut Game) {
    let start = g.state.rules.turn.number;
    for _ in 0..800 {
        let d = Driver::request(g, u64::MAX);
        let rules = &g.state.rules;
        if rules.turn.number > start
            && rules.turn_owner == P0
            && rules.turn.step == TurnStep::PrecombatMain
            && d.reason == Reason::Priority
            && d.player == P0
            && rules.stack.is_empty()
        {
            checked(g);
            assert_recoverable((&*g).into());
            return;
        }
        let answer = match &d.reason {
            Reason::Attackers => d.attack(vec![]),
            _ => mtg_witness::temporary::pass(&d),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("P0's next turn not reached");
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

/// Wolfcaller's Howl counts the opponents with four or more cards in hand
/// at the beginning of its controller's upkeep (CR 503.1a).
#[test]
fn wolfcallers_howl_counts_opponents_by_hand_size() {
    for (second, wolves) in [(2, 1), (3, 2)] {
        // Each opponent draws once before P0's next upkeep (CR 504.1); the
        // third starts with an empty hand.
        let mut b = board().permanent_or_hand("Wolfcaller's Howl", 0, 0, false);
        for (seat, count) in [(1, 3), (2, second)] {
            for _ in 0..count {
                b = b.permanent_or_hand("Island", seat, seat, true);
            }
        }
        let mut g = Game::new(b.libraries("Island", 6).prepare());
        let before = permanents(&g);
        next_own_turn(&mut g);
        assert_eq!(permanents(&g), before + wolves);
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
        let mut g = Game::new(b.prepare());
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

/// Brass's Bounty and Moogles' Valor create one token for each object the
/// count describes, read once as the spell resolves; an opponent's objects
/// are not counted (CR 608.2h).
#[test]
fn for_each_object_creates_that_many_tokens() {
    for (spell, land, cost, counted) in [
        ("Brass's Bounty", "Mountain", 7usize, None),
        ("Moogles' Valor", "Plains", 5, Some("Grizzly Bears")),
    ] {
        let mut b = lands(board().permanent_or_hand(spell, 0, 0, true), land, cost)
            .permanent_or_hand(land, 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false);
        if let Some(creature) = counted {
            b = b
                .permanent_or_hand(creature, 0, 0, false)
                .permanent_or_hand(creature, 0, 0, false);
        }
        let mut g = Game::new(b.libraries("Island", 4).prepare());
        let before = permanents(&g);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &(1..=cost as u32).collect::<Vec<_>>());
        settle(&mut g);
        let tokens = if counted.is_some() { 2 } else { cost };
        assert_eq!(permanents(&g), before + tokens, "{spell}");
    }
}

/// Negative neighbours: a for-each body other than token creation, and a
/// player test over damage history, reject at a located boundary.
#[test]
fn other_bodies_and_player_tests_reject() {
    for (raw, why) in [
        (CULMINATION, "operand:for_each_body:draw"),
        (SPINESPLITTER, "operand:player_count:filter:damageHistory"),
    ] {
        let mtg_compiler::CompileResult::Unsupported { reason, .. } =
            mtg_witness::compile_pinned(raw)
        else {
            panic!("{why}: must reject");
        };
        assert_eq!(reason, why);
    }
}
