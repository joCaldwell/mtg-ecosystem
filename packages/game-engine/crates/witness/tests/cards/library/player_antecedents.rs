//! CR 603.2, 603.10a, 608.2c, 608.2h: "that player" after an event or a
//! target names one player fixed by what happened, never a seat guessed at
//! resolution.
//!
//! - The controller of an opponent's dying creature (Massacre Wurm,
//!   Assault Intercessor) is the player who controlled it when it died
//!   (CR 603.10a), not its owner, whose graveyard it went to.
//! - The controller of a destroyed target (Dalek Drone) is read from its last
//!   known information (CR 608.2h).
//! - "The owner of target permanent shuffles it into their library, then
//!   reveals the top card" (Chaos Warp) names that owner for the reveal and
//!   for the player who puts a permanent card onto the battlefield.
//! - "Whenever this creature or another creature you control enters, ...
//!   that creature" (Verdant Sun's Avatar, Archon of Redemption) names the
//!   one entering object, whichever alternative matched.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const R7: &str = mtg_witness::CURRENT_MANIFEST;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const MASSACRE_WURM: &str = r7!("93cf50cf-0ecc-4d3e-abea-778c1ebacec4");
const ASSAULT_INTERCESSOR: &str = r7!("3ba19659-461f-482c-b882-b4fca7d5d1f8");
const DALEK_DRONE: &str = r7!("95d018f4-7f97-4b2c-abb4-cef69031caa1");
const CHAOS_WARP: &str = r7!("07a0cba9-8768-4fd9-a3d5-b0f83b4bf8e8");
const VERDANT_SUNS_AVATAR: &str = r7!("6ee71432-a44d-495e-86ea-d495d891c331");
const ARCHON_OF_REDEMPTION: &str = r7!("434e58f4-4237-454f-a2d0-61885c9aafaa");
const TREACHEROUS_TERRAIN: &str = r7!("eced76b8-b29a-4c89-b77a-cbae99f56cb7");
const KAPPA_CANNONEER: &str = r7!("7fffbe7f-ad78-4bb6-a611-c37e495c6ee0");

const TRACE_MODES: [TraceMode; 4] = [
    TraceMode::Off,
    TraceMode::Compact,
    TraceMode::Stream,
    TraceMode::Detailed,
];

const QUANTA: [u64; 2] = [1, u64::MAX];

const START: i64 = 20;

fn runs() -> impl Iterator<Item = (TraceMode, u64)> {
    TRACE_MODES
        .into_iter()
        .flat_map(|mode| QUANTA.map(|quantum| (mode, quantum)))
}

fn pinned_board(cards: &[&str], seats: u8, seed: [u8; 32]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for card in cards {
        let result = mtg_witness::compile_pinned(card);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen player witness failed: {result:?}");
        };
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board = Board::new(catalog, "player-antecedents")
        .step(TurnStep::PrecombatMain)
        .seats(seats)
        .seed(seed);
    for seat in 0..seats {
        board = board.life(PlayerId(seat), START.into());
    }
    board
}

fn life_of(g: &Game, seat: usize) -> Quantity {
    g.state.rules.players[seat].life.clone()
}

/// Resolve to an empty stack at `quantum`, answering each target decision
/// with `target`, ordering simultaneous triggers as offered and taking
/// every "may" as `accept`; replay is proven at every decision.
fn resolve(g: &mut Game, quantum: u64, accept: bool, target: Option<TargetEntity>) {
    for _ in 0..64 {
        let d = Driver::request(g, quantum);
        let answer = match &d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => {
                checked(g);
                assert_recoverable((&*g).into());
                return;
            }
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Targets { .. } => d.entity_targets(vec![target.expect("no target")]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            Reason::OptionalEffect => {
                let flag = if accept { Flag::Accept } else { Flag::Decline };
                d.pick_one(&Candidate::Flag { flag }).unwrap()
            }
            reason => panic!("unexpected decision {reason:?}"),
        };
        assert_recoverable((&*g).into());
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("no empty-stack priority");
}

mtg_witness::trace_mode_witness!(
    massacre_wurm_drains_the_controller_of_each_creature_as_it_died,
    massacre_wurm_in_mode
);

/// Massacre Wurm: "When this creature enters, creatures your opponents
/// control get -2/-2 until end of turn. Whenever a creature an opponent
/// controls dies, that player loses 2 life." Each death drains the player
/// who controlled that creature as it died; a creature seat 2 controls but
/// seat 1 owns drains seat 2, and its owner loses nothing for it.
fn massacre_wurm_in_mode(mode: TraceMode) {
    for quantum in QUANTA {
        let mut board =
            pinned_board(&[MASSACRE_WURM], 3, SEED).permanent_or_hand("Massacre Wurm", 0, 0, true);
        for _ in 0..6 {
            board = board.permanent_or_hand("Swamp", 0, 0, false);
        }
        let prepared = board
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 2, 2, false)
            .permanent_or_hand("Grizzly Bears", 1, 2, false)
            .libraries("Swamp", 3)
            .prepare();
        let mut g = Game::with_trace(prepared, mode);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
        resolve(&mut g, quantum, true, None);
        for (id, owner) in [(7, 1), (8, 2), (9, 1)] {
            assert_eq!(
                g.zone(Driver::object(&g, id)),
                Some(Zone::Graveyard {
                    owner: PlayerId(owner)
                })
            );
        }
        assert_eq!(life_of(&g, 0), START.into());
        assert_eq!(life_of(&g, 1), (START - 2).into());
        assert_eq!(life_of(&g, 2), (START - 4).into());
    }
}

/// Dalek Drone: "When this creature enters, destroy target creature an
/// opponent controls. That player loses 3 life." and Assault Intercessor:
/// "Whenever a creature an opponent controls dies, that player loses 2
/// life." The target's controller is read after it died (CR 608.2h), and
/// the death trigger names the same player: seat 2 controls seat 1's
/// creature, so seat 2 loses 5 and seat 1 nothing.
#[test]
fn dalek_drone_and_assault_intercessor_drain_the_destroyed_creatures_controller() {
    for (mode, quantum) in runs() {
        let mut board = pinned_board(&[DALEK_DRONE, ASSAULT_INTERCESSOR], 3, SEED)
            .permanent_or_hand("Dalek Drone", 0, 0, true)
            .permanent_or_hand("Assault Intercessor", 0, 0, false);
        for _ in 0..5 {
            board = board.permanent_or_hand("Swamp", 0, 0, false);
        }
        let prepared = board
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 1, 2, false)
            .libraries("Swamp", 3)
            .prepare();
        let mut g = Game::with_trace(prepared, mode);
        let borrowed = Driver::object(&g, 8);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[2, 3, 4, 5, 6]);
        resolve(
            &mut g,
            quantum,
            true,
            Some(TargetEntity::Object { object: borrowed }),
        );
        assert_eq!(
            g.zone(Driver::object(&g, 8)),
            Some(Zone::Graveyard { owner: PlayerId(1) })
        );
        assert_eq!(g.zone(Driver::object(&g, 7)), Some(Zone::Battlefield));
        assert_eq!(life_of(&g, 0), START.into());
        assert_eq!(life_of(&g, 1), START.into());
        assert_eq!(life_of(&g, 2), (START - 5).into());
    }
}

/// Chaos Warp: "The owner of target permanent shuffles it into their
/// library, then reveals the top card of their library. If it's a permanent
/// card, they put it onto the battlefield." The owner, not the caster,
/// shuffles, reveals and gets the permanent, also when the caster controls
/// it (a stolen permanent); a revealed instant stays on top. Across seeds
/// both outcomes occur.
#[test]
fn chaos_warp_gives_the_owner_their_revealed_permanent_card() {
    for controller in [1u8, 0] {
        let mut outcomes = [false; 2];
        for seed in 1..=8u8 {
            if outcomes == [true, true] {
                break;
            }
            for (mode, quantum) in runs() {
                let prepared = pinned_board(&[CHAOS_WARP], 2, [seed; 32])
                    .permanent_or_hand("Chaos Warp", 0, 0, true)
                    .permanent_or_hand("Mountain", 0, 0, false)
                    .permanent_or_hand("Mountain", 0, 0, false)
                    .permanent_or_hand("Mountain", 0, 0, false)
                    .permanent_or_hand("Grizzly Bears", 1, controller, false)
                    .library_card("Lightning Bolt", 1)
                    .library_card("Lightning Bolt", 1)
                    .library_card("Forest", 0)
                    .prepare();
                let mut g = Game::with_trace(prepared, mode);
                let bears = Driver::object(&g, 4);
                Driver::cast(&mut g, CardId(0));
                Driver::pick_object(&mut g, bears);
                Driver::pay(&mut g, &[1, 2, 3]);
                resolve(&mut g, quantum, true, None);
                assert_eq!(library(&g, 0), [CardId(7)]);
                assert_eq!((shuffles(&g, 0), shuffles(&g, 1)), (0, 1));
                let theirs = library(&g, 1);
                let entered = g.current(Driver::object(&g, 4)).ok();
                if let Some(bears) = entered.filter(|bears| bears.zone == Zone::Battlefield) {
                    // The bears were on top: a new object under its owner.
                    assert_eq!(bears.controller, PlayerId(1));
                    assert_eq!(theirs.len(), 2);
                    outcomes[0] = true;
                } else {
                    // A Lightning Bolt was on top and stays there.
                    assert_eq!(theirs.len(), 3);
                    assert!(theirs.contains(&CardId(4)));
                    assert_ne!(theirs[0], CardId(4));
                    outcomes[1] = true;
                }
            }
        }
        assert_eq!(outcomes, [true, true], "both reveal outcomes occur");
    }
}

mtg_witness::trace_mode_witness!(
    union_triggers_read_the_one_entering_creature,
    union_triggers_in_mode
);

/// Verdant Sun's Avatar: "Whenever this creature or another creature you
/// control enters, you gain life equal to that creature's toughness." and
/// Archon of Redemption: "Whenever this creature or another creature you
/// control with flying enters, you may gain life equal to that creature's
/// power." Each names the one entering creature: the Avatar itself (5),
/// then the Archon (toughness 4 for the Avatar, power 3 for the Archon if
/// taken), then non-flying Grizzly Bears (2, the Avatar only).
fn union_triggers_in_mode(mode: TraceMode) {
    for quantum in QUANTA {
        // The declined "may" needs no second trace matrix.
        let choices: &[bool] = if mode == TraceMode::Detailed {
            &[true, false]
        } else {
            &[true]
        };
        for &accept in choices {
            let mut board = pinned_board(&[VERDANT_SUNS_AVATAR, ARCHON_OF_REDEMPTION], 2, SEED)
                .permanent_or_hand("Verdant Sun's Avatar", 0, 0, true)
                .permanent_or_hand("Archon of Redemption", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, true);
            for _ in 0..9 {
                board = board.permanent_or_hand("Forest", 0, 0, false);
            }
            for _ in 0..5 {
                board = board.permanent_or_hand("Plains", 0, 0, false);
            }
            let prepared = board.libraries("Forest", 3).prepare();
            let mut g = Game::with_trace(prepared, mode);
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &[3, 4, 5, 6, 7, 8, 9]);
            resolve(&mut g, quantum, accept, None);
            assert_eq!(life_of(&g, 0), (START + 5).into());
            Driver::cast(&mut g, CardId(1));
            Driver::pay(&mut g, &[12, 13, 14, 15, 16]);
            resolve(&mut g, quantum, accept, None);
            let archon = if accept { 3 } else { 0 };
            assert_eq!(life_of(&g, 0), (START + 9 + archon).into());
            Driver::cast(&mut g, CardId(2));
            Driver::pay(&mut g, &[10, 11]);
            resolve(&mut g, quantum, accept, None);
            assert_eq!(life_of(&g, 0), (START + 11 + archon).into());
            assert_eq!(life_of(&g, 1), START.into());
        }
    }
}

/// Neighbours stay rejected: "each opponent ... that player" needs a
/// per-player binding (Treacherous Terrain). Kappa Cannoneer's "it" names
/// its source, which the account proves; the combat restriction still
/// rejects that pronoun as its recipient.
#[test]
fn players_and_objects_without_one_antecedent_still_reject() {
    crate::account_rejects_in(
        R7,
        TREACHEROUS_TERRAIN,
        "account:player:that-player:ambiguous",
    );
    crate::rejects_at(R7, KAPPA_CANNONEER, "operand", "operand:cant_recipient:it");
}
