//! CR 118.8, 601.2b, 601.2f-h: the additional costs a spell's own text prints: a choice between costs, several objects, several costs.
use super::*;
use mtg_witness::run_cases;

const BITTER_TRIUMPH: &str = record!("776341cb-d2ec-423f-9250-92dc8bd8d503");
const MIGRATION: &str = record!("006bbd8b-2007-419d-8b84-9ff73f2f95b7");
const REUNION: &str = record!("0f3c3e5f-6af3-4af2-8703-4ccc8ed8f675");
const DISPOSAL: &str = record!("dcd12cb6-6920-4bff-af73-104ad32f7d59");
const MARCH: &str = record!("debc69ea-372a-4720-838a-16856cd50b07");
const DREAMS: &str = record!("18994c4c-9b5d-4b58-a5c3-646fbc92f9c7");
const METEOR_STORM: &str = record!("03f96c23-de0b-4b85-81f8-febc850aa621");
const SLATE: &str = record!("a07483b4-c04f-42a4-b979-8b77c11fa8f5");
const SPITE: &str = record!("7d69be1e-701a-4bcb-a83e-38b4174f7828");
const ANHELO: &str = record!("d3c3f293-6790-4dce-900a-8af0464c2572");
const MASTER_THIEF: &str = record!("a32b8502-7427-48a5-a880-14516ff2fe77");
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
        (
            "any number of cards are picked first, and each takes {2} off the price",
            &[MARCH, TWINCAST],
            "any; 0H March of Swirling Mist; 0H Twincast*3; 0H Forest; 0B Island; 1B Grizzly Bears*2",
            "cast 0; add_cost 0; recover; chk offer_count=3; chk offer_slot 0=1..3; pickc 1,2; recover; x 4; t 6,7; chk zone 1=H0; chk seen 1,0=0; pay 5; chk paid=0+U; settle",
            "zone 1=E; zone 2=E; zone 3=H0; phased 6=y; phased 7=y",
        ),
        (
            "cards discarded at random go last, and nobody picks them",
            &[DREAMS],
            "any; 0H Devastating Dreams; 0H Forest*3; 0B Mountain*3; 1B Forest*3; 1B Grizzly Bears",
            "cast 0; x 2; pay 4,5; chk hand 0=1; pass 4; pickc 4,5; pickc 7,8; settle",
            "hand 0=1; zone 10=G1",
        ),
        (
            "an ability discards two cards at random",
            &[METEOR_STORM],
            "any; 0B Meteor Storm; 0H Island*3; 0B Mountain*2; 0B Forest*2",
            "act 0; t p1; pay 4..=7; settle",
            "hand 0=1; life 1=36",
        ),
        (
            "a whole hand is discarded, and nobody is asked which cards",
            &[SLATE],
            "any; 0B Slate of Ancestry; 0B Grizzly Bears*2; 0B Forest*4; 0H Island*2; libs Forest*4",
            "act 0; pay 3..=6; chk stack=1; chk hand 0=0; settle",
            "zone 7=G0; zone 8=G0; hand 0=2",
        ),
        (
            "an empty hand still pays that",
            &[SLATE],
            "any; 0B Slate of Ancestry; 0B Grizzly Bears*2; 0B Forest*4; libs Forest*4",
            "act 0; pay 3..=6; settle",
            "tap 0=y; hand 0=2",
        ),
        (
            "all permanents are those casualty left, less what a leaving player owned",
            &[SPITE, ANHELO],
            "any; 0H Kaervek's Spite; 0H Forest; 0B Anhelo, the Painter; 0B Grizzly Bears; 2>0B Grizzly Bears; 0B Swamp*3",
            "cast 0; add_cost 0; t p1; pay 5..=7; pickc 3; chk reason=0:OrderCosts; concede 2; req; recover; pick 0; settle",
            "life 1=35; zone 1=G0; zone 2=G0; zone 3=G0; zone 5=G0",
        ),
        (
            "a permanent casualty hands back is no longer among them",
            &[SPITE, ANHELO, MASTER_THIEF],
            "any; 0H Kaervek's Spite; 0H Forest; 0B Anhelo, the Painter; 0H Master Thief; 0B Island*4; 0B Swamp*3; 1B Sol Ring; 0B Grizzly Bears",
            "cast 3; pay 4..=7; to_choice; t 11; settle_stack; chk ctrl 11=0; cast 0; add_cost 0; t p1; pay 8..=10; pickc 3; chk reason=0:OrderCosts; recover; pick 0; settle",
            "life 1=35; zone 1=G0; zone 2=G0; zone 3=G0; zone 11=B; ctrl 11=1; zone 12=G0",
        ),
    ]);
}
