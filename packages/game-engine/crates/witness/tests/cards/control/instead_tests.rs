//! CAP-10 1d: a printed "instead" alternative (CR 614.15), witnessed from
//! frozen source. The condition selects one instruction before either
//! happens: the original or its alternative, never both. The alternative
//! announces and binds only what the original does (CR 601.2b-d, 608.2c):
//! its anaphor names the original's target, and one sentence's steps are
//! replaced as one branch. A new announcement keeps its located rejection.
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

/// "Target player draws four cards, then discards three cards. If you cast
/// this spell during your main phase, instead that player draws four
/// cards, then discards two cards."
const CAREFUL_CONSIDERATION: &str = fixture!("2b34b361-7b0e-4464-874c-ceb501bc5ecc");
/// "Dark Temper deals 2 damage to target creature. If you control a black
/// permanent, destroy the creature instead."
const DARK_TEMPER: &str = fixture!("3a0ea41e-b4f5-4aa1-9f7a-158485313c64");
/// "Kicker {2}{B} ... Destroy target creature or planeswalker with mana
/// value 2 or less. If this spell was kicked, instead destroy target
/// creature or planeswalker."
const BLOODCHIEFS_THIRST: &str = fixture!("4236851b-5366-43a1-bde4-f525b4fbcbce");
/// "... When this creature enters, destroy target attacking creature. If
/// that creature is a Demon, exile it instead."
const GREY_KNIGHT_PARAGON: &str = fixture!("12cc97ec-5d03-4434-a31b-51e77d208466");
/// "Return target permanent to its owner's hand. If that permanent is red
/// or green, put it on top of its owner's library instead."
const CONSIGN_TO_DREAM: &str = fixture!("624bdbfb-b611-43b6-a3c5-cc8b11dbfaae");

/// Cards are numbered in order: `(name, controller, in hand)`.
fn prepared(step: TurnStep, cards: &[(&str, u8, bool)]) -> Prepared {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for card in [CAREFUL_CONSIDERATION, DARK_TEMPER] {
        let result = mtg_witness::compile_pinned(card);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("instead witness failed to lower: {result:?}");
        };
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board = Board::new(catalog, "instead-witness").step(step);
    for (name, seat, hand) in cards {
        board = board.permanent_or_hand(name, *seat, *seat, *hand);
    }
    board.libraries("Island", 6).prepare()
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
}

fn count(g: &Game, zone: Zone) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == zone)
        .count()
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
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.respond(d.player, d.id, pass).unwrap();
    }
    panic!("no boundary within 16 priority passes")
}

/// CR 614.15: seat 0 casts Careful Consideration at seat 1 in its main
/// phase or at its end step. Seat 1 draws four either way and discards
/// two or three: one branch, never both.
#[test]
fn careful_consideration_replaces_its_whole_sentence_in_the_main_phase() {
    for (step, discards) in [(TurnStep::PrecombatMain, 2usize), (TurnStep::End, 3)] {
        let mut g = Game::new(prepared(
            step,
            &[
                ("Careful Consideration", 0, true),
                ("Island", 0, false),
                ("Island", 0, false),
                ("Island", 0, false),
                ("Island", 0, false),
            ],
        ));
        Driver::cast(&mut g, CardId(0));
        mtg_witness::equipped::pay_to_priority(
            &mut g,
            u64::MAX,
            vec![TargetEntity::Player {
                player: PlayerId(1),
            }],
        );
        let d = next_choice(&mut g).expect("the discard");
        assert_eq!(
            (d.player, &d.reason),
            (PlayerId(1), &Reason::ResolveDiscard),
            "{d:?}"
        );
        let hand = Zone::Hand { owner: PlayerId(1) };
        assert_eq!(count(&g, hand), 4);
        checked(&g);
        assert_recoverable((&g).into());
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![(0..u32::try_from(discards).unwrap()).collect()],
            },
        )
        .unwrap();
        assert!(next_choice(&mut g).is_none(), "{step:?}");
        assert_eq!(count(&g, hand), 4 - discards, "{step:?}");
        assert_eq!(count(&g, Zone::Graveyard { owner: PlayerId(1) }), discards);
        assert_recoverable((&g).into());
    }
}

/// CR 614.15, 608.2c: "the creature" is Dark Temper's target. Without a
/// black permanent the 2/3 Vampire Nighthawk is dealt 2 damage and lives;
/// with seat 0's Typhoid Rats it is destroyed and dealt no damage.
#[test]
fn dark_temper_destroys_its_target_instead_with_a_black_permanent() {
    for black in [false, true] {
        let mut cards = vec![
            ("Dark Temper", 0, true),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Vampire Nighthawk", 1, false),
        ];
        if black {
            cards.push(("Typhoid Rats", 0, false));
        }
        let mut g = Game::new(prepared(TurnStep::PrecombatMain, &cards));
        let nighthawk = Driver::object(&g, 4);
        Driver::cast(&mut g, CardId(0));
        mtg_witness::equipped::pay_to_priority(
            &mut g,
            u64::MAX,
            vec![TargetEntity::Object { object: nighthawk }],
        );
        checked(&g);
        assert_recoverable((&g).into());
        assert!(next_choice(&mut g).is_none());
        if black {
            // CR 400.7: the destroyed Nighthawk is a new object.
            assert_eq!(g.zone(nighthawk), None);
            assert_eq!(
                g.zone(Driver::object(&g, 4)),
                Some(Zone::Graveyard { owner: PlayerId(1) })
            );
        } else {
            assert_eq!(g.zone(nighthawk), Some(Zone::Battlefield));
            assert_eq!(
                g.current(nighthawk).unwrap().marked_damage,
                Quantity::from(2)
            );
        }
        assert_recoverable((&g).into());
    }
}

/// CR 601.2c: a kicked Bloodchief's Thirst announces a target the unkicked
/// spell does not, so the alternative is not the original's; it keeps its
/// located rejection.
#[test]
fn bloodchiefs_thirst_with_a_new_announcement_stays_rejected() {
    let result = mtg_witness::compile_pinned(BLOODCHIEFS_THIRST);
    let mtg_compiler::CompileResult::Unsupported { reason, .. } = result else {
        panic!("Bloodchief's Thirst lowered: {result:?}");
    };
    assert!(reason.ends_with("self_replacement_shape"), "{reason}");
}

/// CR 614.15, 608.2c: the alternative lowers as if the original never
/// happened, so its "it" is the original's target, never an object the
/// original moved. Both keep their located rejection at the condition, a
/// characteristic of that target, which KIR cannot yet test.
#[test]
fn an_alternatives_pronoun_names_the_target_the_original_did_not_move() {
    for raw in [GREY_KNIGHT_PARAGON, CONSIGN_TO_DREAM] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Unsupported { reason, .. } = result else {
            panic!("expected the located condition: {result:?}");
        };
        assert_eq!(reason, "condition:is_filter");
    }
}
