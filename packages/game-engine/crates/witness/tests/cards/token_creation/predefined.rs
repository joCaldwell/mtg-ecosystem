//! Predefined & recipe tokens: Blood, Food, Doubling Season, named recipe, quoted mana, Powerstone, and X/X LKI.
//! CR 111.3-4, 111.10a-c/f/g/h, 601.2h, 605.1a, 608.2h, 614.6.
use super::*;
use mtg_witness::run_cases;

const FOUNTAIN: &str = record!("abfa5753-8c02-4e2f-8f98-b0636907293a");
const COOKBOOK: &str = record!("37d5c720-d090-44bc-91df-0a7bab79a03e");
const DOUBLE: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const RIP: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const KHER_KEEP: &str = record!("79638767-fbc7-451a-b29f-d93f2ac6f102");
const AWAKENING_ZONE: &str = record!("f955bc96-d602-4142-a9a2-87009cc7028c");
const ARGOTHIAN_OPPORTUNIST: &str = record!("cc9d3868-9814-4506-80b3-660bc462ff98");
const FLESH_CARVER: &str = record!("8fcaaf1c-c99b-4f28-bf95-7115a11e803d");

#[test]
fn predefined_and_recipe_tokens() {
    run_cases(&[
        (
            "blood token activates with discard under Rest in Peace and draws",
            &[FOUNTAIN, RIP],
            "any; 0H Blood Fountain; 0B Swamp; 0B Island; 1B Rest in Peace; 0H Grizzly Bears; libs Island*6",
            "play 0 pay=1 check; act T0; pay 2; req; pickc 4; req; pick 0; req; chk zone 4=E; settle; recover",
            "tok 0=0; hand 0=1",
        ),
        (
            "doubling season doubles only its controller's blood tokens",
            &[FOUNTAIN, DOUBLE],
            "any; 0H Blood Fountain; 0B Doubling Season; 0B Swamp; 1H Blood Fountain; 1B Swamp; libs Island*6",
            "play 0 pay=2 check; chk tok 0:Blood Token=2; chk tok 1:Blood Token=0; to_main 1; play 3 pay=4 check",
            "tok 0:Blood Token=2; tok 1:Blood Token=1",
        ),
        (
            "cookbook creates food token that sacrifices for 3 life",
            &[COOKBOOK],
            "any; 0B The Underworld Cookbook; 0H Grizzly Bears; 0B Island*2; libs Island*6",
            "act 0; pickc 1; settle; chk zone 1=G0; chk tok 0:Food Token=1; use T0 pay=2,3 check",
            "life 0=43; tok 0=0",
        ),
        (
            "flesh carver X/X horror token reads dead source's pumped power once",
            &[FLESH_CARVER],
            "0B Flesh Carver; 0H Giant Growth; 0H Murder; 0B Forest; 0B Swamp*3",
            "play 1 t=0 pay=3; play 2 t=0 pay=4,5,6; settle; restore",
            "tok 0:Horror Token=1; pt T0=5/5",
        ),
        (
            "named recipe token keeps its printed name",
            &[KHER_KEEP],
            "any; 0B Kher Keep; 0B Mountain*2",
            "use 0 pay=1,2",
            "tok 0:Kobolds of Kher Keep=1",
        ),
        (
            "eldrazi spawn token uses its quoted mana ability without the stack",
            &[AWAKENING_ZONE],
            "1B Awakening Zone; libs Island*6",
            "to_choice; opt y; settle; mana T0; req",
            "tok 1=0; mana 1=C:1",
        ),
        (
            "powerstone token enters tapped",
            &[ARGOTHIAN_OPPORTUNIST],
            "0H Argothian Opportunist; 0B Forest*3",
            "play 0 pay=1,2,3; settle",
            "tok 0:Powerstone Token=1; tap T0=y",
        ),
    ]);
}

/// CR 701.71a, 306.5b-c, 606.3, 704.5i: the token has no loyalty of its own,
/// and is a planeswalker like any other once it has counters.
#[test]
fn an_empowered_jace() {
    const OCULUS: &str = record!("aa9547b3-e4e4-4557-9dd1-3aa9a7cb9937");
    run_cases(&[
        (
            "its loyalty abilities work once a turn, and a save keeps it",
            &[OCULUS],
            "any; 0H Mindseeker Oculus; 0B Island*3; libs Island*9",
            "play 0 pay=1..=3 check; chk tok 0:Jace Token=1; chk ctr T0:loyalty=4; use T0.1 check; restore; chk hand 0=1; chk ctr T0:loyalty=1; chk can_act T0.0=n; to_main 1; to_main 0; chk can_act T0.1=n; act T0.0; to_choice; pick 0; settle",
            "tok 0=0; gy 0=1",
        ),
        (
            "a Jace card is no token, and the next time adds to the one there",
            &[OCULUS, super::super::planeswalker::JACE],
            "any; 0H Mindseeker Oculus*2; 0B Jace Beleren; 0B Island*6; libs Island*9",
            "play 0 pay=3..=5 check; play 1 pay=6..=8 check",
            "tok 0=1; ctr T0:loyalty=8; ctr 2:loyalty=3",
        ),
        (
            "of two made at once, the one not chosen has no loyalty",
            &[OCULUS, record!("84dc94b2-95fb-4d53-aaa2-191cb645639f")],
            "any; 0H Mindseeker Oculus; 0B Parallel Lives; 0B Island*3; libs Island*9",
            "play 0 pay=2..=4 prio; to_choice; pick 0; settle",
            "tok 0=1; ctr T0:loyalty=4",
        ),
        (
            "empowered by zero",
            &[record!("d0372cde-bf30-4a1b-93bb-9ff4ac1c116d")],
            "any; 0H Overwrite the Multiverse; 0B Swamp*6",
            "play 0 pay=1..=6 check",
            "tok 0=0; zone 0=G0",
        ),
        (
            "CR 113.10a: a loyalty ability it is given is one more to choose from",
            &[record!("68d3f547-674a-4d8a-b02f-01bc2f161916")],
            "any; 0H Way of the Pyromancer; 0B Mountain*2; libs Island*9",
            "play 0 pay=1,2 check; act_grant T0; restore; settle_stack; chk can_act T0.0=n",
            "ctr T0:loyalty=3; mana 0=R:1",
        ),
    ]);
}
