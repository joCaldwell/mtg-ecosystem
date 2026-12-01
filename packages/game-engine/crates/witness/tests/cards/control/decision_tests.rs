//! CAP-10 1b: another player's decision, read by "if that player doesn't"
//! or "if they do" (CR 118.12, 608.2c-d), witnessed from frozen source.
//! The decider is the subject the condition names; a target decider that
//! left before resolution makes the spell not resolve, so nothing reads a
//! decision (CR 608.2b), while one that leaves at the question records
//! that they could not (CR 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Tiers, definition_tiers};

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "Target opponent may have Risk Factor deal 4 damage to them. If that
/// player doesn't, you draw three cards."
const RISK_FACTOR: &str = fixture!("7f61a2a6-2fe2-48ec-8e2e-74d147be0a0a");
/// "Counter target spell unless its controller pays {2}. If they do,
/// surveil 2."
const DONT_MAKE_A_SOUND: &str = fixture!("f28a373b-4a8d-40a5-ace1-3bbd8489ad36");

const LIFE: i64 = 20;

/// Cards are numbered in order: `(name, controller, in hand)`.
fn prepared(cards: &[(&str, u8, bool)]) -> Prepared {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for card in [RISK_FACTOR, DONT_MAKE_A_SOUND] {
        let result = mtg_witness::compile_pinned(card);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("decision witness failed to lower: {result:?}");
        };
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board = Board::new(catalog, "decision-witness").step(TurnStep::PrecombatMain);
    for seat in 0..4 {
        board = board.life(PlayerId(seat), LIFE.into());
    }
    for (name, seat, hand) in cards {
        board = board.permanent_or_hand(name, *seat, *seat, *hand);
    }
    board.libraries("Swamp", 6).prepare()
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
}

fn hand(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone
                == (Zone::Hand {
                    owner: PlayerId(seat),
                })
        })
        .count()
}

fn life(g: &Game, seat: u8) -> Quantity {
    g.state.rules.players[usize::from(seat)].life.clone()
}

fn pass(g: &mut Game) {
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.reason, Reason::Priority, "{d:?}");
    let pass = d
        .pick_one(&Candidate::Action {
            action: Action::Pass,
        })
        .unwrap();
    g.respond(d.player, d.id, pass).unwrap();
}

/// Pass priority until the next decision that is not priority; `None` once
/// the stack is empty.
fn next_choice(g: &mut Game) -> Option<Decision<Rules>> {
    for _ in 0..16 {
        let d = Driver::request(g, u64::MAX);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() {
            checked(g);
            return None;
        }
        pass(g);
    }
    panic!("no boundary within 16 priority passes")
}

/// `player`'s optional question is pending; answer it.
fn choose(g: &mut Game, player: u8, accept: bool) {
    let d = next_choice(g).expect("an optional question");
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(player), &Reason::OptionalEffect),
        "{d:?}"
    );
    checked(g);
    assert_recoverable((&*g).into());
    let flag = if accept { Flag::Accept } else { Flag::Decline };
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag { flag }).unwrap(),
    )
    .unwrap();
}

/// Seat 0 casts Risk Factor (card 0) at seat 1 with its Mountains (1-3).
fn cast_risk_factor(g: &mut Game) {
    Driver::cast(g, CardId(0));
    mtg_witness::equipped::pay_to_priority(
        g,
        u64::MAX,
        vec![TargetEntity::Player {
            player: PlayerId(1),
        }],
    );
}

fn risk_factor_board() -> Prepared {
    prepared(&[
        ("Risk Factor", 0, true),
        ("Mountain", 0, false),
        ("Mountain", 0, false),
        ("Mountain", 0, false),
    ])
}

/// The target opponent decides (CR 608.2d): accepting takes 4 damage and
/// draws nothing; declining draws three.
#[test]
fn risk_factor_asks_its_target_opponent_and_draws_only_if_they_decline() {
    for accept in [true, false] {
        let mut g = Game::new(risk_factor_board());
        cast_risk_factor(&mut g);
        choose(&mut g, 1, accept);
        assert!(next_choice(&mut g).is_none());
        let (damage, drawn) = if accept { (4, 0) } else { (0, 3) };
        assert_eq!(life(&g, 1), Quantity::from(LIFE - damage));
        assert_eq!(hand(&g, 0), drawn);
        assert_recoverable((&g).into());
    }
}

/// CR 608.2b: the chooser is the spell's only target; once they have left,
/// the spell doesn't resolve, so no decision is made or read and nothing
/// is drawn.
#[test]
fn risk_factor_with_its_departed_target_does_not_resolve() {
    let mut g = Game::new(risk_factor_board());
    cast_risk_factor(&mut g);
    g.concede(PlayerId(1)).unwrap();
    assert!(next_choice(&mut g).is_none());
    assert_eq!(hand(&g, 0), 0);
    assert!(g.trace().diagnostics().any(|event| matches!(
        event,
        Event::SpellCompleted {
            resolved: false,
            ..
        }
    )));
    assert_recoverable((&g).into());
}

/// CR 800.4a, 118.12: a chooser who leaves while their question is pending
/// could not decide, and a player who can't also doesn't: you draw three.
#[test]
fn risk_factor_whose_chooser_leaves_at_the_question_draws() {
    let mut g = Game::new(risk_factor_board());
    cast_risk_factor(&mut g);
    let d = next_choice(&mut g).expect("the optional question");
    assert_eq!((d.player, d.reason), (PlayerId(1), Reason::OptionalEffect));
    g.concede(PlayerId(1)).unwrap();
    g.validate_state().unwrap();
    assert!(next_choice(&mut g).is_none());
    assert_eq!(hand(&g, 0), 3);
    assert_recoverable((&g).into());
}

/// Seat 0 casts Grizzly Bears; seat 1 answers with Don't Make a Sound.
/// Seat 0, the countered spell's controller, decides whether to pay {2}
/// (CR 118.12a); only if they do does seat 1 surveil, and the Bears
/// resolve.
#[test]
fn dont_make_a_sound_surveils_only_if_the_spells_controller_pays() {
    for pay in [true, false] {
        let mut g = Game::new(prepared(&[
            ("Grizzly Bears", 0, true),
            ("Don't Make a Sound", 1, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 1, false),
            ("Island", 1, false),
        ]));
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[2, 3]);
        let bears = g.state.rules.stack[0].id;
        pass(&mut g);
        Driver::cast(&mut g, CardId(1));
        let d = Driver::request(&mut g, u64::MAX);
        let target = d.pick_one(&Candidate::Stack { stack: bears }).unwrap();
        g.respond(d.player, d.id, target).unwrap();
        Driver::pay(&mut g, &[6, 7]);
        choose(&mut g, 0, pay);
        if pay {
            Driver::pay(&mut g, &[4, 5]);
        }
        let mut surveilled = false;
        while let Some(d) = next_choice(&mut g) {
            checked(&g);
            assert_eq!(d.player, PlayerId(1), "{d:?}");
            surveilled = true;
            let answer = d.pick_objects(d.objects_offered());
            g.respond(d.player, d.id, answer).unwrap();
        }
        assert_eq!(surveilled, pay);
        let resolved = g.zone(Driver::object(&g, 0)).unwrap() == Zone::Battlefield;
        assert_eq!(resolved, pay);
        assert_recoverable((&g).into());
    }
}
