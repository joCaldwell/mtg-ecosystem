//! Counter reads at combat damage and resolution: live counters (attack/block), departure & phased-out
//! LKI counters (Daredevil Dragster), and private library search after 4th counter (Ayara).
//! CR 122.1, 603.2, 603.3a, 603.4, 608.2c/h, 609.3, 701.23e, 702.26b, 702.122a.
use super::*;
use mtg_witness::{check, exec, record, setup};

const DRAGSTER: &str = record!("6aa96a6e-9a88-4662-aa26-b4c16c0ef650");
const AYARA: &str = record!("ff3936bb-3281-4260-84de-1f65dbfbe993");
const BASTION: &str = record!("9fb8cd81-403a-4988-8f1c-b8eccf8abd9c");
const REALITY_RIPPLE: &str = record!("504d5c29-7c37-4c31-8549-2a49eeef74c8");
const BATTLEGROWTH: &str = record!("650bf82e-7f83-470c-bf4a-34281bfe9341");
const BRED_FOR_THE_HUNT: &str = record!("fc7cda6f-7e5e-4a56-8d67-ffdea7edf269");

#[test]
fn combat_damage_reads_the_attackers_counters() {
    let mut g = setup(
        &[BRED_FOR_THE_HUNT, BATTLEGROWTH],
        "any; 0B Bred for the Hunt; 0B Grizzly Bears*2; 0H Battlegrowth; 0B Forest",
    );
    exec(&mut g, "play 3 t=1 pay=4 check");
    let mut plain = g.fork();
    exec(&mut plain, "atk 2->1; blk -; to Main2");
    check(&plain, "hand 0=0");
    exec(&mut g, "atk 1->1; blk -; choice; opt y; to Main2");
    check(&g, "hand 0=1");
}

fn play_until(
    g: &mut Game,
    atks: &[(ObjectId, PlayerId)],
    blks: &[(ObjectId, ObjectId)],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) {
    for _ in 0..4096 {
        let d = g.req();
        if stop(g, &d) {
            return;
        }
        let ans = match &d.reason {
            Reason::Priority => default_answer(&d),
            Reason::Attackers => d.attack(
                atks.iter()
                    .copied()
                    .filter(|(a, _)| {
                        g.current(*a)
                            .is_ok_and(|o| o.controller == d.player && !o.tapped)
                    })
                    .collect(),
            ),
            Reason::Blockers if d.player == PlayerId(0) => d.block(blks.to_vec()),
            Reason::Blockers => d.block(vec![]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..d.candidates.len() as u32).collect(),
            },
            other => panic!("unexpected {other:?}"),
        };
        g.reply(&d, ans);
    }
    panic!("never reached stop");
}

fn crew(g: &mut Game, turn: u64, dragster: ObjectId, member: ObjectId) {
    play_until(g, &[], &[], |g, d| {
        d.reason == Reason::Priority
            && d.player == PlayerId(0)
            && g.turn().number == turn
            && g.turn().step == TurnStep::BeginningCombat
    });
    exec(g, &format!("act {}", dragster.card.0));
    while matches!(g.req().reason, Reason::ChosenObjectCost { .. }) {
        let d = g.req();
        let ans = if d.objects_offered().contains(&member) {
            d.pick_one(&Candidate::Object { object: member }).unwrap()
        } else {
            Answer::Pick {
                picks: vec![vec![]],
            }
        };
        g.reply(&d, ans);
    }
    exec(g, "settle_stack");
    check(g, "tap 1=y; has_type 0=Creature");
}

fn eoc(g: &mut Game, turn: u64, atks: &[(ObjectId, PlayerId)], blks: &[(ObjectId, ObjectId)]) {
    play_until(g, atks, blks, |g, d| {
        d.reason == Reason::Priority
            && d.player == PlayerId(0)
            && g.turn().number == turn
            && g.turn().step == TurnStep::EndCombat
            && triggered(g)
    });
    assert_restorable(g);
}

#[test]
fn source_counter_reads_dragster_and_ayara() {
    let mut base = setup(
        &[DRAGSTER, BASTION, REALITY_RIPPLE],
        "any; 0B Daredevil Dragster; 0B Grizzly Bears*2; 0B Karn's Bastion; 0H Shatter; 1B Grizzly Bears; 0B Island*5; 0B Mountain*2; 0H Reality Ripple; libs Island*6",
    );
    let (dr, cr0, opp) = (base.obj(0), base.obj(1), base.obj(5));
    let t0 = base.turn().number;
    crew(&mut base, t0, dr, cr0);
    eoc(&mut base, t0, &[(dr, PlayerId(1))], &[]);
    check(&base, "ctr 0:velocity=0");
    let h0 = base.hand_cards(0).len();
    exec(&mut base, "settle_stack; restore");
    check(&base, &format!("ctr 0:velocity=1; zone 0=B; hand 0={h0}"));

    for seat in [0u8, 1] {
        let mut g = base.fork();
        let t = t0 + 4 + u64::from(seat);
        crew(&mut g, t, dr, cr0);
        if seat == 0 {
            eoc(&mut g, t, &[(dr, PlayerId(1))], &[]);
        } else {
            eoc(&mut g, t, &[(opp, PlayerId(0))], &[(dr, opp)]);
            check(&g, "zone 5=G1");
        }
        let (h0, h1) = (g.hand_cards(0).len(), g.hand_cards(1).len());
        exec(&mut g, "settle_stack");
        check(&g, &format!("zone 0=G0; hand 0={}; hand 1={h1}", h0 + 2));
        if seat == 0 {
            g.checked_recoverable();
        }
    }

    for (prolif, phase, drawn) in [(true, false, 2), (false, false, 0), (true, true, 2)] {
        let mut g = base.fork();
        crew(&mut g, t0 + 4, dr, cr0);
        eoc(&mut g, t0 + 4, &[(dr, PlayerId(1))], &[]);
        if prolif {
            exec(&mut g, "act 3; pay 6,7,8,9");
            crate::proliferate(&mut g, 0, &[(dr, true)], None);
            play_until(&mut g, &[], &[], |g, d| {
                d.reason == Reason::Priority && d.player == PlayerId(0) && triggered(g)
            });
            check(&g, "ctr 0:velocity=2");
        }
        exec(
            &mut g,
            if phase {
                "play 13 t=0 pay=10,11 prio"
            } else {
                "play 4 t=0 pay=11,12 prio"
            },
        );
        play_until(&mut g, &[], &[], |g, d| {
            d.reason == Reason::Priority && d.player == PlayerId(0) && triggered(g)
        });
        let h0 = g.hand_cards(0).len();
        exec(&mut g, "settle_stack; restore");
        check(
            &g,
            &format!(
                "hand 0={}; {}",
                h0 + drawn,
                if phase {
                    "phased 0=y; ctr 0:velocity=2"
                } else {
                    "zone 0=G0; ctr 0:velocity=0"
                }
            ),
        );
    }

    let mut g = setup(
        &[AYARA, BATTLEGROWTH],
        "any; seed=44; 0B Ayara's Oathsworn; 0H Battlegrowth*3; 0B Forest*3; 0L Grizzly Bears; libs Island*6",
    );
    exec(
        &mut g,
        "play 1 t=0 pay=4 check; play 2 t=0 pay=5 check; play 3 t=0 pay=6 check",
    );
    check(&g, "ctr 0:+1=3");
    let h0 = g.hand_cards(0).len();
    exec(&mut g, "atk 0->1; blk -; choice");
    check(&g, "ctr 0:+1=4");
    assert_recoverable_pending(&g);
    let mut restored = restore_snapshot(&g, &g.snapshot().unwrap());
    let d = g.expect_decision(0, Reason::SearchLibrary);
    assert_eq!(restored.req(), d);
    exec(&mut g, "pickc 7; settle");
    check(&g, &format!("hand 0={}", h0 + 1));
    assert!((1..4u8).all(|s| {
        g.observe_seat(s)
            .view
            .objects
            .iter()
            .filter(|v| v.zone == Zone::Hand { owner: PlayerId(0) })
            .all(|v| v.characteristics.is_none())
    }));
}
