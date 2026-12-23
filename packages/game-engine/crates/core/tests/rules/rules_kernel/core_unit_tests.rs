//! Unit tests moved from `mtg-core` so `mtg-core` compiles once
//! (`[lib] test = false`) while these tests build at opt-level 0.
use mtg_contracts::bulk_catalog::{BulkArtifact, BulkCardFacts, ValidatedCatalog};
use mtg_core::testkit::*;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

#[path = "../../../src/engine/api/tests.rs"]
mod api_tests;
#[path = "../../../src/engine/api/decision/tests.rs"]
mod decision_tests;
#[path = "../../../src/engine/dynamic_admission/tests.rs"]
mod dynamic_admission_tests;

#[test]
fn forced_tapped_entry_still_offers_the_payment_and_enters_tapped() {
    let mut cat = FixtureCatalog::Witness.get().clone();
    let land = cat
        .definitions
        .iter_mut()
        .find(|d| d.name == "Forest")
        .unwrap();
    land.source_labels = None;
    land.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::PayLifeOrEnterTapped { amount: 2.into() },
    });
    land.capabilities = land.requirements();
    for pay in [true, false] {
        let b = Board::new(cat.clone(), "entry-replacement-move")
            .step(TurnStep::PrecombatMain)
            .card("Forest", 0, 0, Zone::Library { owner: PlayerId(0) })
            .libraries("Forest", 4);
        let mut g = Game::new(b.prepare());
        let obj = Driver::object(&g, 0);
        let before = g.state_digest().unwrap();
        assert_eq!(
            g.move_object(obj, Zone::Battlefield).unwrap_err(),
            "payable entry requires a battlefield entry continuation"
        );
        assert_eq!(g.state_digest().unwrap(), before);
        let mut life = g.state.rules.players[0].life.clone();
        g.begin_battlefield_entry(obj, BatchCause::Fixture, Frame::Priority, true)
            .unwrap();
        g.refresh_visibility().unwrap();
        let d = Driver::request(&mut g, u64::MAX);
        assert_eq!(d.reason, Reason::OptionalEffect);
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!()
        };
        assert_eq!(
            slots[0].subject.map(|i| d.candidates[i as usize].clone()),
            Some(Candidate::Object { object: obj })
        );
        let QueryResult::Complete(QueryValue::Observation(mine)) =
            g.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!()
        };
        let Candidate::Object { object: handle } = &mine.decision.as_ref().unwrap().candidates[2]
        else {
            panic!()
        };
        assert!(
            mine.view
                .objects
                .iter()
                .any(|o| &o.handle == handle && matches!(o.zone, Zone::Library { .. }))
        );
        let QueryResult::Complete(QueryValue::Observation(theirs)) =
            g.observe(PlayerId(1), Budget::unlimited())
        else {
            panic!()
        };
        assert!(
            theirs
                .view
                .objects
                .iter()
                .all(|o| !matches!(o.zone, Zone::Library { .. }))
        );
        mtg_core::testkit::with_fixture_entry_allowed(|| g.validate_state()).unwrap();
        let flag = if pay { Flag::Accept } else { Flag::Decline };
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
        let _ = Driver::request(&mut g, u64::MAX);
        if pay {
            life.subtract(&2.into());
        }
        let succ = g.current(Driver::object(&g, 0)).unwrap();
        assert!(
            succ.zone == Zone::Battlefield && succ.tapped && g.state.rules.players[0].life == life
        );
        g.validate_state().unwrap();
    }
}

#[test]
fn pod_admission_normalizes_valid_pods_and_rejects_violations() {
    let c = FixtureCatalog::Match.get();
    let input = MatchConfig::for_profile("commander-foundations-v1", [7; 32], PlayerId(3)).unwrap();
    let pod = validate_pod(c, &input).unwrap();
    let flips: [fn(&mut MatchConfig); 2] =
        [|x| x.seed[0] ^= 1, |x| x.starting_player = PlayerId(2)];
    for f in flips {
        let mut ch = input.clone();
        f(&mut ch);
        assert_ne!(
            pod.identity_digest("").unwrap(),
            validate_pod(c, &ch).unwrap().identity_digest("").unwrap()
        );
    }
    let prof = match_profile("commander-foundations-v1").unwrap();
    for d in &prof.decks[..2] {
        let mut m = input.clone();
        m.decks = std::array::from_fn(|_| d.clone());
        assert!(validate_pod(c, &m).is_ok());
    }
    let base = MatchConfig::for_profile("commander-foundations-v1", [0; 32], PlayerId(0)).unwrap();
    fn row<'a>(x: &'a mut MatchConfig, id: &str) -> &'a mut DeckEntry {
        x.decks[0]
            .cards
            .iter_mut()
            .find(|r| r.oracle_id == id)
            .unwrap()
    }
    use MatchAdmissionError as E;
    #[allow(clippy::type_complexity)]
    let bad: [(fn(&mut MatchConfig), fn(&E) -> bool); 11] = [
        (
            |x| x.decks[0].cards[0].count = 0,
            |e| matches!(e, E::InvalidCount { .. }),
        ),
        (
            |x| x.decks[0].cards[0].count = u32::MAX,
            |e| matches!(e, E::InvalidDeckSize { .. }),
        ),
        (
            |x| row(x, PLAINS).count -= 1,
            |e| matches!(e, E::InvalidDeckSize { total: 99, .. }),
        ),
        (
            |x| {
                row(x, PLAINS).count -= 1;
                x.decks[0].cards.push(DeckEntry {
                    oracle_id: OX.into(),
                    count: 1,
                });
            },
            |e| matches!(e, E::SingletonName { .. }),
        ),
        (
            |x| row(x, OX).oracle_id = FOREST.into(),
            |e| matches!(e, E::ColorIdentity { .. }),
        ),
        (
            |x| row(x, OX).oracle_id = "unknown-oracle".into(),
            |e| matches!(e, E::UnsupportedCard { .. }),
        ),
        (
            |x| x.decks[0].commanders = vec![BEARS.into()],
            |e| matches!(e, E::UnsupportedCommander { .. }),
        ),
        (
            |x| row(x, ISAMARU).oracle_id = PLAINS.into(),
            |e| matches!(e, E::CommanderCount { count: 0, .. }),
        ),
        (
            |x| {
                row(x, PLAINS).count -= 1;
                x.decks[0].cards.push(DeckEntry {
                    oracle_id: ISAMARU.into(),
                    count: 1,
                });
            },
            |e| matches!(e, E::CommanderCount { count: 2, .. }),
        ),
        (
            |x| x.profile = "unreviewed".into(),
            |e| matches!(e, E::UnsupportedProfile),
        ),
        (
            |x| x.starting_player = PlayerId(4),
            |e| matches!(e, E::InvalidStartingPlayer),
        ),
    ];
    for (f, ok) in bad {
        let mut x = base.clone();
        f(&mut x);
        assert!(ok(&validate_pod(c, &x).unwrap_err()));
    }
}

fn finish(s: &PlayerSession<'_>, mut r: QueryResult) -> QueryValue {
    loop {
        r = match r {
            QueryResult::Complete(v) => return v,
            QueryResult::Incomplete { work, .. } => s.resume(work, Budget::new(1)),
            QueryResult::Rejected(e) => panic!("{e:?}"),
        };
    }
}

#[test]
fn sessions_enforce_privacy_purity_and_token_boundaries() {
    let g = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    let (before, pass) = (
        g.snapshot().unwrap(),
        Answer::Pick {
            picks: vec![vec![0]],
        },
    );
    for v in [PlayerId(0), PlayerId(1)] {
        let s = g.player_session(v);
        let QueryValue::Observation(obs) = finish(&s, s.observe(Budget::new(0))) else {
            panic!()
        };
        assert!(
            obs.view.viewer == v
                && obs.view.objects.iter().any(|o| o.oracle_id == SPELL) == (v == PlayerId(0))
        );
        let QueryValue::Decision(dec) = finish(&s, s.decision(Budget::new(0))) else {
            panic!()
        };
        assert_eq!(dec, obs.decision);
        let QueryValue::SearchContext(ctx) =
            finish(&s, s.search_context("s".into(), Budget::new(0)))
        else {
            panic!()
        };
        let QueryResult::Complete(QueryValue::SearchContext(exp)) =
            g.search_context(v, "s".into(), Budget::unlimited())
        else {
            panic!()
        };
        assert_eq!(ctx, exp);
    }
    let s0 = g.player_session(PlayerId(0));
    let QueryValue::Decision(Some(req)) = finish(&s0, s0.decision(Budget::new(0))) else {
        panic!()
    };
    assert!(matches!(
        finish(
            &s0,
            s0.check_response(req.id.clone(), pass.clone(), Budget::new(0))
        ),
        QueryValue::Validated(_)
    ));
    assert_eq!(g.snapshot().unwrap(), before);
    let inv = g.player_session(PlayerId(4));
    for res in [
        inv.observe(Budget::new(0)),
        inv.decision(Budget::new(0)),
        inv.check_response(DecisionToken("x".into()), pass.clone(), Budget::new(0)),
        inv.search_context("s".into(), Budget::new(0)),
    ] {
        assert!(matches!(
            res,
            QueryResult::Rejected(QueryRejection::InvalidViewer)
        ));
    }
    assert!(matches!(
        g.player_session(PlayerId(1))
            .check_response(req.id, pass, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::InvalidResponse)
    ));
}

#[test]
fn sequence_verification_departures_and_forged_snapshots() {
    let p = FixtureCatalog::Base.admit(ScenarioConfig::combat_interactions());
    let (mut g, mut v) = (
        Game::with_trace(p.clone(), TraceMode::Detailed),
        SnapshotVerifier::new(p.clone(), TraceMode::Detailed),
    );
    let (mut fin, mut auto, mut dec) = (false, false, false);
    for i in 0..400 {
        let j = g.snapshot().unwrap();
        let rec = v.verify(&j).unwrap();
        assert!(
            rec.state == g.state
                && rec.trace == g.trace
                && v.verified_digest() == Some(g.state_digest().unwrap().as_str())
        );
        if i % 23 == 0 {
            let s = Game::restore(p.clone(), &j).unwrap();
            assert!(rec.state == s.state && rec.trace == s.trace);
        }
        match g.advance(Budget::new(if i % 2 == 0 { 1 } else { 8 })) {
            Advance::AwaitingDecision(r) => {
                dec = true;
                let a = match r.reason {
                    Reason::Priority => Answer::Pick {
                        picks: vec![vec![0]],
                    },
                    Reason::Attackers => r.attack(vec![]),
                    _ => panic!(),
                };
                g.respond(r.player, r.id, a).unwrap();
            }
            Advance::Suspended { .. } => auto = true,
            Advance::Finished { winner } => {
                assert_eq!(winner, PlayerId(0));
                v.verify(&g.snapshot().unwrap()).unwrap();
                fin = true;
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(fin && auto && dec);

    let p = FixtureCatalog::Base.admit(ScenarioConfig::land_return());
    let (mut g, mut v) = (
        Game::new(p.clone()),
        SnapshotVerifier::new(p.clone(), TraceMode::Detailed),
    );
    for pl in [PlayerId(1), PlayerId(2)] {
        g.concede(pl).unwrap();
        let j = g.snapshot().unwrap();
        assert_eq!(
            v.verify(&j).unwrap().state,
            Game::restore(p.clone(), &j).unwrap().state
        );
    }
    for _ in 0..2 {
        g.advance(Budget::new(1));
        v.verify(&g.snapshot().unwrap()).unwrap();
    }
    g.concede(PlayerId(3)).unwrap();
    v.verify(&g.snapshot().unwrap()).unwrap();
    assert_eq!(
        g.advance(Budget::unlimited()),
        Advance::Finished {
            winner: PlayerId(0)
        }
    );
    v.verify(&g.snapshot().unwrap()).unwrap();

    let p = FixtureCatalog::Base.admit(ScenarioConfig::combat_game());
    let (mut g, mut v) = (
        Game::new(p.clone()),
        SnapshotVerifier::new(p, TraceMode::Detailed),
    );
    let init = g.snapshot().unwrap();
    let mut rec = v.verify(&init).unwrap();
    let pass = Answer::Pick {
        picks: vec![vec![0]],
    };
    assert!(
        rec.submit(g.check_response(PlayerId(0), 0, pass.clone()).unwrap())
            .is_err()
    );
    let forge = |raw: &str, f: fn(&mut Snapshot)| {
        let mut s: Snapshot = strict_read(raw).unwrap();
        f(&mut s);
        s.state_sha256 = digest(&s.state).unwrap();
        canonical(&s).unwrap()
    };
    assert!(
        v.verify(&forge(&init, |s| s.state.rules.turn.lands_played = 1))
            .is_err()
    );
    assert_eq!(v.verify(&init).unwrap().state, g.state);
    g.respond(PlayerId(0), 0, pass.clone()).unwrap();
    let acc = g.snapshot().unwrap();
    v.verify(&acc).unwrap();
    let Advance::AwaitingDecision(req) = g.advance(Budget::unlimited()) else {
        panic!()
    };
    g.respond(req.player, req.id, pass.clone()).unwrap();
    let valid = g.snapshot().unwrap();
    assert!(
        v.verify(&forge(&valid, |s| s.state.rules.turn.lands_played = 1))
            .is_err()
    );
    assert_eq!(v.verify(&acc).unwrap().state.audit.journal.len(), 1);
    let bad_ans = forge(&valid, |s| {
        s.state.audit.journal[0].answer = Answer::Pick {
            picks: vec![vec![u32::MAX]],
        }
    });
    assert!(v.verify(&bad_ans).is_err() && v.verify(&init).is_err());
    let mut bm: Snapshot = strict_read(&valid).unwrap();
    bm.trace.mode = TraceMode::Off;
    assert!(v.verify(&canonical(&bm).unwrap()).is_err());
    let rec = v.verify(&valid).unwrap();
    assert!(rec.state == g.state && rec.trace == g.trace && rec.snapshot().unwrap() == valid);
    assert!(g.check_response(req.player, req.id, pass).is_err());
}
