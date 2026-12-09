//! Pure-KIR trigger events: APNAP draw-step & intervening-if recheck, entered-creature witness,
//! simultaneous dies lookback, tribal attacks, concession witness, and dual entry/death + forgeries.
//! CR 507.1, 508.3a, 603.2, 603.3b, 603.4, 603.6a, 603.10a, 700.4, 704.5m, 800.4a.
use mtg_contracts::kir::{EventPattern, Tiers, definition_tiers};
use mtg_core::{HistoryFact, testkit::*};
use mtg_witness::{check, exec, record, run, setup};

mod annihilator_mentor;
mod attack_destinations;
mod cast_predicates;
mod combat_keywords;
mod delayed_event_objects;
mod departed_objects;
mod discard_events;
mod event_alternatives;
mod event_gates;
mod grouped_damage_source;
mod intervening_history;
mod keyword_triggers;
mod land_plays;
mod object_roles;
mod observed_events;
mod pending_death_watches;
mod resolution_triggers;
mod simultaneous_occurrences;
mod source_counter_reads;
mod turn_history;
mod upkeep_keywords;
mod vocabulary;

const UTVARA_HELLKITE: &str = record!("05a6a571-643e-429e-8e5c-1c3f8b0dc746");
const UNDEAD_AUGUR: &str = record!("c26887e1-27f4-4550-921b-53460e43c079");
const HOWLING_MINE: &str = record!("d26b27db-a567-4631-b4b6-7294222fbdd1");
const ELEMENTAL_BOND: &str = record!("d9a7e5a6-3e41-4fc6-987a-18fe1b9d67dd");
const SHATTERED_ANGEL: &str = record!("e339c6cb-c75d-4dd4-8c1a-78f844983242");
const IMPACT_TREMORS: &str = record!("9242cd3e-1a71-4700-8182-9c1005616033");
const ICHOR_WELLSPRING: &str = record!("5b5ef43b-13fd-4461-8d2d-18be65e9a790");

fn compiled(cards: &[&str], exec_only: bool) -> Vec<Definition> {
    cards
        .iter()
        .map(|r| {
            let d = mtg_witness::lower(r);
            assert!(!exec_only || definition_tiers(&d).unwrap() == Tiers::EXECUTES);
            d
        })
        .collect()
}

fn drive(g: &mut Game, atk: &[ObjectId], stop: impl Fn(&Game) -> bool) {
    for _ in 0..256 {
        let d = g.req();
        if stop(g) {
            return;
        }
        let ans = match &d.reason {
            Reason::Priority | Reason::Blockers => default_answer(&d),
            Reason::Attackers => d.attack(atk.iter().map(|a| (*a, PlayerId(1))).collect()),
            Reason::OptionalEffect => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            Reason::OrderTriggers => {
                assert_restorable(g);
                Answer::Order {
                    order: (0..d.candidates.len() as u32).collect(),
                }
            }
            other => panic!("unexpected {other:?}"),
        };
        g.reply(&d, ans);
    }
    panic!("board never reached stop");
}

fn triggered(g: &Game) -> bool {
    g.state
        .rules
        .stack
        .last()
        .is_some_and(|s| matches!(s.kind, StackKind::Triggered { .. }))
}

fn intervening(g: &Game, src: ObjectId) -> Vec<(bool, bool)> {
    g.trace()
        .diagnostics()
        .filter_map(|e| match e {
            Event::TriggerConditionChecked {
                source,
                stage,
                check,
                ..
            } if *source == src => Some((
                matches!(stage, InterveningStage::Match { .. }),
                check.passed,
            )),
            _ => None,
        })
        .collect()
}

fn snap(g: &Game) -> Snapshot {
    strict_read(&g.snapshot().unwrap()).unwrap()
}

fn dup_trigger(g: &Game, slot: usize) -> Snapshot {
    let mut s = snap(g);
    let mut c = s.state.rules.stack[slot].clone();
    let StackKind::Triggered { trigger_id, .. } = &mut c.kind else {
        panic!()
    };
    trigger_id.0 = s.state.rules.next_trigger_id;
    c.id.0 = s.state.rules.next_stack_id;
    s.state.rules.next_trigger_id += 1;
    s.state.rules.next_stack_id += 1;
    s.state.rules.stack.push(c);
    s
}

fn assert_forgery_rejected(g: &Game, mut f: Snapshot, want: &str) {
    f.state_sha256 = digest(&f.state).unwrap();
    let err = Game::read_snapshot(g.prepared.as_ref().clone(), &canonical(&f).unwrap())
        .err()
        .expect("forged");
    assert!(err.contains(want), "{err}");
}

#[test]
fn core_triggers_apnap_intervening_entered_dies_and_attacks() {
    let mut g = setup(
        &[HOWLING_MINE],
        "step=Upkeep; 0B Howling Mine; 1B Howling Mine; libs Island*6",
    );
    let mines = [g.obj(0), g.obj(1)];
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0]
            .condition
            .pattern(),
        EventPattern::StepBegins { .. }
    ));
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 2);
    check(&g, "step=Draw; hand 0=1");
    let st: Vec<_> = g
        .state
        .rules
        .stack
        .iter()
        .map(|s| (s.controller.0, s.source.unwrap()))
        .collect();
    assert_eq!(st, [(0, mines[0]), (1, mines[1])]);
    exec(&mut g, "restore; settle");
    check(&g, "hand 0=3; hand 1=0");
    assert!(
        mines
            .iter()
            .all(|&m| intervening(&g, m) == [(true, true), (false, true)])
    );

    for tap_before in [true, false] {
        let b = "step=Upkeep; 0B Howling Mine; 0B Icy Manipulator; 0B Plains; libs Island*6";
        let mut g = setup(&[HOWLING_MINE], b);
        let mine = g.obj(0);
        if tap_before {
            exec(&mut g, "use 1 t=0 pay=2 check");
            check(&g, "tap 0=y");
        }
        drive(&mut g, &[], |g| {
            g.turn().step == TurnStep::Draw && matches!(g.state.rules.frame, Frame::Priority)
        });
        if tap_before {
            check(&g, "stack=0; hand 0=1");
            assert_eq!(intervening(&g, mine), [(true, false)]);
        } else {
            check(&g, "stack=1");
            exec(&mut g, "restore; use 1 t=0 pay=2 prio; settle");
            check(&g, "hand 0=1");
            assert_eq!(intervening(&g, mine), [(true, true), (false, false)]);
        }
        g.checked_recoverable();
    }

    let b = "0B Elemental Bond; 0H Grizzly Bears; 0H Colossal Dreadmaw; 1H Colossal Dreadmaw; 0B Forest*8; libs Island*6";
    let mut g = setup(&[ELEMENTAL_BOND], b);
    exec(&mut g, "play 1 pay=4,5 check");
    check(&g, "hand 0=1");
    exec(&mut g, "play 2 pay=6,7,8,9,10,11 prio");
    drive(&mut g, &[], triggered);
    let maw = g.obj(2);
    assert!(matches!(&g.state.rules.stack[0].kind,
        StackKind::Triggered { witness: TriggerEventWitness::Entered { entrant, .. }, .. }
        if entrant.object == maw && entrant.characteristics.power == Some(6.into())));
    exec(&mut g, "restore; settle");
    check(&g, "hand 0=1");
    g.commit(
        ProposedEvent::Move {
            object: g.obj(3),
            destination: Zone::Battlefield,
        },
        BatchCause::Fixture,
    )
    .unwrap();
    assert!(g.state.rules.pending_triggers.is_empty());
    g.validate_state().unwrap();

    let mut g = setup(
        &[UNDEAD_AUGUR],
        "0B Undead Augur*2; 0B Grizzly Bears; 0H Infest; 0B Swamp*3; libs Island*6",
    );
    exec(&mut g, "play 3 pay=4,5,6 prio");
    drive(&mut g, &[], |g| g.state.rules.pending_triggers.len() == 4);
    exec(&mut g, "restore; settle_order");
    check(&g, "hand 0=4; life 0=36");
    run(
        &[UTVARA_HELLKITE],
        "step=BeginCombat; 0B Utvara Hellkite; 0B Grizzly Bears; libs Island*6",
        "atk 0->1,1->1; restore; settle",
        "tok 0=1",
    );
}

#[test]
fn shattered_angel_concession_and_ichor_wellspring_forgeries() {
    let mut g = setup(
        &[SHATTERED_ANGEL],
        "step=Main2; 0B Shattered Angel; 1H Forest; libs Island*6",
    );
    exec(&mut g, "to_main 1; land 1");
    drive(&mut g, &[], triggered);
    assert!(matches!(
        &g.state.rules.stack[0].kind,
        StackKind::Triggered {
            witness: TriggerEventWitness::Entered { .. },
            ..
        }
    ));
    exec(&mut g, "restore; concede 1; restore");
    let mut f = g.fork();
    if let StackKind::Triggered {
        witness: TriggerEventWitness::Entered { entrant, .. },
        ..
    } = &mut f.state.rules.stack[0].kind
    {
        entrant.controller = PlayerId(255);
    }
    assert!(f.validate_state().is_err());
    exec(&mut g, "choice; opt y; settle");
    check(&g, "life 0=43");

    let mut g = setup(
        &[ICHOR_WELLSPRING],
        "0H Ichor Wellspring; 0H Shatter; 0B Island*3; 0B Mountain; libs Island*6",
    );
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0]
            .condition
            .pattern(),
        EventPattern::AnyOf { .. }
    ));
    exec(&mut g, "play 0 pay=2,3 prio");
    drive(&mut g, &[], triggered);
    let src = g.obj(0);
    let is_zc = |e: &StackInstance, prev: bool, dst: Zone| {
        matches!(&e.kind,
        StackKind::Triggered { ability: EffectiveTriggerAbility::Intrinsic { index: 0 }, witness: TriggerEventWitness::ZoneChange { change, .. }, .. }
        if (if prev { change.previous } else { change.successor }) == src && change.destination == dst)
    };
    assert!(is_zc(&g.state.rules.stack[0], false, Zone::Battlefield));
    check(&g, "stack=1; hand 0=1");
    exec(&mut g, "restore; play 1 t=0 pay=4,5 prio");
    drive(&mut g, &[], |g| {
        triggered(g) && g.state.rules.stack.len() == 2
    });
    assert!(is_zc(
        &g.state.rules.stack[1],
        true,
        Zone::Graveyard { owner: PlayerId(0) }
    ));
    assert_restorable(&g);

    let mut f = snap(&g);
    if let StackKind::Triggered { witness, .. } = &mut f.state.rules.stack[1].kind {
        *witness = TriggerEventWitness::Tapped {
            object: src,
            controller: PlayerId(0),
        };
    }
    assert_forgery_rejected(&g, f, "invalid triggered event binding");

    let mut f = snap(&g);
    if let StackKind::Triggered {
        witness: TriggerEventWitness::ZoneChange { member, .. },
        ..
    } = &mut f.state.rules.stack[1].kind
    {
        member.occurrence.path.push(0);
    }
    assert_forgery_rejected(&g, f, "triggered invocation invariant");

    for (slot, diff, err) in [
        (1, false, "duplicate trigger occurrence"),
        (1, true, "duplicate trigger movement"),
        (0, true, "duplicate trigger movement"),
    ] {
        let mut f = dup_trigger(&g, slot);
        if diff
            && let StackKind::Triggered {
                event: TriggerOccurrenceId::Batch(occ),
                witness: TriggerEventWitness::ZoneChange { member, .. },
                ..
            } = &mut f.state.rules.stack.last_mut().unwrap().kind
        {
            occ.path.push(0);
            member.occurrence = occ.clone();
        }
        assert_forgery_rejected(&g, f, err);
    }
    exec(&mut g, "settle");
    check(&g, "hand 0=2");
}
