//! CR 104.3a, 800.4a/j, 106.7, 107.14, 118.3, 118.12, 602.2b, 605.3, 701.6b, 734.1.
use mtg_witness::{record, run_cases};

const WHALE: &str = record!("53b2c8f2-db9a-4ab0-a4e8-17385b2fa3bd");
const SCURRY: &str = record!("ff24d18d-9c5d-4ffe-846f-a8d568b32724");
const ERA: &str = record!("355603d1-f62d-407a-8fa9-74e7dca8ecf9");
const HUB: &str = record!("61c89b11-65c9-4fda-bbcd-d84de25df801");

#[test]
fn energy_payments() {
    run_cases(&[
        (
            "Whale pays once before the ability resolves",
            &[WHALE],
            "any; 0H Aethertide Whale; 0B Island*6",
            "play 0 pay=1..=6; settle_stack; chk energy 0=6; use 0 prio; recover; chk energy 0=2; chk can_act 0=n; settle",
            "zone 0=H0; energy 0=2",
        ),
        (
            "Stifle leaves the tap and the six counters paid",
            &[
                WHALE,
                record!("3cd7ef87-4cb4-42ff-842f-e9a465dab165"),
                record!("b3b00911-ece7-4484-bc36-f211ce72b6cc"),
            ],
            "any; 0H Aethertide Whale; 0B Island*6; 0B Roil Cartographer; 1H Stifle; 1B Island; libs Forest*5",
            "chk can_act 7=n; play 0 pay=1..=6; settle_stack; use 7 prio; recover; pass; cast 8; t s0; pay 9; settle_stack",
            "tap 7=y; energy 0=0; lib 0=5",
        ),
        (
            "two Hubs share one payment and Pool still sees all the colors",
            &[HUB],
            "any; 0H Aether Hub; 0B Aether Hub; 0B Reflecting Pool",
            "land 0; settle_stack; mana 0; pick 1; req; recover; col U; mana 1; req; chk offer_count=1; pick 0; mana 2; col R; req",
            "energy 0=0; mana 0=U:1,C:1,R:1",
        ),
        (
            "Scurry counts both new Gremlins and the Bear",
            &[SCURRY],
            "any; 0H Scurry of Gremlins; 0B Grizzly Bears; 0B Mountain*2; 0B Plains*2",
            "play 0 pay=2..=5; settle",
            "tok 0=2; energy 0=3",
        ),
        (
            "Era pays six energy and itself",
            &[SCURRY, ERA],
            "any; 0B Era of Innovation; 0H Scurry of Gremlins; 0B Grizzly Bears*4; 0B Mountain*2; 0B Plains*2",
            "play 1 pay=6..=9; settle; chk energy 0=6; act 0; req; chk zone 0=G0; recover; settle",
            "energy 0=0; hand 0=3",
        ),
        (
            "Era stays with five energy",
            &[SCURRY, ERA],
            "any; 0B Era of Innovation; 0H Scurry of Gremlins; 0B Grizzly Bears*3; 0B Mountain*2; 0B Plains*2",
            "play 1 pay=5..=8; settle",
            "energy 0=5; can_act 0=n",
        ),
        (
            "Caress gives poison to the player who drew and lost life",
            &[record!("8253fcac-0c07-41e8-afa4-34021f9ef6f4")],
            "any; 0H Caress of Phyrexia; 0B Swamp*5; libs Forest*5",
            "play 0 t=p1 pay=1..=5; settle",
            "lib 1=2; life 1=37; poison 1=3; poison 0=0",
        ),
        (
            "undo the later sacrifice before reversing the mixed bundle",
            &[
                record!("931d3dcb-4bbb-4f1a-95e2-7e315faf4158"),
                record!("68e1f7e0-a9b3-437f-8086-0c0cb85f2880"),
            ],
            "any; 0B Conversion Apparatus; 0B Krark-Clan Ironworks; 0H Colossal Dreadmaw; 0B Island*3; libs Forest*5",
            "use 0 pay=3..=5; to_main 1; to_main 0; chk energy 0=3; cast 2; mana 0; pick 1; req; recover; chk energy 0=0; cols W,W,U; req; chk mana 0=W:2,U:1; mana 1; pickc 0; req; recover; chk zone 0=G0; finish_undo; req; recover",
            "mana 0=-; energy 0=3; zone 0=B; tap 0=n; zone 2=H0",
        ),
        (
            "conceding at the offer leaves energy unspent and play continues",
            &[record!("30ec09e4-82bf-4a6b-b6c8-ff267447e0a9")],
            "any; 0H Thriving Grubs; 0B Mountain*2; libs Forest*6",
            "play 0 pay=1,2; settle_stack; to_main 1; to_main 0; atk 0->1; choice; chk reason=OptionalEffect; concede 0; req",
            "live 0=n; energy 0=2; stack=0; reason=Priority",
        ),
        (
            "decline then pay once for a permanent counter",
            &[record!("30ec09e4-82bf-4a6b-b6c8-ff267447e0a9")],
            "any; 0H Thriving Grubs; 0B Mountain*2; libs Forest*6",
            "play 0 pay=1,2; settle_stack; to_main 1; to_main 0; atk 0->1; choice; recover; opt n; settle_stack; chk energy 0=2; chk ctr 0:+1=0; to_main 1; to_main 0; atk 0->1; choice; opt y; settle_stack; to_main 1",
            "energy 0=0; ctr 0:+1=1; pt 0=3/2",
        ),
        (
            "Leopard pump expires and a second attack cannot pay",
            &[record!("8517e5f4-89c5-4879-9b4f-b35e268798df")],
            "any; 0H Aetherstream Leopard; 0B Forest*3; libs Forest*6",
            "play 0 pay=1..=3; settle_stack; to_main 1; to_main 0; atk 0->1; choice; restore; opt y; settle_stack; chk pt 0=4/3; to_main 1; to_main 0; atk 0->1; settle_stack",
            "energy 0=0; pt 0=2/3",
        ),
    ]);
}
