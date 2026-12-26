use super::*;
use mtg_core::*;
use mtg_observe::action::{Composer, FINISH_KEEP, FINISH_UNDO, MAXIMUM, STOP, Step};
use mtg_observe::{encode, number_bound};
use mtg_sim::play::observe;
use mtg_sim::policy::{Policy, PolicyMemory};

fn dec(a: Advance) -> Decision<Rules> {
    match a {
        Advance::AwaitingDecision(d) => d,
        x => panic!("{x:?}"),
    }
}

/// A learned model's rows have a fixed number of players.
#[test]
fn a_pod_of_three_is_refused() {
    let profile = match_profile("commander-foundations-v1").unwrap();
    let path = std::env::temp_dir().join(format!("mtg-env-three-{}.json", std::process::id()));
    std::fs::write(&path, serde_json::to_vec(&profile.decks[..3]).unwrap()).unwrap();
    let pods = [path.to_str().unwrap().to_owned()];
    let refused = Source::load(&profile.name, &pods, None).is_err();
    std::fs::remove_file(&path).unwrap();
    assert!(refused);
}

#[test]
fn equal_permitted_history_in_distinct_sampled_worlds() {
    let (s, u) = (
        Source::load("commander-foundations-v1", &[], None).unwrap(),
        Budget::unlimited(),
    );
    let (cat, mut pos, pass) = (
        s.catalog(),
        0,
        Candidate::Action {
            action: Action::Pass,
        },
    );
    for seed in 0..256 {
        let mut root = Lane::new(&s, seed, 0, 0).unwrap();
        let viewer = loop {
            let d = dec(root.game.advance(u));
            if root.game.turn().step == TurnStep::PrecombatMain {
                break d.player;
            }
            let o = observe(&root.game, d.player, 1024, &mut 0, &mut 0).unwrap();
            let a = PolicyMemory::default()
                .choose(cat, Policy::Develop, &o)
                .unwrap();
            root.game.respond(d.player, d.id, a).unwrap();
        };
        let CaptureOutcome::Complete(cap) = root.game.capture_search(viewer, u) else {
            panic!()
        };
        let ps = [0, 1]
            .map(|i| mtg_sim::search::propose(&cap, &[57; 32], i, 0, &mut || Ok(())).unwrap());
        assert_ne!(
            ps[0].assignment_digest().unwrap(),
            ps[1].assignment_digest().unwrap()
        );
        let mut ws = ps.map(|p| match SampledGame::build(cat.clone(), &cap, p, u) {
            SampleBuildOutcome::Complete { game, .. } => game,
            _ => panic!(),
        });
        loop {
            let [l, r] = ws.each_mut().map(|w| dec(w.advance(u)));
            assert_eq!(l.player, r.player);
            let obs = ws.each_ref().map(|w| match w.observe(l.player, u) {
                QueryResult::Complete(QueryValue::Observation(o)) => o,
                _ => panic!(),
            });
            if obs[0].view.turn_owner != viewer {
                break;
            }
            let ans = obs.each_ref().map(|o| {
                let d = o.decision.as_ref().unwrap();
                match &d.shape {
                    Shape::Pick { .. } if d.reason == Reason::Priority => {
                        d.pick_one(&pass).unwrap()
                    }
                    Shape::Declare(problem) => problem.default_answer(),
                    Shape::Pick { slots, .. } => Answer::Pick {
                        picks: slots
                            .iter()
                            .map(|x| x.allowed[..x.min as usize].to_vec())
                            .collect(),
                    },
                    _ => PolicyMemory::default()
                        .choose(cat, Policy::Develop, o)
                        .unwrap(),
                }
            });
            if l.player == viewer {
                assert_eq!(ans[0], ans[1]);
                let rows = obs.each_ref().map(|o| {
                    let b = number_bound(&s.observer, o);
                    match Composer::compose(o.decision.as_ref().unwrap(), &[], b.as_ref()).unwrap()
                    {
                        Step::Choose(m) => Some(encode(&s.observer, o, 0, &m, true).unwrap()),
                        _ => None,
                    }
                });
                assert!(rows[0] == rows[1], "seed {seed} pos {pos}");
                pos += usize::from(rows[0].is_some());
            }
            for ((w, o), a) in ws.iter_mut().zip(obs).zip(ans) {
                match w.check_player_response(l.player, o.decision.unwrap().id, a, u) {
                    QueryResult::Complete(QueryValue::Validated(v)) => {
                        w.submit_validated(v).unwrap()
                    }
                    _ => panic!(),
                }
            }
            if pos == 16 {
                return;
            }
        }
    }
    panic!("insufficient viewer positions: {pos}");
}

#[test]
fn vocabulary_pin_rollout_determinism_and_mask_contracts() {
    use Answer::*;
    let src = || Source::load("commander-foundations-v1", &[], None).unwrap();
    let s = src();
    let tbl = mtg_observe::catalog::CardTable::new(s.catalog()).unwrap();
    let pin = "d84a12fdf8493b3865b7cd17697fa03266f63abeca142b2dcb583fe8952f57c5";
    assert_eq!(tbl.vocabulary_sha256, pin);
    assert_eq!(tbl.card_tokens.len(), s.catalog().definitions.len() + 1);
    let make = |t| Gym::new(src(), Config::default(), 23, 5, t).unwrap();
    let (mut l, mut r) = (make(1), make(3));
    let ids = r.pool.broadcast(|_| std::thread::current().id());
    l.advance(None).unwrap();
    r.advance(None).unwrap();
    let full = std::env::var("MTG_RECOVERY").as_deref() == Ok("full");
    for tick in 0..[24, 64][usize::from(full)] {
        assert!(l.storage == r.storage && (0..5).all(|i| l.storage.info[i * 8] == 0));
        let st = &l.storage;
        let mv = [0, 1, 2, 3, 4].map(|i| {
            let (p, n) = (&st.ptr_mask[i * 131..][..131], &st.num_mask[i * 64..][..64]);
            let m = [p, n][usize::from(st.head[i] != 0)];
            let a: Vec<_> = (0..m.len()).filter(|&k| m[k] == 1).collect();
            a[(tick + 7 * i) % a.len()] as i32
        });
        l.advance(Some(&mv)).unwrap();
        r.advance(Some(&mv)).unwrap();
    }
    assert!(l.storage == r.storage);
    for i in 0..5 {
        let (a, b) = (&l.lanes[0][i].game, &r.lanes[i % 3][i / 3].game);
        assert_eq!(a.state_digest().unwrap(), b.state_digest().unwrap());
    }
    r.advance(None).unwrap();
    assert_eq!(r.pool.broadcast(|_| std::thread::current().id()), ids);

    let (mut bl, mut pol) = (Lane::new(&s, 1, 0, 0).unwrap(), PolicyMemory::default());
    let num =
        |x: &mtg_contracts::Quantity| x.to_u32().filter(|&v| v < 63).unwrap_or(MAXIMUM as u32);
    for _ in 0..24 {
        let req = dec(bl.game.advance(Budget::unlimited()));
        let o = observe(&bl.game, req.player, 1024, &mut 0, &mut 0).unwrap();
        let (d, bnd) = (o.decision.as_ref().unwrap(), number_bound(&s.observer, &o));
        let tgt = pol.choose(s.catalog(), Policy::Develop, &o).unwrap();
        let (mut pfx, mut last, mut n) = (vec![], None, 0);
        while let Step::Choose(m) = Composer::compose(d, &pfx, bnd.as_ref()).unwrap() {
            if last != Some(m.slot) {
                (last, n) = (Some(m.slot), 0);
            }
            let a = match &tgt {
                Pick { picks } => picks[m.slot].get(n).map_or(STOP, |&x| x as usize),
                Order { order } => order.get(n).map_or(STOP, |&x| x as usize),
                Distribute { amounts } => num(&amounts[m.slot]) as usize,
                Number { value } => num(value) as usize,
                Pay { pay } => match pay {
                    PayAnswer::Activate { source, .. } => *source as usize,
                    PayAnswer::Finish { undo_on_failure: u } => {
                        [FINISH_KEEP, FINISH_UNDO][usize::from(*u)]
                    }
                    _ => panic!("spend"),
                },
                Name { .. } => panic!("name"),
                Cancel | Back => panic!("exit"),
            };
            let row = encode(&s.observer, &o, pfx.len(), &m, true).unwrap();
            assert_eq!(
                [&row.ptr_mask[..], &row.num_mask[..]][usize::from(m.numeric)][a],
                1
            );
            pfx.push(a);
            n += 1;
        }
        assert!(
            matches!(Composer::compose(d, &pfx, bnd.as_ref()).unwrap(), Step::Answer(a) if a == tgt)
        );
        bl.game.respond(req.player, req.id, tgt).unwrap();
    }
}
