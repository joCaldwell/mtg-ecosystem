//! CR 701.27, 712: permanents that turn over into another card type.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const ODDITY: &str = record!("90379825-1894-4b79-bf72-445175e97ffb");
const ABBEY: &str = record!("04eeb9ad-5c59-411b-8809-db8349838588");
const HAND: &str = record!("ffd3c928-af42-4d69-8d22-a4c72f93b1c7");
const CATHAR: &str = record!("bf28a2ed-cad7-48a7-9dec-06e43af73e9c");
const AWAKE: &str = record!("99d42ae8-8cee-449b-812b-98a81a593077");
const JILL: &str = record!("c6655e05-9e31-4a74-a97d-1eeb473fe900");
const CLONE: &str = record!("42226b87-0746-4ebf-9fd0-108d508462af");
const BEAST: &str = record!("7fbb9547-a805-4768-8574-e283e64600a4");
const EXCISE: &str = record!("d3264482-2a5a-45e8-987f-593b8aceac12");
const SKETCH: &str = record!("dd6601c6-810d-4883-89d2-5d31419fb1cc");
const MOONMIST: &str = record!("2c306e87-e3c8-4066-9be5-570e2f2d6bad");
const LOGGER: &str = record!("29b22d41-4c6e-46de-8553-983d05f12f0f");
const WAXING: &str = record!("4ea5409e-9b39-434c-bdb8-8c798128f199");
const IMMERWOLF: &str = record!("3c2445ee-84d5-47de-8b09-dbdc89ca2db7");
const INQUISITOR: &str = record!("89a59a6d-e9d4-405c-8518-4da86dae30d1");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");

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

/// CR 712.11a, 715.3a: a creature returns as its back face, a Saga that
/// enters with a lore counter; the last chapter returns it front face up.
#[test]
fn a_creature_returns_as_a_saga_and_the_saga_as_the_creature() {
    let mut g = setup(
        &[JILL],
        "any; 0B Jill, Shiva's Dominant; 0B Island*5; 1B Island; libs Island*9",
    );
    exec(&mut g, "act 0; pay 1,2,3,4,5; choice; t 0; settle_stack");
    check(
        &g,
        "inc 0=2; ctr 0:lore=1; subtypes 0=Saga,Elemental; pt 0=4/5; tap 0=n",
    );
    exec(
        &mut g,
        "to_choice; t 0; settle_stack; to_main 0; choice; t -; settle_stack",
    );
    check(
        &g,
        "tap 6=y; ctr 0:lore=0; subtypes 0=Human,Noble,Warrior; pt 0=2/2",
    );
}

/// CR 712.11a: a card without a back face stays where it is.
#[test]
fn a_copy_told_to_return_transformed_stays_in_the_graveyard() {
    let mut g = setup(
        &[HAND, CLONE, MURDER],
        "any; 0B Harvest Hand; 0H Clone; 0H Murder*2; 0B Island*4; 0B Swamp*6",
    );
    exec(
        &mut g,
        "cast 1; pay 4,5,6,7; choice; pickc 0; settle_stack; cast 2; t 1; pay 8,9,10; settle_stack",
    );
    check(&g, "zone 1=G0");
    exec(&mut g, "cast 3; t 0; pay 11,12,13; settle_stack");
    check(&g, "zone 0=B; subtypes 0=Equipment");
}

/// CR 712.11: a sorcery's card enters as its creature face, and is the
/// sorcery again in its owner's hand.
#[test]
fn a_sorcery_card_enters_as_a_creature() {
    let mut g = setup(
        &[AWAKE],
        "any; empty; 0G Startled Awake; 0B Island*9; libs Island*20",
    );
    exec(&mut g, "act 0; pay 1,2,3,4,5; settle_stack");
    check(&g, "kind 0=Creature; pt 0=1/1; has_kw 0=skulk");
    exec(&mut g, "to_main 1; to_main 0; atk 0->1; blk -; to Main2");
    check(&g, "life 1=39; zone 0=H0; can_cast 0=y; can_cast_back 0=n");
}

/// CR 603.7c, 800.4a: a delayed return finds the card it saw die, or
/// nothing once that card's owner has left the game.
#[test]
fn a_delayed_return_turns_its_card_unless_the_owner_left() {
    let mut g = setup(
        &[CATHAR, MURDER],
        "any; 0B Loyal Cathar; 1>0B Loyal Cathar; 0H Murder*2; 0B Swamp*6",
    );
    exec(
        &mut g,
        "cast 2; t 0; pay 4,5,6; settle_stack; cast 3; t 1; pay 7,8,9; settle_stack; chk zone 1=G1; concede 1; to End; settle_stack",
    );
    check(
        &g,
        "zone 0=B; ctrl 0=0; subtypes 0=Zombie,Soldier; zone 1=gone",
    );
}

/// CR 111.10i, 701.27f, 707.8a: two activations turn an Incubator once, which
/// another permanent sees; a copy of the turned token is a turned Incubator
/// without the counters.
#[test]
fn an_incubator_turns_once_and_its_copy_is_turned_too() {
    let mut g = setup(
        &[BEAST, SKETCH, INQUISITOR],
        "any; empty; 0H Converter Beast; 0H Relm's Sketching; 0B Forest*6; 0B Island*8; 0B Norn's Inquisitor",
    );
    exec(&mut g, "cast 0; pay 2,3,4,5; settle_stack");
    check(
        &g,
        "tok 0:Incubator Token=1; kind T0=Artifact; ctr T0:+1=5; transforms T0=0",
    );
    exec(
        &mut g,
        "act T0; pay 6,7; act T0; pay 8,9; settle_stack; recover",
    );
    check(
        &g,
        "transforms T0=1; has_type T0=Creature; pt T0=6/6; subtypes T0=Phyrexian; ctr T0:+1=6",
    );
    exec(&mut g, "cast 1; t T0; pay 10,11,12,13; settle_stack");
    check(&g, "zone T1=gone; pt T0=6/6");
}

/// CR 701.53a, 800.4b: "its controller incubates X" makes that player's
/// token with X counters, or none once they have left.
#[test]
fn the_exiled_permanents_controller_incubates() {
    for (concede, tokens) in [("", 1), ("concede 1; ", 0)] {
        let mut g = setup(
            &[EXCISE],
            "any; 0H Excise the Imperfect; 1>1B Grizzly Bears; 0B Plains*4",
        );
        exec(
            &mut g,
            &format!("cast 0; t 1; pay 2,3,4,5; {concede}settle_stack"),
        );
        check(&g, &format!("tok 1:Incubator Token={tokens}; tok 0=0"));
        if tokens == 1 {
            check(&g, "ctr T0:+1=2; zone 1=E");
        }
    }
}

/// CR 701.27a-f: "all Humans" turns those that can turn, all at once. "Into a
/// non-Human creature" reads the new face; "can't transform" then holds the
/// one permanent it covers while the opponent's turns back.
#[test]
fn a_rule_holds_one_of_two_turned_permanents() {
    let mut g = setup(
        &[MOONMIST, LOGGER, WAXING, IMMERWOLF],
        "any; empty; 0B Hinterland Logger; 1B Hinterland Logger; 0B Cult of the Waxing Moon; 0B Immerwolf; 0H Moonmist*2; 0B Forest*4; libs Forest*20",
    );
    exec(&mut g, "cast 4; pay 6,7; settle_stack; recover");
    check(
        &g,
        "transforms 0=1; transforms 1=1; transforms 2=0; pt 0=5/3; tok 0:Wolf Token=1; tok 0=1",
    );
    exec(&mut g, "cast 5; pay 8,9; settle_stack; to_main 1");
    check(&g, "transforms 0=1; transforms 1=2; tok 0=1");
}

/// CR 306.5b, 704.5i: loyalty counters come with entering, so a creature that
/// turns into a planeswalker has none and dies.
#[test]
fn a_human_that_turns_into_a_planeswalker_dies() {
    let card = crate::pair_faces(
        FaceLayout::ModalDoubleFaced,
        mtg_witness::lower(WAXING),
        mtg_witness::lower(JACE),
    );
    let mut g = mtg_witness::board_defs([card, mtg_witness::lower(MOONMIST)])
        .battlefield(0, "Cult of the Waxing Moon")
        .hand(0, "Moonmist")
        .battlefield_n(0, "Forest", 2)
        .libraries("Forest", 2)
        .start();
    exec(&mut g, "cast 1; pay 2,3; settle_stack");
    check(&g, "zone 0=G0");
}
