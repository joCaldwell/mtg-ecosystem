//! Equipment entry tokens, split second, and outlast (CR 701.3, 702.61/92/107/163/182).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, setup};

const HUSK: &str = record!("5cfdfcac-57fb-4507-a97a-cccbac2d1327");
const BATTERFIST: &str = record!("93c2b91d-7d4e-483c-a11f-4a525f881503");
const BOW: &str = record!("4aceb786-960d-4719-9de8-79dffd491a51");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const SHOCK: &str = record!("7b139231-dcd2-4b03-bcf2-fcb040617b69");
const PATROL: &str = record!("b101943b-23f1-450f-a722-13761dc33419");
const FALCONER: &str = record!("8b972819-507a-40a9-ab1f-1a674ea56083");

#[test]
fn equipment_creates_and_attaches_before_state_based_actions() {
    for (raw, board, script, token) in [
        (
            HUSK,
            "0H Flayer Husk; 0B Plains",
            "play 0 pay=1 check",
            "Phyrexian,Germ; pt T0=1/1",
        ),
        (
            BATTERFIST,
            "0H Barbed Batterfist; 0B Mountain*2",
            "play 0 pay=1,2 check",
            "Rebel; pt T0=3/1",
        ),
        (
            BOW,
            "0H Bard's Bow; 0B Forest*3",
            "play 0 pay=1,2,3 check",
            "Hero,Bard; pt T0=3/3",
        ),
    ] {
        let want = format!("tok 0=1; attach 0=T0; subtypes T0={token}");
        run(&[raw], &format!("any; {board}"), script, &want);
    }
}

#[test]
fn split_second_stops_casting_and_nonmana_abilities_beneath_a_trigger() {
    let mut g = setup(
        &[SHOCK, GUTTERSNIPE, GREED, THINK_TWICE],
        "any; 0H Sudden Shock; 0H Lightning Bolt; 0B Guttersnipe; 0B Greed; 0B Mountain*2; 0B Swamp; 0G Think Twice; 0G Grizzly Bears",
    );
    check(&g, "can_cast 1=y; can_act 3=y");
    exec(&mut g, "play 0 t=p1 pay=4,5 prio; recover");
    check(
        &g,
        "stack=2; can_cast 1=n; can_act 3=n; can_mana 6=y; stopped 0=1,7/3",
    );
    exec(&mut g, "settle");
    check(&g, "life 1=36; can_cast 1=y; can_act 3=y");
}

#[test]
fn outlast_counter_enables_the_falconers_flying_grant() {
    let mut g = setup(
        &[FALCONER, PATROL],
        "any; 0B Salt Road Patrol; 0B Abzan Falconer; 0B Plains*2",
    );
    check(&g, "no_kw 0=flying");
    exec(&mut g, "use 0 pay=2,3 check");
    check(&g, "has_kw 0=flying");
}
