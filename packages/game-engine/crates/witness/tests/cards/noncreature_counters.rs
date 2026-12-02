//! Counters on a permanent that is not a creature, from exact current-cut
//! source on private boards. Counters of every kind go on any permanent
//! (CR 122.1, 122.6); +1/+1 counters change P/T only while it is a
//! creature (CR 122.1a, 208.3, 613.4c) and a keyword counter grants its
//! keyword to any permanent (CR 122.1b). A placement is skipped only when
//! its recipient has left. Every board is checked for state validity, an
//! exact snapshot round trip and journal recovery.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::CounterKind;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}
const OKIBA: &str = record!("142409ce-1187-4554-bc07-6432c4d22dbc");
const COPTER: &str = record!("49136bdc-bc50-49a2-999a-1ef9c16ea130");
const PROPER_BURIAL: &str = record!("e5bf77c2-a9b2-4366-8412-e263160403c1");
const DREADMOBILE: &str = record!("51cc270d-55c8-4b6b-a6d7-f98d7b8e5185");
const LIGHT_THE_WAY: &str = record!("83917116-d2d8-4701-a79f-af17486706ae");
const WHERE_WERE_GOING: &str = record!("bbb4643a-4bc6-4860-95e5-6f69cd1aebbe");
const HELIOD: &str = record!("63e596a2-9126-4af6-8782-c38687d664ad");
const SACRED_NECTAR: &str = record!("30870ee5-6ad7-48a9-983e-d3b018f2344f");
const BARRINS_CODEX: &str = record!("f7c237e6-17a4-4e72-8cc3-456aec738394");

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let r = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = r else {
            panic!("no lower {r:?}");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "noncreature-counters")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([7; 32])
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
    assert_recoverable(g.into());
}

fn settle(g: &mut Game) {
    for _ in 0..24 {
        let d = Driver::request(g, u64::MAX);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            return;
        }
        Driver::pass(g);
    }
    panic!("stack did not empty");
}

/// Answer mode and target decisions until payment, picking `target`; the
/// offered targets must be exactly `offered` when it is given.
fn choose(g: &mut Game, target: ObjectId, offered: Option<&[ObjectId]>) {
    loop {
        let d = Driver::request(g, u64::MAX);
        match d.reason {
            Reason::ChooseModes => {
                let first = d
                    .candidates
                    .iter()
                    .find(|c| matches!(c, Candidate::Modes { mask: 1, .. }))
                    .unwrap()
                    .clone();
                g.respond(d.player, d.id, d.pick_one(&first).unwrap())
                    .unwrap();
            }
            Reason::Targets { .. } => {
                if let Some(offered) = offered {
                    let mut got = d.objects_offered();
                    got.sort();
                    assert_eq!(got, offered);
                }
                g.respond(
                    d.player,
                    d.id,
                    d.pick_one(&Candidate::Object { object: target }).unwrap(),
                )
                .unwrap();
            }
            _ => return,
        }
    }
}

/// Seat 1's permitted view of the one battlefield object carrying counters.
fn viewed(g: &Game) -> mtg_core::VisibleObject {
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        g.player_session(PlayerId(1)).observe(Budget::unlimited())
    else {
        panic!("expected permitted observation");
    };
    let mut found = observation.view.objects.into_iter().filter(|o| {
        o.zone == Zone::Battlefield
            && (o.plus_one_counters > Quantity::zero() || !o.counters.is_empty())
    });
    let o = found.next().unwrap();
    assert!(found.next().is_none());
    o
}

/// Okiba Salvage returns Smuggler's Copter and puts two +1/+1 counters on
/// it (CR 122.1). Uncrewed it has no P/T (CR 208.3); crewed, the counters
/// apply in layer 7c (CR 613.4c): 3/3 + 2.
#[test]
fn okiba_salvage_returns_a_vehicle_with_counters() {
    let gy = Zone::Graveyard { owner: PlayerId(0) };
    let mut b = board(&[OKIBA, COPTER, PROPER_BURIAL])
        .permanent_or_hand("Okiba Salvage", 0, 0, true) // 0
        .card("Smuggler's Copter", 0, 0, gy) // 1
        .permanent_or_hand("Proper Burial", 0, 0, false) // 2
        .permanent_or_hand("Grizzly Bears", 0, 0, false); // 3
    for _ in 0..5 {
        b = b.permanent_or_hand("Swamp", 0, 0, false); // 4..8
    }
    let mut g = Game::new(b.libraries("Island", 8).prepare());
    let card = Driver::object(&g, 1);
    Driver::cast(&mut g, CardId(0));
    choose(&mut g, card, None);
    Driver::pay(&mut g, &[4, 5, 6, 7, 8]);
    settle(&mut g);
    let copter = Driver::object(&g, 1);
    assert_eq!(g.zone(copter), Some(Zone::Battlefield));
    assert_eq!(g.current(copter).unwrap().plus_one_counters, 2.into());
    let c = g.characteristics(copter).unwrap();
    assert!(!c.has_type(CardKind::Creature));
    assert_eq!(c.power, None);
    let seen = viewed(&g);
    assert_eq!(seen.plus_one_counters, 2.into());
    let pt = |o: &mtg_core::VisibleObject| {
        let c = o.characteristics.as_ref().unwrap();
        (c.power.clone(), c.toughness.clone())
    };
    assert_eq!(pt(&seen), (None, None));
    checked(&g);

    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: copter,
            ability: 0,
        },
    );
    loop {
        let d = Driver::request(&mut g, u64::MAX);
        match d.reason {
            Reason::ChosenObjectCost { .. } => {
                let crew = Driver::object(&g, 3);
                let pick = if d.objects_offered().is_empty() || g.current(crew).unwrap().tapped {
                    Answer::Pick {
                        picks: vec![vec![]],
                    }
                } else {
                    d.pick_one(&Candidate::Object { object: crew }).unwrap()
                };
                g.respond(d.player, d.id, pick).unwrap();
            }
            _ => break,
        }
    }
    settle(&mut g);
    let c = g.characteristics(copter).unwrap();
    assert!(c.has_type(CardKind::Creature));
    assert_eq!((c.power, c.toughness), (Some(5.into()), Some(5.into())));
    assert_eq!(pt(&viewed(&g)), (Some(5.into()), Some(5.into())));
    checked(&g);
}

/// Where We're Going... puts a flying counter on an uncrewed Dreadmobile:
/// it has flying (CR 122.1b, 613.1f) though it is not a creature.
#[test]
fn a_keyword_counter_on_a_noncreature_vehicle() {
    let mut g = Game::new(
        board(&[WHERE_WERE_GOING, DREADMOBILE])
            .permanent_or_hand("Where We're Going...", 0, 0, true) // 0
            .permanent_or_hand("Dreadmobile", 0, 0, false) // 1
            .permanent_or_hand("Island", 0, 0, false) // 2
            .libraries("Island", 8)
            .prepare(),
    );
    let vehicle = Driver::object(&g, 1);
    Driver::cast(&mut g, CardId(0));
    choose(&mut g, vehicle, None);
    Driver::pay(&mut g, &[2]);
    settle(&mut g);
    let flying = CounterKind::Keyword {
        keyword: KeywordAbility::Flying,
    };
    assert_eq!(g.current(vehicle).unwrap().counter_count(&flying), 1.into());
    let c = g.characteristics(vehicle).unwrap();
    assert!(!c.has_type(CardKind::Creature));
    let seen = viewed(&g);
    assert_eq!(seen.counters.len(), 1);
    assert!(seen.keywords.contains(&KeywordAbility::Flying), "{seen:?}");
    checked(&g);
}

/// Dreadmobile: "{1}, Sacrifice another artifact or creature: Put a +1/+1
/// counter on this Vehicle." (CR 700.7, 122.1).
#[test]
fn dreadmobile_puts_its_counter_on_this_vehicle() {
    let mut g = Game::new(
        board(&[DREADMOBILE])
            .permanent_or_hand("Dreadmobile", 0, 0, false) // 0
            .permanent_or_hand("Grizzly Bears", 0, 0, false) // 1
            .permanent_or_hand("Swamp", 0, 0, false) // 2
            .libraries("Island", 8)
            .prepare(),
    );
    let vehicle = Driver::object(&g, 0);
    let bears = Driver::object(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: vehicle,
            ability: 0,
        },
    );
    loop {
        let d = Driver::request(&mut g, u64::MAX);
        match d.reason {
            Reason::ChosenObjectCost { .. } => {
                let a = if g.zone(bears) == Some(Zone::Battlefield)
                    && d.objects_offered().contains(&bears)
                {
                    d.pick_one(&Candidate::Object { object: bears }).unwrap()
                } else {
                    Answer::Pick {
                        picks: vec![vec![]],
                    }
                };
                g.respond(d.player, d.id, a).unwrap();
            }
            _ => break,
        }
    }
    Driver::pay(&mut g, &[2]);
    let d = Driver::request(&mut g, u64::MAX);
    if d.reason == Reason::SacrificeCost {
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Object { object: bears }).unwrap(),
        )
        .unwrap();
    }
    settle(&mut g);
    assert_eq!(g.zone(bears), None);
    assert_eq!(g.current(vehicle).unwrap().plus_one_counters, 1.into());
    assert!(
        !g.characteristics(vehicle)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    checked(&g);
}

/// Light the Way: "Put a +1/+1 counter on target creature or Vehicle.
/// Untap it." Proper Burial is not offered.
#[test]
fn light_the_way_targets_a_creature_or_vehicle() {
    let mut g = Game::new(
        board(&[LIGHT_THE_WAY, DREADMOBILE, PROPER_BURIAL])
            .permanent_or_hand("Light the Way", 0, 0, true) // 0
            .permanent_or_hand("Dreadmobile", 0, 0, false) // 1
            .permanent_or_hand("Proper Burial", 0, 0, false) // 2
            .permanent_or_hand("Grizzly Bears", 1, 1, false) // 3
            .permanent_or_hand("Plains", 0, 0, false) // 4
            .libraries("Island", 8)
            .prepare(),
    );
    let vehicle = Driver::object(&g, 1);
    let mut offered = vec![vehicle, Driver::object(&g, 3)];
    offered.sort();
    Driver::cast(&mut g, CardId(0));
    choose(&mut g, vehicle, Some(&offered));
    Driver::pay(&mut g, &[4]);
    settle(&mut g);
    assert_eq!(g.current(vehicle).unwrap().plus_one_counters, 1.into());
    checked(&g);
}

/// Heliod, Sun-Crowned: "Whenever you gain life, put a +1/+1 counter on
/// target creature or enchantment you control." Proper Burial can never
/// be a creature; it keeps the counter (CR 122.1, 208.3), and restore
/// admits it.
#[test]
fn heliod_puts_a_counter_on_an_enchantment() {
    let mut g = Game::new(
        board(&[HELIOD, SACRED_NECTAR, PROPER_BURIAL])
            .permanent_or_hand("Heliod, Sun-Crowned", 0, 0, false) // 0
            .permanent_or_hand("Proper Burial", 0, 0, false) // 1
            .permanent_or_hand("Sacred Nectar", 0, 0, true) // 2
            .permanent_or_hand("Plains", 0, 0, false) // 3
            .permanent_or_hand("Plains", 0, 0, false) // 4
            .libraries("Island", 8)
            .prepare(),
    );
    let burial = Driver::object(&g, 1);
    assert!(
        !g.characteristics(Driver::object(&g, 0))
            .unwrap()
            .has_type(CardKind::Creature)
    );
    Driver::cast(&mut g, CardId(2));
    Driver::pay(&mut g, &[3, 4]);
    for _ in 0..24 {
        let d = Driver::request(&mut g, u64::MAX);
        match d.reason {
            Reason::Targets { .. } => {
                g.respond(
                    d.player,
                    d.id,
                    d.pick_one(&Candidate::Object { object: burial }).unwrap(),
                )
                .unwrap();
            }
            Reason::Priority if g.state.rules.stack.is_empty() => break,
            Reason::Priority => Driver::pass(&mut g),
            ref other => panic!("{other:?}"),
        }
    }
    assert_eq!(g.current(burial).unwrap().plus_one_counters, 1.into());
    assert_eq!(g.characteristics(burial).unwrap().power, None);
    checked(&g);
}

/// Barrin's Codex is sacrificed in response to its own upkeep trigger, "you
/// may put a page counter on this artifact". The recipient has left, so
/// the choice is not offered and the step records that the player could
/// not act (CR 608.2d, 118.12): a following "if you do" reads it as not
/// performed. No counter is put, and the activation drew for the zero
/// counters the Codex last had (CR 608.2h).
#[test]
fn a_departed_recipient_is_not_offered_its_counter() {
    let mut b = board(&[BARRINS_CODEX]).permanent_or_hand("Barrin's Codex", 0, 0, false);
    for _ in 0..4 {
        b = b.permanent_or_hand("Island", 0, 0, false);
    }
    let mut g = Game::new(b.libraries("Island", 12).prepare());
    let codex = Driver::object(&g, 0);
    let turn = g.state.rules.turn.number;
    for _ in 0..400 {
        let d = Driver::request(&mut g, u64::MAX);
        let rules = &g.state.rules;
        if rules.turn.number > turn
            && rules.active == Some(PlayerId(0))
            && rules.turn.step == TurnStep::Upkeep
            && !rules.stack.is_empty()
        {
            assert_eq!(
                (d.reason.clone(), d.player),
                (Reason::Priority, PlayerId(0))
            );
            break;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            ref other => panic!("{other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    let hand = |g: &Game| {
        g.state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == Zone::Hand { owner: PlayerId(0) })
            .count()
    };
    let before = hand(&g);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: codex,
            ability: 0,
        },
    );
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    assert_eq!(g.zone(codex), None);
    for _ in 0..24 {
        let d = Driver::request(&mut g, u64::MAX);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            break;
        }
        Driver::pass(&mut g);
    }
    assert_eq!(g.state.rules.turn.step, TurnStep::Upkeep);
    assert_eq!(hand(&g), before);
    let card = Driver::object(&g, 0);
    assert_eq!(g.zone(card), Some(Zone::Graveyard { owner: PlayerId(0) }));
    assert!(g.current(card).unwrap().counters.is_empty());
    checked(&g);
}
