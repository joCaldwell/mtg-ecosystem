//! Untap step statics (doesn't untap, Seedborn Muse join, Static Orb + Winter Moon limits,
//! and one-step vs as-long-as-controlled untap skips). CR 101.2, 502.3-4.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};
use std::collections::BTreeSet;

const CLAUSTROPHOBIA: &str = record!("62d8c8c8-bc24-42f2-9e2e-9efd08e47bb1");
const BASALT_MONOLITH: &str = record!("6b8cf2a0-b045-4d91-9d91-c602d40c6237");
const MEEKSTONE: &str = record!("5ba73182-30a7-4bad-9cb6-c0feecc2db33");
const SEEDBORN_MUSE: &str = record!("463865bc-087e-477b-9e86-84e77f1ad931");
const OUT_COLD: &str = record!("2d16d51b-47e0-4cdc-83dd-a805ba50bd83");
const STATIC_ORB: &str = record!("0004ebd0-dfd6-4276-b4a6-de0003e94237");
const WINTER_MOON: &str = record!("b922f057-1c91-43eb-b74a-8a933b1be2d2");
const VORINCLEX: &str = record!("dbf0ad03-ab31-49d2-89b1-05b45948a61f");
const TIDEBINDER_MAGE: &str = record!("f881378b-b539-4ea8-981d-e01ee82af105");
const CRIPPLING_CHILL: &str = record!("4459117a-d11c-44f4-9aac-caefc5b2d6f2");
const CONTROL_MAGIC: &str = record!("cd0d7141-46d2-4aa3-bc77-6b3b4513803e");

fn untap_question(g: &mut Game) -> Option<BTreeSet<ObjectId>> {
    let mut left = false;
    loop {
        let d = g.req();
        let main = g.state.rules.active == Some(PlayerId(0))
            && g.state.rules.turn.step == TurnStep::PrecombatMain;
        left |= !main;
        match d.reason {
            Reason::UntapStep { .. } => {
                assert_eq!(d.player, PlayerId(0));
                return Some(d.objects_offered().into_iter().collect());
            }
            Reason::Priority if left && main && d.player == PlayerId(0) => return None,
            Reason::Priority => Driver::pass(g),
            Reason::Attackers => g.reply(&d, d.attack(vec![])),
            Reason::Blockers => g.reply(&d, d.block(vec![])),
            ref r => panic!("unexpected untap boundary {r:?}"),
        }
    }
}

#[test]
fn untap_step_statics_join_limits_and_skips() {
    // Claustrophobia + Basalt Monolith + Meekstone (Dreadmaw 6/6 stays tapped, Bears 2/2 untaps);
    // Monolith's own {3} untap ability still untaps it.
    let mut g = setup(
        &[CLAUSTROPHOBIA, BASALT_MONOLITH, MEEKSTONE],
        "any; 0H Claustrophobia; 0B Grizzly Bears; 0B Basalt Monolith; 0B Colossal Dreadmaw; \
         0B Grizzly Bears; 1B Meekstone; 0B Island*3; libs Forest*6",
    );
    exec(&mut g, "play 0 t=1 pay=2,6,7; settle_stack");
    check(&g, "tap 1=y");
    let events = g.capture_table_events(|g| exec(g, "atk 3->1,4->1; to_main 1"));
    // CR 120.3a, 504.1, 402.3: combat damage and the draw-step draw, public in every stream.
    for seat in events {
        use VisibleTableEvent::{Drawn, LifeChanged};
        let kept: Vec<_> = seat
            .iter()
            .filter(|e| matches!(e, LifeChanged { .. } | Drawn { .. }))
            .collect();
        assert!(
            matches!(kept[..], [LifeChanged { player: PlayerId(1), previous, current }, Drawn { player: PlayerId(1), count }]
                if *previous == 40.into() && *current == 32.into() && *count == 1.into()),
            "{seat:?}"
        );
    }
    exec(&mut g, "to_main 0; recover");
    check(&g, "tap 1=y; tap 2=y; tap 3=y; tap 4=n; tap 6=n; tap 7=n");
    exec(&mut g, "use 2 pay=6,7,8; settle_stack");
    check(&g, "tap 2=n");

    // Seedborn Muse untaps Islands + Claustrophobia'd Bears in seat 1's step; Out Cold spends stun counter.
    let mut g = setup(
        &[SEEDBORN_MUSE, CLAUSTROPHOBIA, OUT_COLD],
        "any; 0B Seedborn Muse; 0B Grizzly Bears*2; 0H Claustrophobia; 0H Out Cold; \
         0B Island*7; libs Forest*6",
    );
    exec(
        &mut g,
        "play 3 t=1 pay=5,6,7; settle_stack; play 4 t=2 pay=8,9,10,11; settle_stack",
    );
    check(&g, "tap 1=y; tap 2=y; ctr 2:stun=1; tap 5=y; tap 11=y");
    exec(&mut g, "to_main 1; recover");
    check(&g, "tap 1=n; tap 5=n; tap 11=n; tap 2=y; ctr 2:stun=0");

    // Static Orb (max 2 permanents) + Winter Moon (max 1 nonbasic land) bind together, then Icy taps Orb.
    let mut g = setup(
        &[STATIC_ORB, WINTER_MOON],
        "any; 0B Static Orb; 0B Winter Moon; 0B Crumbling Necropolis*2; 0B Sol Ring; \
         0B Icy Manipulator; 0B Island; libs Forest*6",
    );
    let set = |g: &Game, cs: &[u32]| cs.iter().map(|&c| g.obj(c)).collect::<BTreeSet<_>>();
    exec(&mut g, "mana 2; col U; mana 3; col U; mana 4; req");
    check(&g, "tap 2=y; tap 3=y; tap 4=y");
    assert_eq!(untap_question(&mut g), Some(set(&g, &[2, 3, 4])));
    exec(&mut g, "pickc 4");
    assert_eq!(untap_question(&mut g), Some(set(&g, &[2, 3])));
    exec(&mut g, "recover; pickc 2");
    assert_eq!(untap_question(&mut g), None);
    check(&g, "tap 2=n; tap 3=y; tap 4=n");

    for seat in g.capture_table_events(|g| exec(g, "mana 2; col U; use 5 t=0 pay=6; settle_stack"))
    {
        assert!(seat.iter().any(|e| matches!(e,
            VisibleTableEvent::Pushed { controller: PlayerId(0), ability: Some(a), .. }
                if a.oracle_id == "3608f1f7-8dc5-4dd1-ae91-c830e1de9529" && a.source.current.is_some())));
    }
    check(&g, "tap 0=y; tap 2=y; tap 3=y; tap 5=y; tap 6=y");
    assert_eq!(untap_question(&mut g), Some(set(&g, &[2, 3])));
    exec(&mut g, "pickc 3");
    assert_eq!(untap_question(&mut g), None);
    check(&g, "tap 0=n; tap 2=y; tap 3=n; tap 5=n; tap 6=n");

    // Vorinclex + Crippling Chill + Control Magic + Tidebinder Mage: one-step skips vs as-long-as-controlled.
    let mut g = setup(
        &[VORINCLEX, TIDEBINDER_MAGE, CRIPPLING_CHILL, CONTROL_MAGIC],
        "any; 0H Tidebinder Mage; 0H Crippling Chill; 0H Control Magic; 0H Murder; \
         0B Island*9; 0B Swamp*3; 1B Vorinclex, Voice of Hunger; 1B Grizzly Bears; 1B Colossal Dreadmaw; libs Forest*6",
    );
    exec(
        &mut g,
        "cast 1; t 18; pay 4,5,6; settle_order; cast 2; t 18; pay 7,8,9,10; settle_order; \
         cast 0; pay 11,12; order 0,1; choice; t 17; settle_order",
    );
    check(&g, "ctrl 18=0; tap 4=y; tap 12=y; tap 17=y; tap 18=y");
    exec(&mut g, "to_main 1");
    check(&g, "tap 4=y; tap 12=y; tap 17=y; tap 18=y");
    exec(&mut g, "to_main 0; recover");
    check(&g, "tap 4=y; tap 12=y; tap 17=y; tap 18=y");
    exec(&mut g, "cast 3; t 0; pay 13,14,15; settle_order; to_main 1");
    check(&g, "tap 17=n");
    exec(&mut g, "to_main 0");
    check(&g, "tap 4=n; tap 12=n; tap 18=n; tap 13=y; tap 15=y");
}

#[test]
fn creatures_an_earlier_step_tapped_skip_their_untaps() {
    run_cases(&[
        (
            "Breaching Leviathan holds nonblue creatures through one untap step",
            &[record!("7d249b16-33ef-463e-9e5d-0b84d434f093")],
            "any; 0H Breaching Leviathan; 0B Island*9; 1B Grizzly Bears; 1B Storm Crow; libs Island*6",
            "cast 0; pay 1..=9; settle; chk tap 10=y; chk tap 11=n; to_main 1; chk tap 10=y; recover; \
             to_main 0; to_main 1",
            "tap 10=n",
        ),
        (
            "Shipbreaker Kraken holds every target until it leaves",
            &[record!("dda7a088-61e3-4c47-b9e0-529fc047f77e")],
            "any; 0B Shipbreaker Kraken; 0B Island*8; 1B Grizzly Bears*2; 0H Murder; 0B Swamp*3; libs Island*6",
            "act 0; pay 1..=8; to_choice; t 9,10; settle_stack; to_main 1; chk tap 9=y; chk tap 10=y; recover; \
             to_main 0; to_main 1; chk tap 9=y; chk tap 10=y; \
             to_main 0; play 11 t=0 pay=12..=14; settle_stack; to_main 1",
            "tap 9=n; tap 10=n",
        ),
    ]);
}
