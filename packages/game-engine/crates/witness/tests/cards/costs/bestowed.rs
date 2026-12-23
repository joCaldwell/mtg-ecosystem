//! CR 702.103: a card cast for its bestow cost is an Aura until it is attached to nothing.
use super::*;

const SATYR: &str = record!("aedcd2fb-813a-4915-b7b9-ac7479863462");
const NIGHTHOWLER: &str = record!("57b3f7fc-1812-4134-a645-6cef48a8aa71");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
const GOLEM: &str = record!("b5cd9c55-34ad-4e1f-92b2-527c9babc4d4");
const REALMWALKER: &str = record!("b81eaa2f-0554-41c6-bdf6-d1cb73b8f56f");
const DANITHA: &str = record!("971b30a8-4ab4-4e96-9d50-597da4d52994");

#[test]
fn a_bestowed_card_is_an_aura_until_it_is_attached_to_nothing() {
    run_cases(&[
        (
            "it enters attached and stays as a creature when its host dies",
            &[SATYR, MURDER],
            "any; 0H Boon Satyr; 0B Grizzly Bears; 0H Murder; 0B Forest*5; 0B Swamp*3",
            "cast 0; add_cost bestow; t 1; req; chk cost=3+G,G; restore; pay 3..=7; settle_stack; chk attach 0=1; chk pt 1=6/4; chk kind 0=enchantment; chk subtypes 0=Aura; chk no_pt 0=y; recover; cast 2; t 1; pay 8..=10; settle_stack; recover",
            "zone 1=G0; zone 0=B; attach 0=-; pt 0=4/2; has_type 0=creature; subtypes 0=Satyr",
        ),
        (
            "its target dies first: it enters as a creature",
            &[SATYR, MURDER],
            "any; 0H Boon Satyr; 0B Grizzly Bears; 0H Murder; 0B Forest*5; 0B Swamp*3",
            "cast 0; add_cost bestow; t 1; pay 3..=7; cast 2; t 1; pay 8..=10; settle_stack; recover",
            "zone 1=G0; zone 0=B; attach 0=-; pt 0=4/2; has_type 0=creature",
        ),
        (
            "creature spells are forbidden: only the Aura can be cast",
            &[SATYR, GOLEM],
            "any; 0H Boon Satyr; 0B Steel Golem; 0B Forest*5",
            "cast 0; t 1; req; chk cost=3+G,G; recover; pay 2..=6; settle",
            "attach 0=1; pt 1=7/6",
        ),
        (
            "only creature spells may be cast from the library: only the creature can be",
            &[SATYR, REALMWALKER],
            "any; 0H Realmwalker; 0L Boon Satyr; 0L Island; 0B Forest*8",
            "play 0 pay=3..=5 prio; choice; ctype Satyr; settle; cast 1; req; chk cost=1+G,G; recover; pay 6..=8; settle",
            "zone 1=B; attach 1=-; pt 1=4/2",
        ),
        (
            "only Aura spells may be cast from the graveyard: only the Aura can be",
            &[SATYR, DANITHA],
            "any; 0G Boon Satyr; 0B Danitha, New Benalia's Light; 0B Forest*5",
            "cast_grant 0@1; t 1; pay 2..=6; settle",
            "attach 0=1",
        ),
        (
            "bestowed, it gives the enchanted creature its count; cast normally, it counts for itself",
            &[NIGHTHOWLER],
            "any; 0H Nighthowler*2; 0B Grizzly Bears; 0G Grizzly Bears; 1G Grizzly Bears; 0B Swamp*7",
            "cast 0; add_cost bestow; t 2; pay 5..=8; settle; chk pt 2=4/4; cast 1; add_cost -; pay 9..=11; settle",
            "attach 0=2; pt 2=4/4; pt 1=2/2",
        ),
    ]);
}
