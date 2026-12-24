//! What mana may be spent on, and what it may be spent as.
//! CR 106.6, 116.2h, 601.2h, 602.2b, 609.4b.
use mtg_witness::{record, run_cases};

const BEARER: &str = record!("de6fd93e-16d8-4855-a655-1cc0755c5d15");
const BEHOLD: &str = record!("d7d2f701-77df-4169-bf98-0d51d6886e9b");
const HARBINGER: &str = record!("0507a9d2-cbad-4a7b-b888-fbd5ac1ed02f");
const LORD: &str = record!("3a25d1e2-63d8-4a93-b0ce-f9307736b3f9");
const MYTHOS: &str = record!("16da72a3-d980-4dd8-99f2-8191cce00978");
const ORRERY: &str = record!("95c3976c-33f3-490b-bfd3-7f1af2fe0416");
const RING: &str = record!("6ad8011d-3471-4369-9d68-b264cc027487");
const STONE: &str = record!("c97361b5-af16-4a7b-af85-a429dbaf4ad2");
const THINK: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");

#[test]
fn mana_goes_where_its_rule_lets_it() {
    run_cases(&[
        (
            "CR 106.6, 601.2a: the same card from its owner's graveyard, not from hand",
            &[LORD, THINK],
            "any; 0B Lord of the Forsaken; 0H Think Twice; 0G Think Twice; 0B Island*2; libs Forest*8",
            "mana 0; req; mana 0; req; cast 1; mana 3; finish; chk zone 1=H0; \
             cast 2; finish; settle",
            "zone 2=E; life 0=38; mana 0=-",
        ),
        (
            "CR 116.2h: foretelling is one of its uses, a creature spell isn't",
            &[HARBINGER, BEHOLD],
            "any; 0B Karfell Harbinger; 0H Behold the Multiverse; 0H Grizzly Bears; 0B Forest*2",
            "mana 0; req; cast 2; mana 3; finish; chk zone 2=H0; exile_hand 1; finish",
            "zone 1=E; mana 0=-",
        ),
        (
            "CR 106.6: it can't pay for one kind of spell, and pays for all else",
            &[BEARER, STONE],
            "any; 0B Battery Bearer; 0B Grizzly Bears; 0H Grizzly Bears; 0B Mind Stone; 0B Forest; libs Forest*8",
            "mana 1; req; cast 2; mana 4; finish; chk zone 2=H0; act 3; finish; settle",
            "zone 3=G0",
        ),
    ]);
}

#[test]
fn mana_spent_as_though_it_were_another_color() {
    run_cases(&[
        (
            "CR 609.4b: blue mana pays {B}; no green or white mana was spent",
            &[ORRERY, MYTHOS, RING],
            "any; 0B Chromatic Orrery; 0H Mythos of Nethroi; 1B Sol Ring; 0B Island*3",
            "cast 1; t 2; pay 3,4,5; settle",
            "zone 1=G0; zone 2=B",
        ),
        (
            "CR 602.2b, 609.4b: and the cost of an ability",
            &[ORRERY, LORD],
            "any; 0B Chromatic Orrery; 0B Lord of the Forsaken; 0B Grizzly Bears; 0B Island; libs Forest*8",
            "act 1; t p1; pay 3; pick 0; settle",
            "zone 2=G0; gy 1=3",
        ),
    ]);
}
