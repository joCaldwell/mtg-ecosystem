//! CR 510.2, 615.5, 616.1f, 800.4a: a player leaves while damage waits for a
//! choice. The rest is dealt as it was prepared, with what already applied.
use super::*;

const FURNACE: &str = record!("68715465-6cf9-4006-87e9-31f227fe9ed3");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const MAW: &str = record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2");
const COLOSSUS: &str = record!("1b09d0cf-403c-4a15-aeee-602a1bdaf0c1");
const CONE: &str = record!("62879f3d-ed6d-4004-8196-f3fd7f614695");
const CONTROL: &str = record!("cd0d7141-46d2-4aa3-bc77-6b3b4513803e");

#[test]
fn combat_damage_goes_on() {
    run_cases(&[
        (
            "a blocker's owner leaves",
            &[
                MAW,
                OX,
                DICTATE,
                URZAS_ARMOR,
                record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0"),
            ],
            "any; 0B Colossal Dreadmaw; 0B Grizzly Bears; 0B Dictate of the Twin Gods; 1B Urza's Armor; 2B Yoked Ox; libs Forest*8",
            "atk 0->1,1->2; blk -; blk 4->1; to_choice; leaves; concede 2; restore; pickc 3; to Main2",
            "life 1=30",
        ),
        (
            "a borrowed attacker goes home and still deals its damage",
            &[
                MAW,
                OX,
                DICTATE,
                URZAS_ARMOR,
                record!("9d08af23-9f4a-4097-9abc-3b17475ab744"),
            ],
            "any; 2B Colossal Dreadmaw; 0H Act of Treason; 0B Mountain*3; 0B Dictate of the Twin Gods; 1B Urza's Armor; 1B Yoked Ox; libs Forest*8",
            "play 1 t=0 pay=2..=4 check; atk 0->1; blk 7->0; to_choice; div 7,7,7,7,p1,p1; to_choice; leaves; concede 0; restore; to Main2",
            "ctrl 0=2; zone 7=G1; life 1=39",
        ),
        (
            "CR 611.2b: a shield that ends with its Saga keeps what it prevented",
            &[
                MAW,
                OX,
                FURNACE,
                DICTATE,
                record!("e4402d21-bb7f-4777-bc8d-b24bf2faccb0"),
            ],
            "any; 0B Colossal Dreadmaw; 2H Old Fat Spider Can't See Me; 2B Island*3; 2B Yoked Ox; 3B Furnace of Rath; 1B Yoked Ox; 3B Dictate of the Twin Gods; libs Forest*20",
            "to_main 2; cast 1; pay 2..=4; to_choice; t 5; to_choice; t 0; settle; to_main 0; atk 0->1; blk 7->0; to_choice; div 7,7,7,7,p1,p1; to_choice; pick 0; to_choice; leaves; concede 2; restore; pickc 6; to Main2",
            "life 1=40; zone 7=G1",
        ),
        (
            "a redirection stands once its attacker is out of combat",
            &[
                MAW,
                FURNACE,
                DICTATE,
                record!("9d08af23-9f4a-4097-9abc-3b17475ab744"),
                record!("d29078c0-1fb8-437a-81d1-bb319f646941"),
            ],
            "any; 2B Colossal Dreadmaw; 0H Act of Treason; 0B Mountain*3; 1B Veteran Bodyguard; 3B Furnace of Rath; 3B Dictate of the Twin Gods; libs Forest*8",
            "play 1 t=0 pay=2..=4 check; atk 0->1; blk -; to_choice; pickc 5; to_choice; leaves; concede 0; restore; pickc 6; to Main2",
            "ctrl 0=2; life 1=40; zone 5=G1",
        ),
    ]);
}

#[test]
fn noncombat_damage_goes_on() {
    run_cases(&[
        (
            "a doubler leaves after it applied to one hit of three",
            &[COLOSSUS, CONE, FURNACE, DICTATE],
            "any; 0B Darksteel Colossus; 0H Cone of Flame; 0B Mountain*5; 2>0B Furnace of Rath; 0B Dictate of the Twin Gods; libs Forest*8",
            "cast 1; t p0,0,p1; pay 2..=6; to_choice; pickc 7; to_choice; leaves; concede 2; restore; settle",
            "life 0=36; dmg 0=4; life 1=34",
        ),
        (
            "a redirection leaves after it applied",
            &[
                OX,
                CONE,
                FURNACE,
                URZAS_ARMOR,
                COLOSSUS,
                record!("f2103ab8-a183-4db8-98dd-4146217b5125"),
            ],
            "any; 2>0B Pariah's Shield; 0H Cone of Flame; 0B Mountain*5; 0B Furnace of Rath; 1B Urza's Armor; 0B Darksteel Colossus; 0B Plains*3; libs Forest*8",
            "use 0 t=9 pay=10..=12 check; cast 1; t p0,p1,9; pay 2..=6; to_choice; pickc 0; to_choice; leaves; concede 2; restore; pickc 8; settle",
            "life 0=40; dmg 9=8; life 1=38",
        ),
        (
            "shielded creatures leave after their shields applied",
            &[
                OX,
                CONE,
                FURNACE,
                URZAS_ARMOR,
                TEST_OF_FAITH,
                record!("1380f0cc-e875-46ec-a802-c6684bf3965c"),
            ],
            "any; 2>0B Yoked Ox*2; 0H Cone of Flame; 0B Mountain*5; 3B Furnace of Rath; 1B Urza's Armor; 0H Test of Faith; 0H Protection Magic; 0B Plains*5; libs Forest*8",
            "play 10 t=0 pay=12,13 check; play 11 t=1 pay=14..=16 check; cast 2; t 0,p1,1; pay 3..=7; to_choice; pick 1; to_choice; pick 1; to_choice; leaves; concede 2; restore; pickc 9; settle",
            "life 1=38",
        ),
        (
            "a stolen creature goes home to another opponent in the damaged group",
            &[
                MAW,
                CONTROL,
                FURNACE,
                URZAS_ARMOR,
                record!("09618da4-6e2d-4047-96d7-0576c0754e7d"),
            ],
            "any; 2B Colossal Dreadmaw; 1H Control Magic; 1B Island*4; 0H End the Festivities; 0B Mountain; 0B Furnace of Rath; 3B Urza's Armor; libs Forest*12",
            "to_main 1; play 1 t=0 pay=2..=5 check; to_main 0; cast 6; pay 7; to_choice; leaves; concede 1; restore; pickc 9; settle",
            "ctrl 0=2; dmg 0=2; life 2=38; life 3=40",
        ),
        (
            "CR 701.14: a fighter changes hands",
            &[
                MAW,
                OX,
                CONTROL,
                FURNACE,
                DICTATE,
                record!("b3c12848-528d-4005-878f-4f950a07240a"),
            ],
            "any; 0B Yoked Ox; 1H Control Magic; 1B Island*4; 0H Prey Upon; 0B Forest; 2B Furnace of Rath; 2B Dictate of the Twin Gods; 0B Colossal Dreadmaw; libs Forest*12",
            "to_main 1; play 1 t=0 pay=2..=5 check; to_main 0; cast 6; t 10|0; pay 7; to_choice; leaves; concede 1; restore; pickc 8; settle",
            "zone 0=G0; dmg 10=0",
        ),
        (
            "CR 608.2h: \"its controller\" is who that was",
            &[
                MAW,
                CONTROL,
                FURNACE,
                DICTATE,
                URZAS_ARMOR,
                record!("5e62b51d-faec-4aa0-9504-cf2c282d08ea"),
            ],
            "any; 2B Colossal Dreadmaw; 1H Control Magic; 1B Island*4; 0H Rakdos Charm; 0B Swamp; 0B Mountain; 3B Furnace of Rath; 0B Urza's Armor; 0B Colossal Dreadmaw; libs Forest*12",
            "to_main 1; play 1 t=0 pay=2..=5 check; to_main 0; cast 6; mode 2; pay 7,8; to_choice; leaves; concede 1; restore; pickc 9; settle",
            "ctrl 0=2; life 0=39; life 2=40",
        ),
    ]);
}
