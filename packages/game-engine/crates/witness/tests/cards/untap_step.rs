//! Statics that change what untaps in an untap step (CR 502.3): the step
//! leaves out each tapped permanent a "doesn't untap" rule covers, read once
//! from current control and characteristics; an untap by an ability is
//! another path and still untaps. "Untap … during each other player's untap
//! step" adds permanents to another player's step. Pinned CR 502.3, 502.4:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::CounterKind;
use mtg_core::ActivatedAbilityIdentity;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Enchant creature / When this Aura enters, tap enchanted creature. /
/// Enchanted creature doesn't untap during its controller's untap step."
const CLAUSTROPHOBIA: &str = record!("62d8c8c8-bc24-42f2-9e2e-9efd08e47bb1");
/// "This artifact doesn't untap during your untap step. / {T}: Add {C}{C}{C}.
/// / {3}: Untap this artifact."
const BASALT_MONOLITH: &str = record!("6b8cf2a0-b045-4d91-9d91-c602d40c6237");
/// "Creatures with power 3 or greater don't untap during their controllers'
/// untap steps."
const MEEKSTONE: &str = record!("5ba73182-30a7-4bad-9cb6-c0feecc2db33");
/// A vanilla 3/3.
const CENTAUR_COURSER: &str = record!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e");
/// "Untap all permanents you control during each other player's untap step."
const SEEDBORN_MUSE: &str = record!("463865bc-087e-477b-9e86-84e77f1ad931");
/// "This spell can't be countered. … Tap up to two target creatures and put a
/// stun counter on each of them. Investigate."
const OUT_COLD: &str = record!("2d16d51b-47e0-4cdc-83dd-a805ba50bd83");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen untap-step witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(
        [
            CLAUSTROPHOBIA,
            BASALT_MONOLITH,
            MEEKSTONE,
            CENTAUR_COURSER,
            SEEDBORN_MUSE,
            OUT_COLD,
        ]
        .map(lowered),
    );
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    catalog
}

/// Pass until `seat` holds priority in its precombat main phase.
fn main_phase_of(g: &mut Game, seat: PlayerId) {
    for _ in 0..200 {
        let r = Driver::request(g, u64::MAX);
        if r.player == seat
            && g.state.rules.active == Some(seat)
            && g.state.rules.turn.step == TurnStep::PrecombatMain
            && g.state.rules.stack.is_empty()
        {
            return;
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            Reason::Blockers => r.block(vec![]),
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("no main phase for {seat:?}");
}

fn tapped(g: &Game, card: u32) -> bool {
    g.state.rules.objects[&CardId(card)].tapped
}

/// Passes priority until the stack and pending triggers are empty.
fn settle(g: &mut Game) {
    for _ in 0..16 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() {
            return;
        }
        assert_eq!(r.reason, Reason::Priority, "unexpected request {r:?}");
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    }
    panic!("the stack never settled");
}

/// Seat 0 casts Claustrophobia on its own Grizzly Bears, paying with Basalt
/// Monolith's {C}{C}{C}, and attacks with a 3/3 and a 2/2 while seat 1's
/// Meekstone is out. In seat 0's next untap step the enchanted Bears, the
/// Monolith and the 3/3 stay tapped; the 2/2 and the Islands untap. The
/// Monolith's own "{3}: Untap" still untaps it.
#[test]
fn statics_keep_permanents_tapped_in_their_controllers_untap_step() {
    let rows = [
        ("Claustrophobia", 0, true),   // 0
        ("Grizzly Bears", 0, false),   // 1: enchanted
        ("Basalt Monolith", 0, false), // 2
        ("Centaur Courser", 0, false), // 3: power 3
        ("Grizzly Bears", 0, false),   // 4: power 2
        ("Meekstone", 1, false),       // 5
        ("Island", 0, false),          // 6
        ("Island", 0, false),          // 7
        ("Island", 0, false),          // 8
    ];
    let mut board = Board::new(catalog(), "untap-step-witness").step(TurnStep::PrecombatMain);
    for (name, seat, hand) in rows {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    let mut g = Game::new(board.libraries("Forest", 6).prepare());
    let object = |g: &Game, card| Driver::object(g, card);

    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    let bears = r
        .index(&Candidate::Object {
            object: object(&g, 1),
        })
        .unwrap();
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pick {
            picks: vec![vec![bears]],
        },
    );
    Driver::pay(&mut g, &[2, 6, 7]);
    settle(&mut g);
    assert!(
        tapped(&g, 1),
        "Claustrophobia taps the creature it enters on"
    );
    for _ in 0..16 {
        let r = Driver::request(&mut g, u64::MAX);
        if r.reason == Reason::Attackers {
            let attackers = [3, 4].map(|card| (object(&g, card), PlayerId(1)));
            g.respond(r.player, r.id, r.attack(attackers.into()))
                .unwrap();
            break;
        }
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    }

    main_phase_of(&mut g, PlayerId(1));
    main_phase_of(&mut g, PlayerId(0));
    let kept = [1, 2, 3].map(|card| tapped(&g, card));
    let untapped = [4, 6, 7].map(|card| !tapped(&g, card));
    assert_eq!((kept, untapped), ([true; 3], [true; 3]));
    assert_recoverable((&g).into());

    let monolith = object(&g, 2);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: monolith,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[6, 7, 8]);
    settle(&mut g);
    assert!(!tapped(&g, 2), "an ability's untap is not the untap step's");
}

/// Seat 0 controls Seedborn Muse, casts Claustrophobia on one of its Bears
/// and Out Cold on the other, tapping all seven Islands. In seat 1's untap
/// step seat 0's permanents untap too: the Islands, and the Claustrophobia
/// Bears, since that step isn't its controller's. The stunned Bears loses its
/// stun counter instead.
#[test]
fn seedborn_muse_untaps_its_controllers_permanents_in_other_players_steps() {
    let mut board = Board::new(catalog(), "untap-step-join-witness").step(TurnStep::PrecombatMain);
    for (name, hand) in [
        ("Seedborn Muse", false), // 0
        ("Grizzly Bears", false), // 1: Claustrophobia
        ("Grizzly Bears", false), // 2: Out Cold
        ("Claustrophobia", true), // 3
        ("Out Cold", true),       // 4
    ] {
        board = board.permanent_or_hand(name, 0, 0, hand);
    }
    for _ in 0..7 {
        board = board.permanent_or_hand("Island", 0, 0, false); // 5..=11
    }
    let mut g = Game::new(board.libraries("Forest", 6).prepare());
    let pick = |g: &mut Game, card| {
        let object = Driver::object(g, card);
        let r = Driver::request(g, u64::MAX);
        let index = r.index(&Candidate::Object { object }).unwrap();
        Driver::answer(
            g,
            u64::MAX,
            Answer::Pick {
                picks: vec![vec![index]],
            },
        );
    };

    Driver::cast(&mut g, CardId(3));
    pick(&mut g, 1);
    Driver::pay(&mut g, &[5, 6, 7]);
    settle(&mut g);
    Driver::cast(&mut g, CardId(4));
    pick(&mut g, 2);
    Driver::pay(&mut g, &[8, 9, 10, 11]);
    settle(&mut g);
    let stunned = Driver::object(&g, 2);
    let stun = |g: &Game| {
        g.current(stunned)
            .unwrap()
            .counter_count(&CounterKind::Stun)
    };
    assert!((5..=11).chain([1, 2]).all(|card| tapped(&g, card)));
    assert_eq!(stun(&g), Quantity::from(1));

    main_phase_of(&mut g, PlayerId(1));
    assert!((5..=11).chain([1]).all(|card| !tapped(&g, card)));
    assert_eq!((tapped(&g, 2), stun(&g)), (true, Quantity::from(0)));
    assert_recoverable((&g).into());
}
