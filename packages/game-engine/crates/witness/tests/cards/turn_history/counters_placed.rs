//! CR 122.1, 122.6, 603.4, 608.2i: "if you put a counter on a creature this
//! turn" reads the controller's placements this turn against each holder as
//! it was just after the placement. Another player's placement on your
//! creature never counts; yours on theirs does.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir;

// Seat 0 holds cards 0-8 and lands 12-18; seat 1 holds 9-11.
const BEARS: u32 = 1;
const GROWTH: u32 = 2;
const FEEDER: u32 = 3;
const PLAN: u32 = 4;
const ARRAY: u32 = 5;
const SOUL: u32 = 6;
const NATURE: u32 = 7;
const BOLT: u32 = 8;
const THEIR_BEARS: u32 = 9;
const THEIR_GROWTH: u32 = 10;
const THEIR_FOREST: u32 = 11;
const FORESTS: [u32; 4] = [12, 13, 14, 15];
const ISLANDS: [u32; 2] = [16, 17];
const MOUNTAIN: u32 = 18;

fn tarfire_board() -> Game {
    Game::new(
        board(&[
            TARFIRE,
            BATTLEGROWTH,
            SPIKE_FEEDER,
            CONTENTIOUS_PLAN,
            GEMSTONE_ARRAY,
            ENSOUL,
            NATURALIZE,
        ])
        .permanent_or_hand("Lasting Tarfire", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Battlegrowth", 0, 0, true)
        .permanent_or_hand("Spike Feeder", 0, 0, true)
        .permanent_or_hand("Contentious Plan", 0, 0, true)
        .permanent_or_hand("Gemstone Array", 0, 0, false)
        .permanent_or_hand("Ensoul Artifact", 0, 0, true)
        .permanent_or_hand("Naturalize", 0, 0, true)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Battlegrowth", 1, 1, true)
        .permanent_or_hand("Forest", 1, 1, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .libraries("Island", 8)
        .prepare(),
    )
}

fn on(game: &Game, card: u32) -> Option<TargetEntity> {
    Some(TargetEntity::Object {
        object: Driver::object(game, card),
    })
}

fn life(game: &Game, seat: usize) -> Quantity {
    game.state.rules.players[seat].life.clone()
}

fn creature(game: &Game, card: u32) -> bool {
    game.characteristics(Driver::object(game, card))
        .unwrap()
        .has_type(CardKind::Creature)
}

/// `{2}`: put a charge counter on Gemstone Array.
fn charge(game: &mut Game, mana: &[u32]) {
    let charge = activation(game, ARRAY, 0);
    Driver::action(game, charge);
    Driver::pay(game, mana);
    settle(game);
}

/// Seat 1 puts its Battlegrowth's counter on seat 0's Bears in seat 0's main
/// phase.
fn their_growth_on_my_bears(game: &mut Game) {
    pass_until(game, |game, decision| {
        decision.reason == Reason::Priority
            && decision.player == PlayerId(1)
            && game.turn().step == TurnStep::PrecombatMain
    });
    let bears = on(game, BEARS);
    cast(game, THEIR_GROWTH, bears, &[THEIR_FOREST]);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Placement {
    /// Battlegrowth on your own Bears.
    Instruction,
    /// Battlegrowth on an opponent's Bears.
    OnTheirs,
    /// An opponent's Battlegrowth on your Bears.
    ByAnother,
    /// The opponent's counter, then your proliferate adds one.
    Proliferate,
    /// Spike Feeder enters with two counters.
    Entry,
    /// A charge counter on the noncreature Gemstone Array.
    Noncreature,
    /// Battlegrowth on your Bears, then Lightning Bolt kills them.
    Departed,
    /// A charge counter, then Ensoul Artifact animates the Array.
    AnimatedAfter,
    /// A charge counter on the ensouled Array, then Naturalize ends it.
    DeanimatedAfter,
}

#[test]
fn tarfire_reads_the_holder_as_it_was_just_after_your_placement() {
    use Placement::*;
    for placement in [
        Instruction,
        OnTheirs,
        ByAnother,
        Proliferate,
        Entry,
        Noncreature,
        Departed,
        AnimatedAfter,
        DeanimatedAfter,
    ] {
        let mut game = tarfire_board();
        match placement {
            Instruction | Departed => {
                let bears = on(&game, BEARS);
                cast(&mut game, GROWTH, bears, &[FORESTS[0]]);
                if placement == Departed {
                    let bears = on(&game, BEARS);
                    cast(&mut game, BOLT, bears, &[MOUNTAIN]);
                    assert_eq!(
                        game.zone(Driver::object(&game, BEARS)),
                        Some(Zone::Graveyard { owner: PlayerId(0) })
                    );
                }
            }
            OnTheirs => {
                let bears = on(&game, THEIR_BEARS);
                cast(&mut game, GROWTH, bears, &[FORESTS[0]]);
            }
            ByAnother | Proliferate => {
                their_growth_on_my_bears(&mut game);
                if placement == Proliferate {
                    Driver::cast(&mut game, CardId(PLAN));
                    Driver::pay(&mut game, &[ISLANDS[0], FORESTS[0]]);
                    let bears = Driver::object(&game, BEARS);
                    crate::proliferate(&mut game, 0, &[(bears, true)], None);
                    settle(&mut game);
                    assert_eq!(counters(&game, BEARS), 2.into());
                }
            }
            Entry => cast(&mut game, FEEDER, None, &FORESTS[..3]),
            Noncreature | AnimatedAfter => {
                charge(&mut game, &FORESTS[..2]);
                if placement == AnimatedAfter {
                    let array = on(&game, ARRAY);
                    cast(&mut game, SOUL, array, &[ISLANDS[0], FORESTS[2]]);
                    assert!(creature(&game, ARRAY));
                }
            }
            DeanimatedAfter => {
                let array = on(&game, ARRAY);
                cast(&mut game, SOUL, array, &[ISLANDS[0], FORESTS[0]]);
                assert!(creature(&game, ARRAY));
                charge(&mut game, &FORESTS[1..3]);
                let soul = on(&game, SOUL);
                cast(&mut game, NATURE, soul, &[FORESTS[3], ISLANDS[1]]);
                assert!(!creature(&game, ARRAY));
            }
        }
        let triggers = !matches!(placement, ByAnother | Noncreature | AnimatedAfter);
        step(&mut game, 1, TurnStep::End);
        checkpoint(&mut game, 0, triggers);
        settle(&mut game);
        for seat in 1..4 {
            let expected = if triggers { 38 } else { 40 };
            assert_eq!(life(&game, seat), expected.into(), "{placement:?}");
        }
        assert_recoverable((&game).into());
    }
}

/// CR 500.1, 603.4: at an opponent's end step "this turn" is that
/// opponent's turn. A placement on the controller's own previous turn is
/// outside it; one made during the opponent's turn is inside it. Damage to
/// each opponent skips a player who has left the game (CR 800.4a).
#[test]
fn tarfire_reads_the_current_turn_at_each_end_step_and_skips_a_departed_opponent() {
    let mut game = Game::new(
        board(&[TARFIRE, BATTLEGROWTH])
            .permanent_or_hand("Lasting Tarfire", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Battlegrowth", 0, 0, true)
            .permanent_or_hand("Battlegrowth", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .libraries("Island", 8)
            .prepare(),
    );
    let bears = on(&game, 1);
    cast(&mut game, 2, bears, &[4]);
    step(&mut game, 1, TurnStep::End);
    checkpoint(&mut game, 0, true);
    settle(&mut game);
    for seat in 1..4 {
        assert_eq!(life(&game, seat), 38.into());
    }
    // Seat 1's end step: the placement was on the controller's own turn.
    step(&mut game, 2, TurnStep::End);
    checkpoint(&mut game, 0, false);

    step(&mut game, 3, TurnStep::PrecombatMain);
    pass_until(&mut game, |game, decision| {
        decision.reason == Reason::Priority
            && decision.player == PlayerId(0)
            && game.turn().step == TurnStep::PrecombatMain
    });
    let bears = on(&game, 1);
    cast(&mut game, 3, bears, &[5]);
    game.concede(PlayerId(3)).unwrap();
    step(&mut game, 3, TurnStep::End);
    checkpoint(&mut game, 0, true);
    settle(&mut game);
    assert_eq!(life(&game, 1), 36.into());
    assert_eq!(life(&game, 2), 36.into());
    assert_eq!(life(&game, 3), 38.into());
    assert_recoverable((&game).into());
}

#[test]
fn jyscal_investigates_after_your_placement_and_not_before_one() {
    for placed in [false, true] {
        let mut game = Game::new(
            board(&[JYSCAL, BATTLEGROWTH])
                .permanent_or_hand("Lord Jyscal Guado", 0, 0, false)
                .permanent_or_hand("Battlegrowth", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .libraries("Island", 8)
                .prepare(),
        );
        if placed {
            let jyscal = on(&game, 0);
            cast(&mut game, 1, jyscal, &[2]);
        }
        step(&mut game, 1, TurnStep::End);
        checkpoint(&mut game, 0, placed);
        settle(&mut game);
        assert_eq!(tokens_created(&game), usize::from(placed));
        assert_recoverable((&game).into());
    }
}

/// CR 603.4: search samples no counter placement, so neither card is
/// admitted to it; the execution path names the definition as well as the
/// unreviewed capability.
#[test]
fn search_admission_refuses_both_counter_placement_triggers() {
    for (raw, name) in [(TARFIRE, "Lasting Tarfire"), (JYSCAL, "Lord Jyscal Guado")] {
        let CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw) else {
            panic!("{name} must lower");
        };
        let (_, unqualified) = kir::unqualified(&definition, ExecutionTier::Search).unwrap();
        assert!(
            unqualified,
            "{name} must not earn search on its execution path"
        );
        let mut catalog = FixtureCatalog::Witness.get().clone();
        catalog.definitions.push(*definition);
        let mut profile = match_profile("commander-foundations-v1").unwrap().clone();
        (profile.search, profile.hosted) = (true, false);
        assert!(matches!(
            profile.validate_requested_features(&catalog),
            Err(ProfileError::UnreviewedCapabilities {
                feature: Feature::Search,
                ..
            })
        ));
    }
}
