//! Annihilator (CR 702.86) and mentor (CR 702.134), lowered to their
//! defining attack triggers, from exact current-cut source on private boards.
//! Mentor's target bound is rechecked on resolution, from the source's last
//! known information once it has left (CR 608.2b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

// The must-attack form reads as the attack-requirement combat rule from
// grammar batch R7-1; earlier cuts' rows carry the retired variant.
const ULAMOGS_CRUSHER: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/cards/597bce51-af89-4d13-9a97-667b4f4f4694.json"
));
const HAMMER_DROPPER: &str = record!("088c9fa7-65ec-48c6-90cc-9087bc9df43e");
const BLADE_INSTRUCTOR: &str = record!("77cff683-013c-4568-8ae0-f86ef0590fe1");

fn zone(g: &Game, object: ObjectId) -> Zone {
    g.state.rules.objects[&object.card].zone
}

fn plus_one(g: &Game, object: ObjectId) -> Quantity {
    g.current(object).unwrap().plus_one_counters.clone()
}

fn triggers_of(g: &Game, source: ObjectId) -> usize {
    g.state
        .rules
        .stack
        .iter()
        .filter(|s| s.source == Some(source) && matches!(s.kind, StackKind::Triggered { .. }))
        .count()
}

/// Target the first of `preferred` that a decision offers.
fn first_of(preferred: &[ObjectId]) -> impl Fn(&[ObjectId]) -> ObjectId + '_ {
    move |offered| {
        *preferred
            .iter()
            .find(|o| offered.contains(o))
            .expect("a preferred target is offered")
    }
}

/// No mentor targets are expected.
fn no_targets(offered: &[ObjectId]) -> ObjectId {
    panic!("unexpected target decision {offered:?}")
}

/// Declare `attacks` and stop at the first priority with the declaration's
/// triggers on the stack. Each mentor target decision targets `pick` of
/// the objects it offers; the offers are returned in order.
fn attack(
    g: &mut Game,
    attacks: &[(ObjectId, PlayerId)],
    pick: impl Fn(&[ObjectId]) -> ObjectId,
) -> Vec<Vec<ObjectId>> {
    let mut offered = vec![];
    let mut declared = false;
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        if declared && d.reason == Reason::Priority {
            return offered;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => {
                declared = true;
                d.attack(attacks.to_vec())
            }
            Reason::Targets { .. } => {
                let objects = d.objects_offered();
                let answer = d.targets(vec![pick(&objects)]);
                offered.push(objects);
                answer
            }
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the attack was never declared");
}

/// Pass priority until a sacrifice decision, returning it, or until the
/// stack is empty.
fn until_sacrifice(g: &mut Game) -> Option<Decision<Rules>> {
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        match &d.reason {
            Reason::Sacrifice => return Some(d),
            Reason::Priority if g.state.rules.stack.is_empty() => return None,
            Reason::Priority => {
                let answer = mtg_witness::temporary::pass(&d);
                g.respond(d.player, d.id, answer).unwrap();
            }
            other => panic!("unexpected decision {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

/// Cast the hand instant `card` at `target`, paying with `land`.
fn cast_at(g: &mut Game, card: u32, target: ObjectId, land: u32) {
    Driver::cast(g, CardId(card));
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{:?}", d.reason);
    g.respond(d.player, d.id, d.targets(vec![target])).unwrap();
    Driver::pay(g, &[land]);
}

/// Four seats. Ulamog's Crusher (annihilator 2) attacks seat 1, who
/// controls three permanents: only seat 1 is asked, for exactly two of its
/// own permanents (CR 702.86a, 508.5), and sacrifices the two it chooses.
/// Seat 2's permanent is never offered.
#[test]
fn annihilator_defending_player_sacrifices_n_of_their_choice() {
    let mut g = Game::with_trace(
        prepare(
            board(&[ULAMOGS_CRUSHER], TurnStep::BeginningCombat)
                .permanent_or_hand("Ulamog's Crusher", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false)
                .permanent_or_hand("Grizzly Bears", 2, 2, false),
        ),
        TraceMode::Detailed,
    );
    let [crusher, bears, first, second, other] = [0, 1, 2, 3, 4].map(|i| Driver::object(&g, i));
    attack(&mut g, &[(crusher, PlayerId(1))], no_targets);
    assert_eq!(triggers_of(&g, crusher), 1);
    checked(&g);
    let d = until_sacrifice(&mut g).expect("the defending player sacrifices");
    assert_eq!(d.player, PlayerId(1));
    assert_eq!(d.required_count(), 2);
    assert_eq!(d.objects_offered(), vec![bears, first, second]);
    g.respond(d.player, d.id, d.pick_objects(vec![bears, second]))
        .unwrap();
    assert!(until_sacrifice(&mut g).is_none());
    assert_eq!(zone(&g, bears), Zone::Graveyard { owner: PlayerId(1) });
    assert_eq!(zone(&g, second), Zone::Graveyard { owner: PlayerId(1) });
    assert_eq!(zone(&g, first), Zone::Battlefield);
    assert_eq!(zone(&g, other), Zone::Battlefield);
    checked(&g);
    assert_recoverable((&g).into());
}

/// CR 508.5: the controller of the attacked planeswalker is the defending
/// player. The planeswalker itself can be one of the sacrificed permanents.
#[test]
fn annihilator_binds_the_attacked_planeswalkers_controller() {
    let mut g = Game::new(prepare(
        board(
            &[ULAMOGS_CRUSHER, crate::planeswalker::JACE],
            TurnStep::BeginningCombat,
        )
        .permanent_or_hand("Ulamog's Crusher", 0, 0, false)
        .permanent_or_hand("Jace Beleren", 1, 1, false)
        .permanent_or_hand("Island", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Island", 2, 2, false),
    ));
    let [jace, island, bears, other] = [1, 2, 3, 4].map(|i| Driver::object(&g, i));
    let d = crate::evasion::until(&mut g, &Reason::Attackers);
    let defender = d.index(&Candidate::Object { object: jace }).unwrap();
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![defender]],
        },
    )
    .unwrap();

    let d = until_sacrifice(&mut g).expect("the defending planeswalker controller sacrifices");
    assert_eq!((d.player, d.required_count()), (PlayerId(1), 2));
    assert_eq!(d.objects_offered(), vec![jace, island, bears]);
    let answer = d.pick_objects(vec![jace, island]);
    g.respond(d.player, d.id, answer).unwrap();
    assert!(until_sacrifice(&mut g).is_none());
    assert_eq!(zone(&g, jace), Zone::Graveyard { owner: PlayerId(1) });
    assert_eq!(zone(&g, other), Zone::Battlefield);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Hammer Dropper (5 power) attacks with Blade Instructor (3), Grizzly Bears
/// (2) and Ulamog's Crusher (8) while another Bears stays home. Dropper's
/// mentor offers only the attacking creatures of lesser power, Instructor
/// and the attacking Bears, never itself, the larger Crusher or the
/// creature at home (CR 702.134a). Instructor's mentor offers only the
/// Bears. Each puts its counter on its target.
#[test]
fn mentor_targets_an_attacking_creature_with_lesser_power() {
    let mut g = Game::with_trace(
        prepare(
            board(
                &[HAMMER_DROPPER, BLADE_INSTRUCTOR, ULAMOGS_CRUSHER],
                TurnStep::BeginningCombat,
            )
            .permanent_or_hand("Hammer Dropper", 0, 0, false)
            .permanent_or_hand("Blade Instructor", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Ulamog's Crusher", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let [dropper, instructor, bears, crusher, home] =
        [0, 1, 2, 3, 4].map(|i| Driver::object(&g, i));
    let defender = PlayerId(1);
    let attacks = [
        (dropper, defender),
        (instructor, defender),
        (bears, defender),
        (crusher, defender),
    ];
    let mut offered = attack(&mut g, &attacks, first_of(&[instructor, bears]));
    // The Crusher's annihilator has nothing to target.
    offered.iter_mut().for_each(|o| o.sort());
    offered.sort_by_key(|o| std::cmp::Reverse(o.len()));
    assert_eq!(offered, [vec![instructor, bears], vec![bears]]);
    assert!(!offered.concat().contains(&home));
    checked(&g);
    assert!(until_sacrifice(&mut g).is_none());
    assert_eq!(plus_one(&g, instructor), Quantity::from(1));
    assert_eq!(plus_one(&g, bears), Quantity::from(1));
    assert_eq!(plus_one(&g, dropper), Quantity::zero());
    assert_eq!(plus_one(&g, crusher), Quantity::zero());
    assert_recoverable((&g).into());
}

/// Hammer Dropper's mentor targets an attacker; in response Disfigure gives
/// Dropper -2/-2 and it dies as a 3/0. On resolution "this creature's
/// power" is its last known power, 3 (CR 608.2b, 113.7a): an attacking
/// Grizzly Bears (2) is still a legal target and gets the counter, but Blade
/// Instructor (3) is not and gets none. Printed power would allow both.
/// (Instructor's own mentor has no lesser attacker beside Dropper and is
/// removed.)
#[test]
fn mentor_rechecks_the_departed_source_by_last_known_power() {
    for (attacker, counters) in [("Grizzly Bears", 1), ("Blade Instructor", 0)] {
        let mut g = Game::with_trace(
            prepare(
                board(
                    &[HAMMER_DROPPER, BLADE_INSTRUCTOR],
                    TurnStep::BeginningCombat,
                )
                .permanent_or_hand("Hammer Dropper", 0, 0, false)
                .permanent_or_hand(attacker, 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Disfigure", 0, 0, true),
            ),
            TraceMode::Detailed,
        );
        let [dropper, target] = [0, 1].map(|i| Driver::object(&g, i));
        attack(
            &mut g,
            &[(dropper, PlayerId(1)), (target, PlayerId(1))],
            first_of(&[target]),
        );
        assert_eq!(g.state.rules.stack.len(), 1);
        cast_at(&mut g, 3, dropper, 2);
        assert!(until_sacrifice(&mut g).is_none());
        assert_eq!(zone(&g, dropper), Zone::Graveyard { owner: PlayerId(0) });
        assert_eq!(plus_one(&g, target), Quantity::from(counters), "{attacker}");
        checked(&g);
        assert_recoverable((&g).into());
    }
}
