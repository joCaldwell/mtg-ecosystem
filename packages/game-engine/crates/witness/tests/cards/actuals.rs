//! E1 Actual parity gate across trace modes (Off/Detailed), with/without listeners, for creation, movement, and counters.
use history_query::HistoryFact;
use mtg_contracts::kir::CounterKind;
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

fn ledger_facts(delta: &LedgerDelta, p: PlayerId) -> Vec<&HistoryFact> {
    delta
        .records
        .iter()
        .filter(|r| r.player == p)
        .map(|r| &r.fact)
        .collect()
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
    assert!(
        toks.len() == 2
            && toks[0].id.occurrence == toks[1].id.occurrence
            && (toks[0].id.member, toks[1].id.member) == (0, 1)
    );
    for tok in &toks {
        let Some(Facet::Created {
            creator,
            invocation,
            ..
        }) = tok.facet(FacetKind::Created)
        else {
            unreachable!()
        };
        let Some(Facet::Entered {
            object,
            controller,
            tapped,
            token: is_tok,
            attached_to,
            ..
        }) = tok.facet(FacetKind::Entered)
        else {
            panic!("entered")
        };
        assert!(
            *creator == PlayerId(0)
                && *invocation == tok.origin.invocation
                && invocation.is_some()
                && (*controller, *tapped, *is_tok, *attached_to)
                    == (PlayerId(0), false, true, None)
        );
        assert!(
            tok.facet(FacetKind::Moved).is_none()
                && tok.origin.root == Root::Effect
                && tok.produced_by_effect()
                && tok.lineage.is_none()
        );
        assert!(
            tok.reference(FacetKind::Entered)
                .unwrap()
                .resolve(&j.actuals)
                == tok.facet(FacetKind::Entered)
                && g.current(*object).unwrap().zone == Zone::Battlefield
        );
    }
    let spell_move = j
        .actuals
        .iter()
        .find_map(|a| a.zone_change().filter(|m| m.from == Zone::Stack))
        .unwrap();
    assert_eq!(
        spell_move.destination,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert!(matches!(ledger_facts(&j.ledger, PlayerId(0)).as_slice(),
        [HistoryFact::Moved { to: Some(Zone::Battlefield), appearance: a, .. }, HistoryFact::CreatedToken {}, HistoryFact::Moved { to: Some(Zone::Battlefield), appearance: b, .. }, HistoryFact::CreatedToken {}]
        if a.characteristics.has_type(CardKind::Creature) && b.characteristics.has_type(CardKind::Creature)));
    assert!(
        turn_history(&g, 0)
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
    let bears = ObjectId {
        card: CardId(3),
        incarnation: 0,
        face: CardFace::Front,
    };
    let death = j.actuals.iter().find(|a| a.departure().is_some()).unwrap();
    let Some(Facet::Moved {
        change,
        prior: Some(prior),
        how,
    }) = death.facet(FacetKind::Moved)
    else {
        panic!("moved")
    };
    assert!(
        change.previous == bears
            && change.redirect.is_none()
            && (prior.controller, prior.zone) == (PlayerId(1), Zone::Battlefield)
            && prior.characteristics.has_type(CardKind::Creature)
            && prior.marked_damage == 3.into()
    );
    assert!(
        (change.from, change.destination, *how)
            == (
                Zone::Battlefield,
                Zone::Graveyard { owner: PlayerId(1) },
                MoveKind::Put
            )
            && (change.successor.card, change.successor.incarnation) == (bears.card, 1)
            && death.origin.root == Root::StateBased
            && death.facet(FacetKind::Entered).is_none()
    );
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
    let [zombie] = created(&j)[..] else {
        panic!("one zombie")
    };
    assert!(
        deps(&j.ledger) == 1
            && matches!(
                zombie.facet(FacetKind::Entered),
                Some(Facet::Entered {
                    controller: PlayerId(0),
                    tapped: true,
                    token: true,
                    ..
                })
            )
    );
    assert!(
        matches!(ledger_facts(&j.ledger, PlayerId(0)).as_slice(), [HistoryFact::Moved { to: Some(Zone::Battlefield), appearance, .. }, HistoryFact::CreatedToken {}] if appearance.characteristics.has_type(CardKind::Creature))
    );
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
            && ledger_facts(&silent.ledger, PlayerId(0)).is_empty()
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
        let (loy, lc) = changes[0];
        assert!(
            lc.holder
                == CounterHolder::Permanent {
                    object: jace,
                    controller: PlayerId(1)
                }
                && lc.counter == CounterKind::Loyalty
                && lc.placed_by == [PlayerId(0)]
                && (lc.previous.clone(), lc.current.clone()) == (3.into(), 4.into())
                && loy.origin.root == Root::Effect
                && loy.origin.invocation == Some(spell)
                && loy.lineage.is_none()
                && loy
                    .reference(FacetKind::Counters)
                    .unwrap()
                    .resolve(&j.actuals)
                    .is_some()
        );
        if include_saga {
            let (lore, sc) = changes[1];
            assert!(
                sc.holder
                    == CounterHolder::Permanent {
                        object: saga,
                        controller: PlayerId(0)
                    }
                    && sc.counter == CounterKind::Lore
                    && (sc.previous.clone(), sc.current.clone()) == (1.into(), 2.into())
            );
            assert!(
                lore.group == loy.group
                    && lore.group
                        == Some(GroupId {
                            batch: lore.id.occurrence.batch,
                            path: vec![]
                        })
                    && loy.id.occurrence.path == [0]
                    && lore.id.occurrence.path == [1]
                    && triggers_from(&g, saga) == 1
            );
            assert!(g.state.rules.stack.iter().any(|e| matches!(&e.kind, StackKind::Triggered { witness: TriggerEventWitness::CounterChanged { member, change: r, .. }, .. } if *member == lore.id && r.as_ref() == sc)));
        } else {
            assert!(loy.group.is_none() && triggers_from(&g, saga) == 0);
        }
        assert!(matches!(
            ledger_facts(&j.ledger, PlayerId(0)).as_slice(),
            [HistoryFact::Drew {}]
        ));
        let draws: Vec<_> = j
            .actuals
            .iter()
            .filter(|a| a.facet(FacetKind::Draw).is_some())
            .collect();
        assert!(
            draws.len() == 1
                && draws[0].facet(FacetKind::Draw)
                    == Some(&Facet::Draw {
                        player: PlayerId(0),
                        status: DrawStatus::Completed
                    })
                && draws[0].origin.invocation == Some(spell)
                && draws[0].id.occurrence > loy.id.occurrence
        );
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
