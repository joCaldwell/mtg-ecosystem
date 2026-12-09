//! Statics that change what untaps in an untap step (CR 502.3): the step
//! leaves out each tapped permanent a "doesn't untap" rule covers, read once
//! from current control and characteristics; an untap by an ability is
//! another path and still untaps. "Untap … during each other player's untap
//! step" adds permanents to another player's step. "Players can't untap
//! more than N" limits what the active player picks (CR 101.2). Pinned
//! CR 101.2, 502.3, 502.4:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::CounterKind;
use mtg_core::ActivatedAbilityIdentity;
use mtg_core::testkit::*;
use std::collections::BTreeSet;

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
/// "As long as this artifact is untapped, players can't untap more than two
/// permanents during their untap steps."
const STATIC_ORB: &str = record!("0004ebd0-dfd6-4276-b4a6-de0003e94237");
/// "Players can't untap more than one nonbasic land during their untap
/// steps."
const WINTER_MOON: &str = record!("b922f057-1c91-43eb-b74a-8a933b1be2d2");
/// "{T}: Add {C}. / {G}, {T}: Untap target Elf."
const WIREWOOD_LODGE: &str = record!("1275653f-de4e-4fe9-aad8-88555fa11680");
/// "{T}: Add {C}. / {T}: This land deals 1 damage to target attacking
/// creature. …"
const DESERT: &str = record!("195107ad-879d-4b02-a44a-a3ba70fedf88");
/// "Trample / If you tap a land for mana, add an additional one mana of any
/// type that land produced. / Whenever an opponent taps a land for mana, that
/// land doesn't untap during its controller's next untap step."
const VORINCLEX: &str = record!("dbf0ad03-ab31-49d2-89b1-05b45948a61f");
/// "When this creature enters, tap target red or green creature an opponent
/// controls. That creature doesn't untap during its controller's untap step
/// for as long as you control this creature."
const TIDEBINDER_MAGE: &str = record!("f881378b-b539-4ea8-981d-e01ee82af105");
/// "Tap target creature. It doesn't untap during its controller's next untap
/// step. / Draw a card."
const CRIPPLING_CHILL: &str = record!("4459117a-d11c-44f4-9aac-caefc5b2d6f2");
/// "Enchant creature / You control enchanted creature."
const CONTROL_MAGIC: &str = record!("cd0d7141-46d2-4aa3-bc77-6b3b4513803e");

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
            STATIC_ORB,
            WINTER_MOON,
            WIREWOOD_LODGE,
            DESERT,
            VORINCLEX,
            TIDEBINDER_MAGE,
            CRIPPLING_CHILL,
            CONTROL_MAGIC,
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

/// Passes until seat 0's untap step asks what untaps, or until seat 0's next
/// main phase when it asks nothing; returns the offered permanents, if asked.
fn untap_question(g: &mut Game) -> Option<BTreeSet<ObjectId>> {
    let mut left = false;
    for _ in 0..200 {
        let r = Driver::request(g, u64::MAX);
        let main = g.state.rules.active == Some(PlayerId(0))
            && g.state.rules.turn.step == TurnStep::PrecombatMain;
        left |= !main;
        let answer = match r.reason {
            Reason::UntapStep { .. } => {
                assert_eq!(r.player, PlayerId(0));
                return Some(
                    r.candidates
                        .iter()
                        .map(|c| match c {
                            Candidate::Object { object } => *object,
                            other => panic!("untap candidate {other:?}"),
                        })
                        .collect(),
                );
            }
            Reason::Priority if left && main && r.player == PlayerId(0) => return None,
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            Reason::Blockers => r.block(vec![]),
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("no untap step for seat 0");
}

/// Seat 0 controls Static Orb and Winter Moon and taps Wirewood Lodge,
/// Desert and Sol Ring for mana. In its next untap step at most two
/// permanents and one nonbasic land untap, so {Lodge, Ring} and {Desert, Ring}
/// are the full sets: it picks Ring, is asked again between Lodge and Desert,
/// picks Lodge, and Desert stays tapped. Then Icy Manipulator taps the Orb:
/// with the Orb tapped only Winter Moon limits, so Ring, Icy, the Orb and the
/// Island all untap and only the two nonbasic lands are offered.
#[test]
fn untap_limits_bind_together() {
    let mut board = Board::new(catalog(), "untap-step-limit-witness").step(TurnStep::PrecombatMain);
    for name in [
        "Static Orb",      // 0
        "Winter Moon",     // 1
        "Wirewood Lodge",  // 2
        "Desert",          // 3
        "Sol Ring",        // 4
        "Icy Manipulator", // 5
        "Island",          // 6
    ] {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    let mut g = Game::new(board.libraries("Forest", 6).prepare());
    let object = |g: &Game, card| Driver::object(g, card);
    let set =
        |g: &Game, cards: &[u32]| cards.iter().map(|c| object(g, *c)).collect::<BTreeSet<_>>();
    let pick = |g: &mut Game, card| {
        let picked = object(g, card);
        Driver::pick_object(g, picked);
    };
    let tap = |g: &mut Game, card| {
        let object = Driver::object(g, card);
        Driver::action(g, Action::ActivateMana { object });
    };
    for card in [2, 3, 4] {
        tap(&mut g, card);
    }
    Driver::request(&mut g, u64::MAX);
    assert!([2, 3, 4].iter().all(|card| tapped(&g, *card)));

    assert_eq!(untap_question(&mut g), Some(set(&g, &[2, 3, 4])));
    pick(&mut g, 4);
    assert_eq!(untap_question(&mut g), Some(set(&g, &[2, 3])));
    assert_recoverable((&g).into());
    pick(&mut g, 2);
    assert_eq!(untap_question(&mut g), None);
    assert_eq!([2, 3, 4].map(|card| tapped(&g, card)), [false, true, false]);

    tap(&mut g, 2);
    let (icy, orb) = (object(&g, 5), object(&g, 0));
    let activate = g.next_test_decision().select(Candidate::Action {
        action: Action::ActivateAbility {
            object: icy,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    });
    Driver::answer(&mut g, u64::MAX, activate);
    let targets = g.next_test_decision().targets(vec![orb]);
    Driver::answer(&mut g, u64::MAX, targets);
    Driver::pay(&mut g, &[6]);
    settle(&mut g);
    assert!([0, 2, 3, 5, 6].iter().all(|card| tapped(&g, *card)));

    assert_eq!(untap_question(&mut g), Some(set(&g, &[2, 3])));
    pick(&mut g, 3);
    assert_eq!(untap_question(&mut g), None);
    assert_eq!(
        [0, 2, 3, 5, 6].map(|card| tapped(&g, card)),
        [false, true, false, false, false]
    );
}

/// Resolves the stack, answering each target request with `pick`.
fn settle_picking(g: &mut Game, pick: ObjectId) {
    for _ in 0..32 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() {
            return;
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(r.candidates.len()).unwrap()).collect(),
            },
            _ => r.entity_targets(vec![TargetEntity::Object { object: pick }]),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("the stack never settled");
}

/// Seat 1 controls Vorinclex, so each land seat 0 taps for mana skips seat
/// 0's next untap step. Seat 0 casts Crippling Chill on seat 1's Courser,
/// takes it with Control Magic, then casts Tidebinder Mage, which taps seat
/// 1's Bears for as long as seat 0 controls the Mage. Seat 1's step untaps
/// nothing: the Courser is seat 0's by then. Seat 0's step keeps the Islands
/// and the Courser tapped and uses up both "next" rules. Murder on the Mage
/// frees the Bears in seat 1's following step; seat 0's following step
/// untaps the Islands and the Courser, and keeps the Swamps Murder tapped.
#[test]
fn untap_skips_last_one_step_or_as_long_as_the_source_stays() {
    let mut board = Board::new(catalog(), "untap-skip-witness").step(TurnStep::PrecombatMain);
    for (name, hand) in [
        ("Tidebinder Mage", true), // 0
        ("Crippling Chill", true), // 1
        ("Control Magic", true),   // 2
        ("Murder", true),          // 3
    ] {
        board = board.permanent_or_hand(name, 0, 0, hand);
    }
    for name in ["Island"; 9].into_iter().chain(["Swamp"; 3]) {
        board = board.permanent_or_hand(name, 0, 0, false); // 4..=12, 13..=15
    }
    for name in [
        "Vorinclex, Voice of Hunger",
        "Grizzly Bears",
        "Centaur Courser",
    ] {
        board = board.permanent_or_hand(name, 1, 1, false); // 16, 17, 18
    }
    let mut g = Game::new(board.libraries("Forest", 6).prepare());
    let object = |g: &Game, card| Driver::object(g, card);
    let (bears, courser) = (object(&g, 17), object(&g, 18));
    let cast = |g: &mut Game, card, pick, lands: &[u32]| {
        Driver::cast(g, CardId(card));
        if let Some(pick) = pick {
            let targets = g.next_test_decision().targets(vec![pick]);
            Driver::answer(g, u64::MAX, targets);
        }
        Driver::pay(g, lands);
        settle_picking(g, bears);
    };
    cast(&mut g, 1, Some(courser), &[4, 5, 6]);
    cast(&mut g, 2, Some(courser), &[7, 8, 9, 10]);
    cast(&mut g, 0, None, &[11, 12]);
    let islands = 4..=12;
    assert!(islands.clone().chain([17, 18]).all(|card| tapped(&g, card)));
    assert_eq!(g.current(courser).unwrap().controller, PlayerId(0));

    main_phase_of(&mut g, PlayerId(1));
    assert!(islands.clone().chain([17, 18]).all(|card| tapped(&g, card)));
    main_phase_of(&mut g, PlayerId(0));
    assert!(islands.clone().chain([17, 18]).all(|card| tapped(&g, card)));
    assert_recoverable((&g).into());

    let mage = object(&g, 0);
    cast(&mut g, 3, Some(mage), &[13, 14, 15]);
    main_phase_of(&mut g, PlayerId(1));
    assert!(!tapped(&g, 17), "the Mage's rule ends when it leaves");
    main_phase_of(&mut g, PlayerId(0));
    assert!(islands.clone().chain([18]).all(|card| !tapped(&g, card)));
    assert!((13..=15).all(|card| tapped(&g, card)));
}
