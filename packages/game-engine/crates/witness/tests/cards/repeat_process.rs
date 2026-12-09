//! CR 608.2c: "repeat this process" from exact current-cut source on private
//! boards. Primal Surge repeats while its controller puts each exiled
//! permanent card onto the battlefield; Zimone and Dina repeats once while
//! its controller controls eight or more lands. Force Away witnesses the
//! "if you do" read of a decision made inside a condition, which Zimone and
//! Dina's lowering generalized. Every board is checked for
//! state validity, an exact snapshot round trip and journal recovery.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record;
const PRIMAL_SURGE: &str = record!("44b12ccc-81cb-4ec1-891e-4bf706e53aa4");
const ZIMONE_AND_DINA: &str = record!("5bc66b18-22ac-4138-b527-fa711116e298");
const FORCE_AWAY: &str = record!("4770ec88-bc7b-457e-8f67-ae46e2cf4caa");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

/// The witness catalog with both consumers lowered from pinned source.
fn board(step: TurnStep) -> Board {
    let catalog = mtg_witness::catalog(&[PRIMAL_SURGE, ZIMONE_AND_DINA, FORCE_AWAY]);
    Board::new(catalog, "repeat-process").step(step)
}

/// Pass priority and answer each resolution decision with `answer` until
/// priority returns on an empty stack. Returns the decisions asked.
fn settle(
    g: &mut Game,
    quantum: u64,
    mut answer: impl FnMut(&Decision<Rules>) -> Answer,
) -> Vec<Reason<Rules>> {
    let mut asked = vec![];
    for _ in 0..256 {
        let d = Driver::request(g, quantum);
        match d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => return asked,
            Reason::Priority => Driver::pass(g),
            _ => {
                let response = answer(&d);
                asked.push(d.reason.clone());
                g.reply(&d, response);
            }
        }
    }
    panic!("no empty-stack priority");
}

/// Primal Surge (0) in seat 0's hand with ten Forests (1-10); `library`
/// is seat 0's library from the top, from card 11.
fn surge(library: &[&str], mode: TraceMode) -> Game {
    let mut board = board(TurnStep::PrecombatMain)
        .hand(0, "Primal Surge")
        .battlefield_n(0, "Forest", 10);
    for name in library {
        board = board.library_card(name, 0);
    }
    let prepared = board.library_card("Island", 1).empty_libraries().prepare();
    let mut g = Game::with_trace(prepared, mode);
    g.play_spell(0)
        .pay(&(1..=10).collect::<Vec<_>>())
        .to_priority();
    g
}

const SURGE_LIBRARY: [&str; 6] = [
    "Sol Ring",
    "Glorious Anthem",
    "Grizzly Bears",
    "Forest",
    "Lightning Bolt",
    "Island",
];

/// Accept the first `accepts` offers, then decline.
fn accepting(accepts: usize) -> impl FnMut(&Decision<Rules>) -> Answer {
    let mut offers = 0;
    move |d| {
        assert_eq!((d.player, &d.reason), (P0, &Reason::OptionalEffect));
        offers += 1;
        let flag = if offers <= accepts {
            Flag::Accept
        } else {
            Flag::Decline
        };
        d.pick_one(&Candidate::Flag { flag }).unwrap()
    }
}

/// CR 608.2c: each pass exiles the top card; while it is a permanent card
/// that its controller puts onto the battlefield, the process repeats. An
/// artifact, an enchantment, a creature and a land each enter; the first
/// nonpermanent card stays exiled with no offer, and the cards below it
/// stay in the library.
#[test]
fn primal_surge_repeats_while_each_permanent_card_enters() {
    let mut g = surge(&SURGE_LIBRARY, TraceMode::Detailed);
    let asked = settle(&mut g, u64::MAX, accepting(usize::MAX));
    assert_eq!(asked.len(), 4);
    for card in 11..=14 {
        assert_eq!(g.card_zone(card).unwrap(), Zone::Battlefield, "{card}");
    }
    assert_eq!(g.card_zone(15).unwrap(), Zone::Exile);
    assert_eq!(g.card_zone(16).unwrap(), Zone::Library { owner: P0 });
    assert_eq!(g.card_zone(0).unwrap(), Zone::Graveyard { owner: P0 });
    g.checked_recoverable();
}

/// Zimone and Dina (0) and Grizzly Bears (1) on seat 0's battlefield with
/// `lands` Forests (2..), two Forests in hand after them, and a library of
/// Islands.
fn zimone(lands: u32) -> Game {
    let board = board(TurnStep::PrecombatMain)
        .battlefield(0, "Zimone and Dina")
        .battlefield(0, "Grizzly Bears")
        .battlefield_n(0, "Forest", lands as usize);
    let prepared = board
        .hand(0, "Forest")
        .hand(0, "Forest")
        .libraries("Island", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let zimone = g.obj(0);
    let bears = g.obj(1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: zimone,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    loop {
        let d = Driver::request(&mut g, 1);
        if !matches!(
            d.reason,
            Reason::ChosenObjectCost { .. } | Reason::SacrificeCost
        ) {
            break;
        }
        let answer = d.pick_one(&Candidate::Object { object: bears }).unwrap();
        g.reply(&d, answer);
    }
    g
}

fn lands(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == P0
                && g.characteristics(o.id).unwrap().has_type(CardKind::Land)
        })
        .count()
}

/// Put the first land card offered onto the battlefield, or decline.
fn put_land(put: bool) -> impl FnMut(&Decision<Rules>) -> Answer {
    move |d| {
        assert_eq!(d.player, P0, "{d:?}");
        // The draw trigger's only legal target is the opponent.
        if matches!(d.reason, Reason::Targets { .. }) {
            return d.pick_one(&Candidate::Player { player: P1 }).unwrap();
        }
        let land = d.candidates.iter().find_map(|candidate| match candidate {
            Candidate::Object { object } => Some(*object),
            _ => None,
        });
        match land {
            Some(object) if put => Answer::Pick {
                picks: vec![vec![d.index(&Candidate::Object { object }).unwrap()]],
            },
            _ => Answer::Pick {
                picks: vec![vec![]],
            },
        }
    }
}

/// CR 608.2c: with seven lands, the first pass draws and puts the eighth
/// land onto the battlefield, so the process repeats exactly once more:
/// two draws and two lands. The second draw is the turn's second, so
/// Zimone and Dina's own draw trigger then drains the opponent.
#[test]
fn zimone_and_dina_repeats_once_at_eight_lands() {
    let mut g = zimone(7);
    let mut life = g.state.rules.players[1].life.clone();
    let asked = settle(&mut g, u64::MAX, put_land(true));
    // One land choice per pass, then the draw trigger's target.
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert!(asked[..2].iter().all(|r| *r == Reason::ResolveCardChoice));
    assert!(matches!(asked[2], Reason::Targets { .. }));
    assert_eq!(lands(&g), 9);
    // Two drawn Islands, no Forest left in hand.
    assert_eq!(g.hand_cards(0).len(), 2);
    life.subtract(&Quantity::from(2));
    assert_eq!(g.state.rules.players[1].life, life);
    g.checked_recoverable();
}

/// Force Away (0) in seat 0's hand with Lightning Bolt (1), two Islands
/// (2, 3), seat 1's Grizzly Bears (4) and, when `ferocious`, seat 0's
/// Colossal Dreadmaw (5). Cast at the Bears.
fn force_away(ferocious: bool) -> Game {
    let mut board = board(TurnStep::PrecombatMain)
        .hand(0, "Force Away")
        .hand(0, "Lightning Bolt")
        .battlefield_n(0, "Island", 2)
        .battlefield(1, "Grizzly Bears");
    if ferocious {
        board = board.battlefield(0, "Colossal Dreadmaw");
    }
    let mut g = board.libraries("Island", 4).game(TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    let r = g.req();
    let bears = g.obj(4);
    g.respond(r.player, r.id, r.targets(vec![bears])).unwrap();
    Driver::pay(&mut g, &[2, 3]);
    g
}

/// Accept or decline the draw; discard Lightning Bolt when asked.
fn ferocious(accept: bool, bolt: ObjectId) -> impl FnMut(&Decision<Rules>) -> Answer {
    move |d| {
        assert_eq!(d.player, P0, "{d:?}");
        if d.reason == Reason::OptionalEffect {
            let flag = if accept { Flag::Accept } else { Flag::Decline };
            return d.pick_one(&Candidate::Flag { flag }).unwrap();
        }
        d.pick_one(&Candidate::Object { object: bolt }).unwrap()
    }
}

/// CR 608.2c: "If you do" reads the decision made inside the Ferocious
/// condition: accepting draws then discards; declining discards nothing.
#[test]
fn force_away_discards_only_after_the_conditional_draw() {
    for accept in [true, false] {
        let mut g = force_away(true);
        let bolt = g.obj(1);
        let asked = settle(&mut g, u64::MAX, ferocious(accept, bolt));
        assert_eq!(asked.len(), if accept { 2 } else { 1 }, "{asked:?}");
        assert_eq!(g.card_zone(4).unwrap(), Zone::Hand { owner: P1 });
        let discarded = g.card_zone(1).unwrap() == Zone::Graveyard { owner: P0 };
        assert_eq!(discarded, accept);
        assert_eq!(g.hand_cards(0).len(), 1);
        g.checked_recoverable();
    }
}
