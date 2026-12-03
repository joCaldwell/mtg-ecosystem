//! CAP-10 2a: a resolution choice of a value (CR 608.2c-d), witnessed from
//! frozen source. "Choose a permanent type" offers the types a permanent
//! can have (CR 110.4) and "choose a card type" every card type (CR
//! 205.2a). "Of the chosen type" reads the object's current types (CR
//! 205.3), so a Vehicle that is not crewed is an artifact and not a
//! creature (CR 301.7). "You may choose ... If you do" performs nothing
//! when the choice is declined (CR 608.2c, 608.2d). Every boundary replays
//! in all trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{CardTypeName, Tiers, ValueKind, definition_tiers};

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "Choose a permanent type. Return all cards of the chosen type from your
/// graveyard to your hand. Flashback {5}{G}{G}"
const CREEPING_RENAISSANCE: &str = fixture!("e2375f13-fd45-4087-abd1-c884acc6c736");
/// "At the beginning of your upkeep, you may choose a card type. If you
/// do, each player sacrifices a permanent of their choice of that type."
const WORLD_QUELLER: &str = fixture!("2ac27b74-aa44-412d-8099-ace5009628f0");
/// An artifact Vehicle; it is a creature only while crewed (CR 301.7).
const SMUGGLERS_COPTER: &str = fixture!("49136bdc-bc50-49a2-999a-1ef9c16ea130");

const QUANTA: [u64; 2] = [1, u64::MAX];

fn board(step: TurnStep) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for card in [CREEPING_RENAISSANCE, WORLD_QUELLER, SMUGGLERS_COPTER] {
        let result = mtg_witness::compile_pinned(card);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("value choice witness failed to lower: {result:?}");
        };
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "value-choice-witness").step(step)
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

fn card_types(d: &Decision<Rules>) -> Vec<CardTypeName> {
    d.candidates
        .iter()
        .map(|candidate| match candidate {
            Candidate::CardType { kind } => *kind,
            other => panic!("not a card type: {other:?}"),
        })
        .collect()
}

fn objects(d: &Decision<Rules>) -> Vec<ObjectId> {
    d.candidates
        .iter()
        .filter_map(|candidate| match candidate {
            Candidate::Object { object } => Some(*object),
            _ => None,
        })
        .collect()
}

fn pick_type(g: &mut Game, d: &Decision<Rules>, kind: CardTypeName) {
    let answer = d.pick_one(&Candidate::CardType { kind }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

fn graveyard(seat: u8) -> Zone {
    Zone::Graveyard {
        owner: PlayerId(seat),
    }
}

fn hand(seat: u8) -> Zone {
    Zone::Hand {
        owner: PlayerId(seat),
    }
}

/// Cards 6.. are seat 0's graveyard; card 11 is seat 1's.
fn renaissance(cast_from_graveyard: bool) -> Game {
    let mut board = board(TurnStep::PrecombatMain);
    board = if cast_from_graveyard {
        board.card("Creeping Renaissance", 0, 0, graveyard(0))
    } else {
        board.permanent_or_hand("Creeping Renaissance", 0, 0, true)
    };
    for _ in 0..7 {
        board = board.permanent_or_hand("Forest", 0, 0, false);
    }
    for name in [
        "Smuggler's Copter",
        "Darksteel Myr",
        "Grizzly Bears",
        "Island",
        "Murder",
    ] {
        board = board.card(name, 0, 0, graveyard(0));
    }
    Game::new(
        board
            .card("Sol Ring", 1, 1, graveyard(1))
            .libraries("Island", 4)
            .prepare(),
    )
}

/// CR 110.4, 205.2a, 205.3, 301.7: choosing artifact returns the uncrewed
/// Vehicle and the artifact creature, not the creature, land or instant,
/// and not an artifact in another player's graveyard. Choosing land
/// returns only the land: a noncreature type. An instant or sorcery is
/// never offered.
#[test]
fn creeping_renaissance_returns_every_card_of_the_chosen_permanent_type() {
    for quanta in QUANTA {
        for (kind, returned) in [
            (CardTypeName::Artifact, &[8u32, 9][..]),
            (CardTypeName::Land, &[11][..]),
        ] {
            let mut g = renaissance(false);
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
            let d = next_choice(&mut g, quanta).expect("the type choice");
            assert_eq!(
                (d.player, &d.reason),
                (
                    PlayerId(0),
                    &Reason::ChooseValue {
                        kind: ValueKind::CardType
                    }
                ),
                "{d:?}"
            );
            assert_eq!(card_types(&d), CardTypeName::PERMANENT.to_vec());
            checked(&g);
            pick_type(&mut g, &d, kind);
            assert!(next_choice(&mut g, quanta).is_none(), "{kind:?}");
            for card in 8..=12 {
                let expected = if returned.contains(&card) {
                    hand(0)
                } else {
                    graveyard(0)
                };
                assert_eq!(
                    g.zone(Driver::object(&g, card)),
                    Some(expected),
                    "{kind:?} card {card}"
                );
            }
            assert_eq!(g.zone(Driver::object(&g, 13)), Some(graveyard(1)));
            assert_eq!(g.zone(Driver::object(&g, 0)), Some(graveyard(0)));
        }
    }
}

/// CR 702.34a: cast with flashback, the spell returns the chosen cards and
/// is then exiled; it is on the stack while it resolves, so it never
/// returns itself.
#[test]
fn creeping_renaissance_flashback_is_exiled_after_returning_the_chosen_cards() {
    for quanta in QUANTA {
        let mut g = renaissance(true);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6, 7]);
        let d = next_choice(&mut g, quanta).expect("the type choice");
        checked(&g);
        pick_type(&mut g, &d, CardTypeName::Creature);
        assert!(next_choice(&mut g, quanta).is_none());
        assert_eq!(g.zone(Driver::object(&g, 9)), Some(hand(0)));
        assert_eq!(g.zone(Driver::object(&g, 10)), Some(hand(0)));
        assert_eq!(g.zone(Driver::object(&g, 8)), Some(graveyard(0)));
        assert_eq!(g.zone(Driver::object(&g, 0)), Some(Zone::Exile));
    }
}

/// Seat 0 controls World Queller and an uncrewed Smuggler's Copter; seat 1
/// controls Sol Ring, Darksteel Myr and Grizzly Bears.
fn queller() -> Game {
    let mut g = Game::new(
        board(TurnStep::Untap)
            .permanent_or_hand("World Queller", 0, 0, false)
            .permanent_or_hand("Smuggler's Copter", 0, 0, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Darksteel Myr", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .libraries("Island", 4)
            .prepare(),
    );
    for _ in 0..=g.live_players().len() {
        let d = Driver::request(&mut g, u64::MAX);
        assert_eq!(d.reason, Reason::Priority);
        if g.turn().step == TurnStep::Upkeep {
            break;
        }
        Driver::pass(&mut g);
    }
    assert_eq!(g.turn().step, TurnStep::Upkeep);
    assert_eq!(g.state.rules.stack.len(), 1, "World Queller triggers");
    g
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

/// CR 205.2a, 301.7, 701.21a: choosing artifact, each player sacrifices an
/// artifact of their choice. The uncrewed Vehicle is seat 0's only one;
/// seat 1 chooses between its artifacts and never its creature.
#[test]
fn world_queller_each_player_sacrifices_a_permanent_of_the_chosen_type() {
    for quanta in QUANTA {
        let mut g = queller();
        optional(&mut g, quanta, Flag::Accept);
        let d = next_choice(&mut g, quanta).expect("the type choice");
        assert_eq!(
            (d.player, &d.reason),
            (
                PlayerId(0),
                &Reason::ChooseValue {
                    kind: ValueKind::CardType
                }
            )
        );
        assert_eq!(card_types(&d), CardTypeName::ALL.to_vec());
        checked(&g);
        pick_type(&mut g, &d, CardTypeName::Artifact);
        let (copter, ring, myr) = (
            Driver::object(&g, 1),
            Driver::object(&g, 2),
            Driver::object(&g, 3),
        );
        let mut chose = vec![];
        while let Some(d) = next_choice(&mut g, quanta) {
            checked(&g);
            let offered = objects(&d);
            chose.push((d.player, offered.clone()));
            let pick = *offered.first().expect("a sacrifice candidate");
            Driver::pick_object(&mut g, pick);
        }
        for (player, offered) in &chose {
            let expected = if *player == PlayerId(0) {
                vec![copter]
            } else {
                vec![ring, myr]
            };
            assert_eq!(offered, &expected, "{player:?}");
        }
        assert!(chose.iter().any(|(player, _)| *player == PlayerId(1)));
        assert_eq!(g.zone(Driver::object(&g, 1)), Some(graveyard(0)));
        assert_eq!(g.zone(Driver::object(&g, 2)), Some(graveyard(1)));
        for card in [0, 3, 4] {
            assert_eq!(g.zone(Driver::object(&g, card)), Some(Zone::Battlefield));
        }
    }
}

/// CR 608.2c-d: declining the choice performs nothing; choosing a type no
/// player's permanent has sacrifices nothing.
#[test]
fn world_queller_declined_or_unmatched_sacrifices_nothing() {
    for quanta in QUANTA {
        let mut declined = queller();
        optional(&mut declined, quanta, Flag::Decline);
        assert!(next_choice(&mut declined, quanta).is_none());
        let mut unmatched = queller();
        optional(&mut unmatched, quanta, Flag::Accept);
        let d = next_choice(&mut unmatched, quanta).expect("the type choice");
        pick_type(&mut unmatched, &d, CardTypeName::Enchantment);
        assert!(next_choice(&mut unmatched, quanta).is_none());
        for g in [&declined, &unmatched] {
            for card in 0..=4 {
                assert_eq!(g.zone(Driver::object(g, card)), Some(Zone::Battlefield));
            }
        }
    }
}
