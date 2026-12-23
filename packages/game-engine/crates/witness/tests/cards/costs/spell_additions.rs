//! CR 118.8, 601.2b, 601.2f-h: the additional costs a spell's own text prints: a choice between costs, several objects, several costs.
use super::*;
use mtg_witness::run_cases;

const BITTER_TRIUMPH: &str = record!("776341cb-d2ec-423f-9250-92dc8bd8d503");
const MIGRATION: &str = record!("006bbd8b-2007-419d-8b84-9ff73f2f95b7");
const REUNION: &str = record!("0f3c3e5f-6af3-4af2-8703-4ccc8ed8f675");
const DISPOSAL: &str = record!("dcd12cb6-6920-4bff-af73-104ad32f7d59");
const RUINATOR: &str = record!("83734824-1cad-4649-87ae-a5c338771c4c");

#[test]
fn each_required_cost_and_each_branch_is_paid() {
    run_cases(&[
        (
            "a required choice pays life",
            &[BITTER_TRIUMPH],
            "any; 0H Bitter Triumph; 0H Forest; 0B Swamp*2; 1B Grizzly Bears",
            "cast 0; chk reason=0:AdditionalCosts; chk offer_count=2; chk offer_slot 0=1..1; add_cost 1; t 4; pay 2,3; settle",
            "zone 4=G1; zone 1=H0; life 0=37",
        ),
        (
            "the same choice discards a card, never the spell itself",
            &[BITTER_TRIUMPH],
            "any; 0H Bitter Triumph; 0H Forest*2; 0B Swamp*2; 1B Grizzly Bears",
            "cast 0; add_cost 0; t 5; pay 3,4; chk reason=0:ChosenObjectCost; chk no_offer=0; recover; pickc 1; settle",
            "zone 5=G1; zone 1=G0; zone 2=H0; life 0=40",
        ),
        (
            "with nothing to reveal the only branch left is still asked for, and adds its mana",
            &[MIGRATION],
            "any; 0H Thunderherd Migration; 0B Forest*3; libs Forest*4",
            "cast 0; chk reason=0:AdditionalCosts; chk offer_count=1; add_cost 0; pay 1..=3; chk paid=2+G; pass 4; pickc 4; settle",
            "zone 0=G0; zone 4=B",
        ),
        (
            "two cards are discarded together",
            &[REUNION],
            "any; 0H Cathartic Reunion; 0H Forest*3; 0B Mountain*2; libs Forest*4",
            "cast 0; pay 4,5; chk reason=0:ChosenObjectCost; chk offer_slot 0=2..2; pickc 1,2; settle",
            "zone 1=G0; zone 2=G0; zone 3=H0; hand 0=4",
        ),
        (
            "one spell discards a card and sacrifices a creature",
            &[DISPOSAL],
            "any; 0H Ruthless Disposal; 0H Forest; 0B Grizzly Bears; 0B Swamp*5; 1B Grizzly Bears*2",
            "cast 0; t 8,9; pay 3..=7; pickc 1; pickc 2; chk reason=0:OrderCosts; pick 0; settle",
            "zone 1=G0; zone 2=G0; zone 8=G1; zone 9=G1",
        ),
        (
            "a creature card cast from the graveyard isn't one of those it exiles",
            &[RUINATOR],
            "any; 0G Skaab Ruinator; 0G Grizzly Bears*4; 0B Island*3",
            "cast 0; pay 5..=7; chk offer_slot 0=3..3; chk no_offer=0; pickc 1,2,3; settle",
            "zone 0=B; zone 1=E; zone 4=G0",
        ),
        (
            "with too few of them it can't be cast",
            &[RUINATOR],
            "any; 0G Skaab Ruinator; 0G Grizzly Bears*2; 0B Island*3",
            "chk can_cast 0=n",
            "zone 0=G0",
        ),
    ]);
}
