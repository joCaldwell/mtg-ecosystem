//! CAP-10 2b: a resolution choice between instructions (CR 608.2d),
//! witnessed from frozen source. The controller chooses one option as the
//! instruction resolves and can't choose one it is impossible to perform:
//! only a tapped permanent can be untapped and only an untapped one tapped
//! (CR 701.26a-b). A printed may is decided first and does nothing when
//! declined. A target that became illegal does nothing while the spell's
//! other instructions still happen (CR 608.2b). Every boundary replays in
//! all trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Tiers, ValueKind, definition_tiers};

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "You may tap or untap target permanent, then you may tap or untap
/// another target permanent."
const TOILS_OF_NIGHT_AND_DAY: &str = fixture!("a50be01d-821f-4fdc-b12a-4a1a76432a21");
/// "Flash / Flying / When this creature enters, you may tap or untap target
/// permanent."
const PESTERMITE: &str = fixture!("83cf4235-eb4e-4c55-839a-f2740d41ed5e");
const TEARDROP_KAMI: &str = fixture!("6f47a67e-1fcd-4f3f-81d0-1a6868606390");
/// "Put target card from a graveyard on your choice of the top or bottom
/// of its owner's library. Create a 1/1 white Spirit creature token with
/// flying."
const NOT_FORGOTTEN: &str = fixture!("e0fa6d08-1808-4a29-b1e4-5cec9d31d798");

const QUANTA: [u64; 2] = [1, u64::MAX];

fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for card in [
        TOILS_OF_NIGHT_AND_DAY,
        PESTERMITE,
        NOT_FORGOTTEN,
        TEARDROP_KAMI,
    ] {
        let result = mtg_witness::compile_pinned(card);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("instruction choice witness failed to lower: {result:?}");
        };
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "instruction-choice-witness").step(TurnStep::PrecombatMain)
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
    assert_recoverable(g.into());
}

/// Pass priority until the next decision that is not priority; `None` once
/// the stack is empty.
fn next_choice(g: &mut Game, quanta: u64) -> Option<Decision<Rules>> {
    for _ in 0..16 {
        let d = Driver::request(g, quanta);
        if d.reason != Reason::Priority {
            return Some(d);
        }
        if g.state.rules.stack.is_empty() {
            checked(g);
            return None;
        }
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.respond(d.player, d.id, pass).unwrap();
    }
    panic!("no boundary within 16 priority passes")
}

fn objects(g: &Game, cards: &[u32]) -> Vec<TargetEntity> {
    cards
        .iter()
        .map(|card| TargetEntity::Object {
            object: Driver::object(g, *card),
        })
        .collect()
}

/// Seat 0 casts `card` choosing `targets`, paying with `lands`.
fn cast(g: &mut Game, card: u32, targets: &[u32], lands: &[u32]) {
    Driver::cast(g, CardId(card));
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    g.respond(d.player, d.id, d.entity_targets(objects(g, targets)))
        .unwrap();
    Driver::pay(g, lands);
}

fn optional(g: &mut Game, quanta: u64, flag: Flag) {
    let d = next_choice(g, quanta).expect("the may");
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::OptionalEffect),
        "{d:?}"
    );
    checked(g);
    let answer = d.pick_one(&Candidate::Flag { flag }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

/// The instruction choice: the offered option indices and their labels.
fn options(g: &mut Game, quanta: u64) -> (Decision<Rules>, Vec<u8>, Vec<String>) {
    let d = next_choice(g, quanta).expect("the instruction choice");
    assert_eq!(
        (d.player, &d.reason),
        (
            PlayerId(0),
            &Reason::ChooseValue {
                kind: ValueKind::Instruction
            }
        ),
        "{d:?}"
    );
    checked(g);
    let indices = d
        .candidates
        .iter()
        .map(|candidate| match candidate {
            Candidate::Instruction { index } => *index,
            other => panic!("not an instruction option: {other:?}"),
        })
        .collect();
    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    let labels = view
        .decision_context
        .expect("labelled options")
        .candidates
        .into_iter()
        .map(|label| label.text)
        .collect();
    (d, indices, labels)
}

fn choose(g: &mut Game, d: &Decision<Rules>, index: u8) {
    let answer = d.pick_one(&Candidate::Instruction { index }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

fn tapped(g: &Game, card: u32) -> bool {
    g.current(Driver::object(g, card)).unwrap().tapped
}

/// Card 0 is Toils in seat 0's hand; cards 1-3 are seat 0's Islands, 4-6
/// its Swamps and 7 its Murder; card 8 is seat 1's Sol Ring, 9 its
/// Grizzly Bears and 10 its Forest.
fn toils() -> Game {
    let mut board = board().permanent_or_hand("Toils of Night and Day", 0, 0, true);
    for land in ["Island", "Island", "Island", "Swamp", "Swamp", "Swamp"] {
        board = board.permanent_or_hand(land, 0, 0, false);
    }
    Game::new(
        board
            .permanent_or_hand("Murder", 0, 0, true)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Forest", 1, 1, false)
            .libraries("Island", 4)
            .prepare(),
    )
}

/// CR 608.2d, 701.26a-b: Toils untaps the Island that paid for it and taps
/// an opponent's Sol Ring, a land and an artifact. Each choice offers only
/// the option it is possible to perform.
#[test]
fn toils_untaps_a_tapped_land_and_taps_an_untapped_artifact() {
    for quanta in QUANTA {
        let mut g = toils();
        cast(&mut g, 0, &[1, 8], &[1, 2, 3]);
        assert!(tapped(&g, 1) && !tapped(&g, 8));
        optional(&mut g, quanta, Flag::Accept);
        let (d, offered, labels) = options(&mut g, quanta);
        assert_eq!((offered, labels), (vec![1], vec!["Untap".to_owned()]));
        choose(&mut g, &d, 1);
        optional(&mut g, quanta, Flag::Accept);
        let (d, offered, labels) = options(&mut g, quanta);
        assert_eq!((offered, labels), (vec![0], vec!["Tap".to_owned()]));
        choose(&mut g, &d, 0);
        assert!(next_choice(&mut g, quanta).is_none());
        assert!(!tapped(&g, 1) && tapped(&g, 8));
    }
}

/// CR 608.2d: declining both mays changes nothing.
#[test]
fn toils_declined_changes_nothing() {
    for quanta in QUANTA {
        let mut g = toils();
        cast(&mut g, 0, &[1, 8], &[1, 2, 3]);
        optional(&mut g, quanta, Flag::Decline);
        optional(&mut g, quanta, Flag::Decline);
        assert!(next_choice(&mut g, quanta).is_none());
        assert!(tapped(&g, 1) && !tapped(&g, 8));
    }
}

/// CR 115.3, 601.2c: "another target permanent" can't be the first target.
#[test]
fn toils_second_target_is_another_permanent() {
    let mut g = toils();
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let same = d.entity_targets(objects(&g, &[8, 8]));
    assert!(g.respond(d.player, d.id, same).is_err());
    checked(&g);
}

/// CR 608.2b: when the Bears die in response, the half that names them
/// does nothing (not even its may), and the Forest is still tapped.
#[test]
fn toils_with_one_illegal_target_performs_the_other_half() {
    for quanta in QUANTA {
        let mut g = toils();
        cast(&mut g, 0, &[10, 9], &[1, 2, 3]);
        cast(&mut g, 7, &[9], &[4, 5, 6]);
        // Murder resolves first.
        let d = next_choice(&mut g, quanta).expect("Toils' first may");
        assert_eq!(d.reason, Reason::OptionalEffect, "{d:?}");
        assert_eq!(
            g.zone(Driver::object(&g, 9)),
            Some(Zone::Graveyard { owner: PlayerId(1) })
        );
        checked(&g);
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
        )
        .unwrap();
        let (d, offered, _) = options(&mut g, quanta);
        assert_eq!(offered, [0]);
        choose(&mut g, &d, 0);
        assert!(next_choice(&mut g, quanta).is_none());
        assert!(tapped(&g, 10));
    }
}

/// Card 0 is Pestermite and 1 Pressure Point in seat 0's hand; cards 2-4
/// are its Islands and 5-6 its Plains; card 7 is seat 1's Grizzly Bears.
fn pestermite() -> Game {
    let mut board = board()
        .permanent_or_hand("Pestermite", 0, 0, true)
        .permanent_or_hand("Pressure Point", 0, 0, true);
    for land in ["Island", "Island", "Island", "Plains", "Plains"] {
        board = board.permanent_or_hand(land, 0, 0, false);
    }
    Game::new(
        board
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .libraries("Island", 4)
            .prepare(),
    )
}

/// CR 603.3d, 608.2d: Pestermite's entry trigger targets the untapped
/// Bears and offers only tap. When Pressure Point taps them in response,
/// the same trigger offers only untap.
#[test]
fn pestermite_offers_what_the_target_allows_when_it_resolves() {
    for quanta in QUANTA {
        for tapped_in_response in [false, true] {
            let mut g = pestermite();
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &[2, 3, 4]);
            let d = next_choice(&mut g, quanta).expect("the entry trigger's target");
            assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
            g.respond(d.player, d.id, d.entity_targets(objects(&g, &[7])))
                .unwrap();
            checked(&g);
            if tapped_in_response {
                cast(&mut g, 1, &[7], &[5, 6]);
                // Every seat passes until Pressure Point resolves.
                while g.state.rules.stack.len() > 1 {
                    Driver::pass(&mut g);
                }
                assert!(tapped(&g, 7));
            }
            optional(&mut g, quanta, Flag::Accept);
            let (d, offered, labels) = options(&mut g, quanta);
            let (index, label) = if tapped_in_response {
                (1, "Untap")
            } else {
                (0, "Tap")
            };
            assert_eq!((offered, labels), (vec![index], vec![label.to_owned()]));
            choose(&mut g, &d, index);
            assert!(next_choice(&mut g, quanta).is_none());
            assert_eq!(tapped(&g, 7), !tapped_in_response);
        }
    }
}

#[test]
fn teardrop_kami_offers_tap_or_untap_for_the_same_creature() {
    for quanta in QUANTA {
        for tapped_in_response in [false, true] {
            let mut g = Game::new(
                board()
                    .permanent_or_hand("Teardrop Kami", 0, 0, false)
                    .permanent_or_hand("Pressure Point", 0, 0, true)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Grizzly Bears", 1, 1, false)
                    .libraries("Island", 4)
                    .prepare(),
            );
            let kami = Driver::object(&g, 0);
            Driver::action(
                &mut g,
                Action::ActivateAbility {
                    object: kami,
                    ability: mtg_core::ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            let d = Driver::request(&mut g, quanta);
            assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
            assert!(
                d.pick_one(&Candidate::Object {
                    object: Driver::object(&g, 2)
                })
                .is_err()
            );
            g.respond(d.player, d.id, d.entity_targets(objects(&g, &[4])))
                .unwrap();
            assert_eq!(Driver::request(&mut g, quanta).reason, Reason::Priority);
            assert_eq!(
                g.zone(Driver::object(&g, 0)),
                Some(Zone::Graveyard { owner: PlayerId(0) })
            );
            if tapped_in_response {
                cast(&mut g, 1, &[4], &[2, 3]);
                while g.state.rules.stack.len() > 1 {
                    Driver::pass(&mut g);
                }
            }
            optional(&mut g, quanta, Flag::Accept);
            let (d, offered, labels) = options(&mut g, quanta);
            let (index, label) = if tapped_in_response {
                (1, "Untap")
            } else {
                (0, "Tap")
            };
            assert_eq!((offered, labels), (vec![index], vec![label.to_owned()]));
            choose(&mut g, &d, index);
            assert!(next_choice(&mut g, quanta).is_none());
            assert_eq!(tapped(&g, 4), !tapped_in_response);
        }
    }
}

/// CR 401.1, 608.2d: Not Forgotten offers both places; the chosen one puts
/// the card there in its owner's library, and the token is still created.
#[test]
fn not_forgotten_puts_the_card_on_the_chosen_end_of_its_owners_library() {
    for quanta in QUANTA {
        for (index, top) in [(0u8, true), (1, false)] {
            let mut g = Game::new(
                board()
                    .permanent_or_hand("Not Forgotten", 0, 0, true)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .card(
                        "Grizzly Bears",
                        1,
                        1,
                        Zone::Graveyard { owner: PlayerId(1) },
                    )
                    .libraries("Island", 4)
                    .prepare(),
            );
            cast(&mut g, 0, &[3], &[1, 2]);
            let (d, offered, labels) = options(&mut g, quanta);
            assert_eq!(offered, [0, 1]);
            assert_eq!(
                labels,
                ["Move: owner library top", "Move: owner library bottom"]
            );
            choose(&mut g, &d, index);
            assert!(next_choice(&mut g, quanta).is_none());
            let library = &g.state.rules.libraries[&PlayerId(1)];
            let at = if top { library.first() } else { library.last() };
            assert_eq!(at, Some(&CardId(3)));
            assert_eq!(g.state.rules.tokens.len(), 1);
        }
    }
}
