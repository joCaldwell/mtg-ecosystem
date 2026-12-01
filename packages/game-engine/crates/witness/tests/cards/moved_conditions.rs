//! CR 400.7, 608.2b, 608.2h: a resolving condition on an announced object
//! reads it as it is now, or, once an earlier instruction moved it, as it
//! last existed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "When ~ enters, return up to one other target artifact or creature you
/// control to its owner's hand. If it was an artifact, put a +1/+1 counter
/// on ~."
const RESCUE: &str = record!("54917578-9493-499e-b200-51d5cf7978ff");
/// "Return target creature card from your graveyard to your hand. If it's a
/// Zombie card, draw a card."
const CEMETERY_RECRUITMENT: &str = record!("07792d72-d5db-41b9-871c-e720e12ce659");
/// "Return target creature to its owner's hand. If it was tapped, create a
/// Map token."
const BRACKISH_BLUNDER: &str = record!("4ad34f85-a185-458a-a7a1-eb60f7efce5b");

#[test]
fn probe() {
    for raw in [RESCUE, CEMETERY_RECRUITMENT, BRACKISH_BLUNDER] {
        let r = format!("{:?}", mtg_witness::compile_pinned(raw));
        println!("{}", &r[..r.len().min(300)]);
    }
}
