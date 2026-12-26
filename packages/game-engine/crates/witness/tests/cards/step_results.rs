//! Pronouns resolved to prior step results (created tokens, target groups, returned permanents).
//! CR 111.1, 115.1d, 122.1d, 122.6, 400.7j, 608.2b-c, 608.2f, 614.1.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, run_cases, setup};

const FRACTAL_SUMMONING: &str = record!("ce690421-db1d-4177-a2db-338f29aab623");
const INVOLUNTARY_COOLDOWN: &str = record!("4640ce0e-f82f-4bfd-93fc-2d865863fc2e");
const BURST_OF_ENERGY: &str = record!("b795ecfd-31ac-4a2a-9679-97b088932d93");
const SMILE_AT_DEATH: &str = record!("9228f04c-506f-4453-a335-e66876b8ce8d");
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const FELIDAR_RETREAT: &str = record!("16629f59-bae8-4c19-bf50-443eb0ed6856");
const FRACTAL_HARNESS: &str = record!("09342fd7-3dad-431e-8b87-de8a9287e757");
const PHYREXIAN_REBIRTH: &str = record!("6ef3c75d-6af2-4ea0-b98d-96c5d7d3af58");
const ENTRAPMENT_MANEUVER: &str = record!("2244bef9-1e4e-44ed-9b27-810f04f9e611");
const SNEAK_ATTACK: &str = record!("e7aee670-e6ac-4b3a-b3d1-7b7013db8f3d");
const COURSER: &str = record!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e");
const YOKED_OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const NINJAS_BLADES: &str = record!("cdaffb13-c2a4-4bc5-a9d6-c1a0d1686a81");

/// CR 111.1, 122.6, 608.2c, 614.1: "it" counters every Fractal created by Doubling Season;
/// "them" counters an already-tapped noncreature artifact; "those creatures" counters returned Bears.
#[test]
fn step_result_pronouns_name_created_targeted_and_returned_objects() {
    // Fractal Summoning X=2 + Doubling Season -> 2 Fractal Tokens, 4 +1/+1 counters each.
    run(
        &[FRACTAL_SUMMONING, DOUBLING_SEASON],
        "any; 0H Fractal Summoning; 0B Doubling Season; 0B Forest*4; libs Island*4",
        "cast 0; x 2; hyb G,G; pay 2,3,4,5; settle",
        "tok 0:Fractal Token=2; ctr T0:+1=4; ctr T1:+1=4",
    );

    // Involuntary Cooldown: tapped noncreature Sol Ring + untapped Bears both get 2 stun counters;
    // Burst of Energy replaces untap by removing 1 stun counter.
    let mut g = setup(
        &[INVOLUNTARY_COOLDOWN, BURST_OF_ENERGY],
        "any; 0H Involuntary Cooldown; 0B Sol Ring; 1B Grizzly Bears; 0B Island*2; \
         0H Burst of Energy; 0B Plains; libs Island*4",
    );
    exec(
        &mut g,
        "chk kind 1=Artifact; mana 1; cast 0; chk tap 1=y; chk tap 2=n; chk offer_objs=1,2; t 1,2; pay 3,4; settle",
    );
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    check(&g, "tap 1=y; tap 2=y; ctr 1:stun=2; ctr 2:stun=2");
    exec(&mut g, "play 5 t=1 pay=6 check");
    check(&g, "tap 1=y; ctr 1:stun=1");
    g.checked_recoverable();

    // Smile at Death upkeep trigger returns 2 of 3 GY Bears with +1/+1 counters; 3rd stays in GY.
    let mut g = setup(
        &[SMILE_AT_DEATH],
        "any; 0B Smile at Death; 0G Grizzly Bears*3; libs Island*8",
    );
    let turn0 = g.state.rules.turn.number;
    let d = g.pass_until(|_, d| matches!(d.reason, Reason::Targets { .. }));
    assert!(g.state.rules.turn.number > turn0 && g.state.rules.active == Some(PlayerId(0)));
    assert_eq!(d.player, PlayerId(0));
    exec(&mut g, "t 1,2; settle");
    check(&g, "zone 1=B; zone 2=B; zone 3=G0; ctr 1:+1=1; ctr 2:+1=1");
    g.checked_recoverable();
}

/// CR 608.2c, 608.2h: a later step acts on the set an earlier step acted on, or reads its size as X.
#[test]
fn later_steps_act_on_an_earlier_steps_result() {
    run_cases(&[
        (
            "Felidar Retreat grants vigilance even when replacements halve one counter to zero",
            &[
                FELIDAR_RETREAT,
                record!("5a3fdf5a-bff8-4896-b288-3f43f9a72d9b"),
            ],
            "any; 0B Felidar Retreat; 0H Forest; 0B Grizzly Bears*2; 1B Vorinclex, Monstrous Raider; libs Island*4",
            "land 1; mode 1; settle",
            "ctr 2:+1=0; ctr 3:+1=0; has_kw 2=vigilance; has_kw 3=vigilance; ctr 4:+1=0; no_kw 4=vigilance",
        ),
        (
            "fractal harness counters and equips the token it created",
            &[FRACTAL_HARNESS],
            "any; 0H Fractal Harness; 0B Forest*5; libs Island*4",
            "cast 0; x 2; pay 1..=5; settle",
            "tok 0=1; ctr T0:+1=2; attach 0=T0",
        ),
        (
            "phyrexian rebirth makes an X/X for the creatures destroyed",
            &[PHYREXIAN_REBIRTH],
            "any; 0H Phyrexian Rebirth; 0B Plains*6; 0B Grizzly Bears; 1B Grizzly Bears*2; libs Island*4",
            "cast 0; pay 1..=6; settle",
            "zone 7=G0; zone 8=G1; zone 9=G1; tok 0=1; pt T0=3/3",
        ),
        (
            "entrapment maneuver's X reads the creature sacrificed before it",
            &[ENTRAPMENT_MANEUVER],
            "any; 1B Grizzly Bears; 0H Entrapment Maneuver; 0B Plains*4; libs Island*4",
            "to_turn 1; atk 0->0; pass 3; cast 1; t p1; pay 2..=5; settle",
            "zone 0=G1; tok 0=2; tok 1=0",
        ),
        (
            "ninja's blades' life loss reads the card its trigger discarded",
            &[NINJAS_BLADES],
            "any; 0B Ninja's Blades; 0B Grizzly Bears; 0B Swamp*2; 0H Colossal Dreadmaw; life 1=20; libs Island*4",
            "use 0 t=1 pay=2,3; atk 1->1; to_choice; pickc 4; settle",
            "zone 4=G0; life 1=11",
        ),
        (
            "forgotten creation draws what it discarded only if accepted",
            &[record!("c26964c7-4259-4281-b450-f0c2ed34b37c")],
            "0B Forgotten Creation; 0H Grizzly Bears*3; libs Island*8",
            "to_choice; opt n; settle; chk hand 0=3; to_choice; opt y; settle",
            "gy 0=4; hand 0=4",
        ),
        (
            "taunt from the rampart keeps exactly the creatures it goaded from blocking",
            &[
                record!("9138a768-d01d-4603-9bae-d3bff6cd2f61"),
                record!("aa5e6894-8c97-46f8-a0fd-07c6db51e9a7"),
            ],
            "any; 0H Taunt from the Rampart; 0B Plains*4; 0B Mountain; 1B Wall of Wood; 1H Grizzly Bears; 1B Forest*2; 2B Grizzly Bears; 0B Grizzly Bears; libs Island*6",
            "cast 0; pay 1..=5; settle; to_main 1; play 7 pay=8,9; settle_stack; to_main 2; atk 10->1; to Blockers; chk no_offer=6; chk has_offer=7; restore; blk -; to_main 0; atk 11->1; to Blockers",
            "has_offer=6; has_offer=7",
        ),
        (
            "thundermaw hellkite taps exactly the flyers it damaged",
            &[record!("e958144e-01bc-46ff-8f56-ddf2eb098630")],
            "any; 0H Thundermaw Hellkite; 0B Mountain*5; 1B Storm Crow; 0B Storm Crow; 1B Grizzly Bears; libs Island*4",
            "cast 0; pay 1..=5; settle",
            "dmg 6=1; tap 6=y; dmg 7=0; tap 7=n; dmg 8=0; tap 8=n",
        ),
        (
            // CR 903.9b: the commander was not returned to a hand.
            "flood of tears counts the permanents that reached a hand",
            &[
                record!(witness_only "3d92f2e6-27df-4329-b552-cf905f7616ba"),
                record!("f5aa7385-12ea-4ecb-86eb-e8622ebb6908"),
            ],
            "any; 0H Flood of Tears; 0B! Halana, Kessig Ranger; 0B Grizzly Bears*3; 0B Island*6; libs Island*6",
            "cast 0; pay 5..=10; to_choice; flag cmd; recover; settle",
            "zone 1=C0; zone 2=H0; zone 4=H0; stack=0",
        ),
        (
            // CR 701.17d: several answers for one value are summed.
            "mindshrieker grows by the mana values of both milled cards",
            &[
                record!(witness_only "f638ceaf-6b44-4d99-95f3-0aa97b1738fe"),
                record!("274b999f-f193-48fd-9a4a-0fdaf535e6c3"),
            ],
            "any; 0B Mindshrieker; 0B Bruvac the Grandiloquent; 0B Forest*2; libs Grizzly Bears*8",
            "act 0; t p1; pay 2,3; settle",
            "gy 1=2; pt 0=5/5",
        ),
        (
            "breaching leviathan holds nonblue creatures through one untap step",
            &[record!("7d249b16-33ef-463e-9e5d-0b84d434f093")],
            "any; 0H Breaching Leviathan; 0B Island*9; 1B Grizzly Bears; 1B Storm Crow; 0B Llanowar Elves; libs Island*6",
            "mana 12; cast 0; pay 1..=8; settle; chk tap 10=y; chk tap 11=n; to_main 1; chk tap 10=y; recover; to_main 0; chk tap 12=y; to_main 1",
            "tap 10=n",
        ),
        (
            "shipbreaker kraken holds every target until it leaves",
            &[record!("dda7a088-61e3-4c47-b9e0-529fc047f77e")],
            "any; 0B Shipbreaker Kraken; 0B Island*8; 1B Grizzly Bears*2; 0H Murder; 0B Swamp*3; libs Island*6",
            "act 0; pay 1..=8; to_choice; t 9,10; settle_stack; to_main 1; chk tap 9=y; chk tap 10=y; recover; to_main 0; to_main 1; chk tap 9=y; chk tap 10=y; to_main 0; play 11 t=0 pay=12..=14; settle_stack; to_main 1",
            "tap 9=n; tap 10=n",
        ),
        (
            "a creature put in from the hand gains haste and is sacrificed at the end step",
            &[SNEAK_ATTACK],
            "0B Sneak Attack; 0B Mountain; 0H Grizzly Bears; libs Island*5",
            "act 0; pay 1; choice; pickc 2; settle; chk zone 2=B; chk has_kw 2=Haste; recover; to End; settle",
            "zone 2=G0",
        ),
        (
            "nothing put in: nothing gains haste or is sacrificed",
            &[SNEAK_ATTACK],
            "0B Sneak Attack; 0B Mountain; 0H Grizzly Bears; libs Island*5",
            "act 0; pay 1; choice; pick -; settle; recover; to End; settle",
            "zone 0=B; zone 2=H0",
        ),
        (
            // CR 400.7: the creature that came back is another object.
            "a creature that left and returned is not sacrificed",
            &[SNEAK_ATTACK],
            "0B Sneak Attack; 0B Mountain; 0H Grizzly Bears; 0H Unsummon; 0B Island; 0B Forest*2; libs Island*5",
            "act 0; pay 1; choice; pickc 2; settle; play 3 t=2 pay=4 check; play 2 pay=5,6 check; to End; settle",
            "zone 2=B",
        ),
        (
            "the power of the card a cost exiled",
            &[
                record!("1392cfbc-ea8a-4eb3-8680-ddd12a3bbb6d"),
                COURSER,
                YOKED_OX,
            ],
            "any; 0H Corpse Lunge; 0G Centaur Courser; 0B Swamp*3; 1B Yoked Ox; libs Island*4",
            "cast 0; t 5; pay 2,3,4; pickc 1; settle",
            "zone 1=E; dmg 5=3",
        ),
        (
            "a revealed card's toughness and power before it reaches the hand",
            &[record!("0c1e2bb8-0629-466c-b435-c4c71cdc755d"), YOKED_OX],
            "any; step=BeginCombat; 0B Sapling of Colfenor; 0L Yoked Ox; libs Island*4",
            "atk 0->1; settle",
            "zone 1=H0; life 0=44",
        ),
        (
            "the total power of the creatures every player sacrificed",
            &[
                record!("3e1a6337-bb29-450f-bf29-ff71b357a983"),
                COURSER,
                YOKED_OX,
            ],
            "any; 0H Reign of the Pit; 0B Swamp*6; 0B Centaur Courser; 1B Grizzly Bears; 2B Yoked Ox; libs Island*4",
            "play 0 pay=1..=6 check",
            "zone 7=G0; zone 8=G1; zone 9=G2; pt T0=5/5",
        ),
        (
            // CR 400.3: a permanent owned by another player goes to their hand.
            "only the cards returned to your own hand are counted",
            &[record!("2cce7250-f8f9-4c0a-87b1-ba3c5b8ed6b3"), YOKED_OX],
            "any; 0H Paradoxical Outcome; 0B Island*4; 0B Grizzly Bears*2; 1>0B Yoked Ox; libs Plains*5",
            "cast 0; t 5,6,7; pay 1,2,3,4; settle",
            "zone 5=H0; zone 7=H1; hand 0=4; hand 1=1",
        ),
    ]);
}

/// CR 120.10, 400.7j, 608.2c, 608.2f, 608.2h, 614.6: a later part of the text
/// asks a step or a cost what it took, what came of it, how much and who did it.
#[test]
fn a_step_says_what_it_took_what_it_left_and_how_much() {
    const REST_IN_PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
    const KAERVEKS_PURGE: &str = record!("daa86c76-aacb-4244-9639-81f758c634b2");
    run_cases(&[
        (
            "the exiled card is not what the other part of the cost sacrificed",
            &[
                record!("871fbbd6-76a0-4f79-b89f-afee6ebe5a59"),
                record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe"),
            ],
            "any; 0B Tawnos, Solemn Survivor; 0H Rapacious Dragon; 0B Mountain*5; 0B Plains; 0B Island*2; 0B Swamp; 0G Grizzly Bears; libs Island*4",
            "cast 1; pay 2..=6; settle; act 0.1; pay 7,8,9,10; pickc T0,T1; pickc 11; settle",
            "zone 11=E; tok 0=1; pt T-1=2/2; has_type T-1=Artifact",
        ),
        (
            "a sacrificed creature is found again where it went",
            &[
                record!("20418984-bc6d-42e5-ada6-30b5281925c0"),
                REST_IN_PEACE,
            ],
            "any; 0B Heart-Shaped Herb; 0B Grizzly Bears; 0B Forest*2; 1B Rest in Peace; libs Island*4",
            "act 0; pay 2,3; pass 4; restore; opt y; settle",
            "zone 0=E; zone 1=B; ctr 1:+1=3; monarch=0",
        ),
        (
            "each opponent who does",
            &[record!("8e356df5-ca92-4be2-871e-8965c2510fbe")],
            "players=4; any; 0H Tempt with Vengeance; 0B Mountain*3; libs Island*4",
            "cast 0; x 2; pay 1..=3; pass 4; opt y; restore; opt n; opt y; settle",
            "tok 0=6; tok 1=2; tok 2=0; tok 3=2",
        ),
        (
            "each opponent who can't",
            &[record!("4c27b7cd-dcbf-45a7-9e15-a6d8dfd3a087")],
            "any; 0H Cruel Grimnarch; 0B Swamp*6; 1H Grizzly Bears; 2H Grizzly Bears; life 0=20; libs Island*4",
            "cast 0; pay 1..=6; settle",
            "life 0=24; gy 1=1; gy 2=1",
        ),
        (
            "excess damage",
            &[record!("39ab72e2-04f2-41cc-ae33-4cc564b1542b")],
            "any; 0H Windswift Slice; 0B Colossal Dreadmaw; 1B Grizzly Bears; 0B Forest*3; libs Island*4",
            "cast 0; t 1,2; pay 3,4,5; settle",
            "tok 0=4",
        ),
        (
            "excess dealt to the named creature",
            &[record!("201c8de7-9675-475b-8f9e-7b1935234488")],
            "any; 0H Lacerate Flesh; 1B Grizzly Bears; 0B Mountain*5; libs Island*4",
            "cast 0; t 1; pay 2..=6; settle",
            "zone 1=G1; tok 0=2",
        ),
        (
            "excess redirected to another creature does not count",
            &[
                record!("51473069-68dc-4e87-b345-d7cbcfdeea74"),
                record!("f38fe1e9-8997-4b63-9109-7513034bac88"),
            ],
            "any; 0H Torch the Witness; 1B Grizzly Bears; 1B Palisade Giant; 0B Mountain*5; libs Island*4",
            "cast 0; x 4; t 1; pay 3..=7; settle",
            "zone 1=B; zone 2=G1; tok 0=0",
        ),
        (
            "damage those creatures dealt to that player",
            &[record!("178a79e2-64fd-4777-95fe-98b7834a642a")],
            "any; 0B Quartzwood Crasher; 0B Grizzly Bears; 0B Colossal Dreadmaw; libs Island*4",
            "atk 0->1,1->1,2->2; to CombatDamage; settle",
            "tok 0=2; pt T0=6/6; pt T1=6/6",
        ),
        (
            "a creature that dies this way",
            &[KAERVEKS_PURGE],
            "any; 0H Kaervek's Purge; 0B Swamp*3; 0B Mountain; 1B Grizzly Bears; 0B Mountain*2; life 1=20; libs Island*4",
            "cast 0; x 2; t 5; pay 1,2,3,4,6,7; settle",
            "zone 5=G1; life 1=18",
        ),
        (
            "a creature exiled instead does not die this way",
            &[KAERVEKS_PURGE, REST_IN_PEACE],
            "any; 0H Kaervek's Purge; 0B Swamp*3; 0B Mountain; 1B Grizzly Bears; 0B Mountain*2; 1B Rest in Peace; life 1=20; libs Island*4",
            "cast 0; x 2; t 5; pay 1,2,3,4,6,7; settle",
            "zone 5=E; life 1=20",
        ),
        (
            // CR 608.2h: the trigger's first instruction reads what it took.
            "the toughness of the creature a trigger took",
            &[record!("f7cac691-960f-4e36-8eae-f24bcdc1269b")],
            "any; 0H Tip the Scales; 0B Swamp*3; 0B Grizzly Bears; 0B Colossal Dreadmaw; 1B Colossal Dreadmaw; libs Island*4",
            "cast 0; pay 1,2,3; to_choice; pickc 4; settle",
            "zone 4=G0; pt 5=4/4; pt 6=4/4",
        ),
        (
            "a counter is not removed from what is gone",
            &[record!("7b9ddff4-82f5-4068-8105-116b8a6180d5")],
            "any; 0H Clockwork Beetle; 1B Colossal Dreadmaw; 0B Mountain; libs Island*9",
            "play 0 pay=2 check; to_turn 1; to_turn 0; atk 0->1; to Blockers; blk 1->0; to_main 1",
            "zone 0=G0; stack=0",
        ),
        (
            "you may become a copy of a creature you pick only then",
            &[record!("0c0d6c7e-a7cc-49e0-bf84-3fc33dd10b90")],
            "any; 0B Deepfathom Echo; 0B Colossal Dreadmaw; 0B Grizzly Bears; 0L Forest; libs Island*4",
            "to_choice; opt y; pickc 1; settle",
            "pt 0=6/6",
        ),
        (
            "the power of the creature that died, not of the one printed after it",
            &[record!("9268d369-173e-4325-98f6-348beeb8ba62")],
            "any; 0H Galuf's Final Act; 0H Lightning Bolt; 0B Forest*2; 0B Mountain*2; 0B Grizzly Bears; 0B Colossal Dreadmaw; libs Island*4",
            "cast 0; t 6; pay 2,3; settle; cast 1; t 6; pay 4; to_choice; t 7; settle",
            "zone 6=G0; ctr 7:+1=3",
        ),
        (
            // CR 701.47c
            "an army that already is a zombie is still the one you amassed",
            &[record!("3a06f4c1-2af1-495f-914f-1ac4e26f87d4")],
            "any; 0H Widespread Brutality; 0B Mountain*3; 0B Swamp; 1B Grizzly Bears; libs Island*4",
            "cast 0; pay 1..=4; settle",
            "zone 5=G1; pt T0=2/2",
        ),
        (
            "only the revealed cards the text describes",
            &[record!("7b002cae-ee7d-400d-af9c-445eb10f1f0c")],
            "any; empty; 0H Fathom Trawl; 0B Island*5; 0L Island; 0L Grizzly Bears; 0L Sol Ring; 0L Lightning Bolt; 0L Forest",
            "cast 0; pay 1..=5; settle",
            "hand 0=3; lib_order 0=10,6",
        ),
        (
            "the dragon the damage was dealt to",
            &[
                record!("cb2803ee-825b-420e-b404-c7c44f15ec15"),
                record!("711eea87-0fa3-46e0-a42b-fa5a86455f04"),
            ],
            "any; 0H The Black Arrow; 0B Mountain*3; 1B Shivan Dragon; libs Island*4",
            "cast 0; pay 1..=3; to_choice; t 4; settle",
            "zone 4=G1; zone 0=B",
        ),
        (
            "a card that has moved was still revealed",
            &[record!("684e2237-b860-45bf-a053-a02cc7ed1527")],
            "any; empty; 0H Madcap Experiment; 0B Mountain*4; 0L Grizzly Bears; 0L Sol Ring; 0L Forest; life 0=20",
            "cast 0; pay 1..=4; settle",
            "zone 6=B; life 0=18",
        ),
        (
            "damage to itself, not to the token made before",
            &[record!("5209e1da-aeed-45b3-9640-c2db121d6612")],
            "any; seed=1; 0B Goblin Kaboomist; libs Island*9",
            "to_turn 1; to_turn 0; to_main 0; settle",
            "zone 0=G0; tok 0=1",
        ),
        (
            // CR 614.5
            "counters for each opponent are one placement",
            &[
                record!("a36dda2e-4cb8-4821-9c93-bd637ae7b333"),
                record!("a1f3da21-af6d-450e-bf0b-985d158418e6"),
            ],
            "players=4; any; 0H Skullslither Worm; 0B Hardened Scales; 0B Swamp*4; 3H Grizzly Bears; libs Island*4",
            "cast 0; pay 2..=5; settle",
            "ctr 0:+1=5",
        ),
    ]);
}

/// CR 400.2, 608.2c, 608.2h, 701.9b, 701.20a, 701.20e: later steps read the
/// cards a step showed, found or let a player choose, and who saw them.
#[test]
fn a_later_step_reads_the_cards_shown_before_it() {
    const HYPOTHESIZZLE: &str = record!("e4e6cb61-f673-4f36-b95c-c84a68459503");
    const HYPOTHESIZZLE_BOARD: &str = "any; 0H Hypothesizzle; 0H Grizzly Bears; 1B Grizzly Bears; 0B Island*4; 0B Mountain; libs Island*6";
    const RAG_MAN: &str = record!("8132c521-44e2-4fc0-b3de-e5b92d04463a");
    run_cases(&[
        (
            "\"when you do\" after a hand card was chosen",
            &[HYPOTHESIZZLE],
            HYPOTHESIZZLE_BOARD,
            "cast 0; pay 3..=7; pass 4; pickc 1; t 2; settle",
            "zone 1=G0; zone 2=G1; hand 0=2",
        ),
        (
            "\"when you do\" after none was",
            &[HYPOTHESIZZLE],
            HYPOTHESIZZLE_BOARD,
            "cast 0; pay 3..=7; pass 4; pickc; settle",
            "zone 1=H0; zone 2=B; hand 0=3",
        ),
        (
            "a card that has moved since was still revealed",
            &[record!("b8780f7b-3093-4509-9cb9-afa9c5f218fa")],
            "any; 0H Stomping Slabs; 0B Mountain*3; life 1=20; 0L Stomping Slabs; 0L Island*6; libs Forest*4",
            "cast 0; t p1; pay 1..=3; pass 4; orderc 4..=10; req",
            "life 1=13",
        ),
        (
            "a price counts the cards revealed",
            &[record!("64c88c94-3a9d-4fd4-b58c-4d2167c2b8d5")],
            "any; empty; 0B Brine Seer; 0H Brine Seer*2; 0B Island*3; 1H Grizzly Bears; 1B Forest*4; libs Island*4",
            "to_main 1; cast 6; pay 7,8; pass 3; act 0; t s0; pay 3,4,5; pass 4; pickc 1,2; to_choice; opt y; pay 9,10; settle",
            "zone 6=B",
        ),
        (
            "an amount counts the cards revealed",
            &[record!("2e88f39d-6177-42d9-b756-144219dc0961"), RAG_MAN],
            "any; 0H Scent of Nightshade; 0H Rag Man*2; 0H Grizzly Bears; 1B Colossal Dreadmaw; 0B Swamp*2; libs Forest*4",
            "cast 0; t 4; pay 5,6; pass 4; pickc 1,2; req",
            "pt 4=4/4; hand 0=3",
        ),
        (
            "the card a reveal stops at, and all others",
            &[record!("de9e8b71-897d-4a9d-942b-af10f31e0425")],
            "any; empty; 0B Sacred Guide; 0B Plains*2; 0L Island; 0L Sacred Guide; 0L Island",
            "act 0; pay 1,2; settle",
            "hand 0=1; zone 3=E; zone 4=H0; zone 5=L0",
        ),
        (
            "only the player who looks sees the cards",
            &[record!("db8b4869-f898-40ad-bbad-62390a02d1b1")],
            "any; empty; 0H Stargaze; 0B Swamp*4; 0L Grizzly Bears*2; 0L Island*4; life 0=20",
            "cast 0; x 2; pay 1..=4; pass 4; req; restore; chk sees 0:5=y; chk sees 1:5=n; pickc 5,7; settle",
            "zone 5=H0; zone 6=G0; zone 7=H0; zone 8=G0; zone 9=L0; life 0=18",
        ),
        (
            "chance picks among revealed cards of a kind",
            &[RAG_MAN],
            "any; empty; 0B Rag Man; 0B Swamp*3; 1H Grizzly Bears; 1H Island*2; libs Island*4",
            "act 0; t p1; pay 1..=3; settle",
            "zone 4=G1; hand 1=2",
        ),
        (
            "that creature is the revealed card that was put onto the battlefield",
            &[record!("f44f2d2d-7899-4cf4-baf0-64d5bef60006")],
            "any; empty; 0H Treacherous Urge; 0B Swamp*5; 1H Grizzly Bears; 1H Island; libs Island*4",
            "cast 0; t p1; pay 1..=5; pass 4; opt y; pickc 6; req; chk ctrl 6=0; to_main 1",
            "zone 6=G1",
        ),
        (
            "each player's own part of what all of them moved",
            &[record!("f525cf10-e24c-4c46-9a13-6f8579d09d50")],
            "any; empty; 0H Winds of Change; 0B Mountain; 0H Forest*2; 1H Island*3; 2H Island; libs Swamp*9",
            "cast 0; pay 1; settle",
            "hand 0=2; hand 1=3; hand 2=1; hand 3=0",
        ),
        (
            "every player chooses before any of them draws",
            &[record!("b8cff5f1-6871-49d2-89a7-24870308aadb")],
            "any; empty; 0H Flux; 0B Island*3; 0H Forest*2; 1H Island*3; 2H Island; libs Swamp*9",
            "cast 0; pay 1..=3; pass 4; pickc 4; pickc 6,7; pickc; settle",
            "hand 0=3; hand 1=3; hand 2=1; hand 3=0; gy 0=2; gy 1=2; gy 2=0",
        ),
        (
            "the controller of what was destroyed gets the creature found",
            &[record!("039115f2-6322-4674-bc64-f21883ed375a")],
            "any; empty; 0H Polymorph; 0B Island*4; 1B Grizzly Bears; 1L Island*2; 1L Colossal Dreadmaw; 1L Island*2; libs Swamp*2",
            "cast 0; t 5; pay 1..=4; settle",
            "zone 5=G1; zone 8=B; ctrl 8=1; zone 6=L1",
        ),
    ]);
}
