//! Votes between two named words: turn-order voting, public incremental ballots, majority vs tie,
//! mid-vote voter concession, and per-option vote counting. CR 101.4b, 122.1, 701.38a-b, 800.4a.
use mtg_core::{Ballot, DecisionSourceKind, testkit::*};
use mtg_witness::{check, exec, record, run_cases, setup};

const ORCHARD_ELEMENTAL: &str = record!("189b7c2b-81df-41c3-94ae-6b32dbd48cec");
const COUNCILS_JUDGMENT: &str = record!(witness_only "acf4d685-a718-42f7-9a7a-dee069ae8db2");
const TYRANTS_CHOICE: &str = record!("ee7d2c2f-e32f-4be6-82ac-ff1e32055376");

fn ballots(cast: &[(u8, u32)]) -> Vec<Ballot> {
    cast.iter()
        .map(|&(s, c)| Ballot {
            voter: PlayerId(s),
            choice: c,
        })
        .collect()
}

fn settle_vote(g: &mut Game, plan: [Option<u32>; 4]) -> Vec<u8> {
    let (mut asked, mut cast) = (vec![], vec![]);
    for _ in 0..256 {
        let d = g.req();
        match &d.reason {
            Reason::Priority
                if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() =>
            {
                return asked;
            }
            Reason::Priority => Driver::pass(g),
            Reason::ChooseValue {
                kind: ChooseValueKind::Word,
            } => {
                assert_eq!(
                    d.candidates,
                    [
                        Candidate::Instruction { index: 0 },
                        Candidate::Instruction { index: 1 }
                    ]
                );
                for s in (0..4u8).filter(|&s| g.is_live(PlayerId(s))) {
                    assert_eq!(
                        g.observe_seat(s).view.votes.pop().unwrap().ballots,
                        ballots(&cast)
                    );
                }
                let context = g.observe_seat(d.player.0).decision_context.unwrap();
                assert!(context.vote.is_some());
                asked.push(d.player.0);
                match plan[usize::from(d.player.0)] {
                    Some(c) => {
                        g.reply(
                            &d,
                            Answer::Pick {
                                picks: vec![vec![c]],
                            },
                        );
                        cast.push((d.player.0, c));
                        // A save between two ballots asks the rest.
                        g.checked_recoverable();
                    }
                    None => g.concede(d.player).unwrap(),
                }
            }
            _ if !d.candidates.is_empty() => {
                let a = d.pick_one(&d.candidates[0]).unwrap();
                g.reply(&d, a);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    panic!("vote did not settle");
}

#[test]
fn tyrants_choice_and_orchard_elemental_voting_contracts() {
    let tb = "any; 0H Tyrant's Choice; 0B Swamp*2; 1B Grizzly Bears; 2B Grizzly Bears; 3B Grizzly Bears; libs Forest*6";
    let (sac, lose) = (
        "zone 3=G1; zone 4=G2; zone 5=G3; life 1=40; life 2=40; life 3=40",
        "zone 3=B; zone 4=B; zone 5=B; life 1=36; life 2=36; life 3=36",
    );
    for (plan, exp) in [
        ([Some(0), Some(0), Some(1), Some(0)], sac),
        ([Some(0), Some(1), Some(0), Some(1)], lose),
        ([Some(1), Some(1), Some(0), Some(1)], lose),
    ] {
        let mut g = setup(&[TYRANTS_CHOICE], tb);
        exec(&mut g, "play 0 pay=1,2 prio");
        assert_eq!(settle_vote(&mut g, plan), [0, 1, 2, 3]);
        check(&g, exp);
        let [mut v0] = g.observe_seat(0).view.votes.try_into().unwrap();
        let [mut v1] = g.observe_seat(1).view.votes.try_into().unwrap();
        let want: Vec<_> = (0..4u8)
            .map(|s| (s, plan[usize::from(s)].unwrap()))
            .collect();
        assert!(
            v0.id == 0
                && v0.turn == 1
                && v0.source.kind == DecisionSourceKind::Spell
                && v0.source.oracle_id.as_deref() == Some("ee7d2c2f-e32f-4be6-82ac-ff1e32055376")
                && v0.options == ["death", "torture"]
                && v0.ballots == ballots(&want)
        );
        (v0.source.object, v1.source.object) = (None, None);
        assert_eq!(v0, v1);
        g.checked_recoverable();
    }

    let mut g = setup(&[TYRANTS_CHOICE], tb);
    exec(&mut g, "play 0 pay=1,2 prio");
    assert_eq!(
        settle_vote(&mut g, [Some(0), Some(1), None, Some(0)]),
        [0, 1, 2, 3]
    );
    check(&g, "live 2=n; zone 3=G1; zone 5=G3; life 1=40; life 3=40");
    assert_eq!(
        g.observe_seat(0).view.votes[0].ballots,
        ballots(&[(0, 0), (1, 1), (3, 0)])
    );
    g.checked_recoverable();

    for (plan, sp) in [([Some(0), Some(0), Some(1), Some(0)], 3), ([Some(1); 4], 0)] {
        let mut g = setup(
            &[ORCHARD_ELEMENTAL],
            "any; 0H Orchard Elemental; 0B Forest*6; libs Forest*6",
        );
        exec(&mut g, "play 0 pay=1,2,3,4,5,6 prio");
        assert_eq!(settle_vote(&mut g, plan), [0, 1, 2, 3]);
        check(
            &g,
            &format!("ctr 0:+1={}; life 0={}", 2 * sp, 40 + 3 * (4 - sp)),
        );
        let [v] = g.observe_seat(0).view.votes.try_into().unwrap();
        assert!(
            v.source.kind == DecisionSourceKind::Triggered && v.options == ["sprout", "harvest"]
        );
        g.checked_recoverable();
    }
}

/// CR 701.38a-b: a vote for permanents exiles every one tied for the most.
#[test]
fn a_vote_for_permanents_keeps_the_ties() {
    let board = "any; 0H Council's Judgment; 0B Plains*3; 1B Grizzly Bears; 2B Grizzly Bears; 3B Grizzly Bears";
    run_cases(&[
        (
            "two of three are tied",
            &[COUNCILS_JUDGMENT],
            board,
            "play 0 pay=1,2,3 prio; choice; chk prompt 0=Vote for a permanent; chk vote 0=0; pickc 4; choice; pickc 5; recover; choice; pickc 5; choice; pickc 4; settle",
            "zone 4=E; zone 5=E; zone 6=B",
        ),
        (
            "one leads",
            &[COUNCILS_JUDGMENT],
            board,
            "play 0 pay=1,2,3 prio; choice; pickc 4; choice; pickc 5; choice; pickc 6; choice; pickc 4; settle",
            "zone 4=E; zone 5=B; zone 6=B",
        ),
        (
            "nobody votes once what was voted for has left",
            &[COUNCILS_JUDGMENT],
            "any; 0H Council's Judgment; 0B Plains*3; 2B Grizzly Bears*2",
            "play 0 pay=1,2,3 prio; choice; pickc 4; concede 2; settle",
            "stack=0; zone 0=G0",
        ),
    ]);
}
