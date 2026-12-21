//! CR 118.9, 119.4, 601.2b/h, 903.3d: printed alternative costs, locked conditions, and taxes.
use super::*;

const FIERCE: &str = record!("d09c9cba-fdd2-479b-ad5d-d05181c3e3f9");
const THORN: &str = record!("0c6c5336-9233-4ab1-9d55-79f20be7ea57");
const SNUFF_OUT: &str = record!("324824cb-f938-401c-b9b5-d8908b431ef0");
const FLARE: &str = record!("1766f1f4-0924-4436-8379-94030adcccc5");
const ABOLISH: &str = record!("d6d7faa8-ecc9-408b-9c46-a0f62c74f567");
const FORCE: &str = record!("956381ba-6d37-4a8a-846c-bad79222dbee");
const GUSH: &str = record!("16d8ee99-8ec8-429f-9ba7-818a74b6f910");

#[test]
fn commander_and_printed_alternative_costs_with_conditions_and_taxes() {
    let key = mtg_contracts::PRINTED_ALTERNATIVE_COST;
    run_cases(&[
        (
            "fierce guardianship is free with controlled commander and still pays thorn tax",
            &[FIERCE, THORN],
            "any; seed=59; 0H Fierce Guardianship; 0H Lightning Bolt; 0B Mountain*2; 0B Island; 0B! Isamaru, Hound of Konda; 1B Thorn of Amethyst; libs Island*3",
            &format!(
                "play 1 t=p1 pay=2,3 prio; cast 0; add_cost {key}; t s0; pay 4; restore; settle"
            ),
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
            &format!("cast 0; add_cost {key}; t 1; restore; settle"),
            "zone 1=G1; life 0=36",
        ),
        (
            "flare of cultivation sacrifices a green creature",
            &[FLARE],
            "any; seed=59; 0H Flare of Cultivation; 0B Grizzly Bears; libs Island*3",
            &format!("cast 0; add_cost {key}; pickc 1; req; choice; pick -; settle"),
            "zone 1=G0",
        ),
        (
            "abolish discards a Plains",
            &[ABOLISH],
            "any; seed=59; 0H Abolish; 1B Sol Ring; 0H Plains; libs Island*3",
            &format!("cast 0; add_cost {key}; t 1; pickc 2; settle"),
            "zone 1=G1; zone 2=G0",
        ),
        (
            "force of will pays 1 life and exiles a blue card from hand",
            &[FORCE],
            "any; seed=59; 0H Force of Will; 0H Lightning Bolt; 0B Mountain; 0H Unsummon; libs Island*3",
            &format!("play 1 t=p1 pay=2 prio; cast 0; add_cost {key}; t s0; req; pickc 3; settle"),
            "life 0=39; life 1=40; zone 3=E",
        ),
        (
            "gush returns two Islands to hand",
            &[GUSH],
            "any; seed=59; 0H Gush; 0B Island*2; libs Island*3",
            &format!("cast 0; add_cost {key}; pickc 1,2; settle"),
            "zone 1=H0; zone 2=H0",
        ),
    ]);
}
