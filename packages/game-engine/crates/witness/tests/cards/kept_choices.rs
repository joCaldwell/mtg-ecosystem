//! What a player chose, kept by a permanent or read later in the same effect.
//! CR 101.4, 105.4, 400.7, 607.2d, 608.2c-d, 614.12, 614.12c, 702.16, 702.155, 707.2, 800.4a, 800.4i.
use mtg_witness::{record, run_cases};

const CRYPT_LURKER: &str = record!("f0cbf361-d7dc-4556-a654-71c08785095a");
const LAST_ONE_STANDING: &str = record!("b01465ea-cab9-4a59-81a6-8db4648b89f4");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const ADAPTIVE_AUTOMATON: &str = record!("53c730c6-2f8c-4af8-b400-b9d573a71e60");
const MIRAGE_MIRROR: &str = record!("6a84eda1-7e72-4b5a-849f-b6e177565aeb");
const CLONE: &str = record!("42226b87-0746-4ebf-9fd0-108d508462af");
const PERMEATING_MASS: &str = record!("5e719329-612e-4ad5-ac95-6eb5328738ab");
const SWORDS: &str = record!("b1544f21-7e98-461b-aed5-e748b0168c52");
const GRAVE_SIFTER: &str = record!(witness_only "07a26388-773e-4614-a3de-f133c6694d59");
const EXTINCTION_EVENT: &str = record!(witness_only "0a11a3a8-ee5f-4caf-bf84-c8248e07c825");
const TRUE_NAME_NEMESIS: &str = record!(witness_only "112322ad-8f66-4cd4-98a1-f425d61a69ce");
const CIRCLE_OF_SOLACE: &str = record!(witness_only "14ebedd1-7a2d-413b-9b76-8610511292a4");
const TRIARCH_STALKER: &str = record!(witness_only "1b3ae9c3-1940-4fb8-a47c-2d9e1790f4a3");
const THE_RACK: &str = record!(witness_only "3d873e1d-4fac-42c4-bb31-77e76099e1ef");
const ELDER_DRAGON_WAR: &str = record!(witness_only "4945f03b-ff99-4923-b62d-3cdb60275ef1");
const STUFFY_DOLL: &str = record!(witness_only "499dceab-1890-49c8-b35d-b059a1dc950f");
const VOICE_OF_ALL: &str = record!(witness_only "b1631e9c-a993-4d44-b009-b2624d79560c");
const SEWER_NEMESIS: &str = record!(witness_only "c7f1a49a-cc22-432f-bf3e-50ba61982b87");
const BY_INVITATION_ONLY: &str = record!(witness_only "d64e96bf-6815-462c-93b4-c9c22dc43eda");
const FROSTCLIFF_SIEGE: &str = record!(witness_only "e7af31ff-fa1b-4225-b3bc-fde80ac72d0a");
const PIRS_WHIM: &str = record!(witness_only "01c2b66a-66d1-4282-a078-b1fa737c57f4");
const GRIMDANCER: &str = record!(witness_only "4afd88fa-f8bb-46d4-9ba7-09419e6f858c");
const BROWBEAT: &str = record!(witness_only "11cd0c42-4148-4d82-9172-b1a1967fe319");
const DWARVEN_DRILLER: &str = record!(witness_only "5967c3d3-2ef1-4496-b51c-23478fa77f09");
const TEMPORAL_CLEANSING: &str = record!(witness_only "5f67698a-28db-43cd-aaf1-52371b0b47eb");
const FANATIC_OF_XENAGOS: &str = record!(witness_only "f1072af9-9e6f-45ce-8c4b-8e678e7da8ce");
const DALEK_EMPEROR: &str = record!(witness_only "07799012-7051-400e-adde-b54b41b80c70");
const SYCORAX_COMMANDER: &str = record!(witness_only "78ed3e01-6d22-429a-a9db-baff38d7bc03");
const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const TARIEL: &str = record!(witness_only "9c00b503-ae5e-4ce3-ad6a-92b541b2e3cd");
const PORPHYRY_NODES: &str = record!(witness_only "7cfeb732-8a35-4a1f-a417-11db4c1499fd");
const DO_OR_DIE: &str = record!(witness_only "f25af42d-f1bf-4bd3-aded-ecadafdbf6e6");
const CACKLING_COUNTERPART: &str = record!("9e2adca5-f39c-4a09-bcce-8238ebac2c4a");
const BRUDICLAD: &str = record!(witness_only "a7ac5d98-805e-4212-be94-333a0c0c44a7");
const DEADBRIDGE_CHANT: &str = record!(witness_only "506667b1-7922-4959-a5b3-0f8abe8c3615");

#[test]
fn an_answer_kept_by_a_permanent() {
    run_cases(&[
        (
            "a permanent that becomes a copy chose nothing",
            &[ADAPTIVE_AUTOMATON, MIRAGE_MIRROR],
            "any; 0H Adaptive Automaton; 0B Mirage Mirror; 0B Grizzly Bears; 0B Island*5; libs Island*8",
            "cast 0; pay 3..=5; choice; ctype Bear; settle; chk pt 2=3/3; act 1; t 0; pay 6,7; settle",
            "kept 0=Bear; subtypes 1=Construct; kept 1=-; pt 2=3/3",
        ),
        (
            "what a copy chose is gone once it copies something else",
            &[ADAPTIVE_AUTOMATON, CLONE, PERMEATING_MASS],
            "any; 0H Clone; 1B Adaptive Automaton; 1B Permeating Mass; 0B Grizzly Bears; 0B Island*4; libs Island*12",
            "cast 0; pay 4..=7; choice; pickc 1; choice; ctype Bear; settle; chk kept 0=Bear; chk pt 3=3/3; to_turn 0; to Attackers; atk 0->1; to Blockers; blk 2->0; settle_stack; to PostcombatMain",
            "pt 0=1/3; kept 0=-; pt 3=2/2",
        ),
        (
            "the player chosen last counts",
            &[TRIARCH_STALKER],
            "any; 0B Triarch Stalker; 0B Grizzly Bears*2; libs Island*12",
            "choice; pickp 1; settle_stack; to_turn 0; choice; pickp 2; settle_stack; to Attackers; atk 1->1,2->2; req",
            "kept 0=2; kw 1=-; kw 2=menace",
        ),
        (
            "a trigger whose source is gone still knows the chosen player",
            &[STUFFY_DOLL, SWORDS],
            "any; life 1=20; 0H Stuffy Doll; 0H Swords to Plowshares; 0B Plains*6; libs Island*12",
            "cast 0; pay 2..=6; choice; pickp 1; settle; to_turn 0; act 0; settle_order; pass 4; cast 1; t 0; pay 7; settle",
            "zone 0=E; life 1=19",
        ),
        (
            "a static ability under an anchor word",
            &[FROSTCLIFF_SIEGE],
            "any; 0H Frostcliff Siege; 0B Grizzly Bears; 0B Island*2; 0B Mountain*2; libs Island*8",
            "cast 0; pay 2..=5; choice; inst 1; settle",
            "pt 1=3/2; kw 1=haste,trample",
        ),
        (
            "protection from the chosen color",
            &[VOICE_OF_ALL],
            "any; 0H Voice of All; 0B Plains*4; 0B Mountain; 0H Lightning Bolt; libs Island*8",
            "cast 0; pay 1..=4; choice; col R; settle; cast 6; req",
            "no_offer=0",
        ),
        (
            "protection from the chosen player: blocks, damage and targets",
            &[TRUE_NAME_NEMESIS],
            "any; 0H True-Name Nemesis; 0B Island*3; 1B Grizzly Bears; 2B Grizzly Bears; 1H Lightning Bolt; 1B Mountain; libs Island*12",
            "cast 0; pay 1..=3; choice; pickp 1; settle; chk blocks 4=!0; chk blocks 5=0; to_main 1; cast 6; req",
            "no_offer=0",
        ),
        (
            "at the beginning of the chosen player's upkeep",
            &[THE_RACK],
            "any; life 1=20; life 2=20; 0H The Rack; 0B Island; 1H Grizzly Bears; libs Island*12",
            "cast 0; pay 1; choice; pickp 1; settle; to_main 2",
            "life 1=18; life 2=20",
        ),
        (
            "the graveyard of a chosen player who left counts as it last was",
            &[SEWER_NEMESIS],
            "any; 0H Sewer Nemesis; 0B Swamp*4; 1G Grizzly Bears*2; libs Island*12",
            "cast 0; pay 1..=4; choice; pickp 1; settle; chk pt 0=2/2; concede 1; settle",
            "live 1=n; pt 0=2/2",
        ),
        (
            "read ahead starts at the chosen chapter and skips those before it",
            &[ELDER_DRAGON_WAR],
            "any; life 1=20; 0H The Elder Dragon War; 0B Mountain*4; 1B Grizzly Bears; libs Island*12",
            "cast 0; pay 1..=4; choice; num 2; settle; chk ctr 0:lore=2; chk life 1=20; chk zone 5=B; to_turn 0; to_main 0; settle_stack",
            "tok 0=1; zone 0=G0",
        ),
        (
            "the next damage by a creature of the chosen type",
            &[CIRCLE_OF_SOLACE],
            "any; life 0=20; 0H Circle of Solace; 0B Plains*6; 1B Grizzly Bears*2; libs Island*12",
            "cast 0; pay 1..=4; choice; ctype Bear; settle; to_turn 1; to Attackers; atk 7->0,8->0; pass 3; act 0; pay 5,6; to_choice; pick 0; to PostcombatMain",
            "life 0=18",
        ),
    ]);
}

#[test]
fn an_answer_read_later_in_the_same_effect() {
    run_cases(&[
        (
            "each player's own type, and a player who leaves is not asked",
            &[GRAVE_SIFTER, ADAPTIVE_AUTOMATON],
            "any; 0H Grave Sifter; 0B Forest*6; 0G Grizzly Bears; 0G Adaptive Automaton; 1G Grizzly Bears; 1G Adaptive Automaton; 2G Grizzly Bears; 3G Grizzly Bears; libs Island*8",
            "cast 0; pay 1..=6; choice; ctype Bear; ctype Construct; concede 2; ctype Elf; pickc 7; pickc 10; settle",
            "zone 7=H0; zone 8=G0; zone 9=G1; zone 10=H1; zone 12=G3",
        ),
        (
            "odd mana values",
            &[EXTINCTION_EVENT, ADAPTIVE_AUTOMATON],
            "any; 0H Extinction Event; 0B Swamp*4; 1B Grizzly Bears; 2B Adaptive Automaton; libs Island*8",
            "cast 0; pay 1..=4; choice; pick 0; settle",
            "zone 5=B; zone 6=E",
        ),
        (
            "that many creatures each",
            &[BY_INVITATION_ONLY],
            "any; 0H By Invitation Only; 0B Plains*5; 0B Grizzly Bears; 1B Grizzly Bears*2; libs Island*8",
            "cast 0; pay 1..=5; choice; num 1; pickc 7; settle",
            "zone 6=G0; zone 7=G1; zone 8=B",
        ),
    ]);
}

#[test]
fn a_chosen_thing_is_acted_on() {
    run_cases(&[
        (
            "a random creature card of an opponent's graveyard",
            &[TARIEL],
            "any; 0B Tariel, Reckoner of Souls; 0G Grizzly Bears; 1G Grizzly Bears; 1G Island; libs Island*8",
            "act 0; t p1; settle",
            "zone 1=G0; zone 2=B; ctrl 2=0; zone 3=G1",
        ),
        (
            "of the tied creatures, you choose one",
            &[PORPHYRY_NODES, TARIEL],
            "any; 0B Porphyry Nodes; 1B Grizzly Bears; 2B Grizzly Bears; 3B Tariel, Reckoner of Souls; libs Island*12",
            "to_choice; chk asks=0; pickc 2; settle",
            "zone 1=B; zone 2=G2; zone 3=B",
        ),
        (
            "a pile may be empty, and may be the one chosen",
            &[DO_OR_DIE],
            "any; 0H Do or Die; 0B Swamp*2; 1B Grizzly Bears*2; libs Island*8",
            "cast 0; t p1; pay 1,2; choice; pick -; chk asks=1; pick 0; settle",
            "zone 3=B; zone 4=B",
        ),
        (
            "each other token becomes a copy of the one chosen",
            &[BRUDICLAD, RAISE_THE_ALARM],
            "any; 0B Brudiclad, Telchor Engineer; 0H Raise the Alarm; 0B Plains*2; libs Island*8",
            "cast 1; pay 2,3; settle; chk tok 0:Soldier Token=2; to_choice; pick 2; settle",
            "tok 0:Soldier Token=0; tok 0:Phyrexian Myr Token=3; pt T0=2/1",
        ),
        (
            "other than the one chosen, not than the token whose ability it is",
            &[BRUDICLAD, CACKLING_COUNTERPART],
            "any; 0B Brudiclad, Telchor Engineer; 0H Cackling Counterpart; 0B Island*3; libs Island*8",
            "cast 1; t 0; pay 2,3,4; pass 4; req; pick 0; settle; chk zone 0=G0; to_choice; pick 1; settle",
            "tok 0:Phyrexian Myr Token=2",
        ),
        (
            "a copy nobody paid for chooses at random too",
            &[LAST_ONE_STANDING, TWINCAST],
            "any; 0H Last One Standing; 0H Twincast; 0B Swamp; 0B Mountain*2; 0B Island*2; 1B Grizzly Bears*3; libs Island*8",
            "cast 0; pay 2,3,4; cast 1; t s0; pay 5,6; pass 4; settle",
            "gy 1=2",
        ),
        (
            "a card chosen at random that isn't a creature goes to hand",
            &[DEADBRIDGE_CHANT],
            "any; 0B Deadbridge Chant; 0G Swamp; libs Island*12",
            "to_turn 0; to_main 0",
            "zone 1=H0",
        ),
    ]);
}

#[test]
fn a_player_picks_what_happens() {
    run_cases(&[
        (
            "an option the chooser's own hand can't fill isn't offered",
            &[CRYPT_LURKER],
            "any; 0H Crypt Lurker; 0B Swamp*4; 0H Swamp; libs Island*8",
            "cast 0; pay 1..=4; choice; opt y; choice; chk offer_count=1; inst 0; settle",
            "zone 0=G0; hand 0=2",
        ),
        (
            "agreeing when neither option can be done buys nothing",
            &[CRYPT_LURKER, SWORDS],
            "any; 0H Crypt Lurker; 0B Swamp*4; 0H Swamp; 0H Swords to Plowshares; 0B Plains; libs Island*8",
            "cast 0; pay 1..=4; to_pending; cast 6; t 0; pay 7; choice; opt y; settle",
            "zone 0=E; hand 0=1",
        ),
        (
            "each opponent faces the villainous choice in turn, and may pick what they can't do",
            &[DALEK_EMPEROR],
            "any; 0B The Dalek Emperor; 2B Grizzly Bears; 3B Grizzly Bears; libs Island*12",
            "to_choice; inst 0; inst 1; inst 0; settle",
            "live 1=y; zone 1=B; zone 2=G3; tok 0=1",
        ),
        (
            "the second step of an option reads the first",
            &[SYCORAX_COMMANDER],
            "any; life 2=20; 0H Sycorax Commander; 0B Swamp*2; 0B Mountain*2; 1H Grizzly Bears*3; 2H Grizzly Bears*2; libs Island*12",
            "cast 0; pay 1..=4; choice; inst 0; inst 1; inst 0; settle",
            "hand 1=2; life 2=18; hand 2=2; hand 3=0",
        ),
        (
            "the controller names another opponent to decide whether a departed creature deals its damage",
            &[record!("073551ca-2e84-4d49-8484-9890718cc483")],
            "any; 0B Pandemonium; 1H Grizzly Bears; 1B Forest*2; libs Forest*4",
            "to_main 1; cast 1; pay 2,3; choice; t p2; choice; chk asks=1; concede 1; choice; chk asks=0; restore; pickp 3; choice; chk asks=3; opt y; settle",
            "life 2=38",
        ),
        (
            "the opponent chosen for tribute pays it",
            &[FANATIC_OF_XENAGOS],
            "any; 0H Fanatic of Xenagos; 0B Mountain; 0B Forest*2; libs Island*8",
            "cast 0; pay 1..=3; choice; pickp 2; choice; chk asks=2; leaves; inst 0; settle",
            "ctr 0:+1=1; no_kw 0=haste",
        ),
        (
            "tribute that wasn't paid",
            &[FANATIC_OF_XENAGOS],
            "any; 0H Fanatic of Xenagos; 0B Mountain; 0B Forest*2; libs Island*8",
            "cast 0; pay 1..=3; choice; pickp 2; inst 1; settle",
            "ctr 0:+1=0; pt 0=4/4; has_kw 0=haste",
        ),
        (
            "two of three counters it could enter with",
            &[GRIMDANCER],
            "any; 0H Grimdancer; 0B Swamp*3; libs Island*8",
            "cast 0; pay 1..=3; choice; inst 1; settle",
            "has_kw 0=menace; has_kw 0=lifelink; no_kw 0=deathtouch",
        ),
        (
            "the owner says where their permanent goes",
            &[TEMPORAL_CLEANSING],
            "any; 0H Temporal Cleansing; 0B Island*4; 1B Grizzly Bears; libs Island*8",
            "cast 0; t 5; pay 1..=4; choice; chk asks=1; inst 1; settle",
            "zone 5=L1",
        ),
        (
            "everyone who accepts the damage is dealt it, and nothing else happens",
            &[BROWBEAT],
            "any; 0H Browbeat; 0B Mountain*3; libs Island*8",
            "cast 0; t p0; pay 1..=3; choice; flag n; flag y; flag y; flag n; settle",
            "life 0=40; life 1=35; life 2=35; life 3=40; hand 0=0",
        ),
        (
            "nobody accepts the damage",
            &[BROWBEAT],
            "any; 0H Browbeat; 0B Mountain*3; libs Island*8",
            "cast 0; t p0; pay 1..=3; choice; flag n; flag n; flag n; flag n; settle",
            "life 1=40; hand 0=3",
        ),
        (
            "a target's controller accepts the damage",
            &[DWARVEN_DRILLER],
            "any; 0B Dwarven Driller; 1B Forest; libs Island*8",
            "act 0; t 1; choice; chk asks=1; chk prompt 1=Take 2 damage?; flag y; settle",
            "life 1=38; zone 1=B",
        ),
        (
            "friends and foes",
            &[PIRS_WHIM],
            "any; 0H Pir's Whim; 0B Forest*4; 1B Sol Ring; 3B Sol Ring; libs Island*8",
            "cast 0; pay 1..=4; choice; inst 0; inst 1; inst 0; inst 1; pickc 7; pickc 23; settle",
            "zone 5=G1; zone 6=G3; zone 7=B; zone 23=B",
        ),
    ]);
}
