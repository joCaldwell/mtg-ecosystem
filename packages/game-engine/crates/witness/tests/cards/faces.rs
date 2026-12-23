//! CR 701.27, 712: permanents that turn over into another card type.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const ODDITY: &str = record!("90379825-1894-4b79-bf72-445175e97ffb");
const ABBEY: &str = record!("04eeb9ad-5c59-411b-8809-db8349838588");

/// CR 506.4, 712.3, 712.15: a modal card's attacker that turns into an
/// artifact leaves combat; it is the same tapped permanent.
#[test]
fn an_attacker_that_turns_into_an_artifact_leaves_combat() {
    let relic = (FixtureCatalog::Witness.get().definitions.iter())
        .find(|d| d.name == "Darksteel Relic")
        .unwrap();
    let card = crate::pair_faces(
        FaceLayout::ModalDoubleFaced,
        mtg_witness::lower(ODDITY),
        relic.clone(),
    );
    let mut g = mtg_witness::board_defs([card])
        .battlefield(0, "Ulvenwald Oddity")
        .battlefield_n(0, "Forest", 7)
        .libraries("Forest", 2)
        .start();
    let object = g.obj(0);
    exec(
        &mut g,
        "atk 0->1; use 0 pay=1,2,3,4,5,6,7; recover; chk transforms 0=1; chk kind 0=Artifact; to Main2",
    );
    check(&g, "life 1=40; tap 0=y; has_kw 0=indestructible");
    assert_eq!(g.obj(0), object);
}

/// CR 305.9, 712.6c: a land front turns into a creature with none of the
/// land's abilities, and "then untap it" is the same permanent.
#[test]
fn a_land_turns_into_a_creature_and_untaps() {
    let mut g = setup(
        &[ABBEY],
        "any; empty; 0B Westvale Abbey; 0B Swamp*5; 0B Grizzly Bears*5",
    );
    exec(
        &mut g,
        "act 0.1; pay 1,2,3,4,5; choice; pickc 6,7,8,9,10; settle_stack; recover",
    );
    check(
        &g,
        "transforms 0=1; kind 0=Creature; pt 0=9/7; tap 0=n; gy 0=5; can_mana 0=n; can_act 0=n",
    );
    exec(&mut g, "atk 0->1; blk -; to Main2");
    check(&g, "life 1=31; life 0=49");
}
