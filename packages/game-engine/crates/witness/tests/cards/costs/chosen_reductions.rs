//! CR 107.3a-b, 107.4e, 601.2b, 601.2f-h, 702.119, 702.180: alternative costs with X, hybrid symbols and an amount the paid creature sets.
use super::*;

const DEEP_FIEND: &str = record!("4eafe717-4ba4-4901-8c67-11757230eb54");
const ELVES: &str = record!("68954295-54e3-4303-a6bc-fc4547a4e3a3");
const CANTOR: &str = record!("24472823-d33c-4d96-add1-233116f6f4f7");
const RIDE: &str = record!("61978202-538b-4f92-acfc-e95f4a6ce466");
const FESTIVAL: &str = record!("4dabba8c-0490-41ec-a03e-f7d0c9f0edb6");
const THORN: &str = record!("0c6c5336-9233-4ab1-9d55-79f20be7ea57");
const SCULPTOR: &str = record!("96b87445-6362-4a17-91b2-cbf203fd03fd");
const TITANS: &str = record!("55e564b4-7c08-4109-bd67-da5f31fe002e");
const KAINE: &str = record!("4ec8a5ea-b750-4711-8843-2bc98f4ce060");
const COOKBOOK: &str = record!("37d5c720-d090-44bc-91df-0a7bab79a03e");

#[test]
fn the_paid_creature_and_the_announced_symbols_set_an_alternative_price() {
    run_cases(&[
        (
            "emerge: the sacrificed creature takes its mana value off, and can be tapped for mana first",
            &[DEEP_FIEND, ELVES],
            "any; 0H Elder Deep-Fiend; 0B Llanowar Elves; 0B Grizzly Bears; 0B Island*5; 1B Mountain*4",
            "cast 0; add_cost emerge; chk offer_objs=1,2; recover; pickc 1; req; chk cost=4+U,U; restore; pay 1,3..=7; choice; t 8,11; settle",
            "zone 0=B; zone 1=G0; zone 2=B; tap 8=y; tap 11=y",
        ),
        (
            "emerge: the picked creature can't be sacrificed for mana first",
            &[DEEP_FIEND, CANTOR],
            "any; 0H Elder Deep-Fiend; 0B Wild Cantor*2; 0B Island*6",
            "cast 0; add_cost emerge; pickc 1; chk can_mana 1=n; chk can_mana 2=y; pay 3..=8; choice; pick -; settle",
            "zone 0=B; zone 1=G0; zone 2=B",
        ),
        (
            "emerge: the picked creature's player leaves before it is paid, and the cast is undone",
            &[DEEP_FIEND],
            "any; 0H Elder Deep-Fiend; 1>0B Grizzly Bears; 0B Island*7",
            "cast 0; add_cost emerge; pickc 1; req; chk cost=3+U,U; concede 1; req; chk stack=0; recover",
            "zone 0=H0",
        ),
        (
            "harmonize: the tapped creature takes its power off, and the spell is exiled",
            &[RIDE],
            "any; 0G Wild Ride; 0B Grizzly Bears; 0B Mountain*3; 0B Storm Crow",
            "cast 0; chk offer_slot 0=0..1; pickc 1; t 5; req; chk cost=2+R; pay 2..=4; chk tap 1=y; settle; recover",
            "zone 0=E; pt 5=4/2",
        ),
        (
            "harmonize: the picked creature's player leaves before the price is set, and it is asked again",
            &[RIDE],
            "any; 0G Wild Ride; 1>0B Grizzly Bears; 0B Mountain*5; 0B Storm Crow",
            "cast 0; pickc 1; req; concede 1; recover; chk offer_objs=7; pick -; t 7; req; chk cost=4+R; pay 2..=6; settle",
            "zone 0=E; tap 7=n; pt 7=4/2",
        ),
        (
            "harmonize: the X of its own price, which an offer keeps beside a tax or what is still taken off it",
            &[
                FESTIVAL,
                THORN,
                SCULPTOR,
                super::super::entry_x::WALKING_BALLISTA,
            ],
            "0G Zenith Festival; 0B Grizzly Bears; 0B Mountain*4; 1B Thorn of Amethyst; 0B Etherium Sculptor; 0H Walking Ballista; libs Mountain*4",
            "chk can_cast 8=Cast Walking Ballista=XX0~1; chk can_cast 0=Harmonize Zenith Festival=X1+R,R=Tap up to one untapped creature; \
             cast 0; pickc 1; x 3; req; chk cost=2+R,R; pay 2..=5; settle",
            "zone 0=E; lib 0=1",
        ),
        (
            "surge: one X where the mana cost has two",
            &[TITANS],
            "any; 0H Fall of the Titans; 0H Lightning Bolt; 0B Mountain*5",
            "play 1 t=p1 pay=2; cast 0; add_cost surge; x 3; t p1; req; chk cost=3+R; pay 3..=6; settle",
            "life 1=34",
        ),
        (
            "mayhem: a hybrid price",
            &[KAINE, COOKBOOK],
            "0H Scarlet Spider, Kaine; 0B The Underworld Cookbook; 0B Swamp",
            "act 1; pickc 0; settle; cast 0; hyb B; pay 2; settle",
            "zone 0=B",
        ),
    ]);
}
