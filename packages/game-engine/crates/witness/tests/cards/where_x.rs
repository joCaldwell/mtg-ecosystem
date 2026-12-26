//! "Where X is" bindings: resolution-time GY count (amass), source power LKI (unless pays {X}),
//! colors spent, creatures in GYs, source power animation, and life gained this turn.
//! CR 107.3, 113.7a, 118.12a, 608.2h, 701.47a, 704.5f.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const INVADE_THE_CITY: &str = record!("583a4744-89fb-4bd6-8d4c-c3d845e2e19c");
pub(super) const ESPER_SENTINEL: &str = record!("5def9f38-0a0b-4e8d-9f9d-29dcb46520b4");
const ESSENCE_PULSE: &str = record!("0d4bd5e0-8346-4025-8694-d2e1897ee0c2");
const PAINFUL_TRUTHS: &str = record!("58a2d15f-1b4b-4303-b524-8cc0d1b3e7d2");
const OBUUN: &str = record!("28fcf855-6372-4d6b-b3fd-76f85247f309");
const AGONY_WARP: &str = record!("377c217b-ddad-4e1a-9122-f347113d3dfa");
const BONEHOARD: &str = record!("83c69c05-173d-4c1b-9541-1dde474fef5f");
const BEARER: &str = record!("7b600c0e-5ad2-48a2-a147-346ca78c8629");

#[test]
fn where_x_binds_amass_lki_power_and_history_amounts() {
    // Invade the City: counts own GY instants/sorceries (2 -> 2/2 Zombie Army; 0 -> 0/0 Army dies).
    for (extra, want) in [
        (
            "; 0G Lightning Bolt; 0G Innocent Blood",
            "tok 0=1; subtypes T0=Zombie,Army; pt T0=2/2",
        ),
        ("", "tok 0=0"),
    ] {
        let mut g = setup(
            &[INVADE_THE_CITY],
            &format!(
                "any; seed=37; 0H Invade the City; 0B Island; 0B Mountain; 0B Island; \
                 0G Grizzly Bears; 1G Unsummon{extra}; libs Island*6"
            ),
        );
        exec(&mut g, "play 0 pay=1,2,3 prio; recover; settle");
        check(&g, &format!("zone 0=G0; {want}"));
        assert_eq!(g.state.rules.tokens.len(), 1);
    }

    // Esper Sentinel: bounced in response -> LKI power 1 paid by P0.
    let mut g = setup(
        &[ESPER_SENTINEL],
        "any; seed=37; 1B Esper Sentinel; 0H Lightning Bolt; 0H Unsummon; \
         0B Mountain; 0B Island*2; libs Island*6",
    );
    exec(&mut g, "play 1 t=p1 pay=3 prio");
    check(&g, "stack=2");
    exec(&mut g, "play 2 t=0 pay=4 prio");
    exec(&mut g, "chk stack=3; choice; chk reason=0:OptionalEffect");
    check(&g, "zone 0=H1");
    let hand1 = g.hand_cards(1).len();
    exec(&mut g, "recover; opt y");
    let pay_d = g.req();
    assert!(
        matches!(&pay_d.shape, Shape::Pay { cost, .. } if cost.generic == 1.into() && cost.colored.is_empty())
    );
    exec(&mut g, "pay 5; settle");
    assert_eq!(g.hand_cards(1).len(), hand1);

    // Painful Truths (2 colors -> draw 2, lose 2), Bonehoard (1 GY creature -> 1/1 Germ),
    // Obuun (power 3 -> 3/3 animated Forest), Essence Pulse (+2 life -> -2/-2 kills Bears & Germ),
    // Liliana's Standard Bearer (CR 700.4: only the Germ died under P0's control -> draw 1).
    let mut g = setup(
        &[PAINFUL_TRUTHS, BONEHOARD, ESSENCE_PULSE, OBUUN, BEARER],
        "any; seed=37; life 0=20; 0H Painful Truths; 0H Bonehoard; 0H Essence Pulse; \
         0B Obuun, Mul Daya Ancestor; 0B Forest; 0B Island*2; 0B Swamp*9; \
         1B Grizzly Bears; 1G Grizzly Bears; 0H Liliana's Standard Bearer; 0B Swamp*3; \
         libs Island*6",
    );
    exec(&mut g, "play 0 pay=7,5,6 check; play 1 pay=8,9,10,11 check");
    check(&g, "hand 0=4; life 0=18; tok 0:Phyrexian Germ Token=1");
    exec(&mut g, "to_choice; chk step=BeginCombat; t 4; settle");
    check(&g, "pt 4=3/3; pt T0=1/1");
    exec(&mut g, "to Main2; play 2 pay=12,13,14,15 check");
    check(&g, "life 0=20; zone 16=G1; tok 0:Phyrexian Germ Token=0");
    exec(&mut g, "play 18 pay=19,20,21 check; chk hand 0=3");
    // CR 107.1b, 613.4b: setting base P/T keeps Obuun's -1 power; the
    // anthem's +1/+1 leaves the land 0/0 and it dies.
    let mut g = setup(
        &[OBUUN, AGONY_WARP],
        "any; 0B Obuun, Mul Daya Ancestor; 0B Glorious Anthem; 0B Forest; 0H Disfigure; \
         0H Agony Warp; 0B Swamp*2; 0B Island; 1B Grizzly Bears",
    );
    exec(
        &mut g,
        "play 3 t=0 pay=5; play 4 t=0,8 pay=6,7; chk pt 0=-1/2",
    );
    exec(
        &mut g,
        "to_choice; chk step=BeginCombat; t 2; settle; chk zone 2=G0",
    );
}

/// CR 107.3i, 608.2c: a sentence reads the X an earlier one defined.
#[test]
fn a_later_sentence_reads_the_same_x() {
    run_cases(&[
        (
            "damage and then life, both the artifacts counted once",
            &[record!("d097991c-41df-47de-a439-57a0693b9581")],
            "any; 0B Tezzeret, Master of the Bridge; 0B Sol Ring*3; libs Forest*9",
            "act 0; settle_stack; recover",
            "life 0=43; life 1=37",
        ),
        (
            "a card only for a spell that five mana was spent on, not for one",
            &[
                record!("381df197-5fb7-44ab-a31f-96c4993a0e53"),
                record!("0de0bc10-9699-47f9-bb98-b5bac2063756"),
            ],
            "any; 0B Shantotto, Tactician Magician; 0H Conflagrate; 0H Sol Ring; 0B Mountain*6; libs Forest*9",
            "cast 1; x 2; t p1; pay 3..=7; settle_stack; chk hand 0=2; cast 2; pay 8; settle_stack",
            "hand 0=1; life 1=38",
        ),
    ]);
}
