//! CR 500.4, 611.2a: a play permission "until your next end step" or "until
//! the beginning of your next upkeep" ends as that step next begins in a
//! turn of its controller. Another player's same step does not end it; a
//! permission made during that step lasts to the same step of the
//! controller's next turn. CR 800.4j: if the controller leaves during their
//! turn, the turn continues and the step still begins; CR 800.4m: if they
//! leave before it, the permission ends where that turn would have begun.
//! Every game here seats four live players, the testkit's real seat count.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{self, Context, Tiers, Until, definition_tiers};
use mtg_contracts::{BeginningStep, Definition};
use mtg_core::testkit::*;

use super::per_part_damage::check_edited;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const ELKIN_BOTTLE: &str = record!("1e381361-7404-4654-bfb4-5ea65f6e4dce");
const QUESTING_DRUID: &str = record!("555df32f-f8e9-49af-bc4a-1194ea325a97");
const WICCAN: &str = record!("a317d5f4-a998-4f72-b080-5345bc7cc668");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("next-step witness did not lower: {result:?}")
    };
    definition.validate().unwrap();
    assert_eq!(
        definition_tiers(&definition).unwrap(),
        Tiers::EXECUTES,
        "{}",
        definition.name
    );
    *definition
}

/// Seat 0's precombat main phase of turn 1 in a four-seat game. Each entry
/// is (name, controller, in hand); object ids follow the order, then seat
/// 0's `top` library cards (top first). Every seat's library then gets ten
/// Islands, so no seat draws from an empty library in these games.
fn game(cards: &[(&str, u8, bool)], top: &[&str]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in [ELKIN_BOTTLE, QUESTING_DRUID, WICCAN].map(lowered) {
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "cap35-next-step-permissions")
        .step(TurnStep::PrecombatMain)
        .seed([7; 32]);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    for name in top {
        board = board.library_card(name, 0);
    }
    let g = Game::new(board.libraries("Island", 10).prepare());
    assert_eq!(g.state.rules.players.len(), 4);
    g
}

/// Every step leaves a restorable, recoverable state.
fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority until `holder` holds priority on an empty stack in
/// `owner`'s `step`. The turn's owner may have left the game (CR 800.4j).
fn at(g: &mut Game, holder: PlayerId, owner: PlayerId, step: TurnStep) {
    for _ in 0..1024 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Priority
            && d.player == holder
            && g.state.rules.turn_owner == owner
            && g.state.rules.turn.step == step
            && g.state.rules.stack.is_empty()
        {
            checked(g);
            return;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never reached {owner:?} {step:?}");
}

/// Pass priority until the stack is empty again.
fn settle(g: &mut Game) {
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Priority && g.state.rules.stack.is_empty() {
            checked(g);
            return;
        }
        assert_eq!(d.reason, Reason::Priority, "unexpected decision");
        let answer = mtg_witness::temporary::pass(&d);
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the stack never emptied");
}

/// `player` concedes and the game settles.
fn leave(g: &mut Game, player: PlayerId) {
    g.concede(player).unwrap();
    let _ = Driver::settle(g, u64::MAX);
    assert_ne!(
        g.state.rules.players[player.0 as usize].status,
        PlayerStatus::Live
    );
    checked(g);
}

/// The play permissions in force and their bounds.
fn permissions(g: &Game) -> Vec<(EffectId, Until)> {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.kind, ResolvedEffectKind::PlayPermission { .. }))
        .map(|e| (e.id, e.duration.until.clone()))
        .collect()
}

fn until(step: BeginningStep) -> Until {
    Until::ControllerNextStep { step }
}

/// Every effect duration `seat` sees, in effect order.
fn seen(g: &Game, seat: PlayerId) -> Vec<VisibleDuration> {
    let QueryResult::Complete(QueryValue::Observation(o)) = g.observe(seat, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    o.view
        .effects
        .iter()
        .map(|effect| {
            let row = serde_json::to_value(effect).unwrap();
            serde_json::from_value(row["duration"].clone()).unwrap()
        })
        .collect()
}

/// The turn transitions journaled after `from` records that ended effects:
/// (owner, step begun, ended ids).
fn expirations(g: &Game, from: usize) -> Vec<(PlayerId, TurnStep, Vec<EffectId>)> {
    g.trace()
        .records
        .iter()
        .skip(from)
        .filter_map(|record| {
            let EvidenceRecord::Batch { batch } = &record.record else {
                return None;
            };
            Some(batch.occurrences.iter().filter_map(|occurrence| {
                let turn = occurrence.actual.turn.as_ref()?;
                let ended = &occurrence.actual.expired_effects;
                (!ended.is_empty()).then(|| (turn.owner, turn.current.step, ended.clone()))
            }))
        })
        .flatten()
        .collect()
}

fn can(d: &Decision<Rules>, action: Action<Rules>) -> bool {
    d.index(&Candidate::Action { action }).is_some()
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

/// Seat 0 casts Seek the Beast with two Mountains in its precombat main
/// phase. Cards: 0 Questing Druid, 1-2 Mountain, 3 Forest (top), 4 Grizzly
/// Bears.
fn seek_the_beast() -> Game {
    let mut g = game(
        &[
            ("Questing Druid", 0, true),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
        ],
        &["Forest", "Grizzly Bears"],
    );
    let card = Driver::object(&g, 0);
    Driver::action(&mut g, Action::CastBackFace { card });
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g);
    assert_eq!((zone(&g, 3), zone(&g, 4)), (Zone::Exile, Zone::Exile));
    assert_eq!(permissions(&g).len(), 1);
    assert_eq!(permissions(&g)[0].1, until(BeginningStep::End));
    g
}

/// CR 500.4: Seek the Beast cast in its controller's precombat main phase.
/// The exiled Forest is playable through that turn; the permission ends as
/// that turn's end step begins, recorded on that transition, and the
/// unplayed Bears stay exiled. Every seat sees the same bound.
#[test]
fn seek_the_beast_ends_as_this_turns_end_step_begins() {
    let mut g = seek_the_beast();
    let bound = VisibleDuration::UntilStepOf {
        player: P0,
        step: BeginningStep::End,
    };
    for seat in [P0, P1, P2, P3] {
        assert_eq!(seen(&g, seat), vec![bound.clone()]);
    }
    let id = permissions(&g)[0].0;
    let d = Driver::request(&mut g, u64::MAX);
    assert!(can(
        &d,
        Action::PlayLand {
            object: Driver::object(&g, 3)
        }
    ));
    let from = g.trace().records.len();
    at(&mut g, P0, P0, TurnStep::PostcombatMain);
    assert_eq!(permissions(&g).len(), 1);
    at(&mut g, P0, P0, TurnStep::End);
    assert!(permissions(&g).is_empty());
    assert!(seen(&g, P1).is_empty());
    assert_eq!(expirations(&g, from), vec![(P0, TurnStep::End, vec![id])]);
    assert_eq!((zone(&g, 3), zone(&g, 4)), (Zone::Exile, Zone::Exile));
    let d = Driver::request(&mut g, u64::MAX);
    assert!(!can(
        &d,
        Action::PlayLand {
            object: Driver::object(&g, 3)
        }
    ));
}

/// Seat 0's Wiccan with a Giant Growth in hand and a Forest; seat 0's
/// library starts with a Forest. Seat 0 casts Giant Growth on Wiccan in
/// `owner`'s `step`, and the trigger exiles the Forest. Cards: 0 Wiccan, 1 Giant Growth, 2 Forest, 3 Forest (top).
fn wiccan_in(owner: PlayerId, step: TurnStep) -> Game {
    let mut g = game(
        &[
            ("Wiccan, Young Avenger", 0, false),
            ("Giant Growth", 0, true),
            ("Forest", 0, false),
        ],
        &["Forest"],
    );
    at(&mut g, P0, owner, step);
    Driver::cast(&mut g, CardId(1));
    let wiccan = Driver::object(&g, 0);
    Driver::pick_object(&mut g, wiccan);
    Driver::pay(&mut g, &[2]);
    settle(&mut g);
    assert_eq!(zone(&g, 3), Zone::Exile);
    assert_eq!(permissions(&g).len(), 1);
    assert_eq!(permissions(&g)[0].1, until(BeginningStep::End));
    g
}

/// CR 500.4: Wiccan triggers during its controller's end step. That step
/// had already begun, so the permission lasts through the other seats'
/// turns and into seat 0's next turn, where the Forest is still playable,
/// and ends as that turn's end step begins.
#[test]
fn wiccan_in_its_own_end_step_lasts_to_the_next_end_step() {
    let mut g = wiccan_in(P0, TurnStep::End);
    let id = permissions(&g)[0].0;
    let from = g.trace().records.len();
    for owner in [P1, P2, P3] {
        at(&mut g, P0, owner, TurnStep::End);
        assert_eq!(permissions(&g).len(), 1);
    }
    at(&mut g, P0, P0, TurnStep::PrecombatMain);
    assert_eq!(permissions(&g).len(), 1);
    let d = Driver::request(&mut g, u64::MAX);
    assert!(can(
        &d,
        Action::PlayLand {
            object: Driver::object(&g, 3)
        }
    ));
    at(&mut g, P0, P0, TurnStep::End);
    assert!(permissions(&g).is_empty());
    assert_eq!(expirations(&g, from), vec![(P0, TurnStep::End, vec![id])]);
}

/// CR 500.4: Wiccan triggers in an opponent's turn. That opponent's end
/// step and the others' do not end it (the bound reads the turn's owner);
/// seat 0's own end step does.
#[test]
fn wiccan_in_an_opponents_turn_ends_at_its_controllers_end_step() {
    let mut g = wiccan_in(P1, TurnStep::PrecombatMain);
    let id = permissions(&g)[0].0;
    let from = g.trace().records.len();
    for owner in [P1, P2, P3] {
        at(&mut g, P0, owner, TurnStep::End);
        assert_eq!(permissions(&g).len(), 1);
    }
    at(&mut g, P0, P0, TurnStep::PostcombatMain);
    assert_eq!(permissions(&g).len(), 1);
    at(&mut g, P0, P0, TurnStep::End);
    assert!(permissions(&g).is_empty());
    assert_eq!(expirations(&g, from), vec![(P0, TurnStep::End, vec![id])]);
}

/// Seat 0 activates Elkin Bottle in its own `step` of its second turn.
/// Cards: 0 Elkin Bottle, 1-3 Plains, 4 Forest (top).
fn bottle_in(step: TurnStep) -> Game {
    let mut g = game(
        &[
            ("Elkin Bottle", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
        ],
        &["Forest"],
    );
    at(&mut g, P1, P1, TurnStep::Upkeep);
    at(&mut g, P0, P0, step);
    let bottle = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: bottle,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[1, 2, 3]);
    settle(&mut g);
    assert_eq!(permissions(&g).len(), 1);
    assert_eq!(permissions(&g)[0].1, until(BeginningStep::Upkeep));
    g
}

/// CR 500.4: Elkin Bottle activated during its controller's upkeep lasts
/// to that player's next upkeep, past every other seat's upkeep; activated
/// in the draw step, the same. A restore before that upkeep keeps the row,
/// and it ends at the same step.
#[test]
fn elkin_bottle_lasts_to_the_controllers_next_upkeep() {
    for step in [TurnStep::Upkeep, TurnStep::Draw] {
        let mut g = bottle_in(step);
        let made_in = g.state.rules.turn.number;
        let id = permissions(&g)[0].0;
        assert_eq!(
            seen(&g, P2),
            vec![VisibleDuration::UntilStepOf {
                player: P0,
                step: BeginningStep::Upkeep,
            }]
        );
        at(&mut g, P0, P0, TurnStep::End);
        for owner in [P1, P2, P3] {
            at(&mut g, P0, owner, TurnStep::Upkeep);
            assert_eq!(permissions(&g).len(), 1);
        }
        let restored = restore_snapshot(&g, &g.snapshot().unwrap());
        for mut g in [g, restored] {
            let from = g.trace().records.len();
            at(&mut g, P0, P0, TurnStep::Upkeep);
            assert!(g.state.rules.turn.number > made_in);
            assert!(permissions(&g).is_empty());
            assert_eq!(
                expirations(&g, from),
                vec![(P0, TurnStep::Upkeep, vec![id])]
            );
        }
    }
}

/// CR 800.4j: seat 0 leaves during its own turn, after Seek the Beast
/// resolved and before the end step. The turn continues without an active
/// player and its end step still begins, ending the permission there.
#[test]
fn a_controller_who_leaves_before_the_step_still_reaches_it() {
    let mut g = seek_the_beast();
    let id = permissions(&g)[0].0;
    leave(&mut g, P0);
    assert_eq!(g.state.rules.active, None);
    assert_eq!(permissions(&g).len(), 1);
    let from = g.trace().records.len();
    at(&mut g, P1, P0, TurnStep::PostcombatMain);
    assert_eq!(permissions(&g).len(), 1);
    at(&mut g, P1, P0, TurnStep::End);
    assert!(permissions(&g).is_empty());
    assert_eq!(expirations(&g, from), vec![(P0, TurnStep::End, vec![id])]);
}

/// CR 800.4m: seat 0 makes the permission in seat 1's turn and leaves in
/// that turn. It holds at seat 1's end step and at the upkeep and end step
/// of seats 2 and 3, and a restore keeps it; it ends at the turn change
/// that passes over seat 0's seat, where its turn would have begun, so seat
/// 1's next upkeep has none.
#[test]
fn a_departed_controllers_permission_ends_where_its_turn_would_have_begun() {
    let mut g = wiccan_in(P1, TurnStep::PrecombatMain);
    leave(&mut g, P0);
    let restored = restore_snapshot(&g, &g.snapshot().unwrap());
    for mut g in [g, restored] {
        at(&mut g, P1, P1, TurnStep::End);
        assert_eq!(permissions(&g).len(), 1);
        for owner in [P2, P3] {
            at(&mut g, P1, owner, TurnStep::Upkeep);
            assert_eq!(permissions(&g).len(), 1, "{owner:?}");
            at(&mut g, P1, owner, TurnStep::End);
            assert_eq!(permissions(&g).len(), 1, "{owner:?}");
        }
        at(&mut g, P1, P1, TurnStep::Upkeep);
        assert!(permissions(&g).is_empty());
        assert!(seen(&g, P1).is_empty());
    }
}

/// CR 800.4m, 800.4j: the seat-distance edge. Wiccan triggers in seat 0's
/// own end step and seat 0 leaves during that turn. The change out of that
/// turn is the farthest from seat 0's next turn, so the permission survives
/// it and every later change until the one that passes over seat 0's seat,
/// where it ends: not a turn earlier, not a turn later.
#[test]
fn a_permission_made_in_the_departed_controllers_end_step_lasts_one_lap() {
    let mut g = wiccan_in(P0, TurnStep::End);
    let made_in = g.state.rules.turn.number;
    leave(&mut g, P0);
    for owner in [P1, P2, P3] {
        at(&mut g, P1, owner, TurnStep::Upkeep);
        assert_eq!(permissions(&g).len(), 1, "{owner:?}");
        at(&mut g, P1, owner, TurnStep::End);
        assert_eq!(permissions(&g).len(), 1, "{owner:?}");
    }
    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert_eq!(g.state.rules.turn.number, made_in + 4);
    assert!(permissions(&g).is_empty());
}

/// The checker admits the bound for an exiled result's permission at
/// upkeep or end step only. Another step is refused by name; a graveyard
/// permission with the bound is refused; every modification kind refuses
/// it (CR 611.2a-b).
#[test]
fn the_step_bound_is_admitted_only_where_a_card_names_it() {
    let bottle = lowered(ELKIN_BOTTLE);
    let program = &bottle.activated[0].program;
    let step = |name: &'static str| {
        move |found: &mut serde_json::Value| {
            found["until"] = serde_json::json!({ "controller_next_step": { "step": name } });
        }
    };
    for name in ["upkeep", "end"] {
        check_edited(
            program,
            Context::Activated,
            false,
            &[],
            "grant_play",
            step(name),
        )
        .unwrap();
    }
    for name in [
        "draw",
        "precombat_main",
        "beginning_of_combat",
        "end_of_combat",
        "postcombat_main",
    ] {
        assert_eq!(
            check_edited(
                program,
                Context::Activated,
                false,
                &[],
                "grant_play",
                step(name)
            ),
            Err(kir::KirError::Unaudited(
                "play permission until a step no card names".into()
            )),
            "{name}"
        );
    }
    let graveyard = serde_json::to_value(kir::SetExpr::Matching {
        zone: kir::ZoneExpr::Graveyard {
            of: kir::PlayerExpr::you(Context::Activated),
        },
        filter: kir::Pred::default(),
    })
    .unwrap();
    assert_eq!(
        check_edited(
            program,
            Context::Activated,
            false,
            &[],
            "grant_play",
            |found| {
                found["what"] = graveyard.clone();
                found["action"] = serde_json::json!("cast");
            }
        ),
        Err(kir::KirError::Unaudited(
            "play permission subject or duration".into()
        ))
    );
    use kir::ContinuousKind as K;
    for kind in [K::Control, K::Pump, K::Grant, K::Setter, K::PoolSubtypes] {
        for step in [BeginningStep::Upkeep, BeginningStep::End] {
            assert!(!kind.admits_until(&until(step)), "{kind:?}");
        }
    }
}
