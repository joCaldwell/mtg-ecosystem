//! E1 Actual parity gate across trace modes (Off/Detailed), with/without listeners, for creation, movement, and counters.
use history_query::HistoryFact;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const IMPACT_TREMORS: &str = record!("9242cd3e-1a71-4700-8182-9c1005616033");
const OVERSEER: &str = record!("c1f085ce-5b52-45b3-aef0-f77f36b3da36");
const HISTORY_BENALIA: &str = record!("c15bb7eb-aaaa-4468-9641-8f706d6137e8");
const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");

#[derive(Debug, PartialEq)]
struct Gate {
    digest: String,
    pending: String,
    stack: String,
    history: history_query::HistoryLedger,
    decision: String,
    actuals: Vec<Actual>,
    events: Vec<EventId>,
    ledger: LedgerDelta,
}

fn parity(f: impl Fn(TraceMode) -> (Game, ActualJournal)) -> (Game, ActualJournal) {
    let mut first = None;
    let mut last = None;
    for mode in [TraceMode::Off, TraceMode::Detailed] {
        let (g, j) = f(mode);
        let at = Gate {
            digest: g.state_digest().unwrap(),
            pending: format!("{:?}", g.state.rules.pending_triggers),
            stack: format!("{:?}", g.state.rules.stack),
            history: g.state.rules.history.clone(),
            decision: format!("{:?}", g.next_test_decision()),
            actuals: j.actuals.clone(),
            events: j.events.clone(),
            ledger: j.ledger.clone(),
        };
        if let Some(prev) = &first {
            assert_eq!(prev, &at, "{mode:?}");
        } else {
            first = Some(at);
        }
        last = Some((g, j));
    }
    last.unwrap()
}

fn resolve_id(g: &mut Game, id: StackId) {
    for _ in 0..24 {
        let d = g.req();
        if !g.state.rules.stack.iter().any(|s| s.id == id) {
            return;
        }
        assert_eq!(d.reason, Reason::Priority);
        Driver::pass(g);
    }
    panic!("entry did not resolve");
}

/// Token creations in committed event order.
pub(super) fn created(j: &ActualJournal) -> Vec<&Actual> {
    j.actuals
        .iter()
        .filter(|a| a.facet(FacetKind::Created).is_some())
        .collect()
}

fn triggers_from(g: &Game, src: ObjectId) -> usize {
    g.state
        .rules
        .stack
        .iter()
        .filter(|s| s.source == Some(src) && matches!(s.kind, StackKind::Triggered { .. }))
        .count()
        + g.state
            .rules
            .pending_triggers
            .iter()
            .filter(|t| t.source == Some(src))
            .count()
}

#[test]
fn creation_and_movement_actuals_match_across_trace_modes_and_listeners() {
    // Creation + entry (Raise the Alarm + Impact Tremors on seat 0 vs seat 1).
    let run_alarm = |mode: TraceMode, obs: u8| {
        let mut g = setup(
            &[RAISE_THE_ALARM, IMPACT_TREMORS],
            &format!(
                "any; unstarted; seed=11; trace={mode:?}; {obs}B Impact Tremors; 0H Raise the Alarm; 0B Plains*2; libs Island*6"
            ),
        );
        exec(&mut g, "play 1 pay=2..=3 prio");
        let id = g.top().unwrap().id;
        g.actual_journal = Some(Box::default());
        resolve_id(&mut g, id);
        let j = *g.actual_journal.take().unwrap();
        (g, j)
    };
    let (g, j) = parity(|m| run_alarm(m, 0));
    let toks = created(&j);
    check(&g, "zone 1=G0; tok 0=2");
    assert!(
        toks.len() == 2
            && turn_history(&g, 0)
                .filter(|f| matches!(f, HistoryFact::CreatedToken {}))
                .count()
                == 2
            && triggers_from(&g, g.obj(0)) == 2
    );
    exec(&mut g.fork(), "restore; recover");
    let (quiet, silent) = parity(|m| run_alarm(m, 1));
    assert!(
        created(&silent) == toks
            && silent.ledger == j.ledger
            && triggers_from(&quiet, quiet.obj(0)) == 0
            && quiet.state.rules.pending_triggers.is_empty()
    );
    assert_recoverable((&quiet).into());

    // Movement + death prior row (Bolt killing Bears with Overseer on seat 0 vs seat 1 vs Rest in Peace).
    let run_bolt = |mode: TraceMode, obs: u8, rip: bool| {
        let recs: &[&str] = if rip {
            &[OVERSEER, super::move_replacements::RIP]
        } else {
            &[OVERSEER]
        };
        let mut g = setup(
            recs,
            &format!(
                "any; unstarted; seed=11; trace={mode:?}; {obs}B Overseer of the Damned; 0H Lightning Bolt; 0B Mountain; 1B Grizzly Bears{}; libs Island*6",
                if rip { "; 0B Rest in Peace" } else { "" }
            ),
        );
        exec(&mut g, "play 1 t=3 pay=2 prio");
        g.actual_journal = Some(Box::default());
        g.resolve_with(|_, d| panic!("expected Priority, got {d:?}"));
        let j = *g.actual_journal.take().unwrap();
        (g, j)
    };
    let (g, j) = parity(|m| run_bolt(m, 0, false));
    let death = j.actuals.iter().find(|a| a.departure().is_some()).unwrap();
    let deps = |d: &LedgerDelta| {
        d.records
            .iter()
            .filter(|r| {
                r.player == PlayerId(1)
                    && matches!(
                        r.fact,
                        HistoryFact::Moved {
                            from: Some(Zone::Battlefield),
                            to: Some(Zone::Graveyard { .. }),
                            ..
                        }
                    )
            })
            .count()
    };
    check(&g, "zone 3=G1; tok 0=1; tap T0=y");
    assert!(deps(&j.ledger) == 1 && created(&j).len() == 1);
    assert_restorable(&g);
    assert_recoverable((&g).into());

    let (quiet, silent) = parity(|m| run_bolt(m, 1, false));
    assert!(
        silent
            .actuals
            .iter()
            .find(|a| a.departure().is_some())
            .unwrap()
            .facets
            == death.facets
            && deps(&silent.ledger) == 1
            && silent
                .ledger
                .records
                .iter()
                .all(|r| r.player != PlayerId(0))
            && created(&silent).is_empty()
    );
    assert_recoverable((&quiet).into());

    let (exiled, redir) = parity(|m| run_bolt(m, 0, true));
    check(&exiled, "zone 3=E");
    assert!(deps(&redir.ledger) == 0 && created(&redir).is_empty());
    assert_recoverable((&exiled).into());
}

#[test]
fn counters_from_proliferate_share_membership_pause_resume_and_hide_draw() {
    let run_prolif = |mode: TraceMode, include_saga: bool| {
        let mut g = setup(
            &[super::planeswalker::JACE, HISTORY_BENALIA, CONTENTIOUS_PLAN],
            &format!(
                "any; unstarted; trace={mode:?}; 0H History of Benalia; 1B Jace Beleren; 0H Contentious Plan; 0B Plains*3; 0B Island*2; 0L Forest; libs Island*6"
            ),
        );
        exec(&mut g, "play 0 pay=3..=5");
        let (saga, jace) = (g.obj(0), g.obj(1));
        exec(&mut g, "cast 2; pay 6..=7");
        crate::proliferate(&mut g, 0, &[(jace, true)], None);
        let choice = (0..24)
            .find_map(|_| {
                let d = Driver::request(&mut g, 1);
                if d.reason == Reason::OptionalEffect {
                    Some(d)
                } else {
                    assert_eq!(d.reason, Reason::Priority);
                    Driver::pass(&mut g);
                    None
                }
            })
            .unwrap();
        assert_eq!(choice.player, PlayerId(0));
        for v in [1, 2, 3] {
            assert!(matches!(
                g.player_session(PlayerId(v)).decision(Budget::unlimited()),
                QueryResult::Complete(QueryValue::Decision(None))
            ));
        }
        let spell = g.top().unwrap().id;
        g.actual_journal = Some(Box::default());
        g.reply(
            &choice,
            choice
                .pick_one(&Candidate::Flag {
                    flag: if include_saga {
                        Flag::Accept
                    } else {
                        Flag::Decline
                    },
                })
                .unwrap(),
        );
        assert!(
            matches!(g.advance(Budget::new(0)), Advance::Suspended { .. })
                && g.actual_journal.as_ref().unwrap().actuals.is_empty()
        );
        for _ in 0..16 {
            assert!(matches!(
                g.advance(Budget::new(1)),
                Advance::Suspended { .. }
            ));
            if g.actual_journal
                .as_ref()
                .unwrap()
                .actuals
                .iter()
                .any(|a| a.counters().is_some())
            {
                break;
            }
        }
        fn cnt(j: &ActualJournal) -> Vec<(&Actual, &CounterChange)> {
            j.actuals
                .iter()
                .filter_map(|a| a.counters().map(|c| (a, c)))
                .collect()
        }
        assert!(
            cnt(g.actual_journal.as_ref().unwrap()).len() == if include_saga { 2 } else { 1 }
                && g.state.rules.stack.iter().any(|e| e.id == spell)
        );
        let mut resumed = restore_snapshot(&g, &g.snapshot().unwrap());
        assert_eq!(g.state_digest().unwrap(), resumed.state_digest().unwrap());
        if mode == TraceMode::Detailed {
            assert_recoverable((&g).into());
        }
        resolve_id(&mut g, spell);
        let j = *g.actual_journal.take().unwrap();
        resolve_id(&mut resumed, spell);
        assert_eq!(resumed.state_digest().unwrap(), g.state_digest().unwrap());
        let changes = cnt(&j);
        assert_eq!(changes.len(), if include_saga { 2 } else { 1 });
        let lore = if include_saga { "; ctr 0:lore=2" } else { "" };
        check(&g, &format!("ctr 1:loyalty=4{lore}"));
        assert_eq!(triggers_from(&g, saga), usize::from(include_saga));
        for v in 0..4 {
            assert_eq!(
                g.observe_seat(v)
                    .view
                    .objects
                    .iter()
                    .filter(|o| o.zone == Zone::Hand { owner: PlayerId(0) })
                    .count(),
                usize::from(v == 0)
            );
        }
        (g, j)
    };
    for inc in [false, true] {
        let (g, _) = parity(|m| run_prolif(m, inc));
        assert_restorable(&g);
        assert_recoverable((&g).into());
    }
}
