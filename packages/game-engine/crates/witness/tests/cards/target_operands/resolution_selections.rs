//! Resolution object selections (bounce land), forged-offer & departure invalidation, derived-power
//! target recheck, and optional up-to-N target groups.
//! CR 109.5, 115.3, 400.7, 601.2c, 608.2b-d, 701.26, 800.4a.
use mtg_contracts::{digest, strict_read};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const SIMIC_GROWTH_CHAMBER: &str = record!("046f5783-cc7b-416a-8cf6-2bcef9c2cc1a");
const VOYAGING_SATYR: &str = record!("bce18f34-848e-4dd2-9a38-6084c0695f78");
const STAND_UP: &str = record!("00e94b75-ad31-4e1f-b3be-eed7cd3e4d76");
const REPEL: &str = record!("47f5ea79-2bf2-4e17-9c6d-e1cbcd9d30d1");

// CR 115.10a, 608.2b-d, 609.3: resolve the choice in instruction order.
#[test]
fn chosen_permanents() {
    mtg_witness::run_cases(&[
        (
            "discard before choosing up to three lands",
            &[record!("16e015b2-f8a3-4b1a-80be-58a8f5fb5e8c")],
            "0H Frantic Search; 0B Island*3; 1B Forest; 0H Plains; 0L Mountain*2",
            "cast 0; pay 1,2,3; choice; pickc 5,6; choice; chk offer_slot 0=0..3; chk has_offer=4; chk fate 0=untapped; recover; pickc 1,3; settle",
            "tap 1=n; tap 2=y; tap 3=n; gy 0=3",
        ),
        (
            "may place counters on one controlled creature before all shrink",
            &[record!("212af747-2ac1-4d33-9456-8b3cc8988f5d")],
            "0H Find; 0B Forest*5; 0B Swamp; 0B Grizzly Bears; 0B Colossal Dreadmaw; 1B Grizzly Bears",
            "cast_back 0; pay 1..=6; choice; opt y; choice; chk offer_slot 0=1..1; chk offer_objs=7,8; pickc 8; settle",
            "ctr 8:+1=2; pt 8=4/4; zone 7=G0; zone 9=G1",
        ),
        (
            "return two lands with only one available",
            &[record!("b0a96e47-91da-43ee-93dd-f866721029c6")],
            "0H Khalni Gem; 0B Sol Ring*2; 0B Forest; 1B Island",
            "play 0 pay=1,2; settle",
            "zone 0=B; zone 3=H0; zone 4=B",
        ),
    ]);
}

// CR 406.2, 508.5, 608.2c-d: the instructed player acts on their own objects.
#[test]
fn exile_by_named_player() {
    mtg_witness::run_cases(&[
        (
            "the target chooses from their own graveyard",
            &[record!("6a9c3401-570c-41cb-a605-75dfa57d6ab7")],
            "0B Relic of Progenitus; 0G Island; 1G Plains; 1G Forest",
            "use 0 t=p1 prio; choice; chk reason=1:ResolveCardChoice; chk offer_objs=2,3; recover; pickc 3; settle",
            "zone 1=G0; zone 2=G1; zone 3=E",
        ),
        (
            "the land's controller exiles two and the ability's controller draws two",
            &[record!("ed6607f4-20ab-4d3f-a8af-bcc148423336")],
            "1B Sire of Stagnation; 0H Forest; 0L Mountain*3; 1L Plains*2",
            "land 1; settle",
            "zone 2=E; zone 3=E; zone 4=L0; hand 1=2",
        ),
        (
            "the defending player picks two permanents they control",
            &[record!("38839894-1706-4e11-8310-5ea8dd8866d9")],
            "0B Bane of Bala Ged; 1B Sol Ring; 1B Island; 1B Grizzly Bears; 0B Forest",
            "atk 0->1; choice; chk reason=1:ResolveEntityChoice; chk fate 1=-; chk offer_objs=1,2,3; pickc 1,3; settle",
            "zone 1=E; zone 2=B; zone 3=E; zone 4=B",
        ),
        (
            "borrowed permanents leave and a linked return was never offered",
            &[
                record!("38839894-1706-4e11-8310-5ea8dd8866d9"),
                record!("f28b21a6-f7ce-437a-8c5b-0423cb55cefb"),
            ],
            "any; 0H Banishing Light; 0B Plains*3; 1B Bane of Bala Ged; 2B Grizzly Bears; 0>2B Forest*2; 2B Island; libs Forest*6",
            "cast 0; pay 1,2,3; choice; pickc 5; settle; to_main 1; atk 4->2; choice; chk offer_count=3; pickc 6,7; concede 0; choice; chk zone 5=B; chk offer_objs=8; chk offer_slot 0=1..1; recover; pickc 8; settle",
            "zone 5=B; zone 8=E",
        ),
    ]);
}

fn land_choice(g: &mut Game) -> Decision<Rules> {
    let d = g.next_choice();
    assert_eq!(
        (d.player, d.reason.clone()),
        (PlayerId(0), Reason::ResolveObjectChoice)
    );
    assert!(g.state.rules.stack.last().unwrap().targets.is_empty());
    let QueryResult::Complete(QueryValue::Decision(Some(perm))) =
        g.player_decision_for(d.player, Budget::new(u64::MAX))
    else {
        panic!("missing permitted object choice");
    };
    assert_eq!(perm.reason, Reason::ResolveObjectChoice);
    assert!(
        perm.candidates
            .iter()
            .all(|c| matches!(c, Candidate::Object { .. }))
    );
    assert!(matches!(
        g.player_decision_for(g.live_players()[1], Budget::new(u64::MAX)),
        QueryResult::Complete(QueryValue::Decision(None))
    ));
    assert_restorable(g);
    d
}

#[test]
fn bounce_land_resolution_forged_offers_and_departure() {
    // Simic Growth Chamber enters tapped, resolves object choice for own land, untaps & adds {G}{U}.
    let mut g = setup(
        &[SIMIC_GROWTH_CHAMBER, VOYAGING_SATYR],
        "empty; 0H Simic Growth Chamber; 0B Forest; 1B Island; 0B Voyaging Satyr",
    );
    let forest = g.obj(1);
    exec(&mut g, "land 0");
    let d = land_choice(&mut g);
    assert_eq!(d.objects_offered(), [forest, g.obj(0)]);
    check(&g, "tap 0=y; prompt 0=Return a permanent to hand");
    exec(&mut g, "pickc 1; settle");
    check(&g, "zone 1=H0");
    assert_ne!(g.obj(1), forest);
    exec(&mut g, "use 3 t=0 check; mana 0; req");
    check(&g, "tap 0=y; mana 0=G:1,U:1");
    g.checked_recoverable();

    // Chooser departure clears trigger; forged saved offers & stale offers after owner departure fail.
    let mut g = setup(
        &[SIMIC_GROWTH_CHAMBER],
        "empty; 0H Simic Growth Chamber; 1>0B Forest; 0B Plains; 2B Island; 0H Mountain",
    );
    exec(&mut g, "land 0");
    let d = land_choice(&mut g);
    let borrowed = g.obj(1);
    let borrowed_idx = d.index(&Candidate::Object { object: borrowed }).unwrap() as usize;

    let mut departed = g.fork();
    exec(&mut departed, "concede 0");
    assert_eq!(departed.req().reason, Reason::Priority);
    check(&departed, "stack=0");
    departed.checked_recoverable();

    exec(&mut g, "pickc 1; restore");
    let valid = g.snapshot().unwrap();
    let mut bad_frame: serde_json::Value = strict_read(&valid).unwrap();
    bad_frame["state"]["rules"]["frame"]["choice"]["candidates"] = serde_json::json!([borrowed]);
    assert!(strict_read::<Snapshot>(&serde_json::to_string(&bad_frame).unwrap()).is_err());
    for (idx, obj) in [
        (borrowed_idx, g.obj(3)),
        (borrowed_idx, g.obj(4)),
        (0, g.obj(2)),
    ] {
        let mut forged: Snapshot = strict_read(&valid).unwrap();
        forged
            .state
            .rules
            .pending
            .as_mut()
            .unwrap()
            .decision
            .candidates[idx] = Candidate::Object { object: obj };
        forged.state_sha256 = digest(&forged.state).unwrap();
        let mut s = g.fork();
        s.state = forged.state.clone();
        assert_eq!(
            s.validate_state().unwrap_err(),
            "resolution object choice offer changed"
        );
        assert!(
            Game::restore(
                g.prepared.as_ref().clone(),
                &serde_json::to_string(&forged).unwrap()
            )
            .is_err()
        );
    }

    // Owner (seat 1) concedes -> borrowed land gone -> fresh offer without borrowed; stale snapshot rejected.
    exec(&mut g, "concede 1");
    let revised = land_choice(&mut g);
    assert!(revised.id != d.id && !revised.objects_offered().contains(&borrowed));
    let old: Snapshot = strict_read(&valid).unwrap();
    let mut stale: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    stale.state.rules.pending = old.state.rules.pending.clone();
    stale.state_sha256 = digest(&stale.state).unwrap();
    assert!(
        Game::restore(
            g.prepared.as_ref().clone(),
            &serde_json::to_string(&stale).unwrap()
        )
        .err()
        .unwrap()
        .contains("resolution object choice offer changed")
    );
    exec(&mut g, "pickc 2; settle");
    check(&g, "zone 2=H0");
}

#[test]
fn derived_power_target_recheck_and_optional_announced_group() {
    // Stand Up for Yourself targets only 3+ power (Anthem-pumped Bears); Disfigure fizzles it.
    let mut g = setup(
        &[STAND_UP],
        "empty; 0H Stand Up for Yourself; 0B Plains; 0B Island; 0B Forest; \
         0B Glorious Anthem; 0B Grizzly Bears; 1B Grizzly Bears; 1H Disfigure; 1B Swamp",
    );
    exec(&mut g, "cast 0");
    assert_eq!(g.req().objects_offered(), [g.obj(5)]);
    exec(
        &mut g,
        "t 5; pay 1,2,3; pass; play 7 t=5 pay=8 prio; settle",
    );
    check(&g, "zone 5=B");

    // Repel the Darkness: slot (0,2), rejects duplicate, 0->draw, 1+killed->fizzle, 2+1 killed->tap+draw.
    for (targets, respond, tapped, drawn) in [
        ("-", false, "n", "H0"),
        ("4", true, "n", "L0"),
        ("4,5", true, "y", "H0"),
    ] {
        let mut g = setup(
            &[REPEL],
            "empty; 0H Repel the Darkness; 0B Plains; 0B Island; 0B Forest; \
             1B Grizzly Bears; 1B Storm Crow; 1H Lightning Bolt; 1B Mountain; 0L Swamp",
        );
        exec(&mut g, "cast 0");
        let d = g.req();
        assert!(
            matches!(&d.shape, Shape::Pick { slots, .. } if slots.len() == 1 && (slots[0].min, slots[0].max) == (0, 2))
        );
        let bi = d.index(&Candidate::Object { object: g.obj(4) }).unwrap();
        assert!(
            g.respond(
                d.player,
                d.id,
                Answer::Pick {
                    picks: vec![vec![bi, bi]]
                }
            )
            .is_err()
        );
        exec(&mut g, &format!("t {targets}; pay 1,2,3"));
        if respond {
            exec(&mut g, "pass; play 6 t=4 pay=7 prio");
        }
        exec(&mut g, "settle");
        check(&g, &format!("tap 5={tapped}; zone 8={drawn}"));
    }
}
