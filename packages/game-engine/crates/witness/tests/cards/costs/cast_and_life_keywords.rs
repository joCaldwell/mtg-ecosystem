//! CR 701.36a, 702.40, 702.101, 702.137, 707.8a/10g: extort, spectacle, storm, disturb, spell copying.
use super::*;
use mtg_witness::{exec, run_cases, setup};

const SYNDIC: &str = record!("8f5c52d2-0583-4c94-a043-15b2118877fa");
const SKEWER: &str = record!("c43b616e-ef87-4c12-810b-a1a3260168fa");
const GRAPE: &str = record!("ebd2d760-5ad8-4027-b124-171822f3edfe");
const WEATHER: &str = record!("3a091f7b-efc9-4aaa-9da8-157ef8099a36");
const COUNTER: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const BEGGAR: &str = record!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const DUALCASTER: &str = record!("8eb7c0a5-6190-40de-b473-2d1daa3bbe28");
const MIRARI: &str = record!("8f6a2fce-719e-4745-80d3-aabce5c9bafa");

// CR 601.2i, 603.3, 608.2h, 707.10c: keep the cast's X and latest
// targets after the original leaves. Each copy may change its own target.
#[test]
fn counted_spell_copies() {
    run_cases(&[
        (
            "commander casts from the command zone",
            &[record!("0af5f9f4-04d6-4701-be1f-65d4a0940737")],
            "any; 0C! Isamaru, Hound of Konda; 0H Empyrial Storm*2; 0B Plains*7",
            "play 1 pay=3..=8 check; chk tok 0:Angel Token=1; play 0 pay=9 check; to_turn 0; to_main 0; play 2 pay=3..=8 check",
            "tok 0:Angel Token=3",
        ),
        (
            "two copies after Redirect and Counterspell",
            &[
                record!("a5424e33-ff4e-4c82-8aa9-9d25ced7830a"),
                record!("74a7d880-5a49-412b-af4d-0b4cdb8453ee"),
                COUNTER,
            ],
            "any; 0H Photon Blast Barrage; 0H Redirect; 0H Counterspell; 1B Grizzly Bears*3; 0B Mountain*4; 0B Island*4",
            "play 0 x=2 t=3 pay=6..=9 prio; chk stack=2; cast 1; t s0; pay 10,11; choice; t 4; req; cast 2; t s0; pay 12,13; pass 4; req; chk zone 0=G0; restore; choice; pick -; choice; pickc 5; settle",
            "dmg 3=0; dmg 4=1; dmg 5=1",
        ),
        (
            "cast trigger reads a countered X spell's X",
            &[
                record!("a9946ea0-bf0e-4c9c-a3c6-21337a5029ab"),
                record!("3428287b-cfd5-45bc-b5f9-1e3f5a425a68"),
                COUNTER,
            ],
            "any; 0B Zaxara, the Exemplary; 0H Mind Spring; 1H Counterspell; 0B Island*5; 1B Island*2; libs Island*5",
            "cast 1; x 3; pay 3..=7; pass; cast 2; t s0; pay 8,9; settle",
            "zone 1=G0; hand 0=0; tok 0=1; ctr T0:+1=3",
        ),
    ]);
}

#[test]
fn storm_disturb_extort_spectacle_and_dualcaster_scenarios() {
    run_cases(&[
        (
            "changing loyalty's replicated copy becomes an Aura token",
            &[record!("cdfa9de4-7d7d-4638-8ac4-793ece6372dd")],
            "0H Changing Loyalty; 0B Swamp*4; 1B Grizzly Bears*2",
            "cast 0; chk offer_slot 0=0..1; add_cost replicate; t 5; pay 1..=4; choice; pickc 6; settle",
            "attach 0=5; tok 0:Changing Loyalty=1; attach T0=6",
        ),
        (
            "exterminate! taps two for two copies, even once countered",
            &[
                record!("90b540ab-b05a-4d29-b896-7ff5da0b101d"),
                record!("338f0ab6-f744-4e5a-a358-05e71b93758d"),
                COUNTER,
            ],
            "any; 0H Exterminate!; 0B Swamp*3; 0B Woodland Changeling*2; 1B Grizzly Bears*3; 1H Counterspell; 1B Island*2",
            "cast 0; chk offer_slot 0=0..2; add_cost replicate,replicate; t 6; pay 1..=3; pickc 4,5; recover; pass; cast 9; t s0; pay 10,11; choice; chk zone 0=G0; pickc 7; choice; pickc 8; settle",
            "tap 4=y; tap 5=y; zone 6=B; zone 7=G1; zone 8=G1; life 1=34",
        ),
        (
            "a little chat's casualty offers no creature below power 1",
            &[
                record!("1167fe30-32b8-4381-8067-a05cd345977b"),
                record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            ],
            "any; 0H A Little Chat; 0B Island*2; 0B Ornithopter; 0B Grizzly Bears; 0L Island*5",
            "cast 0; add_cost casualty; pay 1,2; req; chk offer_objs=4; pickc 4; choice; pickc 5; choice; pickc 7; settle",
            "zone 4=G0; hand 0=2; zone 3=B",
        ),
        (
            "follow the bodies counts a death before it and one in response",
            &[record!("2d6a0d89-7ebd-420e-9892-be1506ab3714")],
            "0H Follow the Bodies; 0H Lightning Bolt*2; 0B Island*3; 0B Mountain*2; 0B Grizzly Bears; 1B Grizzly Bears",
            "play 1 t=8 pay=6 check; play 0 pay=3..=5 prio; play 2 t=9 pay=7 check",
            "tok 0=3",
        ),
        (
            "grapeshot storm retargets and weather the storm ignores copies",
            &[GRAPE, WEATHER],
            "any; profile=r4-cost-witness; 0H Lightning Bolt; 0H Grapeshot; 0H Weather the Storm; 0B Mountain*3; 0B Forest*2; 0H Lightning Bolt; 0B Mountain; 2B Grizzly Bears; libs Island*3",
            "play 0 t=p1 pay=3 check; play 8 t=p2 pay=9 check; cast 1; t p1; pay 4,5; choice; chk reason=ResolveEntityChoice; chk no_offer=p1; recover; pickc 10; choice; chk reason=ResolveEntityChoice; recover; pickp 2; settle; chk life 1=36; chk life 2=36; chk dmg 10=1; play 2 pay=6,7 prio; settle",
            "life 0=52",
        ),
        (
            "dualcaster copies live bolt; mirari's copy retargets",
            &[DUALCASTER, COUNTER, MIRARI],
            "any; profile=r4-cost-witness; 0H Lightning Bolt; 0H Dualcaster Mage; 0H Counterspell; 0B Mountain*4; 0B Island*2; 0B Mirari; 0B Mountain*3; libs Island*3",
            "cast 0; t p1; pay 3; choice; opt y; pay 10..=12; choice; chk reason=ResolveEntityChoice; pickp 2; cast 1; pay 4..=6; choice; chk reason=Targets; t s0; choice; chk reason=ResolveEntityChoice; recover; pick -; settle",
            "life 1=34; life 2=37",
        ),
        (
            "CR 702.144a, 707.10c: demonstrate copies for you, then one opponent retargets their own",
            &[record!("163baf58-b35d-4f2b-aa53-8384b8b5800a")],
            "any; profile=r4-cost-witness; 0H Replication Technique; 0B Island*5; 0B Grizzly Bears; 0B Sol Ring; 1B Llanowar Elves; libs Island*3",
            "cast 0; t 6; pay 1..=5; choice; chk reason=0:OptionalEffect; opt y; choice; chk reason=0:ResolveEntityChoice; pickc 7; choice; pickp 1; choice; chk reason=1:ResolveEntityChoice; pickc 8; settle",
            "tok 0:Grizzly Bears=1; tok 0:Sol Ring=1; tok 0=2; tok 1:Llanowar Elves=1; tok 1=1",
        ),
        (
            "extort pays hybrid W/B and drains 1 from each opponent",
            &[SYNDIC],
            "any; profile=r4-cost-witness; 0B Syndic of Tithes; 0H Lightning Bolt; 0B Mountain; 0B Plains; libs Island*3",
            "cast 1; t p2; pay 2; choice; chk reason=0:OptionalEffect; recover; hyb W; pay 3; settle",
            "life 0=43; life 1=39; life 2=36; life 3=39",
        ),
        (
            "spectacle enables alternative cost after an opponent loses life",
            &[SKEWER],
            "any; profile=r4-cost-witness; 0H Skewer the Critics; 0H Lightning Bolt; 0B Mountain*2; libs Island*3",
            "play 1 t=p1 pay=2 check; cast 0; chk reason=0:AdditionalCosts; add_cost spectacle; t p1; pay 3; settle; recover",
            "life 1=34",
        ),
    ]);

    // Disturb permanent enters transformed back-face up and exiles front-face up on departure.
    let mut g = setup(
        &[BEGGAR],
        "any; profile=r4-cost-witness; 0G Beloved Beggar; 0B Plains*6; 1H Murder; 1B Swamp*3; libs Island*3",
    );
    exec(&mut g, "cast_back 0; pay 1..=6; settle; chk zone 0=B");
    assert_eq!(g.obj(0).face, CardFace::Back);
    exec(
        &mut g,
        "restore; pass; play 7 t=0 pay=8..=10 check; chk zone 0=E; recover",
    );
    assert_eq!(g.obj(0).face, CardFace::Front);
}

/// CR 119.4, 508.1i, 601.2g-h, 602.2b: life is checked as costs are paid, and
/// mana abilities used before that can gain what is missing.
#[test]
fn mana_abilities_gain_the_life_a_cost_takes() {
    const TALISMAN: &str = record!("1b3d7fce-e9fe-4176-9d9a-472415826cdd");
    const GREED: &str = record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a");
    const DELUGE: &str = record!("afaef788-34d1-460b-b884-9d7ae6ddeb18");
    const TRIUMPH: &str = record!("776341cb-d2ec-423f-9250-92dc8bd8d503");
    const ELF: &str = record!("3f0c9466-5ab9-4205-a84f-b4b27b5a678e");
    const ANNEX: &str = record!("9a1fbe72-4a17-42be-8e23-d7d30a5e59c1");
    run_cases(&[
        (
            "an activation, offered only while an untapped source can gain the life",
            &[GREED, TALISMAN],
            "any; life 0=1; 0B Greed; 0B Swamp; 0B Pristine Talisman*2; libs Island*8",
            "act 0; mana 2; mana 3; mana 1; req; recover; finish; settle; chk hand 0=1; chk can_act 0=n",
            "life 0=1; tap 1=y",
        ),
        (
            "the X life of an additional cost",
            &[DELUGE, TALISMAN],
            "any; life 0=2; 0H Toxic Deluge; 0B Swamp*2; 0B Pristine Talisman*2; 1B Grizzly Bears; libs Island*8",
            "cast 0; x 3; mana 1; mana 3; mana 4; pay 2; settle",
            "life 0=1; zone 5=G1",
        ),
        (
            "a choice between costs",
            &[TRIUMPH, TALISMAN],
            "any; life 0=2; 0H Bitter Triumph; 0B Swamp; 0B Pristine Talisman*2; 1B Grizzly Bears; 0H Island; libs Island*8",
            "cast 0; chk offer_count=2; pick 1; t 4; mana 2; mana 3; mana 1; finish; settle",
            "life 0=1; zone 4=G1; zone 5=H0",
        ),
        (
            "a free cast leaves no time to gain it",
            &[TRIUMPH, TALISMAN, ELF],
            "any; life 0=2; 0H Bloodbraid Elf; 0B Mountain*2; 0B Forest*2; 0L Bitter Triumph; 0B Pristine Talisman; 1B Grizzly Bears; 0H Island; libs Island*8",
            "play 0 pay=1..=4 prio; choice; cast 5; t 7; pickc 8; settle",
            "life 0=2; zone 7=G1; zone 8=G0",
        ),
        (
            "an attack that also takes mana",
            &[ANNEX, TALISMAN],
            "any; life 0=1; 0B Grizzly Bears*2; 0B Plains; 0B Pristine Talisman*2; 2B Norn's Annex; libs Island*8",
            "atk 0->2,1->2; hyb W,life; mana 3; mana 4; mana 2; recover; finish; to PostcombatMain",
            "life 0=1; life 2=36",
        ),
    ]);
}
