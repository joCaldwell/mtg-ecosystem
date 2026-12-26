//! CR 205.1b, 301.5, 303.4, 608.2b, 613.7e, 701.3, 702.6/11/16/18, 704.5m–n: attachments, timestamps, protection, control recheck.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const SKULLCLAMP: &str = record!("65986c1b-8e51-4604-b685-d82fa7d1263a");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const BOOTS: &str = record!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const BALAN: &str = record!(witness_only "d12cfd46-73c2-4206-9a10-0d2e7d6ac87e");
const RABBIT: &str = record!(witness_only "c739e180-2f14-41ed-8e7e-50b7df985f35");
const DRACH_NYEN: &str = record!("aaf4a72b-9606-4d8c-a286-fbce4aa08f97");
const GREAVES: &str = record!("ca204b66-8d0c-431a-8d34-282f7c2d17da");

#[test]
fn equipment_timestamps_targeting_and_control_recheck() {
    // Boots (hexproof) & Greaves (shroud): re-equipping same host keeps timestamp; moving advances timestamp.
    let mut g = setup(
        &[GREAVES, BOOTS],
        "profile=attachment-witness; 0B Lightning Greaves; 0B Swiftfoot Boots; 0B Grizzly Bears*2; 0B Forest*2; libs Forest*4",
    );
    let [greaves, boots, a] = [0, 1, 2].map(|i| g.obj(i));
    exec(&mut g, "use 1 t=2 check");
    assert!(g.targetable_by(a, PlayerId(0)) && !g.targetable_by(a, PlayerId(1)));
    let ts = g.current(boots).unwrap().attachment_timestamp.unwrap();
    exec(&mut g, "use 1 t=2 check");
    assert_eq!(g.current(boots).unwrap().attachment_timestamp, Some(ts));
    exec(&mut g, "use 0 t=2 check; chk attach 0=2");
    let old_ts = g.current(greaves).unwrap().attachment_timestamp;
    assert!(!g.targetable_by(a, PlayerId(0)) && !g.targetable_by(a, PlayerId(1)));
    exec(
        &mut g,
        "act 0; req; chk no_offer=2; t 3; pay; settle; chk attach 0=3",
    );
    assert!(g.current(greaves).unwrap().attachment_timestamp > old_ts);

    // CR 608.2b control recheck keeps previous host & timestamp when target becomes controlled by opponent.
    let mut g = setup(
        &[BOOTS],
        "profile=attachment-witness; 0B Swiftfoot Boots; 0B Grizzly Bears*2; 0B Forest*2; libs Forest*4",
    );
    let [boots, first, next] = [0, 1, 2].map(|i| g.obj(i));
    exec(&mut g, "use 0 t=1 check");
    let ts = g.current(boots).unwrap().attachment_timestamp;
    exec(&mut g, "use 0 t=2 prio");
    let grants = [first, next].map(|h| g.force_control_grant(h, PlayerId(1)));
    g.reconcile_controllers().unwrap();
    g.refresh_visibility().unwrap();
    g.finish_pay().to_priority();
    g.resolve_with(|_, d| panic!("expected Priority, got {d:?}"));
    check(&g, "attach 0=1; ctrl 1=1");
    assert_eq!(g.current(boots).unwrap().attachment_timestamp, ts);
    g.state.rules.effects.retain(|e| !grants.contains(&e.id));
    g.reconcile_controllers().unwrap();
    g.validate_state().unwrap();
}

#[test]
fn attach_on_resolution_skullclamp_and_protection() {
    const PLATING: &str = record!("75564721-e4e9-463a-b49e-f0c7cd6f53a7");
    const FINESSE: &str = record!("445c46d1-b571-4fe9-92cc-2873242d748f");
    const FIST: &str = record!("93c2b91d-7d4e-483c-a11f-4a525f881503");
    const SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
    const AKROMA: &str = record!("107f204c-9fd3-490d-8887-be63d14fc6a4");
    const GIFT: &str = record!("2c11c72f-5b04-47d8-bdf8-8d9d197ebc1b");
    const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
    const BLINK: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
    run_cases(&[
        (
            "dying host triggers skullclamp before equipment detaches",
            &[SKULLCLAMP],
            "profile=attachment-witness; 0B Skullclamp; 0B Typhoid Rats; 0B Forest; libs Forest*4",
            "use 0 t=1 check",
            "attach 0=-; zone 0=B; hand 0=2",
        ),
        (
            "drach'nyen adds the exiled card's power and menace (CR 607.2a, 611.3a)",
            &[DRACH_NYEN],
            "any; 0H Drach'Nyen; 1B Vampire Nighthawk; 0B Grizzly Bears; 0B Swamp*4; 0B Mountain*4; libs Forest*4",
            "cast 0; pay 3..=8; choice; pickc 1; settle; chk zone 1=E; use 0 t=2 pay=9,10 check",
            "pt 2=4/2; has_kw 2=menace",
        ),
        (
            "drach'nyen with nothing exiled adds menace only",
            &[DRACH_NYEN],
            "any; 0B Drach'Nyen; 0B Grizzly Bears; 0B Swamp*2; libs Forest*4",
            "use 0 t=1 pay=2,3 check",
            "pt 1=2/2; has_kw 1=menace",
        ),
        (
            "activation and Equip have distinct timing",
            &[PLATING],
            "any; step=End; 0B Cranial Plating; 0B Grizzly Bears; 0B Swamp*2",
            "req; chk can_act 0.1=n; use 0.0 t=1 pay=2,3",
            "attach 0=1; pt 1=3/2",
        ),
        (
            "two targets keep their controllers",
            &[record!("9b22cc97-003f-4227-acdc-7a0857674b67"), GREAVES],
            "any; 0H Magnetic Theft; 1B Lightning Greaves; 0B Grizzly Bears; 0B Mountain",
            "play 0 t=1,2 pay=3",
            "attach 1=2; ctrl 1=1; ctrl 2=0",
        ),
        (
            "one illegal slot skips the move only",
            &[FINESSE, PACIFISM, BLINK],
            "any; 0H Pacifism; 0B Grizzly Bears*2; 0H Aura Finesse; 0H Cloudshift; 0B Plains*3; 0B Island",
            "play 0 t=1 pay=5,6; play 3 t=0,2 pay=8 prio; play 4 t=2 pay=7",
            "attach 0=1; hand 0=1",
        ),
        (
            "untargeted shrouded entrant can receive Aura via Shielded by Faith",
            &[
                record!("79085dea-8daa-41c0-a975-61e3e6da2e26"),
                record!("3a105959-dfce-4202-b37f-ae635dfcb30b"),
            ],
            "any; 0H Shielded by Faith; 0B Grizzly Bears; 0H Empyrial Archangel; 0B Plains*9; 0B Forest; 0B Island",
            "play 0 t=1 pay=3..=5; play 2 pay=6..=13 prio; choice; leaves; opt y; settle_stack",
            "attach 0=2; has_kw 2=indestructible",
        ),
        (
            "protection prevents the move but both targets are legal",
            &[
                record!("8ae3562f-28b7-4462-96ed-be0cf7052ccc"),
                FIST,
                AKROMA,
            ],
            "any; 0H Kor Outfitter; 0B Barbed Batterfist; 0B Akroma, Angel of Wrath; 0B Plains*2; 0B Grizzly Bears; 0B Forest",
            "use 1 t=5 pay=6; play 0 pay=3,4 prio; choice; t 1,2; settle_stack",
            "attach 1=5",
        ),
        (
            "current Equipment controller chooses among multiplied tokens",
            &[
                FIST,
                SEASON,
                record!("b80d2841-03b0-42d3-ac9b-51e793b1dc24"),
            ],
            "any; 0H Barbed Batterfist; 0B Doubling Season; 0B Mountain*2; 1H Word of Seizing; 1B Mountain*5",
            "play 0 pay=2,3 prio; pass 5; play 4 t=0 pay=5..=9 prio; choice; chk reason=1:ResolveObjectChoice; chk offer_count=2; leaves; recover; pickc T0; settle_stack",
            "tok 0=2; ctrl 0=1; attach 0=T0; pt T0=3/1",
        ),
        (
            "Dragon fight prevented, token copy and attack protection",
            &[
                record!("0e11792b-7fe5-4208-aa0b-e5d09b2b65fe"),
                record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe"),
                record!("b3c12848-528d-4005-878f-4f950a07240a"),
                record!("9e2adca5-f39c-4a09-bcce-8238ebac2c4a"),
                record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67"),
                record!("feb244f8-bcb1-44cf-9940-2719221a7309"),
            ],
            "any; 0B Baneslayer Angel; 1B Rapacious Dragon*2; 1B Vampire Nighthawk; 0H Prey Upon; 0H Cackling Counterpart; 0B Forest; 0B Island*5; 0H Turn to Frog; libs Forest*6",
            "cast 4; t 0 | 1; pay 6; settle_stack; chk zone 1=G1; chk dmg 0=0; recover; play 5 t=0 pay=7,8,9; chk qualities T0=Demons,Dragons; play 12 t=T0 pay=10,11; chk qualities T0=-/Demons,Dragons; atk 0->1",
            "blocks 2=!0; blocks 3=0",
        ),
        (
            "protection from artifacts detaches Equipment and lasts to cleanup",
            &[record!("ac08fae8-208c-4602-8d39-9bfd29b53a5e"), BOOTS],
            "any; 0B Grizzly Bears; 0B Swiftfoot Boots; 0B Tower of the Magistrate; 0B Forest*2; libs Forest*6",
            "use 1 t=0 pay=3; chk attach 1=0; use 2 t=0 pay=4; chk attach 1=-; restore; chk qualities 0=artifacts; next_turn",
            "zone 1=B; attach 1=-; qualities 0=-",
        ),
        (
            "an attached Equipment that becomes a 0/0 creature is put into the graveyard once",
            &[
                record!("c1121b83-1ba2-473d-89c9-e3bbd4529072"),
                record!("51092634-308e-4779-aa51-182715dbc734"),
            ],
            "any; 0B Paradise Mantle; 0B Grizzly Bears; 0H March of the Machines; 0B Island*5; libs Island*6",
            "use 0 t=1 pay=3 check; chk attach 0=1; play 2 pay=4,5,6,7 check; settle",
            "attach 0=-; zone 0=G0",
        ),
        (
            "an Aura returns attached to the creature it came back with",
            &[GIFT, MURDER],
            "any; 0H Gift of Immortality; 0H Murder; 0B Grizzly Bears; 0B Plains*3; 0B Swamp*3; libs Island*4",
            "play 0 t=2 pay=3,4,5; play 1 t=2 pay=6,7,8; settle_stack; chk zone 2=B; chk zone 0=G0; recover; to End; settle_stack",
            "zone 0=B; attach 0=2; zone 2=B",
        ),
        (
            "an Aura whose creature left again stays in the graveyard",
            &[
                GIFT,
                MURDER,
                record!("837182db-1bf3-4a2c-bd01-1af9d9873561"),
            ],
            "any; 0H Gift of Immortality; 0H Murder; 0H Unsummon; 0B Grizzly Bears; 0B Plains*3; 0B Swamp*3; 0B Island; libs Island*4",
            "play 0 t=3 pay=4,5,6; play 1 t=3 pay=7,8,9; settle_stack; play 2 t=3 pay=10; settle_stack; to End; settle_stack",
            "zone 0=G0; zone 3=H0",
        ),
        (
            "an enchanted creature that died is read as it last was: its owner shuffles",
            &[record!("677b9c19-4886-4e06-88f8-9afa94e58aa8"), MURDER],
            "any; 0H Dramatic Accusation; 0H Murder; 1B Grizzly Bears; 0B Island*5; 0B Swamp*3; libs Island*4",
            "play 0 t=2 pay=3..=5; settle; act 0; pay 6,7; play 1 t=2 pay=8..=10 prio; pass 4; req; chk zone 2=G1; recover; settle",
            "shuffles 1=1; zone 2=G1; zone 0=G0",
        ),
        (
            "Mantle returns what can be attached to its creature; Equipment comes attached",
            &[
                record!("7424560f-557f-4bc9-a3e7-eb890c73aaa3"),
                SKULLCLAMP,
                PACIFISM,
                record!("706ae742-1807-44b7-a4fa-f2e26f61519a"),
            ],
            "any; 0H Mantle of the Ancients; 0G Skullclamp; 0G Pacifism; 0G Wild Growth; 0B Grizzly Bears; 0B Plains*5; libs Island*4",
            "play 0 t=4 pay=5..=9 prio; choice; t 1,2,3; recover; settle_stack",
            "attach 1=4; attach 2=4; zone 3=G0; pt 4=6/4",
        ),
        (
            "all of a player's Equipment moves at once, from wherever it is",
            &[BALAN, SKULLCLAMP, BOOTS, GREAVES],
            "any; 0B Balan, Wandering Knight; 0B Skullclamp; 0B Swiftfoot Boots; 1B Lightning Greaves; 0B Grizzly Bears; 0B Plains*2; 0B Forest; libs Forest*4",
            "use 1 t=4 pay=7; use 0 pay=5,6",
            "attach 1=0; attach 2=0; attach 3=-; has_kw 0=double strike",
        ),
        (
            "any number of Equipment is picked as the ability resolves",
            &[
                record!(witness_only "2f24637d-8d8e-49de-b229-4cdb97595ed7"),
                SKULLCLAMP,
                BOOTS,
            ],
            "any; 0B Beatrix, Loyal General; 0B Skullclamp; 0B Swiftfoot Boots; 0B Grizzly Bears; 0B Skullclamp; 0B Forest; libs Forest*4",
            "use 4 t=3 pay=5; settle; to_choice; t 3; choice; chk offer_objs=1,2; recover; pickc 2; settle_stack",
            "attach 1=-; attach 2=3; attach 4=3",
        ),
        (
            "nothing is asked any more once the creature to attach Equipment to has left",
            &[
                record!(witness_only "c5b85aa7-6a76-4fe2-a63e-4f376b6c9af7"),
                SKULLCLAMP,
            ],
            "any; 0H Battlefield Improvisation; 0B Skullclamp; 0B Plains*2; 1B Grizzly Bears; libs Forest*4",
            "to_main 1; atk 4->0; pass 3; play 0 t=4 pay=2,3 prio; choice; chk offer_objs=1; concede 1; req; chk reason=2:Priority; recover",
            "attach 1=-",
        ),
        (
            "a found Equipment is attached before the shuffle",
            &[
                record!(witness_only "b3d99ea0-d61f-4394-8913-b4057c38ff3e"),
                SKULLCLAMP,
            ],
            "any; 0B Stonehewer Giant; 0L Skullclamp; 0B Grizzly Bears; 0B Plains*2; libs Forest*4",
            "use 0 pay=3,4 prio; choice; pickc 1; choice; chk shuffles 0=0; recover; pickc 2; settle_stack",
            "zone 1=B; attach 1=2; shuffles 0=1",
        ),
        (
            "only what is attached to the target comes off",
            &[
                record!(witness_only "44d54814-2eeb-4df8-b8d3-789f0bcb307a"),
                SKULLCLAMP,
                BOOTS,
                GREAVES,
            ],
            "any; 0H Disarm; 0B Skullclamp; 0B Swiftfoot Boots; 0B Lightning Greaves; 0B Grizzly Bears*2; 0B Island; 0B Forest*2; libs Forest*4",
            "use 1 t=4 pay=7; use 2 t=4 pay=8; use 3 t=5; play 0 t=4 pay=6",
            "attach 1=-; attach 2=-; attach 3=5",
        ),
        (
            "a granted ability unattaches the Equipment that granted it",
            &[
                record!(witness_only "d5f72164-441e-4e04-8b2b-0d6ab618d22e"),
                BOOTS,
            ],
            "any; 0B Leonin Bola; 0B Swiftfoot Boots; 0B Llanowar Elves; 1B Grizzly Bears; 0B Forest*2; libs Forest*4",
            "use 0 t=2 pay=4; use 1 t=2 pay=5; act_grant 2; t 3; pass; chk stack=1; chk attach 0=-; chk tap 3=n; recover; settle_stack",
            "attach 0=-; attach 1=2; tap 2=y; tap 3=y",
        ),
        (
            "a reconfigured Equipment is no creature until it comes off",
            &[RABBIT],
            "any; 0B Rabbit Battery; 0B Grizzly Bears; 0B Mountain*2; libs Forest*4",
            "req; chk can_act 0.1=n; use 0.0 t=1 pay=2; chk attach 0=1; chk no_pt 0=y; chk pt 1=3/3; chk can_act 0.1=y; recover; use 0.1 pay=3",
            "attach 0=-; pt 0=1/1; pt 1=2/2",
        ),
        (
            "a reconfigured Equipment is a creature again once its host dies",
            &[RABBIT, MURDER],
            "any; 0B Rabbit Battery; 0B Grizzly Bears; 0H Murder; 0B Mountain; 0B Swamp*3; libs Forest*4",
            "use 0.0 t=1 pay=3; play 2 t=1 pay=4,5,6",
            "zone 0=B; attach 0=-; pt 0=1/1",
        ),
        (
            "a later effect that makes it a creature takes it off",
            &[RABBIT, record!("51092634-308e-4779-aa51-182715dbc734")],
            "any; 0B Rabbit Battery; 0B Grizzly Bears; 0H March of the Machines; 0B Mountain; 0B Island*4; libs Forest*4",
            "use 0.0 t=1 pay=3; play 2 pay=4,5,6,7 check; settle",
            "zone 0=B; attach 0=-; pt 0=1/1",
        ),
    ]);
}
