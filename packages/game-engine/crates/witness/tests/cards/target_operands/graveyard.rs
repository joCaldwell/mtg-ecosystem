//! Graveyard targets: hidden-world handle order, Sun Titan entry choices, Scavenging Ooze LKI &
//! Cremate fizzle, Nurgle's Conscription theft and owner-graveyard exile, Soul-Guide Lantern
//! opponents-only exile, and Reanimate MV life loss.
//! CR 115.3, 303.4f, 400.7, 406.2, 601.2c, 608.2b-c, 608.2f, 608.2h, 614.12.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const TITAN: &str = record!("b2e950fb-cb7e-40a0-a311-5bbdd0477b29");
const OOZE: &str = record!("1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const TEMPLE_GARDEN: &str = record!("f413a83d-a40d-434c-b20a-4c707c0527fa");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");
const CONSCRIPTION: &str = record!("967f0c23-7af2-4e86-9ebc-dc2f8856c7c5");
const LANTERN: &str = record!("1b5e6560-ff2e-4475-96cb-63f64c8a86db");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");

#[test]
fn graveyard_target_order_uses_viewer_handles_in_both_hidden_worlds() {
    let games = [
        (
            "empty; 0H Giant Growth; 0H Unsummon; 0H Island; 0B Grizzly Bears; 0B Forest; 0B Island; 1H Cremate; 1B Swamp",
            "play 0 t=3 pay=4 check; play 1 t=3 pay=5 check; pass; cast 6",
        ),
        (
            "empty; 0H Unsummon; 0H Forest; 0H Giant Growth; 0B Grizzly Bears; 0B Forest; 0B Island; 1H Cremate; 1B Swamp",
            "play 2 t=3 pay=4 check; play 0 t=3 pay=5 check; pass; cast 6",
        ),
    ]
    .map(|(board, script)| {
        let mut g = setup(&[CREMATE], board);
        exec(&mut g, script);
        let d = g.req();
        assert_eq!(d.player, PlayerId(1));
        assert!(matches!(d.reason, Reason::Targets { .. }) && d.candidates.len() == 2);
        g.checked_recoverable();
        g
    });
    assert_ne!(
        games[0].state_digest().unwrap(),
        games[1].state_digest().unwrap()
    );
    let obs = games.each_ref().map(|g| g.observe_seat(1));
    assert_eq!(obs[0], obs[1]);
    let [
        Candidate::Object { object: a },
        Candidate::Object { object: b },
    ] = obs[0].decision.as_ref().unwrap().candidates.as_slice()
    else {
        panic!("expected two object candidates");
    };
    assert!(a.0 < b.0, "same-zone targets follow issued handle order");
}

#[test]
fn graveyard_reanimation_exile_and_entry_choices() {
    // Sun Titan: offers only own permanent MV<=3 (Pacifism, Temple Garden), resumes entry choice.
    for aura in [false, true] {
        let mut g = setup(
            &[TITAN, PACIFISM, TEMPLE_GARDEN],
            "empty; 0H Sun Titan; 0B Plains*6; 0G Pacifism; 0G Temple Garden; \
             0G Colossal Dreadmaw; 1G Grizzly Bears; 0G Giant Growth",
        );
        exec(&mut g, "play 0 pay=1,2,3,4,5,6 prio; choice");
        let d = g.req();
        let (pacifism, garden) = (g.obj(7), g.obj(8));
        assert_eq!(d.objects_offered(), [pacifism, garden]);
        let (id, prev, choice_reason, step) = if aura {
            (7, pacifism, Reason::EntryAttachment, "pickc 0")
        } else {
            (8, garden, Reason::OptionalEffect, "opt y")
        };
        exec(&mut g, &format!("t {id}; choice; opt y"));
        let c = g.req();
        assert_eq!(c.reason, choice_reason);
        exec(&mut g, &format!("recover; {step}; settle"));
        assert_ne!(g.obj(id), prev);
        check(&g, &format!("zone {id}=B; tap {id}=n"));
        if aura {
            check(&g, "attach 7=0");
        } else {
            check(&g, "attach 8=-; life 0=38");
        }
    }

    // Scavenging Ooze exiles GY target before Cremate resolves (Cremate fizzles, no draw).
    for (name, bonus) in [("Forest", 0), ("Grizzly Bears", 1)] {
        let mut g = setup(
            &[OOZE, CREMATE],
            &format!(
                "empty; 0B Scavenging Ooze; 0B Forest; 0H Cremate; 0B Swamp; 1G {name}; 0L Island"
            ),
        );
        exec(&mut g, "play 2 t=4 pay=3 prio; act 0; t 4; pay 1; settle");
        check(
            &g,
            &format!(
                "zone 4=E; zone 5=L0; ctr 0:+1={bonus}; life 0={}",
                40 + bonus
            ),
        );
    }

    // Nurgle's Conscription targets only an opponent's GY creature, enters tapped under seat 0,
    // then exiles that owner's graveyard and leaves seat 0's; Bolt returns it to G1.
    let mut g = setup(
        &[CONSCRIPTION],
        "empty; 0H Nurgle's Conscription; 0B Swamp*5; 0G Grizzly Bears; 1G Grizzly Bears; \
         1G Forest; 0H Lightning Bolt; 0B Mountain",
    );
    let orig = g.obj(7);
    exec(&mut g, "cast 0");
    assert_eq!(g.req().objects_offered(), [orig]);
    exec(&mut g, "t 7; pay 1,2,3,4,5; recover; settle");
    let stolen = g.obj(7);
    assert_ne!(stolen, orig);
    assert_eq!(g.state.rules.cards[&CardId(7)].owner, PlayerId(1));
    check(&g, "zone 7=B; ctrl 7=0; tap 7=y; zone 6=G0; zone 8=E");
    exec(&mut g, "play 9 t=7 pay=10 check");
    check(&g, "zone 7=G1");
    assert_ne!(g.obj(7), stolen);

    // Soul-Guide Lantern's sacrifice exiles each opponent's graveyard; seat 0's keeps its cards.
    let mut g = setup(
        &[LANTERN],
        "empty; 0B Soul-Guide Lantern; 0G Grizzly Bears; 1G Grizzly Bears; 1G Forest",
    );
    exec(&mut g, "act 0; pay; settle");
    check(&g, "zone 0=G0; zone 1=G0; zone 2=E; zone 3=E");

    // Reanimate targets any GY creature and loses life equal to its mana value (6 -> 34).
    let mut g = setup(
        &[REANIMATE],
        "empty; 0H Reanimate; 0B Swamp; 0G Grizzly Bears; 1G Colossal Dreadmaw",
    );
    exec(&mut g, "cast 0");
    assert_eq!(g.req().objects_offered(), [g.obj(2), g.obj(3)]);
    exec(&mut g, "t 3; pay 1; settle");
    check(&g, "zone 3=B; ctrl 3=0; life 0=34");

    // Rakshasa Debaser targets only the defending player's creature cards (CR 508.5).
    let mut g = setup(
        &[record!("db286eef-f0df-4f7c-8e06-957447166950")],
        "any; step=BeginCombat; 0B Rakshasa Debaser; 0G Grizzly Bears; 1G Grizzly Bears; \
         2G Grizzly Bears; 2G Lightning Bolt; libs Island*4",
    );
    exec(
        &mut g,
        "atk 0->2; to_choice; chk offer_objs=3; t 3; recover; settle",
    );
    check(&g, "zone 3=B; ctrl 3=0; zone 2=G1");
}
