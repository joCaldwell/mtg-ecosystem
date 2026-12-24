//! "Until end of turn, you don't lose this mana as steps and phases end":
//! Savage Ventmaw and Sakura-Tribe Springcaller. CR 106.4, 500.5, 514.2.
use super::*;
use mtg_witness::run;

const SAVAGE_VENTMAW: &str = record!("f743d85f-754e-4e70-9907-af54acb9e8d4");
const SPRINGCALLER: &str = record!("675a0eff-4da0-45cd-9371-fca96c313f4c");

/// Kept mana survives combat into the second main phase and pays there; as
/// upkeep ends only the kept units stay, and an unspent kept unit empties
/// as the cleanup step ends.
#[test]
fn kept_mana_survives_steps_until_cleanup() {
    run(
        &[SAVAGE_VENTMAW],
        "0B Savage Ventmaw; 0H Colossal Dreadmaw",
        "atk 0->1; to Main2; chk mana 0=R:3,G:3; play 1",
        "zone 1=B; mana 0=-",
    );
    run(
        &[SPRINGCALLER],
        "0B Sakura-Tribe Springcaller*2; 0B Forest; 0H Llanowar Elves",
        "to_turn 0; chk step=Upkeep; mana 2; req; chk mana 0=G:3; to Draw; chk mana 0=G:2; \
         to_main 0; play 3; chk mana 0=G:1; to_turn 1",
        "zone 3=B; mana 0=-",
    );
}

/// CR 601.2h, 734.1: a Forest's green pays before the kept green, and a
/// cancelled cast takes back the Forest's, so the kept mana is still there in
/// the end step.
#[test]
fn kept_mana_is_spent_last_and_outlasts_a_cancelled_cast() {
    for pay in ["finish; settle_stack", "cancel"] {
        run(
            &[SAVAGE_VENTMAW],
            "0B Savage Ventmaw; 0B Forest; 0H Llanowar Elves",
            &format!("atk 0->1; to Main2; cast 2; mana 1; req; chk mana 0=R:3,G:4; {pay}; to End"),
            "mana 0=R:3,G:3",
        );
    }
}
