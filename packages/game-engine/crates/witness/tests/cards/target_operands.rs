//! Target and selection operands: controller-qualified targets, self-bounce incarnation (CR 400.7),
//! commander return replacement (CR 903.9b), independent domains, and announced-X distinct targets.
//! CR 109.5, 115.1d, 115.3, 400.7, 601.2b-c, 603.3d, 608.2b, 903.9b.
use mtg_witness::{record, run_cases};

mod compared;
mod declared;
mod descriptions;
mod graveyard;
mod own_numbers;
mod picked;
mod resolution_selections;
mod target_groups;

const BLOSSOMING_DEFENSE: &str = record!("5a851367-1c4a-4cc9-a9c3-3d2775986b4c");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const BLINKING_SPIRIT: &str = record!("a26f6958-9bc8-46f8-8ca7-7f55098e1291");
const SELENIA: &str = record!("3db1ac09-e35a-4f50-97c4-f65dbc28daef");
const BY_FORCE: &str = record!("7ce950fb-e065-45d3-aeff-f8c475460754");
const BURGEONING: &str = record!("88cf4c1a-5863-45fc-b76d-7ad33b175b2b");
const ARCANE_DENIAL: &str = record!("ab1cc360-b9de-48d9-9983-4dfe4a7d2a37");

#[test]
fn target_operands_and_independent_domains() {
    let heritage = record!("09955b4b-6052-4c27-8b63-9548482b3c5c");
    run_cases(&[
        (
            "blossoming defense offers only own creature and fizzles opponent unsummon via hexproof",
            &[BLOSSOMING_DEFENSE],
            "empty; 0H Blossoming Defense; 0B Forest; 0B Grizzly Bears; 1B Grizzly Bears; 1H Unsummon; 1B Island",
            "pass; cast 4; t 2; pay 5; pass 3; cast 0; req; chk offer_objs=2; t 2; pay 1; settle",
            "pt 2=4/4; has_kw 2=hexproof; no_kw 3=hexproof; zone 2=B",
        ),
        (
            "exclusion mage etb offers only opponent creature",
            &[EXCLUSION_MAGE],
            "empty; 0H Exclusion Mage; 0B Island*3; 0B Grizzly Bears; 1B Grizzly Bears",
            "play 0 pay=1,2,3 prio; choice; chk offer_objs=5; t 5; settle",
            "zone 5=H1; zone 4=B",
        ),
        (
            "blinking spirit double {0} activation bounces once then second is a no-op",
            &[BLINKING_SPIRIT],
            "0B Blinking Spirit; libs Plains*2",
            "act 0; req; act 0; req; chk stack=2; restore; pass 4; req; chk zone 0=H0; chk stack=1; restore; settle",
            "zone 0=H0; stack=0",
        ),
        (
            "selenia commander self-bounce offers CommandZone replacement",
            &[SELENIA],
            "empty; 0B! Selenia, Dark Angel",
            "act 0; choice; chk reason=0:CommanderReturn; recover; flag cmd; settle",
            "life 0=38; zone 0=C0",
        ),
        (
            "by force destroys X distinct artifacts",
            &[BY_FORCE],
            "empty; 0H By Force; 0B Mountain*3; 1B Sol Ring; 0B Sol Ring",
            "cast 0; x 2; recover; t 4,5; pay 1,2,3; settle",
            "zone 4=G1; zone 5=G0",
        ),
        (
            "CR 601.2c: X = 0 takes no targets, so payment is asked next",
            &[BY_FORCE],
            "empty; 0H By Force; 0B Mountain; 1B Sol Ring",
            "cast 0; x 0; req; chk reason=0:Mana; recover; pay 1; settle",
            "zone 0=G0; zone 2=B",
        ),
        (
            "a target's mana value must equal the announced X",
            &[record!("b1f2b26c-91b2-4f3c-9f48-6429ec3fde48")],
            "empty; 0H Repeal; 0B Island*3; 1B Grizzly Bears; 1B Sol Ring; libs Island*2",
            "cast 0; x 2; recover; chk offer_objs=4; t 4; pay 1..=3; settle",
            "zone 4=H1; zone 5=B",
        ),
        (
            "only the first spell to exile the chosen card resolves and draws",
            &[heritage],
            "0H Heritage Reclamation*2; 0G Forest; 0B Forest*4; libs Forest*3",
            "cast 0; t 2; pay 3,4; cast 1; t 2; pay 5,6; settle",
            "hand 0=1; zone 2=E",
        ),
        (
            "a vanished enchantment leaves the graveyard mode legal",
            &[
                record!("c7a98058-b40d-4d74-9b97-6f04adf3c684"),
                record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a"),
            ],
            "any; 0H Dawn to Dusk; 0G Glorious Anthem; 1B Glorious Anthem; 0H Disenchant; 0B Plains*6",
            "cast 0; mode 0,1; t 1,2; pay 4..=7; play 3 t=2 pay=8,9",
            "zone 1=H0; zone 2=G1",
        ),
        (
            "counter the spell and ability before bouncing and drawing",
            &[
                record!("56148ae7-a9df-4771-8d53-d9ffb815c884"),
                record!("6bc8fd7e-7616-484a-ac23-04d37c93733b"),
            ],
            "any; 0H Sublime Epiphany; 0H Lightning Bolt; 1B Grizzly Bears; 0B Island*6; 0B Mountain; 0H Piranha Marsh",
            "land 10; t p1; cast 1; t p1; pay 9; cast 0; mode 0,1,2,4; t s1,s0,2,p1; pay 3..=8; restore; settle",
            "life 1=40; zone 1=G0; zone 2=H1; hand 1=2",
        ),
        (
            "each repeat mode chooses its own player beside a graveyard card",
            &[record!("fb430640-81b6-4720-84d6-b8ec3af6a2c3")],
            "0H Wretched Confluence; 0G Grizzly Bears; 0B Swamp*5",
            "cast 0; mode 0,0,2; t p1,p2,1; pay 2..=6; settle",
            "life 1=39; hand 1=1; life 2=39; hand 2=1; zone 1=H0",
        ),
        (
            "the trigger and its retargeted copy both omit the optional creature",
            &[
                record!("45866598-4ee4-46b6-ade2-ffcdbe98e58f"),
                record!("cf751552-156f-4f81-ac94-9814dce099f9"),
            ],
            "any; 0H Necron Deathmark; 0B Swamp*7; 0B Strionic Resonator; libs Island*5",
            "cast 0; pay 1..=5; choice; t -|p1; req; restore; act 8; t s0; pay 6,7; choice; pickp 2; req; restore; settle",
            "zone 0=B; gy 1=3; gy 2=3",
        ),
        (
            "a divided share to an illegal target is not dealt",
            &[
                record!("07b222d7-24f2-4994-9004-ff6672ebe161"),
                record!("6bc8fd7e-7616-484a-ac23-04d37c93733b"),
            ],
            "any; 0H Electrolyze; 0H Lightning Bolt; 1B Grizzly Bears; 0B Island; 0B Mountain*3; libs Island*3",
            "cast 0; t 2,p2; pay 3..=5; cast 1; t 2; pay 6; settle",
            "zone 2=G1; life 2=39; hand 0=1",
        ),
        (
            "zero targets distribute nothing; the trigger distributes counters among its targets",
            &[
                record!("ae7643ea-ef1c-43a3-9605-4e8585239ea3"),
                record!("3765e8bb-e70d-4503-b8dc-1e684e434c18"),
            ],
            "0H Storm the Seedcore; 0H Verdurous Gearhulk; 0B Grizzly Bears*3; 0B Forest*9",
            "cast 0; t -; pay 5..=8; settle; cast 1; pay 9..=13; choice; t 4,3,2; div 2,3,4,2; settle",
            "kw 2=vigilance,trample; ctr 2:+1=2; ctr 3:+1=1; ctr 4:+1=1",
        ),
        (
            "the countered enchantment's controller gets the Bird",
            &[record!("8ddfc283-c9b4-41a5-af88-cf0068e986cc"), BURGEONING],
            "0H Burgeoning; 1H Swan Song; 0B Forest; 1B Island",
            "cast 0; pay 2; pass; cast 1; t s0; pay 3; settle",
            "zone 0=G0; zone 1=G1; tok 0=1; tok 1=0",
        ),
        (
            "each other player draws the up-to-N count they chose",
            &[record!("8ccb3bca-73da-450d-a9d0-61d3e2bd05a5")],
            "0H Indentured Djinn; 0B Island*3; libs Island*6",
            "cast 0; pay 1..=3; choice; recover; num 3; num 0; choice; num 1; settle",
            "hand 1=3; hand 2=0; hand 3=1",
        ),
        (
            "the countered spell's controller and the caster draw at the next upkeep",
            &[BURGEONING, ARCANE_DENIAL],
            "0H Burgeoning; 1H Arcane Denial; 0B Forest; 1B Island*2; libs Island*6",
            "cast 0; pay 2; pass; cast 1; t s0; pay 3..=4; settle; to_choice; recover; num 2; settle",
            "zone 0=G0; hand 0=2; hand 1=1",
        ),
        (
            "the countered spell's controller is also the caster",
            &[ARCANE_DENIAL],
            "0H Lightning Bolt; 0B Mountain; 0H Arcane Denial; 0B Island*2; libs Island*9",
            "cast 0; t p1; pay 1; cast 2; t s0; pay 3,4; settle; to_choice; recover; num 2; settle",
            "zone 0=G0; life 1=40; hand 0=3",
        ),
    ]);
}

/// CR 115.3–4, 608.2b. An illegal pick removes only its own hit
/// or action. The other occurrences still use the original choices.
#[test]
fn surviving_target_operands() {
    run_cases(&[
        (
            "the first damage recipient leaves before the trigger resolves",
            &[record!("060deaff-44d6-4f03-9568-bcb7add80255")],
            "any; 0B Drakuseth, Maw of Flames; 1B Grizzly Bears; 0H Unsummon; 0B Island; libs Island*4",
            "atk 0->1; choice; t 1|p2,p3; req; recover; play 2 t=1 pay=3 prio; settle_stack",
            "zone 1=H1; life 2=37; life 3=37",
        ),
        (
            "an excluded creature subtype leaves player recipients legal",
            &[record!("1ba92b64-d821-4c24-aed6-fc90d0c63c10")],
            "any; 0B Wrathful Raptors; 0H Lightning Bolt; 0B Mountain; libs Island*4",
            "play 1 t=0 pay=2 prio; choice; chk no_offer=0; t p1; settle",
            "life 1=37",
        ),
        (
            "the return to hand survives loss of the counter recipient",
            &[record!("c8c5cd28-4f27-424d-92bc-e7d6f15a5f9f")],
            "any; 0B Forcemage Advocate; 1G Island; 1B Grizzly Bears; 0H Unsummon; 0B Island; libs Forest*4",
            "use 0 t=1,2 prio; play 3 t=2 pay=4 check",
            "zone 1=H1; zone 2=H1",
        ),
        (
            "the same legal group supplies the total and the move",
            &[record!("198d31e4-1ae1-4bf9-a05a-7fa45c0aeddb")],
            "any; 0H Command the Dreadhorde; 0B Swamp*6; 1G Grizzly Bears; 2G Llanowar Elves; libs Island*4",
            "cast 0; t 7,8; pay 1..=6; concede 1; req; recover; settle",
            "life 0=39; zone 8=B; ctrl 8=0",
        ),
    ]);
}
