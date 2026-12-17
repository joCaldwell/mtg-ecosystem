//! Resolution-created delayed and reflexive triggers.
//! CR 110.2a, 117.3b, 118.12, 400.7, 400.7e, 400.7j, 513.2, 603.3b/d, 603.7, 603.12, 608.2f, 701.21a.
use super::*;
use mtg_witness::{check, exec, record, setup};

const LIBERATE: &str = record!("f17e6c85-4813-4b0f-a0e9-d295822e9bb5");
const GALVANIC: &str = record!("c51ed6e3-813b-49c4-b1de-7f92a77f8f6e");
const CASEY_JONES: &str = record!("bc163b5a-0b1a-4257-8c07-5c7d5284015f");
const SPARKTONGUE_DRAGON: &str = record!("1817acd5-5ed0-47b8-8e56-4715a488867e");
const RUTHLESS_LAWBRINGER: &str = record!("82b6a283-9897-4ce1-8de3-e7579cc9b75b");
const SAVAI_THUNDERMANE: &str = record!("620a2037-8bf5-48e0-af94-f4f7d3650c60");
const BELOVED_BEGGAR: &str = record!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const FLOURISHING_FOX: &str = record!("44add927-4e6b-408e-907f-6a665add8b16");
const ZIATORA: &str = record!("d46c3fb6-f1c7-4a96-ae42-5bce17fc7c1d");
const FLINGER: &str = record!("f701ada1-e9e1-42ce-9a62-c11bcec03da7");
const DROPPER: &str = record!("088c9fa7-65ec-48c6-90cc-9087bc9df43e");
const TERASTODON: &str = record!("17975a20-2c13-4325-be1e-0bcda5063a2d");
const RAMPAGE: &str = record!("5dc34e93-97e3-434b-9f12-f45c6d556f13");
const PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const RELIC: &str = record!("2bda1fb1-528c-4e66-89f1-bb1a85e9181e");
const CURSE_OF_THE_SWINE: &str = record!("5669ea7c-c4fc-494c-896b-4bce9b494817");
const BLOOD_MONEY: &str = record!("75f5d372-4ff9-430c-8302-72472439e0d2");
const KING_SOLOMONS_FROGS: &str = record!("36396a14-9d0b-4670-bf8a-5c346fdda197");
const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const LOCUST_GOD: &str = record!("e025a714-02da-4b0c-8021-cf3e8dc9b19e");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");
const EERIE_INTERLUDE: &str = record!("0634091a-a74c-4cea-b6d1-7324a725554a");
const AVACYN: &str = record!("4af61d45-7114-4eb4-a905-9e03caf87454");

pub(super) fn deliveries(g: &Game) -> usize {
    g.trace()
        .diagnostics()
        .filter(|e| {
            matches!(
                e,
                Event::TriggerCollected {
                    ability: EffectiveTriggerAbility::Followup { .. },
                    ..
                }
            )
        })
        .count()
}

#[test]
fn delayed_and_reflexive_resolution_triggers() {
    // Liberate targets only controlled creature (excludes opponent's Bears and own Sol Ring).
    let mut g = setup(
        &[LIBERATE],
        "0H Liberate; 1>0B Grizzly Bears; 1B Grizzly Bears; 0B Sol Ring; 0B Plains*2; libs Island*6",
    );
    exec(&mut g, "cast 0");
    assert_eq!(g.req().objects_offered(), [g.obj(1)]);
    exec(&mut g, "t 1; pay 4,5; settle");
    check(&g, "zone 1=E");
    // CR 707.2, 707.10a: a copied Liberate's return names Liberate after the copy ceased.
    let mut g = setup(
        &[LIBERATE, GALVANIC],
        "0H Galvanic Iteration; 0H Liberate; 0B Grizzly Bears*2; 0B Island; 0B Mountain; 0B Plains*2; libs Island*6",
    );
    exec(
        &mut g,
        "cast 0; pay 4,5; settle; cast 1; t 2; pay 6,7; choice; pickc 3; settle",
    );
    check(&g, "zone 2=E; zone 3=E");
    let rows = g.visible_effects(PlayerId(0)).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|row| matches!(row, VisibleEffect::DelayedTrigger {
        oracle_id, source: None, .. } if oracle_id.as_deref() == Some("f17e6c85-4813-4b0f-a0e9-d295822e9bb5")))
    );

    // Casey Jones ("your next upkeep") skips turn 2 opponent upkeep and fires at turn 5 own upkeep.
    let mut g = setup(
        &[CASEY_JONES],
        "seed=41; 0H Casey Jones, Vigilante; 0H Mountain; 0B Mountain*8; libs Island*6",
    );
    exec(&mut g, "play 0");
    check(&g, "hand 0=4");
    drive(&mut g, &[], |g| {
        g.turn().number == 2 && g.turn().step == TurnStep::Upkeep
    });
    assert_eq!(deliveries(&g), 0);
    drive(&mut g, &[], triggered);
    check(&g, "turn=5; step=Upkeep");
    exec(&mut g, "restore; settle");
    check(&g, "hand 0=1");

    // Sparktongue Dragon: optional {2}{R} payment happens before reflexive trigger targets seat 1.
    let mut g = setup(
        &[SPARKTONGUE_DRAGON],
        "0H Sparktongue Dragon; 0B Mountain*8; libs Island*6",
    );
    exec(&mut g, "play 0 pay=1,2,3,4,5 prio");
    let pay = vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    assert!(pay.player == PlayerId(0) && g.top().unwrap().entity_targets.is_empty());
    exec(&mut g, "opt y; pay 6,7,8; recover; t p1; settle");
    check(&g, "life 1=37");

    // Ruthless Lawbringer sacrifices Generous Soul (disturbed Beloved Beggar); disturb exiles it
    // instead of GY, yet sacrifice payment still fires reflexive trigger targeting opp Sol Ring.
    let mut g = setup(
        &[RUTHLESS_LAWBRINGER, BELOVED_BEGGAR],
        "0H Ruthless Lawbringer; 0B Plains; 0B Swamp*2; 1B Sol Ring; 0G Beloved Beggar; 0B Plains*6; libs Island*6",
    );
    exec(&mut g, "cast_back 5; pay 6,7,8,9,10,11; settle");
    assert_eq!(g.obj(5).face, CardFace::Back);
    exec(&mut g, "play 0 pay=1,2,3 prio");
    let pay = vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    assert_eq!(
        pay.candidates,
        [
            Candidate::Flag {
                flag: Flag::Decline
            },
            Candidate::Object { object: g.obj(5) }
        ]
    );
    exec(&mut g, "recover; pickc 5");
    assert!(matches!(g.req().reason, Reason::Targets { .. }));
    assert_eq!(
        (g.card_zone(5), g.obj(5).face, deliveries(&g)),
        (Some(Zone::Exile), CardFace::Front, 1)
    );
    let lawbringer = g.obj(0);
    exec(&mut g, "recover; t 4");
    assert_eq!(
        (g.req().reason, g.top().unwrap().source),
        (Reason::Priority, Some(lawbringer))
    );
    exec(&mut g, "recover; settle");
    check(&g, "zone 4=G1");
    assert_eq!(deliveries(&g), 1);

    // Savai Thundermane: cycling Fox -> pay {2} -> reflexive two-step body deals 2 to Bears & gains 2 life.
    let mut g = setup(
        &[SAVAI_THUNDERMANE, FLOURISHING_FOX],
        "0B Savai Thundermane; 0H Flourishing Fox; 1B Grizzly Bears; 0B Plains*3; libs Island*6",
    );
    let savai = g.obj(0);
    exec(&mut g, "act 1; pay 3");
    vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    exec(&mut g, "opt y; pay 4,5; recover; t 2");
    assert_eq!(g.top().unwrap().source, Some(savai));
    exec(&mut g, "settle");
    check(&g, "zone 2=G1; life 0=42");

    // Ziatora: "that creature's power" is the sacrificed creature's last
    // known power (CR 603.12, 608.2h).
    let mut g = setup(
        &[ZIATORA],
        "0B Ziatora, the Incinerator; 0B Grizzly Bears; libs Island*6",
    );
    exec(&mut g, "to End");
    vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    exec(&mut g, "recover; pickc 1; recover; t p1; settle");
    check(&g, "zone 1=G0; life 1=38; tok 0:Treasure Token=3");

    // CR 614.15: the Giant replacement retains the reflexive target.
    for (paid, life) in [("Grizzly Bears", 38), ("Hammer Dropper", 30)] {
        let mut g = setup(
            &[FLINGER, DROPPER],
            &format!("step=BeginCombat; 0B Surtland Flinger; 0B {paid}"),
        );
        exec(&mut g, "atk 0->1");
        vocabulary::until_reason(&mut g, Reason::OptionalEffect);
        exec(&mut g, "pickc 1; recover; t p2; recover; settle");
        check(&g, &format!("zone 1=G0; life 2={life}"));
    }

    // CR 614.6, 701.8: redirected destruction counts, indestructible does
    // not. Both controllers create in the same batch (CR 608.2f).
    let mut g = setup(
        &[RAMPAGE, PEACE, RELIC],
        "0H Rampage of the Clans; 0B Forest*4; 2>1B Sol Ring; 1B Sol Ring; 0B Rest in Peace; 0B Darksteel Relic",
    );
    g.actual_journal = Some(Box::default());
    exec(&mut g, "play 0 pay=1..=4; settle");
    check(
        &g,
        "zone 5=E; zone 6=E; zone 7=E; zone 8=B; tok 0=1; tok 1=2; tok 2=0",
    );
    let created = crate::actuals::created(g.actual_journal.as_ref().unwrap());
    assert_eq!(created.len(), 3);
    assert!(
        created
            .iter()
            .all(|a| a.id.occurrence.batch == created[0].id.occurrence.batch)
    );

    // CR 608.2h: an exiled permanent, token or not, pays its last controller, in one batch.
    let mut g = setup(
        &[CURSE_OF_THE_SWINE, BLOOD_MONEY, RAISE_THE_ALARM],
        "any; 0H Curse of the Swine; 0H Blood Money; 0H Raise the Alarm; 2>1B Grizzly Bears; 3B Grizzly Bears; 1B Grizzly Bears*2; 0B Plains*2; 0B Island*5; 0B Swamp*7",
    );
    exec(&mut g, "play 2 pay=7,8; settle");
    g.actual_journal = Some(Box::default());
    exec(&mut g, "cast 0; x 3; t 3,4,T0; pay 9..=13; settle");
    check(
        &g,
        "zone 3=E; zone 4=E; tok 0:Boar Token=1; tok 1=1; tok 2=0; tok 3=1",
    );
    let created = crate::actuals::created(g.actual_journal.as_ref().unwrap());
    assert!(
        created
            .iter()
            .all(|a| a.id.occurrence.batch == created[0].id.occurrence.batch)
    );
    // Four tokens and two cards die; only the cards count.
    exec(&mut g, "play 1 pay=14..=20; settle");
    check(
        &g,
        "tok 0=2; tok 0:Treasure Token=2; tok 1=0; tok 3=0; tap T-1=y",
    );

    // Each exiled permanent's last controller draws; its owner and an unpicked opponent do not.
    let mut g = setup(
        &[KING_SOLOMONS_FROGS, FLINGER],
        "0H King Solomon's Frogs; 0B Plains*4; 1B Surtland Flinger; 0>2B Surtland Flinger; 3B Surtland Flinger",
    );
    exec(
        &mut g,
        "play 0 pay=1..=4 prio; to_choice; t 5|6|-; recover; settle",
    );
    check(
        &g,
        "zone 5=E; zone 6=E; zone 7=B; hand 0=0; hand 1=1; hand 2=1; hand 3=0",
    );

    // Only actual graveyard arrivals pay out, to the last controller.
    for (extra, targets, choice, outcome) in [
        (
            "; 0B Darksteel Relic",
            "9,10,1",
            "y",
            "zone 9=G2; zone 10=B; zone 1=G0; tok 1=1; tok 0=1",
        ),
        ("; 0B Rest in Peace", "9", "y", "zone 9=E; tok 1=0"),
        ("", "9", "n", "zone 9=B; tok 1=0"),
    ] {
        let mut g = setup(
            &[TERASTODON, PEACE, RELIC],
            &format!("0H Terastodon; 0B Forest*8; 2>1B Sol Ring{extra}"),
        );
        exec(
            &mut g,
            &format!("play 0 pay=1..=8 prio; choice; t {targets}"),
        );
        vocabulary::until_reason(&mut g, Reason::OptionalEffect);
        exec(&mut g, &format!("recover; opt {choice}; settle"));
        check(&g, outcome);
    }

    // The Locust God: the end step returns the card it became in the
    // graveyard (CR 400.7e); once exiled from there it is a new object and
    // stays (CR 603.7c).
    let board = "0B The Locust God; 0H Murder; 0B Swamp; 0B Swamp; 0B Swamp; \
                 1H Cremate; 1B Swamp; libs Island*6";
    for (script, zone) in [
        ("", "zone 0=H0"),
        ("pass; play 5 t=0 pay=6; settle; ", "zone 0=E"),
    ] {
        let mut g = setup(&[LOCUST_GOD, CREMATE], board);
        exec(&mut g, "play 1 t=0 pay=2..=4; settle");
        check(&g, "zone 0=G0");
        exec(&mut g, &format!("{script}to End; settle"));
        check(&g, zone);
    }

    // Eerie Interlude returns every exiled member in one event, each under
    // its owner (CR 608.2f, 110.2a).
    let mut g = setup(
        &[EERIE_INTERLUDE],
        "1>0B Grizzly Bears; 0H Eerie Interlude; 0B Grizzly Bears; 0B Plains*3; libs Island*6",
    );
    exec(&mut g, "cast 1; t 0,2; pay 3..=5; settle; chk zone 0=E");
    // CR 603.7c-d: an opponent's Effects row names both exiled cards.
    let shown = |id| Some(g.handle_for(PlayerId(1), g.obj(id)).unwrap());
    assert!(matches!(&g.visible_effects(PlayerId(1)).unwrap()[..],
        [VisibleEffect::DelayedTrigger { controller: PlayerId(0), source: None, text: Some(_), targets, .. }]
            if targets.iter().map(|t| t.current.clone()).eq([shown(0), shown(2)])));
    g.actual_journal = Some(Box::default());
    exec(&mut g, "to End; settle");
    check(&g, "zone 0=B; ctrl 0=1; zone 2=B; ctrl 2=0");
    let j = g.actual_journal.as_ref().unwrap();
    let entered: Vec<_> = j
        .actuals
        .iter()
        .filter(|a| a.facet(FacetKind::Entered).is_some())
        .collect();
    assert!(entered.len() == 2 && entered[0].id.occurrence.batch == entered[1].id.occurrence.batch);

    // A returned Clone's copy choice goes to its owner (CR 101.4, 707.5).
    let mut g = setup(
        &[
            EERIE_INTERLUDE,
            super::super::permanent_copies::CLONE,
            super::super::payment_advice::GLORIOUS_ANTHEM,
        ],
        "any; 1>0B Clone; 0B Glorious Anthem; 0H Eerie Interlude; 0B Grizzly Bears; 0B Plains*3; 1B Colossal Dreadmaw; libs Island*6",
    );
    exec(
        &mut g,
        "cast 2; t 0,3; pay 4..=6; settle; to End; to_choice",
    );
    assert_eq!(g.req().player, PlayerId(1));
    exec(&mut g, "pickc 7; settle");
    check(&g, "zone 0=B; ctrl 0=1; pt 0=6/6; zone 3=B; ctrl 3=0");

    // Avacyn returns the died card under you; once exiled from the
    // graveyard it is a new object and stays (CR 400.7).
    let board = "0B Avacyn, Angel of Horror; 1>0B Grizzly Bears; 0H Murder; 0B Swamp*3; \
                 1H Cremate; 1B Swamp; libs Island*6";
    for (script, zone) in [
        ("", "zone 1=B; ctrl 1=0"),
        ("pass; play 6 t=1 pay=7; settle; ", "zone 1=E"),
    ] {
        let mut g = setup(&[AVACYN, CREMATE], board);
        exec(&mut g, "play 2 t=1 pay=3..=5; settle");
        check(&g, "zone 1=G1");
        assert!(
            matches!(&g.visible_effects(PlayerId(1)).unwrap()[..], [VisibleEffect::DelayedTrigger {
            text: Some(t), .. }] if t.starts_with("Whenever Avacyn or another"))
        );
        exec(&mut g, &format!("{script}to End; settle"));
        check(&g, zone);
    }
}
