//! CR 118.9, 119.4, 601.2b/h, 601.3b, 903.3d: printed alternative costs, prices for flash, locked conditions, and taxes.
use super::*;

const FIERCE: &str = record!("d09c9cba-fdd2-479b-ad5d-d05181c3e3f9");
const THORN: &str = record!("0c6c5336-9233-4ab1-9d55-79f20be7ea57");
const SNUFF_OUT: &str = record!("324824cb-f938-401c-b9b5-d8908b431ef0");
const FLARE: &str = record!("1766f1f4-0924-4436-8379-94030adcccc5");
const ABOLISH: &str = record!("d6d7faa8-ecc9-408b-9c46-a0f62c74f567");
const FORCE: &str = record!("956381ba-6d37-4a8a-846c-bad79222dbee");
const GUSH: &str = record!("16d8ee99-8ec8-429f-9ba7-818a74b6f910");
const WHIPLASH: &str = record!("1bd26692-c030-4493-883e-2d26b3a1d025");
const ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const BRINGER: &str = record!("a9f98ad5-e8d4-4142-a19f-3368b85d1c95");
const SIEGE: &str = record!("ebb24fc7-dc71-4712-8c2a-b5920f78e55d");
const HARBINGER: &str = record!("9f5277e8-1cbe-478c-a8bc-ac028f13305e");
const SCOURING: &str = record!("58ebaaba-7e35-4588-9679-23b22e39789b");

#[test]
fn commander_and_printed_alternative_costs_with_conditions_and_taxes() {
    run_cases(&[
        (
            "fierce guardianship is free with controlled commander and still pays thorn tax",
            &[FIERCE, THORN],
            "any; seed=59; 0H Fierce Guardianship; 0H Lightning Bolt; 0B Mountain*2; 0B Island; 0B! Isamaru, Hound of Konda; 1B Thorn of Amethyst; libs Island*3",
            "play 1 t=p1 pay=2,3 prio; cast 0; add_cost 0; t s0; pay 4; restore; settle",
            "life 1=40",
        ),
        (
            "fierce guardianship offers no alternative cost when commander is in command zone",
            &[FIERCE],
            "any; seed=59; 0H Fierce Guardianship; 0H Lightning Bolt; 0B Mountain; 0B Island*3; 0C! Isamaru, Hound of Konda; libs Island*3",
            "play 1 t=p1 pay=2 prio; cast 0; chk reason=0:Targets; t s0; pay 3..=5; settle",
            "life 1=40",
        ),
        (
            "snuff out pays 4 life instead of mana",
            &[SNUFF_OUT],
            "any; seed=59; 0H Snuff Out; 1B Grizzly Bears; 0B Swamp; libs Island*3",
            "cast 0; add_cost 0; t 1; restore; settle",
            "zone 1=G1; life 0=36",
        ),
        (
            "flare of cultivation sacrifices a green creature",
            &[FLARE],
            "any; seed=59; 0H Flare of Cultivation; 0B Grizzly Bears; libs Island*3",
            "cast 0; add_cost 0; pickc 1; req; choice; pick -; settle",
            "zone 1=G0",
        ),
        (
            "abolish discards a Plains",
            &[ABOLISH],
            "any; seed=59; 0H Abolish; 1B Sol Ring; 0H Plains; libs Island*3",
            "cast 0; add_cost 0; t 1; pickc 2; settle",
            "zone 1=G1; zone 2=G0",
        ),
        (
            "force of will pays 1 life, exiles a blue card from hand and still says and pays thorn tax",
            &[FORCE, THORN],
            "any; seed=59; 0H Force of Will; 0H Lightning Bolt; 0B Mountain; 0H Unsummon; 0B Mountain; 0B Island; 1B Thorn of Amethyst; libs Island*3",
            "play 1 t=p1 pay=2,4 prio; cast 0; chk offer_cost=pay=1; add_cost 0; t s0; pay 5; req; pickc 3; settle",
            "life 0=39; life 1=40; zone 3=E",
        ),
        (
            "gush returns two Islands to hand",
            &[GUSH],
            "any; seed=59; 0H Gush; 0B Island*2; libs Island*3",
            "cast 0; add_cost 0; pickc 1,2; settle",
            "zone 1=H0; zone 2=H0",
        ),
        (
            "a trap costs {U} once an opponent had two creatures enter this turn",
            &[WHIPLASH, ALARM],
            "any; 0H Whiplash Trap; 0B Island; 1H Raise the Alarm; 1B Plains*2",
            "pass; cast 2; pay 3,4; settle; cast 0; add_cost 0; t T0,T1; pay 1; settle",
            "tok 1:Soldier Token=0",
        ),
        (
            "a card another card lets you cast from exile offers its own alternative cost",
            &[BRINGER, SIEGE],
            "any; 0H Outpost Siege; 0B Mountain*4; 0B Plains; 0B Island; 0B Swamp; 0B Forest; 0L Bringer of the Black Dawn; 0L Island",
            "cast 0; pay 1..=4; choice; inst 0; settle; to_turn 0; to_main 0; chk zone 9=E; cast 9; add_cost 0; req; chk cost=0+W,U,B,R,G; pay 1,5,6,7,8; settle",
            "zone 9=B",
        ),
        (
            "{2} more casts a creature on another player's turn",
            &[HARBINGER],
            "any; 0H Harbinger of the Tides; 0B Island*4; 1B Grizzly Bears",
            "cast 0; req; chk cost=0+U,U; cancel; to_turn 1; atk 5->0; pass 3; cast 0; req; chk cost=2+U,U; pay 1..=4; to_choice; t 5; to_choice; opt y; settle",
            "zone 0=B; zone 5=H1",
        ),
        (
            "tapping three creatures with flying casts a sorcery on another player's turn",
            &[SCOURING],
            "any; 0H Tegwyll's Scouring; 0B Swamp*6; 0B Storm Crow*3; 0B Grizzly Bears",
            "to_turn 1; pass 3; cast 0; req; chk cost=4+B,B; pay 1..=6; chk offer_objs=7,8,9; pickc 7,8,9; settle",
            "zone 10=G0; tok 0:Faerie Rogue Token=3",
        ),
    ]);
}
