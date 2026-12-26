//! Departed trigger objects: self/aura dies-return to hand & battlefield (stolen, opponent, token,
//! commander, owner concedes), LKI counter read after bounce, persist/undying/Unholy Indenture, and
//! cards moved into or out of a graveyard.
//! CR 110.2a, 111.8, 122.6, 400.7e, 603.2, 603.4, 603.6c, 603.10a, 608.2h, 702.79a, 702.93a, 800.4a, 903.9a.
use super::*;
use mtg_core::{Advance, Budget, CoreInputIdentity, InputProcessingFact};
use mtg_witness::{check, exec, record, run_cases, setup};

const MICHELANGELO: &str = record!("e0e3feb8-2add-41c9-839c-587af6ca8f93");
const DEMONIC_VIGOR: &str = record!("00cb93a8-5d33-4c6a-9e2a-4b3560f76f3f");
const SURRAKAR_SPELLBLADE: &str = record!("e87813a3-893d-4416-9263-2ea2e3140490");
const FUNGAL_FORTITUDE: &str = record!("cf73d2e7-584f-41d0-8fc7-50d886dcf9fe");
const FOOLS_DEMISE: &str = record!("d719b761-a35d-4cec-b3fe-f0fc64278677");
const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const UNHOLY_INDENTURE: &str = record!("df8fe368-00eb-42fa-89d6-794fc61f8f8c");
const SAFEHOLD_ELITE: &str = record!("68ca91ba-31fb-47e0-9b32-e4f3504cbbca");
const YOUNG_WOLF: &str = record!("8b492764-10b6-4506-be11-22daa9220a91");
const SYR_KONRAD: &str = record!("14c3ff84-1e82-4606-a433-869fc52cc382");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const SCAVENGING_OOZE: &str = record!("1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67");
const ANGELIC_DESTINY: &str = record!("8ba36878-0816-44c7-b543-8ebfc28c2ecd");
const RIVER_KELPIE: &str = record!("ef5c93ae-91e0-4edb-b8a3-1171a3694bb8");
const GOD_ETERNAL_OKETRA: &str = record!("3b03358d-f87e-4939-afc9-5ee3f044146a");
const MURDEROUS_RIDER: &str = record!("1080c5b5-6651-4c6a-93e6-099fbe389e26");
const SWORDS: &str = record!("b1544f21-7e98-461b-aed5-e748b0168c52");
const BANISHING_LIGHT: &str = record!("f28b21a6-f7ce-437a-8c5b-0423cb55cefb");
const PESTILENCE_DEMON: &str = record!("2572add6-c0b1-44bd-8713-1e94e3fe69d6");
const HYENA_UMBRA: &str = record!("354affb3-1be7-4a9e-91da-2989eb54f62d");
const TRAGIC_ARROGANCE: &str = record!("8a29bd35-33ef-4317-9fe5-8aaff5d7d64d");
const DREAMTAIL_HERON: &str = record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
const ABDEL_ADRIAN: &str = record!(witness_only "cab092f9-b7ff-43b9-935f-310869a4daf8");

#[test]
fn dead_creatures_return_to_hand_or_battlefield_and_read_lki() {
    // Return to hand: self (Michelangelo), aura on opponent's Bears (Demonic Vigor), and both together (CR 400.7 once).
    run_cases(&[
        (
            "another artifact excludes the dead source but offers its namesake (CR 400.7e)",
            &[record!("d07d3be3-f69d-4484-8467-cffd43871788")],
            "0B Myr Retriever; 0G Myr Retriever; 0H Lightning Bolt; 0B Mountain; libs Island*6",
            "play 2 t=0 pay=3 prio; choice; restore; chk offer_objs=1; t 1; req; restore; settle",
            "zone 0=G0; zone 1=H0",
        ),
        (
            "dead creature returns own card",
            &[MICHELANGELO],
            "0B Michelangelo, On the Scene; 0H Murder; 0B Swamp*3; libs Island*6",
            "play 1 t=0 pay=2,3,4 prio; settle",
            "zone 0=H0",
        ),
        (
            "aura returns dead host to owner",
            &[DEMONIC_VIGOR],
            "0H Demonic Vigor; 1B Grizzly Bears; 0H Lightning Bolt; 0B Swamp; 0B Mountain; libs Island*6",
            "play 0 t=1 pay=3 check; play 2 t=1 pay=4 prio; settle",
            "zone 1=H1; zone 0=G0",
        ),
        (
            "an Aura that watches its host's controller is quiet as the host dies",
            &[record!("32638d03-c101-42f0-8a4b-8c6290257a28")],
            "0H Festering Wound; 1B Grizzly Bears; 0H Lightning Bolt; 0B Swamp*2; 0B Mountain; libs Island*6",
            "play 0 t=1 pay=3,4 check; play 2 t=1 pay=5 check",
            "zone 0=G0; zone 1=G1",
        ),
        (
            "two return triggers move one card once",
            &[MICHELANGELO, DEMONIC_VIGOR],
            "0B Michelangelo, On the Scene; 0H Demonic Vigor; 0H Murder; 0B Swamp*4; libs Island*6",
            "play 1 t=0 pay=3 check; play 2 t=0 pay=4,5,6 prio; choice; chk reason=0:OrderTriggers; chk offer_count=2; order 0,1; req; chk stack=2; restore; settle",
            "zone 0=H0; hand 0=1",
        ),
        (
            "Aura put into the graveyard by 704.5m returns itself, across restore (CR 400.7f, 603.6e)",
            &[ANGELIC_DESTINY],
            "0H Angelic Destiny; 0B Grizzly Bears; 0H Murder; 0B Plains*4; 0B Swamp*3; libs Island*6",
            "play 0 t=1 pay=3,4,5,6 check; play 2 t=1 pay=7,8,9 prio; pass 4; req; chk stack=1; restore; settle",
            "zone 0=H0; zone 1=G0",
        ),
        (
            "Aura destroyed by a later step of the spell that killed its host stays (CR 400.7f)",
            &[
                ANGELIC_DESTINY,
                record!("a97e760a-99c8-47ea-a875-451aca913ee7"),
            ],
            "0H Angelic Destiny; 0B Grizzly Bears; 0H Collective Effort; 0B Llanowar Elves; 0B Plains*7; libs Island*6",
            "play 0 t=1 pay=4,5,6,7 check; cast 2; mode 0,1; t 1 | 0; mana 8; mana 9; mana 10; finish_undo; req; chk reason=0:Things; pickc 3; settle",
            "zone 0=G0; zone 1=G0",
        ),
        (
            "Aura returns from your graveyard enchanting another creature (CR 303.4f, 400.7f)",
            &[record!("a3b3b9ae-1e48-481d-80a5-7e2a26cf2f50")],
            "0H Screams from Within; 1B Grizzly Bears; 1B Colossal Dreadmaw; 0H Lightning Bolt; 0B Swamp*3; 0B Mountain; libs Island*6",
            "play 0 t=1 pay=4,5,6 check; play 3 t=1 pay=7 prio; to_choice; chk reason=0:EntryAttachment; pickc 2; settle",
            "zone 0=B; attach 0=2; zone 1=G1; pt 2=5/5",
        ),
        (
            "Fungal Fortitude returns stolen Bears under owner tapped",
            &[FUNGAL_FORTITUDE],
            "0H Fungal Fortitude; 0H Lightning Bolt; 0B Forest; 0B Swamp; 0B Mountain; 1>0B Grizzly Bears; libs Island*6",
            "play 0 t=5 pay=2,3 check; play 1 t=5 pay=4 check",
            "zone 5=B; ctrl 5=1; tap 5=y",
        ),
        (
            "Fool's Demise returns opponent's Bears under your control untapped",
            &[FOOLS_DEMISE],
            "0H Fool's Demise; 0H Lightning Bolt; 0B Island*5; 0B Mountain; 1B Grizzly Bears; libs Island*6",
            "play 0 t=8 pay=2,3,4,5,6 check; play 1 t=8 pay=7 prio; settle_order",
            "zone 8=B; ctrl 8=0; tap 8=n",
        ),
        (
            "the opponent's graveyard receives their stolen Bears and a token, only the card counts",
            &[
                record!("11a28f60-2456-4ed5-b1cc-03c395f55e59"), // Vulturous Zombie
                record!("68418069-f615-40ef-ae0d-764192acae00"), // Krenko, Mob Boss
                record!("e4bcd4ea-e7cd-4471-8f3b-18bb51d3d70c"), // Pyroclasm
            ],
            "0B Vulturous Zombie; 1>0B Grizzly Bears; 1B Krenko, Mob Boss; 0H Pyroclasm; 0B Mountain*2; libs Island*6",
            "pass; use 2; settle; chk tok 1=1; play 3 pay=4,5 prio; pass 4; req; chk stack=1; restore; settle",
            "zone 1=G1; tok 1=0; ctr 0:+1=1",
        ),
        (
            "one Spirit when the Bog exiles three cards together (CR 603.2c, 603.10a)",
            &[
                record!("28b64167-b7ea-4b4f-8434-061298050366"), // Quintorius, Field Historian
                record!("04b7362d-0490-4cb0-b5d7-2a7732f659ce"), // Bojuka Bog
            ],
            "0B Quintorius, Field Historian; 0H Bojuka Bog; 0G Island*3; libs Island*6",
            "land 1; t p0; pass 4; req; chk stack=1; restore; settle",
            "zone 2=E; zone 3=E; zone 4=E; tok 0=1",
        ),
        (
            "one Plant when two land cards are milled together (CR 603.2c, 701.17a)",
            &[
                record!("23d7d8ba-5237-4ffc-bd5f-b07ff9ec73af"), // Turntimber Sower
                record!("83101ba8-a569-4827-8c53-9ca0dfcd59a7"), // Thought Scour
            ],
            "0B Turntimber Sower; 0H Thought Scour; 0B Island; libs Island*6",
            "play 1 t=p0 pay=2 prio; pass 4; req; chk stack=1; restore; settle",
            "gy 0=3; tok 0=1",
        ),
        (
            "milled creature cards each trigger the put-into-a-graveyard move",
            &[SYR_KONRAD],
            "0B Syr Konrad, the Grim; 0B Swamp*2; libs Grizzly Bears*6",
            "act 0; pay 1,2; settle_order",
            "life 1=36; life 3=36; life 0=40; gy 3=1",
        ),
        (
            "creature card leaving your graveyard is read there, across restore",
            &[SYR_KONRAD, SCAVENGING_OOZE],
            "0B Syr Konrad, the Grim; 0B Scavenging Ooze; 0B Forest*3; 0G Grizzly Bears; 0G Island; 1G Grizzly Bears; libs Island*6",
            "act 1; t 5; pay 2; pass 2; chk stack=1; restore; settle; act 1; t 6; pay 3; settle; act 1; t 7; pay 4; settle",
            "life 1=39; life 2=39; zone 5=E; zone 6=E; zone 7=E",
        ),
        (
            "creature card returned from your graveyard to the battlefield",
            &[SYR_KONRAD, REANIMATE],
            "0B Syr Konrad, the Grim; 0H Reanimate; 0B Swamp; 0G Grizzly Bears; libs Island*6",
            "play 1 t=3 pay=2; settle",
            "zone 3=B; life 0=38; life 1=39; life 3=39",
        ),
        (
            "Fungal Fortitude does not return commander moved to command zone",
            &[FUNGAL_FORTITUDE],
            "0H Fungal Fortitude; 0H Lightning Bolt; 0B Forest; 0B Swamp; 0B Mountain; 1B! Isamaru, Hound of Konda; libs Island*6",
            "play 0 t=5 pay=2,3 check; play 1 t=5 pay=4 prio; choice; flag cmd; settle",
            "zone 5=C1",
        ),
        (
            "your graveyard asks who owns the dead creature, not who controlled it (CR 400.3)",
            &[record!("4d7a5b14-8fce-41f2-a0d5-fff3d15f41f6")],
            "0B Field of Souls; 0>1B Grizzly Bears; 1>0B Grizzly Bears; 0H Lightning Bolt*2; 0B Mountain*2; libs Island*6",
            "play 3 t=1 pay=5 check; chk tok 0:Spirit Token=1; play 4 t=2 pay=6 check",
            "zone 1=G0; zone 2=G1; tok 0=1; tok 1=0",
        ),
        (
            "a graveyard source returns for another death, not for one it shared (CR 603.10a)",
            &[
                record!("6f16c3ac-a9b8-47e6-b18b-ae37c74d44a0"), // Nether Traitor
                record!("e4bcd4ea-e7cd-4471-8f3b-18bb51d3d70c"), // Pyroclasm
            ],
            "0G Nether Traitor; 0B Grizzly Bears*2; 0H Lightning Bolt; 0H Pyroclasm; 0B Swamp; 0B Mountain*3; libs Island*6",
            "play 3 t=1 pay=6 prio; to_choice; restore; opt y; pay 5; settle; chk zone 0=B; play 4 pay=7,8 prio; pass 4; req; chk stack=0",
            "zone 0=G0; zone 2=G0",
        ),
        (
            "an exiled God goes third from the top of its owner's library, and a dead one stays if declined (CR 400.7e, 401.7)",
            &[GOD_ETERNAL_OKETRA, SWORDS],
            "0B God-Eternal Oketra; 1B God-Eternal Oketra; 0H Murder; 0H Swords to Plowshares; 0B Swamp*3; 0B Plains; libs Island*4",
            "play 3 t=0 pay=7 prio; choice; opt y; settle; play 2 t=1 pay=4,5,6 prio; choice; opt n; settle",
            "lib_order 0=8,9,0,10,11; zone 1=G1",
        ),
        (
            "your graveyard's card goes third from the top of your library, not its controller's (CR 400.3)",
            &[record!("6fb84ecd-ab60-4c2c-987d-8a0749db5777")],
            "0B Enigma Sphinx; 1>0B Enigma Sphinx; 0H Murder*2; 0B Swamp*6; libs Island*4",
            "play 2 t=0 pay=4,5,6 check; play 3 t=1 pay=7,8,9 check",
            "lib_order 0=10,11,0,12,13; zone 1=G1",
        ),
        (
            "one merged permanent exiled creates one Soldier (CR 731.3)",
            &[ABDEL_ADRIAN, DREAMTAIL_HERON],
            "any; 0H Dreamtail Heron; 0H Abdel Adrian, Gorion's Ward; 0B Grizzly Bears; 0B Island*4; 0B Plains*5; libs Island*4",
            "cast 0; add_cost mutate; t 2; pay 3..=6; choice; inst 0; settle; cast 1; pay 7..=11; choice; pickc 2; choice; order 0,1; settle",
            "zone 0=E; zone 2=E; tok 0=1",
        ),
        (
            "a dead merged God's cards go there together in their owner's order (CR 401.4, 731.3c)",
            &[GOD_ETERNAL_OKETRA, DREAMTAIL_HERON],
            "any; 0H Dreamtail Heron; 0H Murder; 0B God-Eternal Oketra; 0B Island*4; 0B Swamp*3; libs Island*4",
            "cast 0; add_cost mutate; t 2; pay 3..=6; choice; inst 0; settle_order; cast 1; t 2; pay 7..=9; choice; order 0,1; choice; opt y; choice; chk reason=0:OrderLibraryTop; chk depth 0=3; leaves; orderc 2,0; settle",
            "lib_order 0=11,12,2,0,13",
        ),
        (
            "a dead merged Rider's cards go on the bottom in their owner's order, across restore (CR 401.4, 731.3c)",
            &[MURDEROUS_RIDER, DREAMTAIL_HERON],
            "any; 0H Dreamtail Heron; 0H Murder; 0B Murderous Rider; 0B Island*4; 0B Swamp*3; libs Island*3",
            "cast 0; add_cost mutate; t 2; pay 3..=6; choice; inst 0; settle_order; cast 1; t 2; pay 7..=9; choice; order 0,1; choice; chk reason=0:OrderLibraryBottom; restore; orderc 2,0; settle",
            "lib_order 0=11,12,2,0",
        ),
    ]);

    // Fool's Demise on token -> token not returned (CR 111.8); owner concedes -> not returned (CR 800.4a).
    let mut g = setup(
        &[FOOLS_DEMISE, RAISE_THE_ALARM],
        "any; 0H Fool's Demise; 0H Raise the Alarm; 0H Lightning Bolt; 0B Island*5; 0B Plains*2; 0B Mountain; libs Island*6",
    );
    exec(&mut g, "play 1 pay=8,9 check");
    let tok = g.tokens(0, None)[0].card.0;
    exec(
        &mut g,
        &format!("play 0 t={tok} pay=3,4,5,6,7 check; play 2 t={tok} pay=10 prio; settle_order"),
    );
    assert!(
        g.state
            .rules
            .objects
            .get(&CardId(tok))
            .is_none_or(|o| o.zone != Zone::Battlefield)
    );

    let mut g = setup(
        &[FOOLS_DEMISE],
        "0H Fool's Demise; 0H Lightning Bolt; 0B Island*5; 0B Mountain; 1B Grizzly Bears; libs Island*6",
    );
    exec(
        &mut g,
        "play 0 t=8 pay=2,3,4,5,6 check; play 1 t=8 pay=7 prio",
    );
    drive(&mut g, &[], triggered);
    exec(&mut g, "restore; concede 1; settle_order");
    assert!(
        g.state
            .rules
            .objects
            .get(&CardId(8))
            .is_none_or(|o| o.zone != Zone::Battlefield)
    );

    // Surrakar Spellblade bounced by opponent Unsummon in response to combat damage trigger: LKI draws 1.
    let mut g = setup(
        &[SURRAKAR_SPELLBLADE],
        "0B Surrakar Spellblade; 0H Giant Growth; 0B Forest; 1H Unsummon; 1B Island; libs Island*6",
    );
    exec(&mut g, "play 1 t=0 pay=2 prio; choice; opt y; settle");
    check(&g, "ctr 0:charge=1");
    exec(&mut g, "atk 0->1; blk -");
    drive(&mut g, &[], |g| {
        g.state.rules.turn.step == TurnStep::CombatDamage && triggered(g)
    });
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    exec(&mut g, "play 3 t=0 pay=4 prio; restore");
    let lib0 = g.state.rules.libraries[&PlayerId(0)].len();
    exec(&mut g, "choice; opt y; settle");
    check(&g, &format!("zone 0=H0; lib 0={}", lib0 - 1));

    // Undying returns Young Wolf once with a +1/+1 counter.
    let mut g = setup(
        &[YOUNG_WOLF],
        "0B Young Wolf; 0H Lightning Bolt*2; 0B Mountain*2; libs Island*6",
    );
    exec(&mut g, "play 1 t=0 pay=3 check");
    check(&g, "zone 0=B; ctrl 0=0; ctr 0:+1=1");
    exec(&mut g, "play 2 t=0 pay=4 check");
    check(&g, "zone 0=G0");
    // CR 603.6a, 400.7: "enters from a graveyard" reads the entry's origin: the land played
    // from hand draws nothing, the persist return draws one, and persist stays dead on 2nd death.
    mtg_witness::run(
        &[RIVER_KELPIE, SAFEHOLD_ELITE],
        "0B River Kelpie; 0B Safehold Elite; 0H Lightning Bolt*2; 0H Mountain; 0B Mountain*2; libs Island*6",
        "land 4; play 2 t=1 pay=5 check; settle; play 3 t=1 pay=6 check; settle",
        "zone 1=G0; hand 0=1; lib 0=5",
    );
    mtg_witness::run(
        &[UNHOLY_INDENTURE],
        "1B Grizzly Bears; 0H Lightning Bolt; 0H Unholy Indenture; 0B Mountain; 0B Swamp*3; libs Island*6",
        "play 2 t=0 pay=4,5,6 check; play 1 t=0 pay=3 check",
        "zone 0=B; ctrl 0=0; ctr 0:+1=1",
    );
}

/// CR 608.2h, 707.2, 708.9: once it has left, a trigger's creature is named by its last
/// name and size, a Clone's too, alike for every seat; a face-down one still in play stays unnamed.
#[test]
fn a_trigger_names_the_creature_that_left() {
    let mut g = setup(
        &[
            record!("5f4ff27f-ebc1-4a86-8b0b-eeea470a25fb"), // Stalking Vengeance
            record!("b5516bc9-ec8d-4323-8748-96c49d7d0622"), // Deadly Tempest
            record!("0aae277e-e58e-4115-b5fd-0459451e17ec"), // Willbender
            record!("241d00bf-3301-4385-b559-d50565603dcc"), // Stonehoof Chieftain
            crate::permanent_copies::CLONE,
        ],
        "any; 0B Stalking Vengeance; 0B Grizzly Bears*2; 0H Giant Growth; 0H Willbender; 0H Clone; 0H Deadly Tempest; 0B Forest; \
         0B Island*7; 0B Swamp*6; 0B Stonehoof Chieftain; 0H Willbender; 0B Island*3; 1H Lightning Bolt; 1B Mountain; libs Island*6",
    );
    exec(
        &mut g,
        "cast_down 4; pay 8,9,10; settle; play 5 pay=11,12,13,14 prio; to_choice; pickc 1; settle; \
         play 3 t=2 pay=7 check; play 6 pay=15..=20 prio; choice; chk reason=0:OrderTriggers",
    );
    let asked = &serde_json::json!(g.observe_seat(0).decision_context)["candidates"][1];
    assert_eq!(asked["event_reads"][0]["was"]["power"], "5");
    exec(&mut g, "order 0,1,2,3; t p1; t p1; t p1; t p1");
    for was in "Grizzly Bears 2/2,Willbender 2/2,Grizzly Bears 5/5,Grizzly Bears 2/2".split(',') {
        let reads = format!("chk reads 0=subject:{was}; chk reads 1=subject:{was}");
        exec(&mut g, &format!("req; {reads}; pass 4"));
    }
    exec(
        &mut g,
        "settle; cast_down 22; pay 23,24,25; settle; to_turn 1; to_turn 0; atk 22->1; req; chk reads 1=subject:22; pass; \
         play 26 t=22 pay=27 prio; pass 4; req; chk reads 1=subject:Willbender 2/2; restore; chk reads 0=subject:Willbender 2/2; settle",
    );
}

/// CR 104.3a, 800.4a: a player who concedes after another's answer was accepted leaves once
/// that answer has been followed, so it isn't asked again and nothing returns while it waits.
#[test]
fn an_accepted_answer_stands_when_another_player_leaves() {
    run_cases(&[
        (
            "a declared attack",
            &[],
            "any; 0B Grizzly Bears; libs Island*8",
            "atk 0->1; concede 2; recover; to PostcombatMain",
            "life 1=38; tap 0=y",
        ),
        (
            "a choice, as a permanent returns the card it exiled",
            &[BANISHING_LIGHT, TRAGIC_ARROGANCE],
            "any; 3H Banishing Light; 3B Plains*3; 1B Colossal Dreadmaw; 1B Grizzly Bears*2; 2H Tragic Arrogance; 2B Plains*5; libs Island*8",
            "to_main 3; play 0 pay=1,2,3 prio; to_choice; t 4; settle; chk zone 4=E; to_main 2; play 7 pay=8,9,10,11,12 prio; pass 4; req; chk offer_objs=5,6; \
             leaves; pickc 6; leaves; concede 3; recover; settle",
            "zone 4=B; zone 5=G1; zone 6=B",
        ),
        (
            "the last pass on an Aura spell, as its creature's owner leaves",
            &[record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330")],
            "any; 0H Pacifism; 1B Grizzly Bears; 0B Plains*2; libs Island*8",
            "play 0 t=1 pay=2,3 prio; pass 4; concede 1; recover; settle",
            "live 1=n; zone 0=G0; zone 1=gone",
        ),
    ]);
}

/// CR 616.1, 704.3: the answer chooses which Umbra saves the Elves, and its step also makes
/// the conceding player lose. Their concession is then done, whether or not the game goes on.
/// CR 104.3a, 104.4a: when it makes every other player lose, the game is a draw.
#[test]
fn a_concession_is_settled_when_the_answer_makes_the_player_lose() {
    for (lives, ends) in [
        ("life 2=3", None),
        ("life 1=3; life 2=3; life 3=3", Some(Some(PlayerId(0)))),
        ("life 0=3; life 1=3; life 3=3", Some(None)),
    ] {
        let mut g = setup(
            &[PESTILENCE_DEMON, HYENA_UMBRA],
            &format!(
                "any; {lives}; 0B Pestilence Demon; 0B Llanowar Elves; 0H Hyena Umbra*2; 0B Plains*2; 0B Swamp*3; libs Island*6"
            ),
        );
        exec(
            &mut g,
            "play 2 t=1 pay=4; play 3 t=1 pay=5; use 0 pay=6; use 0 pay=7; use 0 pay=8 prio; to_choice; pick 0; concede 2",
        );
        let report = g.advance_with_report(Budget::unlimited());
        let result = match report.advance {
            Advance::Finished { winner } => Some(Some(winner)),
            Advance::Draw => Some(None),
            Advance::AwaitingDecision(_) => None,
            other => panic!("unexpected {other:?}"),
        };
        assert_eq!(result, ends);
        let conceded = |fact: &InputProcessingFact| {
            matches!(fact.identity, CoreInputIdentity::Concession { .. })
        };
        assert_eq!(
            report
                .processed
                .iter()
                .filter(|fact| conceded(fact))
                .count(),
            1
        );
        exec(&mut g, "recover; chk live 2=n");
    }
}

/// CR 104.2a, 104.3a: a concession that leaves one player wins them the game, though the
/// spell about to resolve would make them lose.
#[test]
fn the_last_opponent_to_concede_does_not_win() {
    let mut g = setup(
        &[record!("c6207f6a-a624-4754-88f5-dbe700c841ff")],
        "any; life 0=2; 1H Sign in Blood; 1B Swamp*2; libs Island*8",
    );
    exec(
        &mut g,
        "concede 2; concede 3; to_main 1; play 0 t=p0 pay=1,2 prio; pass 2; concede 1",
    );
    let ended = g.advance(Budget::unlimited());
    assert!(matches!(
        ended,
        Advance::Finished {
            winner: PlayerId(0)
        }
    ));
    exec(&mut g, "recover");
}
