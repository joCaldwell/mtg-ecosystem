//! Pure-KIR trigger events: APNAP draw-step & intervening-if recheck, entered-creature witness,
//! simultaneous dies lookback, and tribal attacks.
//! CR 507.1, 508.3a, 603.2, 603.3b, 603.4, 603.6a, 603.10a, 700.4, 704.5m, 800.4a.
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::{HistoryFact, testkit::*};
use mtg_witness::{check, exec, record, run, setup};

mod action_limits;
mod annihilator_mentor;
mod attack_destinations;
mod cast_predicates;
mod combat_events;
mod combat_keywords;
mod delayed_event_objects;
mod departed_objects;
mod discard_events;
mod enchanted_player;
mod event_alternatives;
mod event_gates;
mod first_each_turn;
mod grouped_damage_source;
mod intervening_history;
mod keyword_triggers;
mod land_plays;
mod object_roles;
mod observed_events;
mod pending_death_watches;
mod performed_actions;
mod player_events;
mod repeating_waits;
mod resolution_triggers;
mod simultaneous_occurrences;
mod source_counter_reads;
mod turn_history;
mod upkeep_keywords;
mod vocabulary;
mod zone_events;

const UTVARA_HELLKITE: &str = record!("05a6a571-643e-429e-8e5c-1c3f8b0dc746");
const UNDEAD_AUGUR: &str = record!("c26887e1-27f4-4550-921b-53460e43c079");
const HOWLING_MINE: &str = record!("d26b27db-a567-4631-b4b6-7294222fbdd1");
const ELEMENTAL_BOND: &str = record!("d9a7e5a6-3e41-4fc6-987a-18fe1b9d67dd");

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

    // Intervening-if recheck fails when tapped in response.
    let mut g = setup(
        &[HOWLING_MINE],
        "step=Upkeep; 0B Howling Mine; 0B Icy Manipulator; 0B Plains; libs Island*6",
    );
    let mine = g.obj(0);
    drive(&mut g, &[], |g| {
        g.turn().step == TurnStep::Draw && matches!(g.state.rules.frame, Frame::Priority)
    });
    exec(&mut g, "restore; use 1 t=0 pay=2 prio; settle");
    check(&g, "hand 0=1");
    assert_eq!(intervening(&g, mine), [(true, true), (false, false)]);

    // Elemental Bond triggers only on power >= 3.
    run(
        &[ELEMENTAL_BOND],
        "0B Elemental Bond; 0H Grizzly Bears; 0H Colossal Dreadmaw; 0B Forest*8; libs Island*6",
        "play 1 pay=3,4 check; chk hand 0=1; play 2 pay=5..=10 check",
        "hand 0=1",
    );

    // CR 603.3b, 118.12a, 120.3a: order both enters triggers before the opponent decides.
    run(
        &[
            ELEMENTAL_BOND,
            record!(witness_only "c8f1e3bd-bbf0-4750-b054-03553fc61850"),
        ],
        "0B Elemental Bond; 0H Demanding Dragon; 0B Mountain*5; 1B Grizzly Bears; libs Island*6",
        "play 1 pay=2..=6 prio; choice; chk reason=0:OrderTriggers; order 0,1; choice; t p1; choice; chk reason=1:OptionalEffect; chk offer_objs=7; recover; flag n; settle",
        "life 1=35; zone 7=B; hand 0=1",
    );

    // Simultaneous dies lookback + tribal attack trigger.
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
