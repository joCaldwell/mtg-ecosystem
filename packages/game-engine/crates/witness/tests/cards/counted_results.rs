//! CR 101.4, 115.1, 506.4, 608.2b-c/h, 701.21a/26a: counted results ("that many"), "if you do",
//! APNAP discard/sacrifice groups, tap results, and attacked recipients.
use mtg_witness::{record as r7, run_cases};

const TOLARIAN_WINDS: &str = r7!("686cce6e-18ec-45b0-8d2e-74fa353a905e");
const HEARTWARMING_REDEMPTION: &str = r7!("011af4c1-e8ed-44bf-b7b5-dfdc18524cd0");
const VICTIMIZE: &str = r7!("240e85d3-e495-4877-8609-4b4056c402f7");
const VITO: &str = r7!("7336a541-3ae9-4ab2-acb8-f574c0a5b3a9");
const AWAKEN: &str = r7!("06fa6719-aa4f-4857-8029-e42d01232645");
const DOUBLING_SEASON: &str = r7!("01546b7d-a233-4176-8843-d732074dc5b6");
const WINDFALL: &str = r7!("08becc07-28bc-4a2f-a6b0-28a2998d2f50");
const DEADLY_TEMPEST: &str = r7!("b5516bc9-ec8d-4323-8748-96c49d7d0622");
const FAR_WANDERINGS: &str = r7!("2ef797ef-c05f-4309-85c7-1bd151dac3fa");
const STITCH_TOGETHER: &str = r7!("bc3d5911-3580-4132-9daf-2826495b5739");

#[test]
fn counted_results_groups_and_attacked_recipients() {
    const HELLRIDER: &str = r7!(witness_only "f02557b0-f422-48cb-875e-2c814c39967d");
    run_cases(&[
        (
            "tolarian winds draws count discarded",
            &[TOLARIAN_WINDS],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Tolarian Winds; 0B Island*2; 0H Grizzly Bears*3; libs Swamp*6",
            "cast 0; pay 1,2; settle",
            "hand 0=3; zone 3=G0; zone 4=G0; zone 5=G0",
        ),
        (
            "windfall draws the greatest count discarded",
            &[WINDFALL],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Windfall; 0B Island*3; 0H Grizzly Bears; 1H Grizzly Bears*3; libs Swamp*6",
            "cast 0; pay 1..=3; settle",
            "hand 0=3; hand 1=3; zone 4=G0; zone 7=G1",
        ),
        (
            "deadly tempest charges a stolen creature to its controller",
            &[DEADLY_TEMPEST],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Deadly Tempest; 0B Swamp*6; 0B Grizzly Bears; 0>1B Grizzly Bears; 1B Grizzly Bears*2; libs Swamp*4",
            "cast 0; pay 1..=6; settle",
            "life 0=19; life 1=17; zone 8=G0",
        ),
        (
            "stitch together at threshold returns the creature to the battlefield",
            &[STITCH_TOGETHER],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Stitch Together; 0B Swamp*2; 0G Grizzly Bears; 0G Swamp*6; libs Swamp*3",
            "cast 0; t 3; pay 1,2; settle",
            "zone 3=B; hand 0=0",
        ),
        (
            "far wanderings at threshold puts three searched lands in tapped",
            &[FAR_WANDERINGS],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Far Wanderings; 0B Forest*3; 0G Swamp*7; libs Swamp*5",
            "cast 0; pay 1..=3; choice; pickc 11,12,13; settle",
            "zone 11=B; tap 11=y; zone 12=B; tap 12=y; zone 13=B; tap 13=y; zone 14=L0; stack=0",
        ),
        (
            "victimize returns targets only when creature sacrificed",
            &[VICTIMIZE],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Victimize; 0B Swamp*3; 0G Grizzly Bears*3; 0B Grizzly Bears; libs Swamp*3",
            "cast 0; t 4,5; pay 1..=3; choice; pickc 7; settle",
            "zone 4=B; tap 4=y; zone 5=B; tap 5=y; zone 6=G0; zone 7=G0",
        ),
        (
            "vito reads heartwarming redemption's life gain witness through recovery",
            &[VITO, HEARTWARMING_REDEMPTION],
            "seed=23; life 0=20; life 1=20; profile=counted-results; unstarted; 0B Vito, Thorn of the Dusk Rose; 0H Heartwarming Redemption; 0B Mountain*2; 0B Plains*2; libs Swamp*6",
            "cast 1; pay 2..=5; pass 4; req; chk reason=Targets; recover; t p1; req; recover; settle",
            "life 0=21; life 1=19",
        ),
        (
            "awaken the erstwhile + doubling season creates tokens per discarded card",
            &[AWAKEN, DOUBLING_SEASON],
            "seed=23; life 0=20; life 1=20; profile=counted-results; 0H Awaken the Erstwhile; 0B Swamp*5; 0H Grizzly Bears*2; 1H Grizzly Bears*3; 3H Grizzly Bears; 1B Doubling Season; libs Swamp*8",
            "cast 0; pay 1..=5; settle",
            "hand 0=0; hand 1=0; tok 0=2; tok 1=6; tok 2=0; tok 3=1",
        ),
        (
            "the tap result sets both power and damage",
            &[
                r7!(witness_only "c53ba31a-ba27-4e17-9a92-311acb1cab29"),
                r7!("d071e2fc-3be8-4168-afa9-ba34edad18b9"),
            ],
            "any; 0B Myr Battlesphere; 0B Myr Propagator*2; libs Forest*4",
            "atk 0->1; choice; recover; leaves; chk offer_slot 0=0..2; pickc 1,2; settle_stack",
            "pt 0=6/7; tap 1=y; tap 2=y; life 1=38",
        ),
        (
            "Hellrider hits the attacked planeswalker",
            &[HELLRIDER, crate::planeswalker::JACE],
            "any; 0B Hellrider; 1B Jace Beleren; libs Island*4",
            "to Attackers; pickc 1; settle_stack",
            "ctr 1:loyalty=2; life 1=40",
        ),
        (
            "Hellrider uses departure facts after a bounce",
            &[HELLRIDER],
            "any; 0B Hellrider; 0B Grizzly Bears; 0H Unsummon; 0B Island; libs Forest*4",
            "atk 1->1; play 2 t=1 pay=3",
            "zone 1=H0; life 1=39",
        ),
        (
            // CR 608.2c, 614.6: what was really drawn, not what was printed.
            "\"that many\" counts the cards a doubled draw drew",
            &[
                r7!("5fcbb5d3-71d1-4946-b806-ba6376338eba"),
                r7!("692a6833-3014-42f6-b1ad-333bb3292c65"),
            ],
            "any; 0B Horrid Shadowspinner; 0B Thought Reflection; libs Island*9",
            "atk 0->1; to_choice; opt y; settle_stack",
            "hand 0=0; lib 0=5",
        ),
        (
            "scapeshift finds up to as many lands as were sacrificed",
            &[r7!("c235015e-a7a9-4f8d-bf4a-cf68b3847f83")],
            "any; 0H Scapeshift; 0B Forest*4; libs Island*5",
            "cast 0; pay 1..=4; to_choice; recover; chk offer_slot 0=0..4; pickc 1,2; to_choice; recover; chk offer_slot 0=0..2; pickc 5,6; settle",
            "zone 1=G0; zone 3=B; zone 5=B; tap 6=y; lib 0=3",
        ),
        (
            "a hand shuffled away is replaced card for card",
            &[r7!("13a3f2c1-0454-4661-a462-542254f8360d")],
            "any; 0H Whirlpool Rider; 0H Grizzly Bears*3; 0B Island*2; libs Island*5",
            "cast 0; pay 4,5; settle",
            "hand 0=3; lib 0=5",
        ),
        (
            "an attack counts its legendary creatures only",
            &[r7!("5a824aff-52fe-4402-b074-884afb5286d4")],
            "any; 0B Amazing Alliance; 0B Isamaru, Hound of Konda; 0B Grizzly Bears; libs Island*5",
            "atk 1->1,2->1; settle_stack",
            "life 0=41",
        ),
    ]);
}
