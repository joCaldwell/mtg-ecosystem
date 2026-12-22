//! CR 506.6, 508.1c-d, 508.4, 509.1b-c: combat rules that spells, abilities and printed text make.
use mtg_witness::{record, run, run_cases};

const ACT_OF_HEROISM: &str = record!("25edb501-11b5-4617-8a65-2eb4869cccd5");
const ALLURING_SIREN: &str = record!("5f358544-7319-4f8e-9d60-a410c4feb774");
const BONDED_HORNCREST: &str = record!("bf71c210-8fef-4eda-a943-8c52cbae6159");
const CULLING_MARK: &str = record!("0cb7f468-070a-463c-b00c-16db3421d16a");
const DUCT_CRAWLER: &str = record!("d47a7aa5-3b64-4ff8-bb10-e46a34d1993c");
const DULCET_SIRENS: &str = record!("37c3cd4d-8e9a-46d4-a9c2-55f70a321eb6");
const FIRE_FIEND: &str = record!("61f84dbb-e9bb-45b1-a30e-c631be6ad25c");
const GHIRAPUR_GUIDE: &str = record!("92d5bb7e-08ba-448e-8763-f47c89505e80");
const GINGERBRUTE: &str = record!("10b8d4c7-7553-4d76-b643-d98b80701e13");
const HUNT_DOWN: &str = record!("29b0f3bd-d9bd-4c54-b4c3-9c2e01720e34");
const IRRESISTIBLE_PREY: &str = record!("cb102767-f8d8-4477-9a24-07686870bda7");
const LUMINOUS_GUARDIAN: &str = record!("0d9a31f5-20d0-4266-95ec-38b4fa96b8aa");
const MARBLE_PRIEST: &str = record!("96bcabee-e84e-409f-8439-80f5308d73e9");
const MAXIMUM_CARNAGE: &str = record!("7351fca5-8672-4ba3-a015-bd4b6b289efc");
const ORCISH_CONSCRIPTS: &str = record!("d99e1d08-32ca-49c5-97cc-e064d661202f");
const PLAGON: &str = record!("1c95b7cf-be4d-4961-9073-3e39487492c8");
const RAMPANT_ELEPHANT: &str = record!("aaaaf370-6486-4e17-9a93-92e05ebcf29f");
const RAZORGRASS_SCREEN: &str = record!("1818324c-2738-42e2-a78b-63abf325d8e9");
const RELENTLESS_RAPTOR: &str = record!("4727db28-98e9-453d-90c3-2d51365d32fc");
const SEEKER_OF_SLAANESH: &str = record!("47af21d3-b43f-4101-81cf-ca44db1a2706");
const SNEAKY_HOMUNCULUS: &str = record!("0b76bb3b-1ada-4c78-bd13-3464371d4fa0");
const TAUNTING_ELF: &str = record!("aef07e62-ac7f-4a5b-9732-136052d88a06");
const TROVE_OF_TEMPTATION: &str = record!("f624c0f1-1c09-4b7a-b140-11329f27e3c7");
const WALKING_BULWARK: &str = record!("8ad0d89b-beef-40f7-8ce8-65589e3970be");
const WAR_PRIDE: &str = record!("692fdca7-0eff-4d2d-b744-213b6f6e18fb");

#[test]
fn blocks_that_text_and_spells_require_or_forbid() {
    run_cases(&[
        (
            "each creature that must be blocked has a blocker",
            &[FIRE_FIEND, IRRESISTIBLE_PREY],
            "any; 0B Goblin Fire Fiend; 0B Grizzly Bears; 0H Irresistible Prey; 0B Forest; 1B Grizzly Bears*2; libs Island*8",
            "play 2 t=1 pay=3; atk 0->1,1->1; refuse -; refuse 4->0,5->0; refuse 4->1; blk 4->0,5->1",
            "",
        ),
        (
            "every creature able to block does, one requirement each",
            &[TAUNTING_ELF, MARBLE_PRIEST, RAZORGRASS_SCREEN],
            "any; 0B Taunting Elf; 0B Marble Priest; 0B Grizzly Bears; 1B Grizzly Bears; 1B Razorgrass Screen; libs Island*8",
            "atk 0->1,1->1,2->1; refuse -; refuse 3->2,4->0; refuse 3->0,4->2; blk 3->0,4->1",
            "",
        ),
        (
            "exactly one creature blocks it, and each copy that enters attacking",
            &[WAR_PRIDE],
            "any; 0B Nacatl War-Pride; 1B Grizzly Bears*2; libs Island*8",
            "atk 0->1; to_choice; pickp 1; pickp 1; refuse -; refuse 1->0,2->0; refuse 1->0; blk 1->0,2->T0",
            "",
        ),
        (
            "a creature blocks one named attacker",
            &[RAMPANT_ELEPHANT, HUNT_DOWN],
            "any; 0B Rampant Elephant; 0B Grizzly Bears; 0H Hunt Down; 0B Forest*2; 1B Grizzly Bears*2; libs Island*8",
            "use 0 t=5 pay=3; play 2 t=6,1 pay=4; atk 0->1,1->1; refuse -; refuse 5->1,6->1; refuse 5->0; blk 5->0,6->1",
            "",
        ),
        (
            "an attacker that stayed home requires nothing",
            &[RAMPANT_ELEPHANT, CULLING_MARK],
            "any; 0B Rampant Elephant; 0B Grizzly Bears; 0H Culling Mark; 0B Forest*4; 1B Grizzly Bears*2; libs Island*8",
            "use 0 t=7 pay=3; play 2 t=8 pay=4..=6; atk 1->1; refuse -; refuse 7->1; blk 8->1",
            "",
        ),
        (
            "a creature can't block one named attacker, or any with greater power",
            &[DUCT_CRAWLER, SNEAKY_HOMUNCULUS],
            "any; 0B Duct Crawler; 0B Sneaky Homunculus; 0B Mountain*2; 0B Grizzly Bears; 1B Grizzly Bears; 1B Sneaky Homunculus; libs Island*8",
            "use 0 t=5 pay=2,3; atk 0->1,1->1,4->1; refuse 5->0; refuse 5->1; refuse 6->4; blk 5->4,6->0",
            "",
        ),
        (
            "an ability names the creatures that may block",
            &[GINGERBRUTE, GHIRAPUR_GUIDE, FIRE_FIEND],
            "any; 0B Gingerbrute; 0B Ghirapur Guide; 0B Forest*4; 1B Grizzly Bears; 1B Colossal Dreadmaw; 1B Goblin Fire Fiend; libs Island*8",
            "use 0.0 pay=2; use 1 t=1 pay=3..=5; atk 0->1,1->1; refuse 7->0; refuse 6->1; refuse 8->1; blk 7->1,8->0",
            "",
        ),
        (
            "a creature blocks only beside enough others",
            &[BONDED_HORNCREST, ORCISH_CONSCRIPTS],
            "any; 0B Grizzly Bears; 1B Bonded Horncrest; 1B Orcish Conscripts; 1B Grizzly Bears; libs Island*8",
            "atk 0->1; refuse 1->0; refuse 1->0,2->0; blk 1->0,3->0",
            "",
        ),
        (
            "one creature blocks an additional attacker",
            &[LUMINOUS_GUARDIAN, ACT_OF_HEROISM],
            "any; 0B Storm Crow; 0B Grizzly Bears*3; 1B Luminous Guardian; 1B Grizzly Bears; 1H Act of Heroism; 1B Plains*4; libs Island*8",
            "atk 1->1,2->1,3->1; pass; use 4.1 pay=7,8 prio; play 6 t=5 pay=9,10 prio; settle; refuse 4->1,4->2,4->3; blk 4->1,4->2,5->2,5->3",
            "",
        ),
    ]);
}

#[test]
fn attacks_that_text_and_spells_require_or_forbid() {
    run_cases(&[
        (
            "a creature attacks one named player",
            &[ALLURING_SIREN, DULCET_SIRENS],
            "any; 0B Grizzly Bears*2; 1B Alluring Siren; 2B Dulcet Sirens; 2B Island; libs Island*8",
            "pass; use 2 t=0 prio; pass; use 3 t=1,p3 pay=4 prio; settle; refuse -; refuse 0->1; refuse 0->2,1->3; atk 0->1,1->3",
            "",
        ),
        (
            "one creature attacks the enchantment's controller",
            &[TROVE_OF_TEMPTATION],
            "any; 0B Grizzly Bears*2; 1B Trove of Temptation; libs Island*8",
            "refuse -; refuse 0->2; atk 0->2,1->1",
            "",
        ),
        (
            "one creature attacks any player",
            &[SEEKER_OF_SLAANESH],
            "any; 0B Grizzly Bears*2; 1B Seeker of Slaanesh; libs Island*8",
            "refuse -; atk 1->3",
            "",
        ),
        (
            "each creature attacks a player other than the Saga's controller",
            &[MAXIMUM_CARNAGE],
            "any; 0H Maximum Carnage; 0B Mountain*5; 1B Grizzly Bears; libs Island*8",
            "play 0 pay=1..=5; to_main 1; refuse -; refuse 6->0; atk 6->2",
            "",
        ),
        (
            "a creature attacks only beside enough others",
            &[BONDED_HORNCREST, ORCISH_CONSCRIPTS],
            "any; 0B Bonded Horncrest; 0B Orcish Conscripts; 0B Grizzly Bears; libs Island*8",
            "refuse 0->1; refuse 0->1,1->1; atk 0->1,1->2,2->3",
            "",
        ),
        (
            "one text requires an attack",
            &[RELENTLESS_RAPTOR],
            "any; 0B Relentless Raptor; 0B Grizzly Bears; libs Island*8",
            "refuse -; refuse 1->1; atk 0->1",
            "",
        ),
        (
            "and a block",
            &[RELENTLESS_RAPTOR],
            "any; 0B Grizzly Bears; 1B Relentless Raptor; libs Island*8",
            "atk 0->1; refuse -; blk 1->0",
            "",
        ),
    ]);
    // CR 510.1a, 609.4: an ability grants several combat rules at once.
    run(
        &[WALKING_BULWARK, PLAGON],
        "any; 0B Walking Bulwark; 0B Plagon, Lord of the Beach; 0B Island*3; libs Island*8",
        "use 0 t=0 pay=2,3; act 1; hyb U; t 1; pay 4; settle; atk 0->1,1->1; to PostcombatMain",
        "life 1=34",
    );
}
