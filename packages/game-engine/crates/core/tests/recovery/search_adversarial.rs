//! Independent permitted-capture and hypothetical-origin adversarial proofs (public API only).
use crate::support::{
    Fixture, fixture_catalog, observe, pass_default, request, settle_budget, submit as submit_only,
};
use mtg_contracts::{CardKind, canonical, digest, sha256};
use mtg_core::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn cfg(i: u16) -> MatchConfig {
    let h = sha256(format!("p7-independent-capture/{i}").as_bytes());
    let b = std::array::from_fn(|k| u8::from_str_radix(&h[2 * k..2 * k + 2], 16).unwrap());
    MatchConfig::for_profile("commander-foundations-v1", b, PlayerId(0)).unwrap()
}
fn pass() -> Answer {
    Answer::Pick {
        picks: vec![vec![0]],
    }
}
fn mapped(m: &RootHandleMap, g: &SampledGame) -> Observation {
    m.mapped_observation(&sobs(g, PlayerId(0))).unwrap()
}
fn swap_diff(lib: &mut [HypotheticalCard]) {
    let i = lib.iter().position(|x| x.oracle_id != lib[0].oracle_id);
    lib.swap(0, i.unwrap());
}
fn root(i: u16, mulls: [u8; 4], own_turn: usize) -> Game {
    let p = Prepared::admit_pod(fixture_catalog(Fixture::Match).clone(), cfg(i)).unwrap();
    let mut g = Game::with_trace(p, TraceMode::Off);
    let mut seen = BTreeSet::new();
    for _ in 0..20_000 {
        assert!(matches!(
            settle_budget(&mut g, 1024),
            Advance::AwaitingDecision(_)
        ));
        let (p, r) = request(&g);
        let a = match &r.reason {
            Reason::OpeningHandAction => Answer::Pick {
                picks: vec![vec![]],
            },
            Reason::OpeningHand {
                mulligans_taken: m, ..
            } => {
                let flag = if *m < mulls[p.0 as usize] {
                    Flag::Mulligan
                } else {
                    Flag::Keep
                };
                r.select(Candidate::Flag { flag })
            }
            Reason::BottomOpening => {
                let n = r.required_count();
                r.order_objects(r.objects_offered().into_iter().rev().take(n).collect())
            }
            Reason::Priority => {
                let v = observe(&g, p).view;
                let m0 = v.active == Some(p) && v.turn.step == TurnStep::PrecombatMain;
                if p == PlayerId(0) && m0 {
                    seen.insert(v.turn.number);
                    if seen.len() == own_turn && v.turn.lands_played == 0 {
                        return g;
                    }
                }
                let is_l = |o: &&VisibleObject| {
                    let k = o.characteristics.as_ref().map(|c| c.kind);
                    o.zone == Zone::Hand { owner: p } && k == Some(CardKind::Land)
                };
                let land = (m0 && v.turn.lands_played == 0).then(|| v.objects.iter().find(is_l));
                if let Some(Some(l)) = land {
                    let action = Action::PlayLand {
                        object: l.handle.clone(),
                    };
                    r.select(Candidate::Action { action })
                } else {
                    pass_default(&r)
                }
            }
            Reason::Attackers | Reason::Blockers | Reason::Discard => pass_default(&r),
            _ => panic!("unexpected root request"),
        };
        submit_only(&mut g, a);
    }
    panic!("root bound")
}
fn capture(g: &Game, q: u64) -> SearchCapture {
    let mut r = g.capture_search(PlayerId(0), Budget::new(q));
    for _ in 0..1_000_000 {
        r = match r {
            CaptureOutcome::Complete(c) => return c,
            CaptureOutcome::Incomplete {
                work,
                required_minimum: m,
            } => g.resume_search_capture(work, Budget::new(q.max(m))),
            CaptureOutcome::Rejected(e) => panic!("capture rejected {e:?}"),
        };
    }
    panic!("capture bound")
}
pub(crate) fn proposal(c: &SearchCapture, rev: bool) -> WorldProposal {
    let (d, v) = (c.data(), &c.data().context.observation.view);
    let mut ser = 0u64;
    let mut mk = |s: usize, oracle_id: String| {
        ser += 1;
        HypotheticalCard {
            symbol: format!("hypothesis-{s}-{}", ser - 1),
            oracle_id,
        }
    };
    let take = |m: &mut BTreeMap<String, u32>, id: &str| {
        let n = m.get_mut(id).unwrap();
        assert!(*n > 0);
        *n -= 1;
    };
    let seats = std::array::from_fn(|s| {
        let p = PlayerId(s as u8);
        if v.players[s].status != PlayerStatus::Live {
            return SeatHypothesis {
                hidden_hand: vec![],
                ordered_library: vec![],
            };
        }
        let dk = &d.profile.decks[s].cards;
        let mut pool: BTreeMap<_, _> = dk.iter().map(|r| (r.oracle_id.clone(), r.count)).collect();
        for o in v.objects.iter().filter(|o| o.owner == p) {
            take(&mut pool, &o.oracle_id);
        }
        let mut hidden_hand = vec![];
        if p != v.viewer {
            for m in d.known_hands.iter().filter(|m| m.player == p) {
                take(&mut pool, &m.oracle_id);
                hidden_hand.push(mk(s, m.oracle_id.clone()));
            }
        }
        let bot: Vec<_> = if p == v.viewer {
            d.known_bottom.iter().map(|m| m.oracle_id.clone()).collect()
        } else {
            vec![]
        };
        bot.iter().for_each(|id| take(&mut pool, id));
        let mut rem = vec![];
        for (id, n) in pool {
            rem.extend(std::iter::repeat_n(id, n as usize));
        }
        if rev {
            rem.reverse();
        }
        let hlen = if p == v.viewer {
            0
        } else {
            v.players[s].hand_count as usize
        };
        while hidden_hand.len() < hlen {
            hidden_hand.push(mk(s, rem.remove(0)));
        }
        let ordered_library: Vec<_> = rem.into_iter().chain(bot).map(|id| mk(s, id)).collect();
        assert_eq!(ordered_library.len(), v.players[s].library_count as usize);
        SeatHypothesis {
            hidden_hand,
            ordered_library,
        }
    });
    WorldProposal {
        proposal_version: mtg_core::formats::PROPOSAL_VERSION,
        context_id: c.context_id().into(),
        sampler_version: mtg_core::SEARCH_SAMPLER.into(),
        world_index: 0,
        seats,
        future_seed: [73; 32],
    }
}
fn build(c: &SearchCapture, p: WorldProposal, q: u64) -> (SampledGame, RootHandleMap) {
    let cat = fixture_catalog(Fixture::Match).clone();
    let mut r = SampledGame::build(cat, c, p, Budget::new(q));
    for _ in 0..1_000_000 {
        r = match r {
            SampleBuildOutcome::Complete { game, root_map } => return (game, root_map),
            SampleBuildOutcome::Incomplete {
                work,
                required_minimum: m,
            } => work.resume(Budget::new(q.max(m))),
            SampleBuildOutcome::Rejected(e) => panic!("sample rejected {e:?}"),
        };
    }
    panic!("build bound")
}
fn squery(g: &SampledGame, mut q: QueryResult) -> QueryValue {
    for _ in 0..100_000 {
        q = match q {
            QueryResult::Complete(v) => return v,
            QueryResult::Incomplete { work, .. } => g.resume_work(work, Budget::new(16)),
            QueryResult::Rejected(e) => panic!("query rejected {e:?}"),
        };
    }
    panic!("query bound")
}
fn sobs(g: &SampledGame, p: PlayerId) -> Observation {
    let QueryValue::Observation(o) = squery(g, g.observe(p, Budget::new(100_000))) else {
        panic!()
    };
    o
}
fn ssubmit(g: &mut SampledGame, p: PlayerId, tok: DecisionToken, ans: Answer) {
    let q = g.check_player_response(p, tok, ans, Budget::new(100_000));
    let QueryValue::Validated(rec) = squery(g, q) else {
        panic!("rec")
    };
    g.submit_validated(rec).unwrap();
}
pub(crate) fn root_with_public_lands() -> Game {
    root(12, [0; 4], 2)
}

#[test]
fn capture_is_permitted_seed_free_and_budget_partitions_preserve_full_history() {
    let g = root(0, [2, 0, 0, 0], 2);
    let before = g.state_digest().unwrap();
    let (a, b) = (capture(&g, 1), capture(&g, 100_000));
    assert_eq!(canonical(a.data()).unwrap(), canonical(b.data()).unwrap());
    assert_eq!(a.context_id(), b.context_id());
    let d = a.data();
    let hd = digest(&d.context.permitted_history).unwrap();
    let key = (
        "capture-identity-v1",
        d.capture_version,
        &d.profile,
        &d.context.observation,
        &d.projection,
        &d.own_knowledge,
        &d.known_bottom,
        &d.known_hands,
        hd,
    );
    assert_eq!(a.context_id(), digest(&key).unwrap().as_str());
    assert_eq!(before, g.state_digest().unwrap());
    assert!(d.context.permitted_history.len() > 4 && !d.own_knowledge.is_empty());
    fn no_hidden(v: &Value) {
        const BAD: &[&str] = &[
            "state_sha256",
            "profile_digest",
            "match_state",
            "seat_random",
            "seed",
            "source_state",
        ];
        match v {
            Value::Object(m) => {
                for (k, v) in m {
                    assert!(!BAD.contains(&k.as_str()), "{k}");
                    no_hidden(v);
                }
            }
            Value::Array(a) => a.iter().for_each(no_hidden),
            _ => {}
        }
    }
    no_hidden(&serde_json::to_value(d).unwrap());
    assert_eq!(
        d.profile.reconstruction_schema,
        "foundations-fresh-precombat-v1"
    );
    assert_eq!(
        d.profile.information_policy,
        "foundations-open-decklists-v1"
    );
}

#[test]
fn projected_root_hides_hands_hypotheses_library_order_and_future_rng() {
    let c = capture(&root(3, [2, 0, 0, 0], 2), 100_000);
    let a = proposal(&c, false);
    let (mut g1, m1) = build(&c, a.clone(), 1);
    assert_eq!(mapped(&m1, &g1), c.data().context.observation);
    for o in &c.data().context.observation.view.objects {
        assert!(m1.object(&o.handle).is_ok());
    }
    let bad_h = ObjectHandle(a.seats[1].hidden_hand[0].symbol.clone());
    assert!(m1.object(&bad_h).is_err());
    for v in 0..4 {
        let view = sobs(&g1, PlayerId(v)).view;
        for o in &view.objects {
            if let Zone::Hand { owner } = o.zone {
                assert_eq!(owner, PlayerId(v));
            }
        }
        let enc = canonical(&view).unwrap();
        for s in &a.seats {
            for card in s.hidden_hand.iter().chain(&s.ordered_library) {
                assert!(!enc.contains(&card.symbol));
            }
        }
    }
    let mut b = a.clone();
    swap_diff(&mut b.seats[1].ordered_library);
    b.future_seed[0] ^= 1;
    assert_ne!(
        a.assignment_digest().unwrap(),
        b.assignment_digest().unwrap()
    );
    let (mut g2, m2) = build(&c, b, 100_000);
    assert_ne!(g1.state_digest().unwrap(), g2.state_digest().unwrap());
    for v in (0..4).map(PlayerId) {
        assert_eq!(sobs(&g1, v), sobs(&g2, v));
    }
    assert_eq!(mapped(&m1, &g1), mapped(&m2, &g2));
    for g in [&mut g1, &mut g2] {
        let r = sobs(g, PlayerId(0)).decision.unwrap();
        ssubmit(g, PlayerId(0), r.id, pass());
        for _ in 0..10_000 {
            if !matches!(g.advance(Budget::new(1)), Advance::Suspended { .. }) {
                break;
            }
        }
    }
    for v in (0..4).map(PlayerId) {
        assert_eq!(sobs(&g1, v), sobs(&g2, v));
    }
}

#[test]
fn hypothetical_query_work_and_receipts_are_foreign_stale_and_recovery_prefix_scoped() {
    let c = capture(&root(7, [0; 4], 2), 100_000);
    let (mut a, _) = build(&c, proposal(&c, false), 1);
    let (b, _) = build(&c, proposal(&c, true), 1);
    let tok = sobs(&a, PlayerId(0)).decision.unwrap().id;
    let q = a.check_player_response(PlayerId(0), tok.clone(), pass(), Budget::new(0));
    let QueryResult::Incomplete { work, .. } = q else {
        panic!("chk")
    };
    let sidecar = a.save_work(&work).unwrap();
    assert!(b.restore_work(&sidecar).is_err());
    let mut bad: Value = serde_json::from_str(&sidecar).unwrap();
    bad["data"]["units_done"] = json!(999999999u64);
    assert!(a.restore_work(&canonical(&bad).unwrap()).is_err());
    let rec = a.restore_work(&sidecar).unwrap();
    let v = squery(&a, a.resume_work(rec, Budget::new(100_000)));
    let QueryValue::Validated(receipt) = v else {
        panic!("rec")
    };
    assert!(a.fork().submit_validated(receipt).is_err());
    ssubmit(&mut a, PlayerId(0), tok, pass());
    assert!(a.restore_work(&sidecar).is_err());
    assert!(matches!(
        a.resume_work(work, Budget::new(1)),
        QueryResult::Rejected(_)
    ));
}

#[test]
fn future_draw_uses_hypothesized_library_without_touching_true_game_or_other_sample() {
    let real = root(9, [0; 4], 2);
    let before = real.state_digest().unwrap();
    let c = capture(&real, 100_000);
    let mut a = proposal(&c, false);
    let mut b = a.clone();
    swap_diff(&mut b.seats[0].ordered_library);
    (a.future_seed, b.future_seed) = ([43; 32], [44; 32]);
    let at = a.seats[0].ordered_library[0].oracle_id.clone();
    let bt = b.seats[0].ordered_library[0].oracle_id.clone();
    assert_ne!(at, bt);
    let ((mut ga, ma), (mut gb, mb)) = (build(&c, a, 1), build(&c, b, 1));
    let exp_obs = &c.data().context.observation;
    assert_eq!((&mapped(&ma, &ga), &mapped(&mb, &gb)), (exp_obs, exp_obs));
    let (indep, lib) = (
        gb.state_digest().unwrap(),
        exp_obs.view.players[0].library_count,
    );
    let draw_own = |g: &mut SampledGame| {
        for _ in 0..1000 {
            let p = loop {
                match g.advance(Budget::new(1024)) {
                    Advance::Suspended { .. } => {}
                    Advance::AwaitingDecision(r) => break r.player,
                    _ => panic!("terminated"),
                }
            };
            let own = sobs(g, PlayerId(0));
            if own.view.players[0].library_count == lib - 1 {
                return own;
            }
            let obs = sobs(g, p);
            for o in &obs.view.objects {
                if let Zone::Hand { owner } = o.zone {
                    assert_eq!(owner, p);
                }
            }
            let r = obs.decision.unwrap();
            ssubmit(g, p, r.id.clone(), pass_default(&r));
        }
        panic!("draw bound")
    };
    let oa = draw_own(&mut ga);
    assert_eq!(gb.state_digest().unwrap(), indep);
    let ob = draw_own(&mut gb);
    let hand = |o: &Observation, rm: &str| {
        let mut m = BTreeMap::<String, usize>::new();
        for x in o
            .view
            .objects
            .iter()
            .filter(|x| x.zone == Zone::Hand { owner: PlayerId(0) })
        {
            *m.entry(x.oracle_id.clone()).or_default() += 1;
        }
        *m.get_mut(rm).unwrap() -= 1;
        m.retain(|_, n| *n > 0);
        m
    };
    assert_eq!(hand(&oa, &at), hand(&ob, &bt));
    assert_eq!(before, real.state_digest().unwrap());
}
