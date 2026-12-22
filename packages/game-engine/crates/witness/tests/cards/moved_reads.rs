//! Last-known information reads after object moves (CR 400.2, 601.2h, 608.2h, 707.10).
use mtg_witness::{record, run_cases};

const FLING: &str = record!("24227761-b50e-4b9e-93a2-e82d053b3e3d");
const AETHER_MUTATION: &str = record!("6697fe5b-90ac-4321-aa2f-cdc6ec283cb4");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const SISTER_HOSPITALLER: &str = record!("06c39c1c-0e34-4ef0-bd06-23245cb9cc59");
const AKOUM_HELLKITE: &str = record!("05b6f9e3-9acd-43a6-acff-caa811aaf0a1");

/// CR 601.2h, 608.2h, 707.10: Fling reads sacrificed creature's last-known power (under Anthem),
/// Twincast's copy reads the original's sacrificed LKI (CR 707.10), and Aether Mutation reads a bounced
/// creature's last-known mana value.
#[test]
fn moved_object_lki_reads_and_copied_sacrifice_fact() {
    run_cases(&[
        (
            "Fling deals sacrificed Bears' boosted 3 power",
            &[FLING],
            "any; seed=11; 0H Fling; 0B Grizzly Bears; 0B Glorious Anthem; 0B Mountain*2; libs Island*10",
            "cast 0; t p1; pay 3,4; pickc 1; settle",
            "zone 1=G0; life 1=37",
        ),
        (
            "Fling sacrifices the Bears tapped for convoke (CR 702.51a)",
            &[FLING, record!("3d175a59-c1b4-43b8-8a1f-f7cbcefe130e")],
            "any; seed=11; 0H Fling; 0B Grizzly Bears; 0B Wand of the Worldsoul; 0B Mountain; libs Island*10",
            "act 2; settle; cast 0; t p1; reserve 1; pay 3; pickc 1; req; restore; settle",
            "zone 1=G0; life 1=38",
        ),
        (
            "Aether Mutation creates 6 Saprolings from bounced Dreadmaw's MV",
            &[AETHER_MUTATION],
            "any; seed=11; 0H Aether Mutation; 1B Colossal Dreadmaw; 0B Island; 0B Forest*4; libs Island*10",
            "play 0 t=1 pay=2,3,4,5,6 check",
            "zone 1=H1; tok 0=6",
        ),
        (
            "an opponent's Twincast copy of Fling deals the sacrificed Bears' 3 power",
            &[FLING, TWINCAST],
            "any; seed=11; empty; 0H Fling; 1H Twincast; 0B Grizzly Bears; 0B Glorious Anthem; 0B Mountain*2; 1B Island*2",
            "cast 0; t p1; pay 4,5; pickc 2; req; recover; pass; cast 1; t s0; pay 6,7; choice; pickp 0; req; recover; settle",
            "life 0=37; life 1=37",
        ),
        (
            "Akoum Hellkite reads the entered Mountain as it is now (CR 608.2h)",
            &[AKOUM_HELLKITE],
            "any; seed=11; 0B Akoum Hellkite; 0H Mountain; 1B Grizzly Bears; libs Island*10",
            "land 1; to_choice; t 2; settle",
            "zone 2=G1",
        ),
        (
            "Sister Hospitaller gains the returned Dreadmaw's mana value",
            &[SISTER_HOSPITALLER],
            "any; seed=11; 0H Sister Hospitaller; 0G Colossal Dreadmaw; 0B Plains*4; 0B Swamp*2; libs Island*10",
            "play 0 pay=2,3,4,5,6,7 prio; to_choice; t 1; settle",
            "zone 1=B; life 0=46",
        ),
        (
            "Sister Hospitaller reads a returned Clone as the Dreadmaw it copies",
            &[SISTER_HOSPITALLER, super::permanent_copies::CLONE],
            "any; seed=11; 0H Sister Hospitaller; 0G Clone; 0B Colossal Dreadmaw; 0B Plains*4; 0B Swamp*2; libs Island*10",
            "play 0 pay=3,4,5,6,7,8 prio; to_choice; t 1; to_choice; pickc 2; settle",
            "zone 1=B; life 0=46",
        ),
        (
            "Disciple of Bolas gains and draws the boosted 3 power (CR 107.3i)",
            &[record!("8f2c8498-5b10-4ec7-8678-598c90987556")],
            "any; 0H Disciple of Bolas; 0B Grizzly Bears; 0B Glorious Anthem; 0B Swamp*4; libs Island*10",
            "play 0 pay=3..=6 check",
            "zone 1=G0; life 0=43; hand 0=3",
        ),
        (
            "Disciple of Freyalise sacrifices the boosted Bears, then a second one declines",
            &[record!("2699005b-a471-429f-a9d8-fbf2077ee2fd")],
            "any; 0H Disciple of Freyalise*2; 0B Grizzly Bears; 0B Glorious Anthem; 0B Forest*12; libs Island*10",
            "play 0 pay=4..=9 prio; to_choice; opt y; settle; chk zone 2=G0; chk life 0=43; chk hand 0=4; play 1 pay=10..=15 prio; to_choice; opt n; settle",
            "zone 0=B; zone 1=B; life 0=43; hand 0=3",
        ),
        (
            "Shadow offers nothing beside a land; later each opponent loses the Dreadmaw's mana value",
            &[record!("13ca49a2-8a78-4be4-976a-b684086864bb")],
            "any; 0B Shadow, Mysterious Assassin; 0H Colossal Dreadmaw; 0H Grizzly Bears; 0B Forest*8; libs Island*10",
            "atk 0->1; to PostcombatMain; chk life 1=37; chk hand 0=2; play 1 pay=3..=8; play 2 pay=9,10; to_turn 0; atk 0->1; to_choice; restore; opt y; to_choice; chk offer_objs=1,2; restore; pickc 1; to PostcombatMain",
            "zone 1=G0; zone 2=B; life 0=40; life 1=28; life 2=34; life 3=34; hand 0=3",
        ),
        (
            "Dread Summons counts every graveyard's milled creatures, not one there before or exiled (CR 614.6)",
            &[
                record!("642fa01d-025e-44dd-8360-5325e5a28282"),
                super::move_replacements::RIP,
            ],
            "any; empty; 0H Dread Summons*2; 0H Rest in Peace; 0B Swamp*8; 0B Plains*2; 1G Grizzly Bears; 0L Grizzly Bears*4; 1L Grizzly Bears*4; 2L Island*4",
            "play 0 x=2 pay=3..=6 check; chk tok 0=4; chk tap T0=y; chk pt T0=2/2; chk gy 1=3; play 2 pay=11,12 check; play 1 x=2 pay=7..=10 check",
            "gy 1=0; tok 0=4",
        ),
        (
            "Fated Return's creature stays indestructible after the turn ends",
            &[record!("0eeab568-9186-4813-87e7-9c1e6a7c76e7")],
            "any; 0H Fated Return; 1G Grizzly Bears; 0B Swamp*7; libs Island*10",
            "play 0 t=1 pay=2..=8 prio; to_choice; pick -; order 0,1; to_turn 1",
            "turn=2; zone 1=B; ctrl 1=0; kw 1=indestructible",
        ),
    ]);
}
