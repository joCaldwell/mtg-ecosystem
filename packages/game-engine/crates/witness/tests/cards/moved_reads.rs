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
    ]);
}
