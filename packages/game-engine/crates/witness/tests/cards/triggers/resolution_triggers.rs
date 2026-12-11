//! Resolution-created delayed & reflexive triggers: Liberate delayed return to owner, Casey Jones
//! your-next-upkeep, Sparktongue Dragon reflexive mana payment, Ruthless Lawbringer sacrifice
//! replaced by disturb exile, Savai Thundermane two-step reflexive body, Ziatora's body
//! reading the creature it sacrificed, and The Locust God's delayed return of its card.
//! CR 110.2a, 117.3b, 118.12, 400.7e, 400.7j, 513.2, 603.3b/d, 603.7, 603.12, 701.21a.
use super::*;
use mtg_witness::{check, exec, record, setup};

const LIBERATE: &str = record!("f17e6c85-4813-4b0f-a0e9-d295822e9bb5");
const CASEY_JONES: &str = record!("bc163b5a-0b1a-4257-8c07-5c7d5284015f");
const SPARKTONGUE_DRAGON: &str = record!("1817acd5-5ed0-47b8-8e56-4715a488867e");
const RUTHLESS_LAWBRINGER: &str = record!("82b6a283-9897-4ce1-8de3-e7579cc9b75b");
const SAVAI_THUNDERMANE: &str = record!("620a2037-8bf5-48e0-af94-f4f7d3650c60");
const BELOVED_BEGGAR: &str = record!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const FLOURISHING_FOX: &str = record!("44add927-4e6b-408e-907f-6a665add8b16");
const ZIATORA: &str = record!("d46c3fb6-f1c7-4a96-ae42-5bce17fc7c1d");
const LOCUST_GOD: &str = record!("e025a714-02da-4b0c-8021-cf3e8dc9b19e");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");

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
    // Liberate targets only controlled creature (excludes opponent's Bears and own Sol Ring),
    // exiles it, and returns it at end step under its owner's (seat 1) control.
    let mut g = setup(
        &[LIBERATE],
        "0H Liberate; 1>0B Grizzly Bears; 1B Grizzly Bears; 0B Sol Ring; 0B Plains*2; libs Island*6",
    );
    exec(&mut g, "cast 0");
    assert_eq!(g.req().objects_offered(), [g.obj(1)]);
    exec(&mut g, "t 1; pay 4,5; settle");
    check(&g, "zone 1=E");
    drive(&mut g, &[], triggered);
    check(&g, "step=End");
    exec(&mut g, "settle");
    check(&g, "zone 1=B; ctrl 1=1");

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
}
