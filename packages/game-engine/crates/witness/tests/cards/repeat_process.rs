//! "Repeat this process" loops and conditional "if you do" resolution reads. CR 608.2c.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const PRIMAL_SURGE: &str = record!("44b12ccc-81cb-4ec1-891e-4bf706e53aa4");
const ZIMONE_AND_DINA: &str = record!("5bc66b18-22ac-4138-b527-fa711116e298");
const FORCE_AWAY: &str = record!("4770ec88-bc7b-457e-8f67-ae46e2cf4caa");

/// CR 608.2c: Primal Surge loops through 4 permanents until first nonpermanent; Zimone and Dina
/// repeats once at 8 lands and triggers its 2nd-draw drain; Force Away discards iff conditional draw accepted.
#[test]
fn repeat_process_loops_and_conditional_if_you_do_reads() {
    // Primal Surge: 4 permanents enter, Lightning Bolt stays exiled (no offer), Island stays in library.
    let mut g = setup(
        &[PRIMAL_SURGE],
        "any; empty; 0H Primal Surge; 0B Forest*10; 0L Sol Ring; 0L Glorious Anthem; \
         0L Grizzly Bears; 0L Forest; 0L Lightning Bolt; 0L Island; 1L Island",
    );
    exec(&mut g, "play 0 pay=1,2,3,4,5,6,7,8,9,10 prio");
    let mut offers = 0;
    g.resolve_with(|_, d| {
        assert_eq!(
            (d.player, &d.reason),
            (PlayerId(0), &Reason::OptionalEffect)
        );
        offers += 1;
        d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap()
    });
    assert_eq!(offers, 4);
    check(
        &g,
        "zone 11=B; zone 12=B; zone 13=B; zone 14=B; zone 15=E; zone 16=L0; zone 0=G0",
    );
    exec(&mut g, "recover");

    // Zimone and Dina: 7 lands -> 1st pass drops 8th -> repeats once -> 9 lands, 2 cards, drains P1 for 2.
    let mut g = setup(
        &[ZIMONE_AND_DINA],
        "any; 0B Zimone and Dina; 0B Grizzly Bears; 0B Forest*7; 0H Forest*2; libs Island*6",
    );
    exec(&mut g, "act 0; pickc 1");
    let mut asked = vec![];
    g.resolve_with(|_, d| {
        assert_eq!(d.player, PlayerId(0));
        asked.push(d.reason.clone());
        if matches!(d.reason, Reason::Targets { .. }) {
            d.pick_one(&Candidate::Player {
                player: PlayerId(1),
            })
            .unwrap()
        } else {
            let obj = d
                .candidates
                .iter()
                .find_map(|c| match c {
                    Candidate::Object { object } => Some(*object),
                    _ => None,
                })
                .unwrap();
            Answer::Pick {
                picks: vec![vec![d.index(&Candidate::Object { object: obj }).unwrap()]],
            }
        }
    });
    assert_eq!(asked.len(), 3);
    assert!(asked[..2].iter().all(|r| *r == Reason::ResolveCardChoice));
    assert!(matches!(asked[2], Reason::Targets { .. }));
    let land_count = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == PlayerId(0)
                && g.characteristics(o.id).unwrap().has_type(CardKind::Land)
        })
        .count();
    assert_eq!(land_count, 9);
    check(&g, "hand 0=2; life 1=38");
    exec(&mut g, "recover");

    // Force Away (ferocious): accept draws & prompts discard; decline skips discard.
    for accept in [true, false] {
        let mut g = setup(
            &[FORCE_AWAY],
            "any; 0H Force Away; 0H Lightning Bolt; 0B Island*2; 1B Grizzly Bears; 0B Colossal Dreadmaw; libs Island*4",
        );
        let bolt = g.obj(1);
        exec(&mut g, "play 0 t=4 pay=2,3 prio");
        let mut asked = 0;
        g.resolve_with(|_, d| {
            asked += 1;
            if d.reason == Reason::OptionalEffect {
                let flag = if accept { Flag::Accept } else { Flag::Decline };
                d.pick_one(&Candidate::Flag { flag }).unwrap()
            } else {
                d.pick_one(&Candidate::Object { object: bolt }).unwrap()
            }
        });
        assert_eq!(asked, if accept { 2 } else { 1 });
        check(
            &g,
            &format!(
                "zone 4=H1; zone 1={}; hand 0=1",
                if accept { "G0" } else { "H0" }
            ),
        );
        exec(&mut g, "recover");
    }
}
