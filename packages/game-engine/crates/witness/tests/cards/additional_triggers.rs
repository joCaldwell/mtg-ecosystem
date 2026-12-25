//! CR 110.1, 603.2d, 603.10: Panharmonicon and Veyran additional-trigger statics vs landfall, delayed returns, and storm, and a once-each-turn cap.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const PANHARMONICON: &str = record!("76678885-3674-443d-b9a2-2a460cf6aac0");
const VEYRAN: &str = record!("d57a6b19-bd06-4b07-8ee1-0b45612ba9e4");
const FLICKERWISP: &str = record!("b23a3d30-6b8e-4aad-890f-db0c3af43ace");
const ESSENCE_WARDEN: &str = record!("6ca2a89e-7032-4864-b4e9-66f3178f90ab");
const FEARLESS_FLEDGLING: &str = record!("75ae9b87-7137-47a0-b3e1-8915ccd0edf1");
const WITHERBLOOM_APPRENTICE: &str = record!("696f554d-0485-48a5-9273-3f6fb7d16a5d");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const PRISMARI: &str = record!("258f5045-3aa7-4b95-a15f-3172577294a8");
const JIN_GITAXIAS: &str = record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e");

fn drive(g: &mut Game, tgts: &mut Vec<ObjectId>, stop: impl Fn(&Game, PlayerId) -> bool) {
    for _ in 0..128 {
        let d = Driver::request(g, 1);
        match d.reason {
            Reason::Priority if stop(g, d.player) => {
                exec(g, "restore; recover");
                return;
            }
            Reason::Priority => exec(g, "restore; pass"),
            Reason::OrderTriggers => g.reply(
                &d,
                Answer::Order {
                    order: (0..d.candidates.len() as u32).collect(),
                },
            ),
            Reason::Targets { .. } => {
                let at = tgts
                    .iter()
                    .position(|t| d.index(&Candidate::Object { object: *t }).is_some())
                    .unwrap();
                Driver::pick_object(g, tgts.remove(at));
            }
            Reason::ResolveEntityChoice => g.reply(
                &d,
                Answer::Pick {
                    picks: vec![vec![]],
                },
            ),
            Reason::Attackers => g.reply(&d, d.attack(vec![])),
            Reason::Blockers => g.reply(&d, d.block(vec![])),
            r => panic!("unexpected {r:?}"),
        }
    }
    panic!("no stop");
}

#[test]
fn panharmonicon_and_veyran_double_only_matching_permanent_triggers() {
    // Panharmonicon (1 & 2 copies): doubles creature ETB (Flickerwisp + Essence Warden), not Landfall or delayed returns.
    for copies in [1usize, 2] {
        let mut g = setup(
            &[
                PANHARMONICON,
                FLICKERWISP,
                ESSENCE_WARDEN,
                FEARLESS_FLEDGLING,
            ],
            &format!(
                "any; seed=77; 0H Flickerwisp; 0B Plains*3; 0B Essence Warden; 0B Fearless Fledgling; 0H Forest; 1B Island*3; 0B Panharmonicon*{copies}"
            ),
        );
        let times = 1 + copies;
        exec(&mut g, "cast 0; pay 1..=3");
        let mut tgts: Vec<_> = [7, 8, 9].map(|i| g.obj(i)).to_vec();
        drive(&mut g, &mut tgts, |g, _| g.state.rules.stack.is_empty());
        check(&g, &format!("life 0={}", 40 + times));
        assert_eq!(
            [7, 8, 9]
                .into_iter()
                .filter(|&i| g.card_zone(i) == Some(Zone::Exile))
                .count(),
            times
        );
        exec(&mut g, "land 6; settle; chk ctr 5:+1=1");
        drive(&mut g, &mut vec![], |g, _| {
            g.turn().step == TurnStep::End && !g.state.rules.stack.is_empty()
        });
        assert_eq!(g.state.rules.stack.len(), times);
        drive(&mut g, &mut vec![], |g, _| g.state.rules.stack.is_empty());
        check(&g, "zone 7=B; zone 8=B; zone 9=B");
    }

    // CR 607.3, 608.2f: Skyclave Apparition's doubled exile gives each owner one token of the total.
    for (seat, tokens) in [
        (1, "tok 1=1; tok 2=0; pt T0=5/5"),
        (2, "tok 1=1; tok 2=1; pt T0=5/5; pt T1=5/5"),
    ] {
        let mut g = setup(
            &[
                PANHARMONICON,
                FLICKERWISP,
                WITHERBLOOM_APPRENTICE,
                record!("d90af00a-d322-4265-9954-7b1e80702e18"),
                record!("938b4e2c-88d9-4637-bc00-e228920c9a78"),
            ],
            &format!(
                "any; 0H Skyclave Apparition; 0H Murder; 1B Flickerwisp; {seat}B Witherbloom Apprentice; 0B Panharmonicon; 0B Plains*3; 0B Swamp*3"
            ),
        );
        exec(&mut g, "cast 0; pay 5..=7");
        let mut tgts = [2, 3].map(|i| g.obj(i)).to_vec();
        drive(&mut g, &mut tgts, |g, _| g.state.rules.stack.is_empty());
        exec(&mut g, "cast 1; t 0; pay 8..=10");
        drive(&mut g, &mut vec![], |g, _| g.state.rules.stack.is_empty());
        check(&g, "zone 2=E; zone 3=E; tok 0=0");
        check(&g, tokens);
    }

    // Veyran: doubles Witherbloom Apprentice on Bolt cast, Twincast cast, and Bolt copy (28 vs 31 life).
    for veyran in [false, true] {
        let mut g = setup(
            &[VEYRAN, WITHERBLOOM_APPRENTICE, TWINCAST],
            &format!(
                "any; seed=77; 0H Lightning Bolt; 0H Twincast; 0B Mountain; 0B Island*2; 0B Witherbloom Apprentice{}",
                if veyran {
                    "; 0B Veyran, Voice of Duality"
                } else {
                    ""
                }
            ),
        );
        exec(&mut g, "cast 0; t p1; pay 2");
        drive(&mut g, &mut vec![], |g, p| {
            p == PlayerId(0) && g.state.rules.stack.len() > 1
        });
        exec(&mut g, "cast 1; t s0; pay 3..=4");
        drive(&mut g, &mut vec![], |g, _| g.state.rules.stack.is_empty());
        check(&g, if veyran { "life 1=28" } else { "life 1=31" });
    }

    // Prismari storm on spell is not a permanent trigger, and Jin-Gitaxias "triggers only once each
    // turn" (CR 101.2 caps CR 603.2d): each triggers once (+ Veyran's own magecraft twice => stack=4).
    for (card, name) in [
        (PRISMARI, "Prismari, the Inspiration"),
        (JIN_GITAXIAS, "Jin-Gitaxias, Progress Tyrant"),
    ] {
        let mut g = setup(
            &[VEYRAN, card],
            &format!(
                "any; profile=cap77-additional-triggers; seed=77; unstarted; 0H Lightning Bolt; 0B Mountain; 0B {name}; 0B Veyran, Voice of Duality; libs Island*4"
            ),
        );
        exec(&mut g, "cast 0; t p1; pay 1");
        drive(&mut g, &mut vec![], |_, p| p == PlayerId(0));
        check(&g, "stack=4");
    }
}

#[test]
fn a_static_changes_how_often_an_event_triggers() {
    const VISIONARY: &str = record!("c6a3a882-a127-4590-93d7-679ef4313efe");
    mtg_witness::run_cases(&[
        (
            "attacking causes the attacker's ability and \"whenever you attack\"",
            &[
                record!("65114758-9a75-43a7-96e8-0aa68faa6b24"),
                record!("464bfcdb-a82b-4573-92a4-c5e463724fbe"),
                record!("a89994d0-2110-4ca0-abfc-5dd232981acf"),
            ],
            "any; 0B Isshin, Two Heavens as One; 0B Military Intelligence; 0B Mortis Dogs; \
             0B Grizzly Bears; libs Island*8",
            "atk 2->1,3->1; restore; settle_order",
            "hand 0=2; pt 2=6/2",
        ),
        (
            "a death counts while the static dies with it",
            &[
                record!("644eeefd-e684-4ca8-8aef-a892ca130c07"),
                record!("b544f690-e4bf-4a5b-984d-9256518fd574"),
                record!("0230de18-8d15-4cfa-9d42-7ccddd9f9570"),
            ],
            "any; 0B Teysa Karlov; 0B Filigree Familiar; 1B Filigree Familiar; 0H Supreme Verdict; \
             0B Plains*3; 0B Island; libs Island*8",
            "play 3; restore; settle_order",
            "hand 0=2; hand 1=1",
        ),
        (
            "no cause: becoming a target also counts, for the chosen type",
            &[
                record!("3640c29b-1534-4952-b297-619ade948431"),
                record!("a9530416-d5fb-4ddd-ae6f-0eefb9f276c5"),
                record!("5748ebf1-24e3-499d-ab7c-c2cebd462a24"),
            ],
            "any; 0H Roaming Throne; 0B Stormchaser Drake; 0H Giant Growth*2; 0B Forest*6; libs Island*8",
            "play 0 prio; to_choice; ctype Drake; settle; play 2 t=1 prio; restore; settle_order",
            "hand 0=3",
        ),
        (
            "of a creature with power 2 or less",
            &[record!("245d0ccf-87b6-460a-8b99-9e2079f2d375"), VISIONARY],
            "any; 0B Delney, Streetwise Lookout; 0H Elvish Visionary; 0B Forest*2; libs Island*8",
            "play 1; settle",
            "hand 0=2",
        ),
        (
            "creatures entering cause nothing, not even once more",
            &[
                record!("97326cad-b13c-4e52-82ce-850a39e5ff08"),
                PANHARMONICON,
                VISIONARY,
            ],
            "any; 1B Torpor Orb; 0B Panharmonicon; 0H Elvish Visionary; 0B Forest*2; libs Island*8",
            "play 2; settle",
            "hand 0=0; zone 2=B",
        ),
        (
            "CR 603.6a, 603.10a: a noncreature card still leaves the graveyard as it enters",
            &[
                record!("97326cad-b13c-4e52-82ce-850a39e5ff08"),
                record!("28b64167-b7ea-4b4f-8434-061298050366"),
                record!("34143cfa-aa48-481c-af42-1240af174b80"),
            ],
            "any; 1B Torpor Orb; 0B Quintorius, Field Historian; 0H Wake the Past; 0G Torpor Orb; 0B Mountain*4; 0B Plains*3; libs Island*8",
            "play 2; settle",
            "zone 3=B; tok 0=1",
        ),
    ]);
}
