//! CR 702.103: a card cast for its bestow cost is an Aura until it is attached to nothing.
use super::*;

const SATYR: &str = record!("aedcd2fb-813a-4915-b7b9-ac7479863462");
const NIGHTHOWLER: &str = record!("57b3f7fc-1812-4134-a645-6cef48a8aa71");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
const GOLEM: &str = record!("b5cd9c55-34ad-4e1f-92b2-527c9babc4d4");
const REALMWALKER: &str = record!("b81eaa2f-0554-41c6-bdf6-d1cb73b8f56f");
const DANITHA: &str = record!("971b30a8-4ab4-4e96-9d50-597da4d52994");
const THALIA: &str = record!("9b7f1d05-707c-4ed3-9f0e-8ced1232c2ee");
const GORECLAW: &str = record!("befb211f-37ca-4083-98d4-9ff1f28be3f2");
const APOSTLE: &str = record!("8a446307-d9ff-4854-90e6-9cdff5b77aa6");
const BILEPIPER: &str = record!("6bd38092-7788-4bb6-9447-16c56e11e603");
const PIKER: &str = record!("50608184-90d3-43d2-a221-deb186c78323");
const SCHEMES: &str = record!("854cac11-9a22-4dea-8c1b-c49a4858a754");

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

/// CR 601.2f, 611.2f, 702.103b: it is an Aura spell as it is put on the stack,
/// for its price and for all it is given.
#[test]
fn a_card_cast_bestowed_is_no_creature_spell() {
    run_cases(&[
        (
            "a tax on noncreature spells",
            &[SATYR, THALIA],
            "any; 0H Boon Satyr; 0B Thalia, Guardian of Thraben; 0B Forest*6",
            "cast 0; add_cost bestow; t 1; req; chk cost=4+G,G; recover; pay 2..=7; settle",
            "attach 0=1; pt 1=6/3",
        ),
        (
            "a discount for creature spells",
            &[SATYR, GORECLAW],
            "any; 0H Boon Satyr; 0B Goreclaw, Terror of Qal Sisma; 0B Forest*5",
            "cast 0; add_cost bestow; t 1; req; chk cost=3+G,G; recover; pay 2..=6; settle",
            "attach 0=1; pt 1=8/5",
        ),
        (
            "the next noncreature spell has cascade: the Aura, also after a cancelled cast, and no later one",
            &[SATYR, APOSTLE],
            "any; 0B Dark Apostle; 0H Boon Satyr; 0H Lightning Bolt; 0B Forest*5; 0B Mountain*4; 0L Grizzly Bears; libs Forest*6",
            "act 0; pay 8..=10; settle; cast 1; add_cost bestow; t 0; cancel; cast 1; add_cost bestow; t 0; pay 3..=7; chk stack=2; recover; \
             choice; pick 1; settle; chk zone 12=B; cast 2; t p1; pay 11; chk stack=1; settle",
            "attach 1=0; life 1=37",
        ),
        (
            "the next creature spell has cascade: not the Aura, but the creature after it",
            &[SATYR, BILEPIPER, PIKER],
            "any; 0B Sloppity Bilepiper; 0H Boon Satyr; 0H Goblin Piker; 0B Grizzly Bears*2; 0B Forest*7; 0B Mountain*4; 0L Lightning Bolt; libs Forest*6",
            "act 0; pay 12,13; pickc 3; settle; cast 1; add_cost bestow; t 4; pay 5..=9; chk stack=1; recover; settle; \
             cast 2; pay 14,15; chk stack=2",
            "attach 1=4",
        ),
        (
            "conspire for noncreature spells goes with bestow alone",
            &[SATYR, SCHEMES],
            "any; 0H Boon Satyr; 0B Raiding Schemes; 0B Grizzly Bears*2; 0B Forest*8",
            "cast 0; chk offer_count=2; add_cost bestow,conspire; t 2; pay 4..=8; pickc 2,3; recover; pass 4; pick -; settle; recover",
            "attach 0=2; tap 3=y; pt 2=10/6",
        ),
    ]);

    // Conspire without bestow isn't an answer, and the creature is given none.
    let mut g = mtg_witness::setup(
        &[SATYR, SCHEMES],
        "any; 0H Boon Satyr; 0B Raiding Schemes; 0B Grizzly Bears*2; 0B Forest*8",
    );
    mtg_witness::exec(&mut g, "cast 0");
    let asked = Driver::request(&mut g, 512);
    let at = |wanted: &str| {
        let mut rows = asked.candidates.iter();
        let row = rows.position(|c| {
            matches!(c, Candidate::CastOption { label, .. } if label.to_lowercase().starts_with(wanted))
        });
        row.unwrap() as u32
    };
    let fits = |picks: Vec<u32>| {
        asked
            .shape
            .check(&Answer::Pick { picks: vec![picks] })
            .is_ok()
    };
    assert!(fits(vec![]) && fits(vec![at("bestow")]) && !fits(vec![at("conspire")]));
}
