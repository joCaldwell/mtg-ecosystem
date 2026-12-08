//! CR 122.1, 603.3a, 603.4, 608.2c, 608.2h, 614.1: a resolving "if" reads
//! its own triggered source's counters at that point of the resolution:
//! live on the battlefield, as it last existed once it left or phased out.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::CounterKind;

const DRAGSTER: &str = record!("6aa96a6e-9a88-4662-aa26-b4c16c0ef650");
const AYARA: &str = record!("ff3936bb-3281-4260-84de-1f65dbfbe993");
const BASTION: &str = record!("9fb8cd81-403a-4988-8f1c-b8eccf8abd9c");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
const REALITY_RIPPLE: &str = record!("504d5c29-7c37-4c31-8549-2a49eeef74c8");
const BATTLEGROWTH: &str = record!("650bf82e-7f83-470c-bf4a-34281bfe9341");
const HARDENED_SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");
const CORPSEJACK: &str = record!("ca0cc02b-b106-4eca-9388-d4b48dd3be49");
const A: PlayerId = PlayerId(0);

fn velocity(g: &Game, dragster: ObjectId) -> Quantity {
    g.current(dragster)
        .unwrap()
        .counter_count(&CounterKind::Named {
            name: "velocity".into(),
        })
}

fn is_creature(g: &Game, object: ObjectId) -> bool {
    g.characteristics(object)
        .is_ok_and(|c| c.has_type(CardKind::Creature))
}

fn priority_to_a(d: &Decision<Rules>) -> bool {
    d.reason == Reason::Priority && d.player == A
}

/// Answer every decision until `stop`: pass priority, declare each listed
/// attack for the seat that controls it, let A make `blocks`, and order
/// triggers as offered.
fn play(
    g: &mut Game,
    attacks: &[(ObjectId, PlayerId)],
    blocks: &[(ObjectId, ObjectId)],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) {
    for _ in 0..4096 {
        let d = Driver::request(g, u64::MAX);
        if stop(g, &d) {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(
                attacks
                    .iter()
                    .copied()
                    .filter(|(attacker, _)| {
                        g.current(*attacker)
                            .is_ok_and(|o| o.controller == d.player && !o.tapped)
                    })
                    .collect(),
            ),
            Reason::Blockers if d.player == A => d.block(blocks.to_vec()),
            Reason::Blockers => d.block(vec![]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the board never reached its stop");
}

/// A crews the Vehicle with `member` at the beginning of combat on `turn`,
/// whoever's turn it is, and the Crew ability resolves (CR 702.122a).
fn crew(g: &mut Game, turn: u64, dragster: ObjectId, member: ObjectId) {
    play(g, &[], &[], |g, d| {
        priority_to_a(d) && g.turn().number == turn && g.turn().step == TurnStep::BeginningCombat
    });
    Driver::action(
        g,
        Action::ActivateAbility {
            object: dragster,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    loop {
        let d = Driver::request(g, u64::MAX);
        if !matches!(d.reason, Reason::ChosenObjectCost { .. }) {
            break;
        }
        let pick = if d.objects_offered().contains(&member) {
            d.pick_one(&Candidate::Object { object: member }).unwrap()
        } else {
            Answer::Pick {
                picks: vec![vec![]],
            }
        };
        g.respond(d.player, d.id, pick).unwrap();
    }
    assert!(g.current(member).unwrap().tapped);
    play(g, &[], &[], |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
    assert!(is_creature(g, dragster));
}

/// Play to `turn`'s end-of-combat trigger with A holding priority over it.
fn end_of_combat(
    g: &mut Game,
    turn: u64,
    attacks: &[(ObjectId, PlayerId)],
    blocks: &[(ObjectId, ObjectId)],
) {
    play(g, attacks, blocks, |g, d| {
        priority_to_a(d)
            && g.turn().number == turn
            && g.turn().step == TurnStep::EndCombat
            && triggered(g)
    });
    checked(g);
}

/// Resolve the stack in the current step.
fn resolve(g: &mut Game) {
    play(g, &[], &[], |g, d| {
        d.reason == Reason::Priority
            && g.state.rules.stack.is_empty()
            && g.state.rules.pending_triggers.is_empty()
    });
    checked(g);
}

struct Dragster {
    g: Game,
    dragster: ObjectId,
    crew: [ObjectId; 2],
    bastion: ObjectId,
    /// Each opponent's Grizzly Bears, by seat 1, 2 and 3.
    attackers: [ObjectId; 3],
    first: u64,
}

impl Dragster {
    fn fork(&self) -> Self {
        Self {
            g: self.g.fork(),
            ..*self
        }
    }
}

/// A's Daredevil Dragster attacks on A's first turn and gets its first
/// velocity counter; nothing else happens. A also controls two crew
/// members, Karn's Bastion and lands, and holds Disenchant and Reality
/// Ripple; B, C and D each control a creature.
fn dragster() -> Dragster {
    let mut definitions = compiled(&[DRAGSTER], true);
    definitions.extend(compiled(&[BASTION, DISENCHANT, REALITY_RIPPLE], false));
    let mut setup = board_with(definitions, TurnStep::PrecombatMain)
        .permanent_or_hand("Daredevil Dragster", 0, 0, false) // 0
        .permanent_or_hand("Grizzly Bears", 0, 0, false) // 1
        .permanent_or_hand("Grizzly Bears", 0, 0, false) // 2
        .permanent_or_hand("Karn's Bastion", 0, 0, false) // 3
        .permanent_or_hand("Disenchant", 0, 0, true) // 4
        .permanent_or_hand("Grizzly Bears", 1, 1, false) // 5
        .permanent_or_hand("Grizzly Bears", 2, 2, false) // 6
        .permanent_or_hand("Grizzly Bears", 3, 3, false); // 7
    for land in ["Island", "Island", "Island", "Island", "Plains", "Plains"] {
        setup = setup.permanent_or_hand(land, 0, 0, false); // 8..13
    }
    setup = setup
        .permanent_or_hand("Reality Ripple", 0, 0, true) // 14
        .permanent_or_hand("Island", 0, 0, false); // 15
    // A, B, C and D each have six Islands in their library.
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    assert_eq!(g.active_player(), Some(A));
    let first = g.turn().number;
    let dragster = Driver::object(&g, 0);
    let crew_members = [Driver::object(&g, 1), Driver::object(&g, 2)];
    let attackers = [5, 6, 7].map(|card| Driver::object(&g, card));
    crew(&mut g, first, dragster, crew_members[0]);
    end_of_combat(&mut g, first, &[(dragster, PlayerId(1))], &[]);
    assert_eq!(velocity(&g, dragster), 0.into());
    let before = hand(&g, 0);
    resolve(&mut g);
    // One counter is fewer than two: no sacrifice and no draw.
    assert_eq!(velocity(&g, dragster), 1.into());
    assert_eq!(g.zone(dragster), Some(Zone::Battlefield));
    assert_eq!(hand(&g, 0), before);
    assert_recoverable((&g).into());
    let bastion = Driver::object(&g, 3);
    Dragster {
        g,
        dragster,
        crew: crew_members,
        bastion,
        attackers,
        first,
    }
}

/// How the second end-of-combat trigger is answered while it waits.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Response {
    None,
    /// Karn's Bastion proliferates the velocity counter, then Disenchant
    /// destroys the Vehicle.
    SecondCounterThenLeave,
    /// Disenchant destroys the Vehicle at one counter.
    Leave,
    /// Karn's Bastion proliferates, then Reality Ripple phases the Vehicle
    /// out.
    SecondCounterThenPhase,
}

fn respond(s: &mut Dragster, response: Response) {
    let g = &mut s.g;
    if matches!(
        response,
        Response::SecondCounterThenLeave | Response::SecondCounterThenPhase
    ) {
        Driver::action(
            g,
            Action::ActivateAbility {
                object: s.bastion,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pay(g, &[8, 9, 10, 11]);
        crate::proliferate(g, 0, &[(s.dragster, true)], None);
        play(g, &[], &[], |g, d| priority_to_a(d) && triggered(g));
        assert_eq!(velocity(g, s.dragster), 2.into());
    }
    match response {
        Response::SecondCounterThenLeave | Response::Leave => {
            Driver::cast(g, CardId(4));
            Driver::pick_object(g, s.dragster);
            Driver::pay(g, &[12, 13]);
            play(g, &[], &[], |g, d| priority_to_a(d) && triggered(g));
            assert!(g.current(s.dragster).is_err());
            assert_eq!(
                g.zone(Driver::object(g, 0)),
                Some(Zone::Graveyard { owner: A })
            );
            assert_recoverable((&*g).into());
        }
        Response::SecondCounterThenPhase => {
            Driver::cast(g, CardId(14));
            Driver::pick_object(g, s.dragster);
            Driver::pay(g, &[12, 15]);
            play(g, &[], &[], |g, d| priority_to_a(d) && triggered(g));
            assert!(g.current(s.dragster).unwrap().phased_out.is_some());
            assert_recoverable((&*g).into());
        }
        Response::None => {}
    }
}

/// The second combat: on A's next turn the Vehicle attacks; on another
/// seat's turn it blocks that seat's attacker. The trigger is A's either
/// way, and A draws (CR 603.3a).
fn second_combat(s: &mut Dragster, seat: u8, response: Response) {
    let turn = s.first + 4 + u64::from(seat);
    crew(&mut s.g, turn, s.dragster, s.crew[0]);
    assert_eq!(s.g.active_player(), Some(PlayerId(seat)));
    if seat == 0 {
        end_of_combat(&mut s.g, turn, &[(s.dragster, PlayerId(1))], &[]);
    } else {
        let attacker = s.attackers[usize::from(seat) - 1];
        end_of_combat(&mut s.g, turn, &[(attacker, A)], &[(s.dragster, attacker)]);
        assert_ne!(s.g.zone(attacker), Some(Zone::Battlefield));
    }
    assert_eq!(velocity(&s.g, s.dragster), 1.into());
    assert_recoverable((&s.g).into());
    respond(s, response);
}

fn hands(g: &Game) -> [usize; 4] {
    [0, 1, 2, 3].map(|seat| hand(g, seat))
}

/// CR 608.2c, 603.3a: the placement makes two, so the Vehicle is
/// sacrificed and its controller draws two, on every seat's turn.
#[test]
fn daredevil_dragster_reaches_two_on_every_seats_turn() {
    let base = dragster();
    for seat in 0..4u8 {
        let mut s = base.fork();
        second_combat(&mut s, seat, Response::None);
        let before = hands(&s.g);
        resolve(&mut s.g);
        assert!(s.g.current(s.dragster).is_err(), "seat {seat}");
        let mut expected = before;
        expected[0] += 2;
        assert_eq!(hands(&s.g), expected, "seat {seat}");
        assert_recoverable((&s.g).into());
    }
}

/// CR 608.2h, 609.3: once the Vehicle left, the placement does nothing
/// and the "if" reads it as it last existed: with the second counter put
/// on in response it had two, so A draws two (and the sacrifice is
/// impossible). Without it, it had one: nothing more happens. A read of
/// the stack-time facts, or of "one was put", would get both wrong.
#[test]
fn daredevil_dragster_reads_its_departure_counters_on_every_seats_turn() {
    let base = dragster();
    for seat in 0..4u8 {
        for (response, drawn) in [(Response::SecondCounterThenLeave, 2), (Response::Leave, 0)] {
            let mut s = base.fork();
            second_combat(&mut s, seat, response);
            let before = hands(&s.g);
            let graveyard = Driver::object(&s.g, 0);
            resolve(&mut s.g);
            let mut expected = before;
            expected[0] += drawn;
            assert_eq!(hands(&s.g), expected, "seat {seat} {response:?}");
            assert_eq!(s.g.zone(graveyard), Some(Zone::Graveyard { owner: A }));
            assert_eq!(velocity(&s.g, graveyard), 0.into());
            assert_recoverable((&s.g).into());
        }
    }
}

/// CR 702.26b, 608.2h: a phased-out source is read as it phased out (two
/// counters): A draws two, while the placement and the sacrifice do
/// nothing. Once it phases in at A's untap step its live count is read
/// again.
#[test]
fn daredevil_dragster_reads_its_phased_out_counters() {
    let base = dragster();
    let mut s = base.fork();
    second_combat(&mut s, 0, Response::SecondCounterThenPhase);
    let before = hands(&s.g);
    play(&mut s.g, &[], &[], |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
    checked(&s.g);
    let mut expected = before;
    expected[0] += 2;
    assert_eq!(hands(&s.g), expected);
    assert!(s.g.current(s.dragster).unwrap().phased_out.is_some());
    assert_eq!(velocity(&s.g, s.dragster), 2.into());

    let turn = s.first + 8;
    crew(&mut s.g, turn, s.dragster, s.crew[0]);
    assert!(s.g.current(s.dragster).unwrap().phased_out.is_none());
    assert_eq!(velocity(&s.g, s.dragster), 2.into());
    play(&mut s.g, &[(s.dragster, PlayerId(1))], &[], |g, d| {
        priority_to_a(d) && g.turn().step == TurnStep::EndCombat && triggered(g)
    });
    let before = hands(&s.g);
    play(&mut s.g, &[], &[], |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
    checked(&s.g);
    assert!(s.g.current(s.dragster).is_err());
    let mut expected = before;
    expected[0] += 2;
    assert_eq!(hands(&s.g), expected);
}

/// Ayara's Oathsworn with three +1/+1 counters attacks B; `replacement`
/// (Hardened Scales or Corpsejack Menace) is cast after the counters.
fn ayara(replacement: Option<&str>) -> (Game, ObjectId) {
    let mut definitions = compiled(&[AYARA], true);
    definitions.extend(compiled(
        &[BATTLEGROWTH, HARDENED_SCALES, CORPSEJACK],
        false,
    ));
    let mut setup = board_with(definitions, TurnStep::PrecombatMain)
        .permanent_or_hand("Ayara's Oathsworn", 0, 0, false) // 0
        .permanent_or_hand(replacement.unwrap_or("Hardened Scales"), 0, 0, true); // 1
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Battlegrowth", 0, 0, true); // 2..5
    }
    for land in [
        "Forest", "Forest", "Forest", "Forest", "Forest", "Forest", "Swamp", "Swamp",
    ] {
        setup = setup.permanent_or_hand(land, 0, 0, false); // 6..13
    }
    let setup = setup.library_card("Grizzly Bears", 0).seed([44; 32]);
    // A, B, C and D each have six Islands in their library.
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let ayara = Driver::object(&g, 0);
    for (card, land) in [(2, 6), (3, 7), (4, 8)] {
        Driver::cast(&mut g, CardId(card));
        Driver::pick_object(&mut g, ayara);
        Driver::pay(&mut g, &[land]);
        resolve(&mut g);
    }
    assert_eq!(g.current(ayara).unwrap().plus_one_counters, 3.into());
    if let Some(name) = replacement {
        Driver::cast(&mut g, CardId(1));
        let lands: &[u32] = if name == "Hardened Scales" {
            &[9]
        } else {
            &[9, 10, 12, 13]
        };
        Driver::pay(&mut g, lands);
        resolve(&mut g);
    }
    assert_eq!(g.current(ayara).unwrap().plus_one_counters, 3.into());
    play(&mut g, &[(ayara, PlayerId(1))], &[], |g, d| {
        priority_to_a(d) && g.turn().step == TurnStep::CombatDamage && triggered(g)
    });
    checked(&g);
    (g, ayara)
}

/// CR 608.2c: the placement makes four, so A searches for a card. The
/// search is hidden from every opponent, before and after a restore while
/// it is open (CR 701.23e).
#[test]
fn ayara_searches_when_the_placement_makes_four() {
    let (mut g, ayara) = ayara(None);
    let before = hands(&g);
    play(&mut g, &[], &[], |_, d| d.reason == Reason::SearchLibrary);
    assert_eq!(g.current(ayara).unwrap().plus_one_counters, 4.into());
    assert_recoverable_pending(&g);
    let mut restored = restore_snapshot(&g, &g.snapshot().unwrap());
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!((d.reason.clone(), d.player), (Reason::SearchLibrary, A));
    assert_eq!(Driver::request(&mut restored, u64::MAX), d);
    let bears = d
        .objects_offered()
        .into_iter()
        .find(|&o| {
            g.characteristics(o)
                .is_ok_and(|c| c.has_type(CardKind::Creature))
        })
        .unwrap();
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Object { object: bears }).unwrap(),
    )
    .unwrap();
    resolve(&mut g);
    let mut expected = before;
    expected[0] += 1;
    assert_eq!(hands(&g), expected);
    for seat in 1..4u8 {
        let QueryResult::Complete(QueryValue::Observation(o)) = g
            .player_session(PlayerId(seat))
            .observe(Budget::unlimited())
        else {
            panic!("expected permitted observation");
        };
        assert!(
            o.view
                .objects
                .iter()
                .filter(|v| v.zone == Zone::Hand { owner: A })
                .all(|v| v.characteristics.is_none()),
            "seat {seat} sees A's hand"
        );
    }
    assert_recoverable((&g).into());
}

/// CR 614.1, 608.2c: Hardened Scales and Corpsejack Menace each make the
/// placement two, so Ayara has five: "exactly four" is false and nothing
/// is searched. A shortcut over the printed "a counter" would search.
#[test]
fn ayara_reads_the_replaced_placement() {
    for replacement in ["Hardened Scales", "Corpsejack Menace"] {
        let (mut g, ayara) = ayara(Some(replacement));
        let before = hands(&g);
        play(&mut g, &[], &[], |g, d| {
            assert_ne!(d.reason, Reason::SearchLibrary, "{replacement}");
            d.reason == Reason::Priority && g.state.rules.stack.is_empty()
        });
        assert_eq!(
            g.current(ayara).unwrap().plus_one_counters,
            5.into(),
            "{replacement}"
        );
        assert_eq!(hands(&g), before, "{replacement}");
        assert_recoverable((&g).into());
    }
}

/// CR 603.4: a fourth counter put on in response fails the intervening
/// "if" on resolution, so nothing happens, not even the placement.
#[test]
fn ayara_does_nothing_when_a_response_makes_four() {
    let (mut g, ayara) = ayara(None);
    Driver::cast(&mut g, CardId(5));
    Driver::pick_object(&mut g, ayara);
    Driver::pay(&mut g, &[11]);
    let before = hands(&g);
    play(&mut g, &[], &[], |g, d| {
        assert_ne!(d.reason, Reason::SearchLibrary);
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
    assert_eq!(g.current(ayara).unwrap().plus_one_counters, 4.into());
    assert_eq!(intervening(&g, ayara), [(true, true), (false, false)]);
    assert_eq!(hands(&g), before);
    assert_recoverable((&g).into());
}
