//! CR 118.11, 122.6, 601.2b/h, 602.2b, 614.16, 616.1, 701.68: counter placement costs & replacements.
use super::*;

const DRUID: &str = record!("cb814e16-acf7-41d5-a357-1323dcc369f3");
const QUILL: &str = record!("79cf9c52-56e0-4237-a595-ec07824e5eed");
const STRIKE: &str = record!("5ea1d89c-8650-4373-9835-e369587020ef");
const HEX: &str = record!("eda16b31-33db-4ad2-901a-80fbe6273733");
const VIZIER: &str = record!("79770e65-740a-44c7-bea2-a24e6a722c22");
const SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");

#[test]
fn counter_cost_replacements_and_reversal() {
    run_cases(&[
        (
            "devoted druid + vizier replaces -1/-1 counter cost to 0 and untaps",
            &[DRUID, VIZIER],
            "any; profile=r4-cost-witness; unstarted; 0B Devoted Druid; 0B Vizier of Remedies*2; libs Forest*2",
            "mana 0; req; chk tap 0=y; act 0; req; settle",
            "zone 0=B; tap 0=n; ctr 0:-1=0",
        ),
        (
            "bloodletter quill orders blood counter cost and removes it",
            &[QUILL],
            "any; profile=r4-cost-witness; unstarted; 0B Bloodletter Quill; 0B Island; 0B Swamp; 0B Island; 0B Swamp; libs Forest*2",
            "act 0; pay 1,2; req; chk reason=0:OrderCosts; pick 0; req; settle; chk life 0=39; chk hand 0=1; chk ctr 0:blood=1; act 0.1; pay 3,4; settle",
            "ctr 0:blood=0",
        ),
        (
            "requiting hex still counts cost as paid when vizier reduces counter placement to 0",
            &[HEX, VIZIER],
            "any; profile=r4-cost-witness; unstarted; 0H Requiting Hex; 0B Swamp; 0B Vizier of Remedies; 1B Grizzly Bears; libs Forest*2",
            "cast 0; add_cost 0; t 3; pay 1; req; chk reason=0:ChosenObjectCost; recover; pickc 2; settle",
            "life 0=42; zone 3=G1; ctr 2:-1=0",
        ),
        (
            "pyrrhic strike blight cost with doubling season and vizier destroys both modes",
            &[STRIKE, VIZIER, SEASON],
            "any; 0H Pyrrhic Strike; 0B Plains; 0B Forest*2; 0B Colossal Dreadmaw; 1B Sol Ring; 0B Doubling Season; 0B Vizier of Remedies; libs Forest*2",
            "cast 0; add_cost 0; t 5 | 4; pay 1..=3; req; pickc 4; req; chk ctr 4:-1=2; settle",
            "zone 5=G1; zone 4=G0",
        ),
        (
            "losing last counter-cost recipient reverses cast and untaps mana",
            &[STRIKE],
            "any; profile=r4-cost-witness; unstarted; 0H Pyrrhic Strike; 0B Plains; 0B Forest*2; 1B Colossal Dreadmaw; 1B Sol Ring; 2>0B Llanowar Elves; libs Forest*2",
            "cast 0; add_cost 0; t 5 | 4; pay 1..=3; req; chk reason=0:ChosenObjectCost; chk offer_objs=6; concede 2; req; recover",
            "reason=0:Priority; zone 0=H0; stack=0; mana 0=-; tap 1=n; tap 2=n; tap 3=n",
        ),
    ]);
}
