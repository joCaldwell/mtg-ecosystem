//! Resolution-created delayed and reflexive triggers.
//! CR 110.2a, 117.3b, 118.12, 400.7, 513.2, 603.3b/d, 603.7, 603.12, 608.2f, 701.21a.
use super::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const LIBERATE: &str = record!("f17e6c85-4813-4b0f-a0e9-d295822e9bb5");
const SPARKTONGUE_DRAGON: &str = record!("1817acd5-5ed0-47b8-8e56-4715a488867e");
const RUTHLESS_LAWBRINGER: &str = record!("82b6a283-9897-4ce1-8de3-e7579cc9b75b");
const BELOVED_BEGGAR: &str = record!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const ZIATORA: &str = record!("d46c3fb6-f1c7-4a96-ae42-5bce17fc7c1d");
const RAMPAGE: &str = record!("5dc34e93-97e3-434b-9f12-f45c6d556f13");
const PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const RELIC: &str = record!("2bda1fb1-528c-4e66-89f1-bb1a85e9181e");
const CURSE_OF_THE_SWINE: &str = record!("5669ea7c-c4fc-494c-896b-4bce9b494817");
const BLOOD_MONEY: &str = record!("75f5d372-4ff9-430c-8302-72472439e0d2");
const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const LOCUST_GOD: &str = record!("e025a714-02da-4b0c-8021-cf3e8dc9b19e");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");
const EERIE_INTERLUDE: &str = record!("0634091a-a74c-4cea-b6d1-7324a725554a");

#[test]
fn delayed_and_reflexive_resolution_triggers() {
    run_cases(&[
        (
            "liberate targets only controlled creature and exiles for end-step return",
            &[LIBERATE],
            "0H Liberate; 1>0B Grizzly Bears; 1B Grizzly Bears; 0B Plains*2; libs Island*6",
            "cast 0; req; chk offer_objs=1; t 1; pay 3,4; settle; chk zone 1=E; to End; settle",
            "zone 1=B; ctrl 1=1",
        ),
        (
            "sparktongue dragon optional payment fires reflexive damage trigger",
            &[SPARKTONGUE_DRAGON],
            "0H Sparktongue Dragon; 0B Mountain*8; libs Island*6",
            "play 0 pay=1..=5 prio; to_choice; opt y; pay 6..=8; recover; t p1; settle",
            "life 1=37",
        ),
        (
            "ruthless lawbringer sacrificing disturbed permanent still fires reflexive destroy",
            &[RUTHLESS_LAWBRINGER, BELOVED_BEGGAR],
            "0H Ruthless Lawbringer; 0B Plains; 0B Swamp*2; 1B Sol Ring; 0G Beloved Beggar; 0B Plains*6; libs Island*6",
            "cast_back 5; pay 6..=11; settle; play 0 pay=1..=3 prio; to_choice; recover; pickc 5; req; chk zone 5=E; recover; t 4; recover; settle",
            "zone 4=G1",
        ),
        (
            "ziatora reads sacrificed creature's last known power",
            &[ZIATORA],
            "0B Ziatora, the Incinerator; 0B Grizzly Bears; libs Island*6",
            "to End; to_choice; recover; pickc 1; recover; t p1; settle",
            "zone 1=G0; life 1=38; tok 0:Treasure Token=3",
        ),
        (
            "rampage of the clans counts redirected destruction but not indestructible",
            &[RAMPAGE, PEACE, RELIC],
            "0H Rampage of the Clans; 0B Forest*4; 2>1B Sol Ring; 1B Sol Ring; 0B Rest in Peace; 0B Darksteel Relic",
            "play 0 pay=1..=4; settle",
            "zone 5=E; zone 6=E; zone 7=E; zone 8=B; tok 0=1; tok 1=2; tok 2=0",
        ),
        (
            "curse of the swine and blood money credit last controller and non-token deaths",
            &[CURSE_OF_THE_SWINE, BLOOD_MONEY, RAISE_THE_ALARM],
            "any; 0H Curse of the Swine; 0H Blood Money; 0H Raise the Alarm; 2>1B Grizzly Bears; 3B Grizzly Bears; 1B Grizzly Bears*2; 0B Plains*2; 0B Island*5; 0B Swamp*7",
            "play 2 pay=7,8; settle; cast 0; x 3; t 3,4,T0; pay 9..=13; settle; chk zone 3=E; chk zone 4=E; chk tok 0:Boar Token=1; chk tok 1=1; chk tok 2=0; chk tok 3=1; play 1 pay=14..=20; settle",
            "tok 0=2; tok 0:Treasure Token=2; tok 1=0; tok 3=0; tap T5=y; tap T6=y",
        ),
        (
            "locust god returns from graveyard at end step unless exiled first",
            &[LOCUST_GOD, CREMATE],
            "0B The Locust God; 0H Murder; 0B Swamp*3; 1H Cremate; 1B Swamp; libs Island*6",
            "play 1 t=0 pay=2..=4; settle; chk zone 0=G0; pass; play 5 t=0 pay=6; settle; to End; settle",
            "zone 0=E",
        ),
        (
            "locust god returns to hand at end step when still in graveyard",
            &[LOCUST_GOD],
            "0B The Locust God; 0H Murder; 0B Swamp*3; libs Island*6",
            "play 1 t=0 pay=2..=4; settle; chk zone 0=G0; to End; settle",
            "zone 0=H0",
        ),
        (
            // CR 608.2h: Halana's trigger took the creature that entered.
            "the entered creature deals its last known power after it died",
            &[
                record!("f5aa7385-12ea-4ecb-86eb-e8622ebb6908"),
                record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8"),
            ],
            "any; 0B Halana, Kessig Ranger; 0H Grizzly Bears; 0H Murder; 0B Forest*4; 0B Swamp*3; 1B Yoked Ox; libs Island*6",
            "play 1 pay=3,4 prio; to_choice; opt y; pay 5,6; recover; t 10; recover; play 2 t=1 pay=7..=9 prio; settle",
            "zone 1=G0; dmg 10=2",
        ),
        (
            "the creature a spell returned fights when it did",
            &[
                record!("670df8be-21cd-49d8-92e3-d7cc38b256d6"),
                record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8"),
            ],
            "any; 0H Back for More; 0G Grizzly Bears; 0B Forest*3; 0B Swamp*3; 1B Yoked Ox; libs Island*6",
            "cast 0; t 1; pay 2..=7; to_choice; recover; t 8; recover; settle",
            "zone 1=B; dmg 8=2",
        ),
        (
            "falcon declined stays without a trigger; sacrificed, its reflexive return fires",
            &[record!("9f4093a6-83f1-4c1d-8b03-8fe15647fb11")],
            "0B The Falcon, Airship Restored; 0B Grizzly Bears; 0G Grizzly Bears; libs Island*6",
            "act 0.1; pickc 1; settle; atk 0->1; to_choice; opt n; settle; chk zone 0=B; chk zone 2=G0; to_turn 1; to_turn 0; to Main; act 0.1; pickc 1; settle; atk 0->1; to_choice; recover; opt y; to_choice; t 2; settle",
            "zone 0=G0; zone 2=B",
        ),
        (
            "foot chopper offers nothing once its creature left, else draws its last power",
            &[record!("1eed017a-342a-47a8-9395-890ef0bd1eb2")],
            "0B Foot Chopper; 0B Grizzly Bears*2; 0H Murder; 0H Giant Growth; 0B Swamp*5; 0B Forest*2; libs Island*8",
            "use 0 t=1 pay=5,6; atk 1->1; blk -; to_pending; play 3 t=1 pay=7..=9 prio; settle; chk hand 0=1; chk zone 1=G0; to_turn 1; to_turn 0; to Main; use 0 t=2 pay=5,6; atk 2->1; play 4 t=2 pay=10; to_choice; recover; opt y; settle",
            "zone 2=G0; hand 0=6",
        ),
        (
            "curse of shallow graves lets the attacking opponent decide and keep the zombie",
            &[record!("dc66dbed-f979-4ad1-b5f9-08538886167f")],
            "0H Curse of Shallow Graves; 0B Swamp*3; 1B Grizzly Bears; libs Island*8",
            "play 0 t=p2 pay=1..=3; settle; to_turn 1; to Main; atk 4->2; to_choice; chk reason=1:OptionalEffect; recover; opt y; settle",
            "tok 1=1; tok 0=0; tap T0=y",
        ),
        (
            "with no counter to remove, woeleecher does nothing for its if you do",
            &[record!("52e73390-75e4-45a1-8dbe-96e7cceb0a14")],
            "0B Woeleecher; 0B Plains; 0B Grizzly Bears; libs Island*6",
            "act 0; t 2; pay 1; settle",
            "tap 0=y; life 0=40",
        ),
        (
            "halana deals the power of the creature that entered and has left since",
            &[record!("f5aa7385-12ea-4ecb-86eb-e8622ebb6908")],
            "any; 0B Halana, Kessig Ranger; 0H Grizzly Bears; 1H Murder; 0B Forest*4; 1B Swamp*3; 1B Colossal Dreadmaw; libs Island*6",
            "play 1 pay=3,4 prio; pass 5; cast 2; t 1; pay 7..=9; pass 5; chk zone 1=G0; to_choice; opt y; pay 5,6; recover; t 10; settle",
            "dmg 10=2",
        ),
        (
            "a land risen reef's controller leaves goes to the hand",
            &[record!("2ae71e86-4400-4a30-9077-4d57a43e7395")],
            "0H Risen Reef; 0B Forest*2; 0B Island; libs Island*6",
            "play 0 pay=1..=3 prio; to_choice; recover; opt n; settle",
            "hand 0=1; lib 0=5",
        ),
        (
            "flameshadow conjuring exiles at the end step the copy its payment made",
            &[record!("343460ea-7999-4d9e-b425-97fa1621f9d6")],
            "0B Flameshadow Conjuring; 0H Grizzly Bears; 0B Forest*2; 0B Mountain; libs Island*6",
            "play 1 pay=2,3 prio; to_choice; opt y; pay 4; recover; settle; chk tok 0:Grizzly Bears=1; to End; settle",
            "tok 0=0; zone 1=B",
        ),
        (
            "one cosmic larva takes two lands and the other, with one left, is sacrificed",
            &[record!("97428d25-d850-4a98-8852-9440e06a9091")],
            "0B Cosmic Larva*2; 0B Mountain*3; libs Island*8",
            "to_turn 3; to_choice; opt y; to_choice; pickc 2,3; recover; settle",
            "zone 0=G0; zone 1=B; zone 2=G0; zone 3=G0; zone 4=B",
        ),
    ]);

    // CR 113.7a: Ziatora printed the trigger that made the Treasures, though Dimir Doppelganger has
    // become a copy of Grizzly Bears since.
    let mut g = setup(
        &[ZIATORA, record!("1916f120-4418-404a-aed5-b95ebf60d3a3")],
        "any; 0B Dimir Doppelganger; 0B Grizzly Bears; 0G Ziatora, the Incinerator; 0G Grizzly Bears; 0B Island*2; 0B Swamp*4; libs Island*6",
    );
    exec(
        &mut g,
        "act 0; t 2; pay 4,6,7; settle; to Main2; to_pending; req",
    );
    let ability = ActivatedAbilityIdentity::Gained { index: 0 };
    let object = g.obj(0);
    Driver::action(&mut g, Action::ActivateAbility { object, ability });
    exec(
        &mut g,
        "t 3; pay 5,8,9; to_choice; recover; pickc 1; recover; t p1; settle; recover",
    );
    check(
        &g,
        "zone 1=G0; subtypes 0=Bear; life 1=38; tok 0:Treasure Token=3",
    );
    super::super::token_creation::check_creator(&g, "Treasure Token", 2);

    // Eerie Interlude returns every exiled member under its owner, and a returned Clone's copy choice goes to its owner.
    let mut g = setup(
        &[
            EERIE_INTERLUDE,
            super::super::permanent_copies::CLONE,
            super::super::payment_advice::GLORIOUS_ANTHEM,
        ],
        "any; 1>0B Clone; 0B Glorious Anthem; 0H Eerie Interlude; 0B Grizzly Bears; 0B Plains*3; 1B Colossal Dreadmaw; 0H Eerie Interlude; 0B Grizzly Bears; 0B Plains*3; libs Island*6",
    );
    exec(
        &mut g,
        "cast 2; t 0,3; pay 4..=6; settle; cast 8; t 9; pay 10..=12; settle; to Main2; to_pending; req",
    );
    // CR 603.3b: the order choice tells the two returns apart by what each exiled.
    let asked = g.observe_seat(0).decision_context.unwrap();
    let about = (asked.candidates.iter()).map(|label| label.about.len());
    assert_eq!(about.collect::<Vec<_>>(), [2, 1]);
    exec(&mut g, "order 0,1; to_choice");
    assert_eq!(g.req().player, PlayerId(1));
    exec(&mut g, "pickc 7; settle");
    check(&g, "zone 0=B; ctrl 0=1; pt 0=6/6; zone 3=B; ctrl 3=0");
}
