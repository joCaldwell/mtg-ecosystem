//! Cast & cast-or-copy trigger predicates: announced-X MV, historic, mana-spent, Magecraft, cast-from-zone.
//! CR 102.3, 113.6k, 202.3e, 601.2i, 603.2c/3b, 608.2h, 700.6, 702.34a, 707.10.
use mtg_witness::{check, exec, record, run_cases, setup};

const PROWLER: &str = record!("d9c0e089-92ca-4fbd-9ddd-1802ac3553c9");
const GADWICK: &str = record!("c7530ecd-e22f-41e7-a76b-de32809901c8");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const DISCIPLE: &str = record!("0f052d9f-5a40-4eb9-9d8a-e01dec1db191");
const FIREBOLT: &str = record!("7aa31280-12c3-479d-a6dd-f1c669043083");
const CHATTERSTORM: &str = record!("7e6c7b57-bd6a-4ac8-bcab-c3a879f479c2");
const PYROMANCER: &str = record!("5fac139a-07d3-4e6c-98e3-d98b199f7a6f");
const ASH_ZEALOT: &str = record!("ab9f03b4-eb67-4709-904d-abf4d491f0ee");
const FLARING_PAIN: &str = record!("cad19ad2-3ea9-43f5-bb5a-b0793402fab0");
const TACKLE_ARTIST: &str = record!("2e80d632-cf84-4562-8c93-5850cceb5bec");
const DEEKAH: &str = record!("6b071146-2f83-4fda-a55a-46fcb74e6f28");
const BANNER: &str = record!("8cf38025-5821-45a0-9483-266353b7e82d");
const GWENNA: &str = record!("7d95e72a-461e-4993-a190-847466a4b17c");
const DUNGROVE: &str = record!("32083c9f-04c6-4b6f-9e24-cc8f3cae3e3e");
const ARTISAN: &str = record!("19409704-09c4-4a4b-a5a7-f95120b425db");
const BYGONE: &str = record!("494dc919-e429-491b-b19b-5037499e2dd6");
const VANGUARD: &str = record!("3da6d24b-ecbd-4a41-a37e-84a19b243414");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const ALELA: &str = record!("1cae5752-b4af-4a8f-8c8c-2493e163083b");

#[test]
fn cast_spell_predicates_and_self_cast_triggers() {
    run_cases(&[
        (
            "Banner draws only for the creature type chosen as it entered",
            &[BANNER],
            "0H Vanquisher's Banner; 0H Grizzly Bears; 0H Isamaru, Hound of Konda; \
             0B Island*5; 0B Forest*2; 0B Plains; libs Island*4",
            "play 0 pay=3..=7 prio; choice; ctype Bear; settle; play 2 pay=10; chk hand 0=1; \
             play 1 pay=8,9 prio; recover; pass 4; req; chk zone 1=S; chk hand 0=1; settle",
            "pt 1=3/3; pt 2=2/2",
        ),
        (
            "five Forests give Dungrove Elder power five on the stack",
            &[GWENNA, DUNGROVE],
            "0B Gwenna, Eyes of Gaea; 0H Dungrove Elder; 0B Forest*5; libs Island*4",
            "mana 0; cols G,G; req; chk tap 0=y; cast 1; pay 2; req; pass 4; req",
            "zone 1=S; ctr 0:+1=1; tap 0=n",
        ),
        (
            "Stormkeld Prowler reads announced-X mana value and survives counterspell",
            &[PROWLER, GADWICK, COUNTERSPELL],
            "0B Stormkeld Prowler; 0H Gadwick, the Wizened; 1H Counterspell; 0B Island*5; 1B Island*2; libs Island*6",
            "cast 1; x 2; pay 3..=7; req; chk triggers=1; pass; cast 2; t s0; pay 8,9; settle",
            "zone 1=G0; pt 0=4/3",
        ),
        (
            "Serra Disciple triggers on historic Sol Ring and not Grizzly Bears",
            &[DISCIPLE],
            "0B Serra Disciple; 0H Grizzly Bears; 0H Sol Ring; 0B Forest*2; 0B Plains; libs Island*6",
            "cast 1; pay 3,4; req; chk triggers=0; settle; cast 2; pay 5; req; chk triggers=1; settle",
            "pt 0=2/2",
        ),
        (
            "a countered Artisan's self-cast trigger still returns its target",
            &[ARTISAN, COUNTERSPELL],
            "0H Artisan of Kozilek; 0G Grizzly Bears; 1H Counterspell; 0B Island*9; 1B Island*2",
            "cast 0; pay 3..=11; choice; recover; t 1; pass; cast 2; t s0; pay 12,13; pass 4; \
             req; chk zone 0=G0; chk triggers=1; choice; opt y; settle",
            "zone 1=B",
        ),
        (
            "ten permanent cards copy Bygone Marvels twice, seven left copy nothing",
            &[BYGONE],
            "0H Bygone Marvels*2; 0G Forest*10; 0B Forest*4",
            "cast 0; t 2; pay 12,13; choice; recover; t 3; choice; t 4; settle; chk gy 0=7; \
             cast 1; t 5; pay 14,15; req; chk triggers=0; settle",
            "zone 0=E; zone 2=H0; zone 3=H0; zone 4=H0; hand 0=4",
        ),
        (
            "Titans' Vanguard triggers once as cast and once as it attacks",
            &[VANGUARD, ORNITHOPTER],
            "any; 0H Titans' Vanguard; 0B Ornithopter; 0B Mountain*3; 0B Forest*2; libs Island*9",
            "cast 0; pay 2..=6; pass 4; req; chk zone 0=S; chk ctr 1:+1=1; settle; \
             chk ctr 0:+1=0; to_turn 0; atk 0->1; settle",
            "ctr 0:+1=1; ctr 1:+1=2",
        ),
        (
            "Tackle Artist distinguishes 1 vs 5 mana spent on Firebolt",
            &[TACKLE_ARTIST, FIREBOLT, COUNTERSPELL],
            "any; 0B Tackle Artist; 0H Firebolt; 1H Counterspell; 0B Mountain*4; 0B Sol Ring; 1B Island*2; libs Island*20",
            "cast 1; t p1; pay 3; settle; chk pt 0=5/4; cast 1; t p1; pay 4,5,6,7; pass; cast 2; t s0; pay 8,9; settle",
            "zone 1=E; pt 0=7/6",
        ),
        (
            "Ash Zealot triggers only on spells cast from a graveyard",
            &[ASH_ZEALOT, FLARING_PAIN],
            "any; 0B Ash Zealot; 0H Lightning Bolt; 0G Flaring Pain; 1G Flaring Pain; 0B Mountain*2; 1B Mountain; libs Island*6",
            "play 1 t=p1 pay=4; chk life 0=40; play 2 pay=5; chk life 0=37; pass; play 3 pay=6",
            "life 0=37; life 1=34",
        ),
        (
            "Alela makes one Faerie Rogue for two spells on an opponent's turn, none on its own",
            &[ALELA],
            "0B Alela, Cunning Conqueror; 0H Lightning Bolt*3; 0B Mountain*3; libs Island*6",
            "to_turn 1; pass 3; cast 1; t p1; pay 4; settle; pass 3; cast 2; t p1; pay 5; settle; \
             chk tok 0=1; to_turn 0; cast 3; t p1; pay 6; settle",
            "tok 0=1; life 1=31",
        ),
    ]);

    // Magecraft (Deekah) triggers on storm copies too, while Young Pyromancer counts casts only.
    let mut g = setup(
        &[DEEKAH, CHATTERSTORM, PYROMANCER],
        "0B Young Pyromancer; 0B Deekah, Fractal Theorist; 0H Lightning Bolt*2; 0H Chatterstorm; 0B Mountain*2; 0B Forest*2; libs Island*8",
    );
    exec(
        &mut g,
        "cast 2; t p1; pay 5; settle_order; cast 3; t p1; pay 6; settle_order; cast 4; pay 7,8; settle_order",
    );
    check(&g, "tok 0:Elemental Token=3; tok 0:Fractal Token=5");
}
