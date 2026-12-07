//! CR 113.7a, 400.7, 702.146b and 712.11a: a permanent cast with disturb
//! enters with its back face up, and a trigger of that permanent on the
//! stack names the incarnation that entered so. A saved game with such a
//! trigger on the stack restores and plays on, also after its source left.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

/// Overwhelmed Archivist // Archive Haunt: "Disturb {3}{U}" // "Whenever
/// this creature attacks, draw a card, then discard a card." and "If
/// Archive Haunt would be put into a graveyard from anywhere, exile it
/// instead."
const ARCHIVIST: &str =
    include_str!("../../../../../tests/fixtures/cards/13c90d78-cfb1-4d40-a35e-1fd170450b45.json");
/// Lunarch Veteran // Luminous Phantom: "Disturb {1}{W}" // "Whenever
/// another creature you control leaves the battlefield, you gain 1 life."
const VETERAN: &str =
    include_str!("../../../../../tests/fixtures/cards/0761a0e7-d443-4bab-bb15-307c83d4a6a1.json");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const GRAVEYARD: Zone = Zone::Graveyard { owner: P0 };

fn top_triggered(g: &Game) -> bool {
    g.state
        .rules
        .stack
        .last()
        .is_some_and(|entry| matches!(entry.kind, StackKind::Triggered { .. }))
}

/// Pass (and declare `attacker` at seat 1 once it can attack) until `stop`;
/// `watch` runs at every decision on the way.
fn drive(
    g: &mut Game,
    attacker: Option<ObjectId>,
    mut watch: impl FnMut(&Game),
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    for _ in 0..400 {
        let d = Driver::request(g, u64::MAX);
        watch(g);
        if stop(g, &d) {
            return d;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => match attacker {
                Some(attacker) if d.player == P0 && g.state.rules.turn.number > 1 => {
                    d.attack(vec![(attacker, P1)])
                }
                _ => d.attack(vec![]),
            },
            Reason::Blockers => d.block(vec![]),
            ref other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the stop condition never held");
}

/// Cast card 0 from seat 0's graveyard transformed, paying with `lands`.
fn disturb(g: &mut Game, lands: &[u32]) -> ObjectId {
    let card = g.state.rules.objects[&CardId(0)].id;
    Driver::action(g, Action::CastBackFace { card });
    Driver::pay(g, lands);
    settle(g);
    let permanent = &g.state.rules.objects[&CardId(0)];
    assert_eq!(
        (permanent.zone, permanent.id.face),
        (Zone::Battlefield, CardFace::Back)
    );
    permanent.id
}

/// The trigger on top of the stack names `source`, the back-face
/// incarnation. The state checks accept it, and the saved game restores
/// into a game that continues from it.
fn restore_with_trigger(g: &Game, source: ObjectId) -> Game {
    let entry = g.state.rules.stack.last().unwrap();
    assert!(matches!(entry.kind, StackKind::Triggered { .. }));
    assert_eq!(entry.source, Some(source));
    assert_eq!(source.face, CardFace::Back);
    checked(g);
    assert_recoverable(g.into());
    let restored = restore_snapshot(g, &g.snapshot().unwrap());
    assert_eq!(restored.state, g.state);
    restored
}

/// Archive Haunt, cast with disturb on turn 1, attacks seat 1 on seat 0's
/// next turn; its trigger is on the stack.
fn haunt_attacks() -> (Game, ObjectId) {
    let mut b = board(&[(ARCHIVIST, None)]).card("Overwhelmed Archivist", 0, 0, GRAVEYARD);
    for _ in 0..4 {
        b = b.permanent_or_hand("Island", 0, 0, false);
    }
    b = b.permanent_or_hand("Murder", 1, 1, true);
    for _ in 0..3 {
        b = b.permanent_or_hand("Swamp", 1, 1, false);
    }
    let mut g = Game::with_trace(b.libraries("Island", 3).prepare(), TraceMode::Detailed);
    let haunt = disturb(&mut g, &[1, 2, 3, 4]);
    // The permanent keeps the face it entered with through each seat's turn.
    let mut seats = std::collections::BTreeSet::new();
    drive(
        &mut g,
        Some(haunt),
        |g| {
            assert_eq!(g.state.rules.objects[&CardId(0)].id, haunt);
            seats.insert(g.state.rules.active);
        },
        |g, _| top_triggered(g),
    );
    assert_eq!(seats.len(), 4);
    assert_eq!(g.state.rules.active, Some(P0));
    (g, haunt)
}

/// Resolve the loot on top of the stack in `g`: seat 0 draws, then
/// discards the card it drew.
fn resolve_loot(g: &mut Game) {
    let zone_len = |g: &Game, zone: Zone| {
        g.state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == zone)
            .count()
    };
    let hand = Zone::Hand { owner: P0 };
    let library = Zone::Library { owner: P0 };
    let before = [hand, library, GRAVEYARD].map(|zone| zone_len(g, zone));
    let d = drive(g, None, |_| {}, |_, d| d.reason == Reason::ResolveDiscard);
    assert_eq!((d.player, d.required_count()), (P0, 1));
    let drawn = *d.objects_offered().last().unwrap();
    Driver::answer(g, 1, d.pick_objects(vec![drawn]));
    settle(g);
    assert_eq!(
        [hand, library, GRAVEYARD].map(|zone| zone_len(g, zone)),
        [before[0], before[1] - 1, before[2] + 1]
    );
}

#[test]
fn disturbed_attack_trigger_restores_and_resolves() {
    let (g, haunt) = haunt_attacks();
    let mut restored = restore_with_trigger(&g, haunt);
    resolve_loot(&mut restored);
}

#[test]
fn disturbed_trigger_restores_after_its_source_is_exiled() {
    let (mut g, haunt) = haunt_attacks();
    let trigger = g.state.rules.stack.last().unwrap().id;
    // Seat 1 answers the trigger by killing its source, which its own
    // replacement exiles instead (CR 614.6); the trigger still resolves.
    drive(&mut g, None, |_| {}, |_, d| d.player == P1);
    Driver::cast(&mut g, CardId(5));
    let reason = Driver::request(&mut g, 1).reason;
    pick(&mut g, 1, reason, &[Candidate::Object { object: haunt }]);
    Driver::pay(&mut g, &[6, 7, 8]);
    drive(
        &mut g,
        None,
        |_| {},
        |g, _| g.state.rules.stack.last().map(|e| e.id) == Some(trigger),
    );
    let exiled = &g.state.rules.objects[&CardId(0)];
    assert_eq!(
        (exiled.zone, exiled.id.face),
        (Zone::Exile, CardFace::Front)
    );
    assert_ne!(exiled.id, haunt);
    let mut restored = restore_with_trigger(&g, haunt);
    resolve_loot(&mut restored);
}

#[test]
fn disturbed_leave_trigger_restores_and_resolves() {
    let mut g = Game::with_trace(
        board(&[(VETERAN, None)])
            .card("Lunarch Veteran", 0, 0, GRAVEYARD)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Murder", 1, 1, true)
            .permanent_or_hand("Swamp", 1, 1, false)
            .permanent_or_hand("Swamp", 1, 1, false)
            .permanent_or_hand("Swamp", 1, 1, false)
            .libraries("Island", 3)
            .prepare(),
        TraceMode::Detailed,
    );
    let phantom = disturb(&mut g, &[1, 2]);
    let bears = Driver::object(&g, 3);
    Driver::pass(&mut g);
    Driver::cast(&mut g, CardId(4));
    let reason = Driver::request(&mut g, 1).reason;
    pick(&mut g, 1, reason, &[Candidate::Object { object: bears }]);
    Driver::pay(&mut g, &[5, 6, 7]);
    drive(&mut g, None, |_| {}, |g, _| top_triggered(g));
    let life = |g: &Game| g.state.rules.players[0].life.clone();
    let mut gained = life(&g);
    gained.add(&Quantity::from(1));
    let mut restored = restore_with_trigger(&g, phantom);
    settle(&mut restored);
    assert_eq!(life(&restored), gained);
}
