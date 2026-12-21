//! "Activate only if" conditions (turn history, shared names, delirium, formidable, limits) and mana-sacrifice reversal.
//! CR 102.2-3, 103.4, 111.2, 201.2, 205.2a, 208.1, 302.6, 400.7, 500, 601.2i, 602.5, 605.3a-b, 700.4, 734.1.
use super::*;
use mtg_witness::{check, exec, run_cases, setup};

const IDOL: &str = record!("c232d974-9c65-4bce-b045-e5a7cc0c62e0");
const ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const PRIEST: &str = record!("c6064c08-e4e0-49f4-9f0b-55cdecf443af");
const ATLAS: &str = record!("cb923c4d-1d2e-4039-90bb-72d1981b9738");
const STALLION: &str = record!("0dc6a90e-c517-445e-9a93-29b3119fb4dc");
const PIT_IMP: &str = record!("3decbc45-3e79-455f-9d62-878ee31b458d");
const BEAR: &str = record!("2f6f49a4-f2ea-4147-a6d3-69cf875c302e");
const WILD_CANTOR: &str = record!("24472823-d33c-4d96-add1-233116f6f4f7");
const OVERSEER: &str = record!("c1f085ce-5b52-45b3-aef0-f77f36b3da36");

#[test]
fn activation_conditions_limits_and_mana_sacrifice_reversal() {
    run_cases(&[
        (
            "idol of oblivion checks token creation this turn",
            &[IDOL, ALARM],
            "any; profile=r4-cost-witness; 0B Idol of Oblivion; 0H Raise the Alarm; 0B Plains; 0B Sol Ring; libs Forest*3",
            "chk can_act 0=n; play 1 pay=2,3 check; chk can_act 0=y; act 0; req; restore; settle",
            "hand 0=1",
        ),
        (
            "skirsdag high priest morbid reads any creature dying",
            &[PRIEST],
            "profile=r4-cost-witness; unstarted; 0B Skirsdag High Priest; 0B Grizzly Bears*2; 1B Grizzly Bears; 0H Lightning Bolt; 0B Mountain; empty",
            "chk can_act 0=n; play 4 t=3 pay=5 check",
            "can_act 0=y",
        ),
        (
            "endless atlas checks three lands with the same name",
            &[ATLAS],
            "0B Endless Atlas; 0B Forest*3; 0B Sol Ring; libs Forest*3",
            "chk can_act 0=y; act 0; pay 4; restore; settle",
            "hand 0=1",
        ),
        (
            "stallion of ashmouth delirium requires four card types in graveyard",
            &[STALLION],
            "0B Stallion of Ashmouth; 0B Swamp; 0B Forest; 0G Forest; 0G Lightning Bolt; 0G Grizzly Bears; 0G Sol Ring; empty",
            "chk can_act 0=y; act 0; pay 1,2; restore; settle",
            "pt 0=4/4",
        ),
        (
            "dragon-scarred bear formidable checks total power >= 8",
            &[BEAR],
            "0B Dragon-Scarred Bear; 0B Forest*2; 0B Grizzly Bears*2; 0B Colossal Dreadmaw; empty",
            "chk can_act 0=y; act 0; pay 1,2; restore; settle",
            "zone 0=B",
        ),
        (
            "pit imp per-turn activation limit resets across zone change",
            &[PIT_IMP],
            "profile=r4-cost-witness; unstarted; 0B Pit Imp; 0B Swamp*4; 0H Unsummon; 0B Island; empty",
            "chk can_act 0=y; use 0 pay=1 check; chk can_act 0=y; use 0 pay=2 check; chk can_act 0=n; chk pt 0=2/1; play 5 t=0 pay=6 check; cast 0; pay 3; settle",
            "can_act 0=y",
        ),
    ]);

    // Wild Cantor: sacrifice death + pending Overseer trigger survive only on completed payment.
    for complete in [false, true] {
        let mut g = setup(
            &[WILD_CANTOR, OVERSEER],
            "any; profile=r4-cost-witness; unstarted; 0H Wild Cantor; 0B Forest; 0H Murder; 1B Grizzly Bears; 1B Overseer of the Damned; 0B Swamp; 0B Island; libs Island*4",
        );
        exec(
            &mut g,
            "cast 0; chk reason=0:ManaCostChoices; hyb G; pay 1; settle",
        );
        let hist = g.state.rules.history.clone();
        exec(
            &mut g,
            "cast 2; t 3; mana 0; req; chk reason=ManaColor; chk zone 0=G0; recover; col B; req",
        );
        exec(
            &mut g,
            if complete {
                "recover; pay 5,6; settle"
            } else {
                "recover; pay -; settle"
            },
        );
        if complete {
            check(&g, "zone 0=G0; tok 1=1");
        } else {
            check(&g, "zone 0=B; mana 0=-; tok 1=0");
            assert_eq!(g.state.rules.history, hist);
        }
    }
}
