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
const RUFFIAN: &str = record!("73a3b9a1-37a0-469a-9557-8c118a1ee78f");
const BREAKER: &str = record!("4cbfb898-e1ca-4e34-9cb2-11ba50272984");
const VANDAL: &str = record!("7af23925-6d32-407d-9a99-a57b2ebb63ac");
const CELESTUS: &str = record!("c0ad2b5f-066b-424b-bddf-d3014731e599");
const PHOENIX: &str = record!("94f14f42-ea66-4432-81cc-667ad62a4497");
const LAWBRINGER: &str = record!("82b6a283-9897-4ce1-8de3-e7579cc9b75b");
const SUNFALL: &str = record!("fb3f5097-0da0-458c-8508-60823567e2da");
const WOODREADERS: &str = record!("a4555bd2-be42-442a-8ead-3398318e91c5");
const RUBINIA: &str = record!("bd3eeaba-964b-49ea-bb11-5875a78b8a4c");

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
    check(
        &g,
        "can_act 0.1={5}, {T}, sacrifice 5 creatures: Transform and untap=-",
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

/// CR 614.16, 701.53a: a doubler of both makes two Incubators, each with twice
/// the counters.
#[test]
fn a_doubler_doubles_incubators_and_their_counters() {
    let doubler = record!("01546b7d-a233-4176-8843-d732074dc5b6");
    let mut g = setup(
        &[BEAST, doubler],
        "any; empty; 0H Converter Beast; 0B Forest*4; 0B Doubling Season",
    );
    exec(&mut g, "cast 0; pay 1,2,3,4; settle_stack; recover");
    check(&g, "tok 0:Incubator Token=2; ctr T0:+1=10; ctr T1:+1=10");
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

/// CR 109.2: "creatures exiled this way" counts what they were on the
/// battlefield, also when the card's front face is no creature.
#[test]
fn a_turned_token_counts_as_the_creature_it_was() {
    let mut g = setup(
        &[BEAST, SUNFALL],
        "any; empty; 0H Converter Beast; 0H Sunfall; 0B Forest*6; 0B Plains*5",
    );
    exec(
        &mut g,
        "cast 0; pay 2,3,4,5; settle_stack; act T0; pay 6,7; settle_stack; cast 1; pay 8,9,10,11,12; settle_stack; recover",
    );
    check(&g, "tok 0:Incubator Token=1; ctr T1:+1=2");
}

/// CR 400.7d, 702.145b: a werewolf cast as its front with an option paid
/// enters turned at night and keeps the receipt.
#[test]
fn a_kicked_werewolf_enters_turned_at_night() {
    let (mut front, werewolf) = (mtg_witness::lower(WOODREADERS), mtg_witness::lower(RUFFIAN));
    front.keywords = werewolf.keywords;
    let card = crate::pair_faces(
        FaceLayout::Transforming,
        front,
        *werewolf.back_face.unwrap(),
    );
    let mut g = mtg_witness::board_defs([card, mtg_witness::lower(CELESTUS)])
        .battlefield(0, "The Celestus")
        .hand(0, "Citanul Woodreaders")
        .battlefield_n(0, "Forest", 9)
        .libraries("Forest", 9)
        .start();
    exec(
        &mut g,
        "act 0; pay 2,3,4; settle_stack; cast 1; add_cost 0; pay 5,6,7,8,9,10; settle_stack; recover",
    );
    check(&g, "pt 1=6/5");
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

/// CR 502.2, 702.145b-c, 732.2a: a turn without its player's spell brings
/// night to the next one. Two werewolves and a token copy turn; a werewolf
/// cast at night enters with its back face up.
#[test]
fn a_turn_without_spells_brings_night() {
    let mut g = setup(
        &[RUFFIAN, BREAKER, VANDAL, SKETCH],
        "any; empty; 0B Tavern Ruffian; 1B Burly Breaker; 0B Brimstone Vandal; 0H Relm's Sketching; 0B Island*4; 1H Burly Breaker; 1B Forest*5; libs Forest*20",
    );
    exec(
        &mut g,
        "cast 3; t 0; pay 4,5,6,7; settle_stack; to_main 1; recover",
    );
    check(
        &g,
        "transforms 0=0; transforms 1=0; transforms T0=0; life 1=40",
    );
    exec(&mut g, "to_main 2; recover");
    check(
        &g,
        "transforms 0=1; transforms 1=1; transforms T0=1; pt T0=6/5; life 0=40; life 1=39; life 3=39",
    );
    exec(
        &mut g,
        "to_main 1; cast 8; pay 9,10,11,12,13; settle_stack; recover",
    );
    check(&g, "transforms 8=0; pt 8=8/7; life 1=39");
}

/// CR 702.145f, 732.2b: two spells bring day, and "can't transform" holds one
/// werewolf. It turns once the rule is gone, before the "when you do" of the
/// same resolution goes on the stack.
#[test]
fn a_held_werewolf_turns_when_the_rule_leaves() {
    let mut g = setup(
        &[RUFFIAN, IMMERWOLF, BREAKER, LAWBRINGER],
        "any; empty; 0B Tavern Ruffian; 0B Immerwolf; 1B Burly Breaker; 0H Ruthless Lawbringer; 0B Plains; 0B Swamp*2; 3H Grizzly Bears*2; 3B Forest*4; libs Forest*20",
    );
    exec(
        &mut g,
        "to_main 3; chk transforms 0=1; chk transforms 2=1; cast 7; pay 9,10; settle_stack; cast 8; pay 11,12; settle_stack; to_main 0",
    );
    check(&g, "transforms 0=1; transforms 2=2");
    exec(
        &mut g,
        "play 3 pay=4,5,6 prio; to_choice; pickc 1; req; recover",
    );
    check(&g, "zone 1=G0; transforms 0=2");
    exec(&mut g, "t 7; settle_stack");
    check(&g, "zone 7=G3");
}

/// CR 502.2, 502.3, 800.4: the check still reads the turn of a player who
/// left in it, and is over when the untap step asks its question.
#[test]
fn night_falls_after_a_player_leaves_and_before_the_untap_question() {
    let mut g = setup(
        &[BREAKER, RUBINIA],
        "any; empty; 1B Burly Breaker; 1B Rubinia Soulsinger; libs Forest*20",
    );
    exec(
        &mut g,
        "pass; act 1; t 0; settle_stack; chk tap 1=y; concede 0; choice; chk transforms 0=1; restore; pickc 1; to_main 1; recover",
    );
    check(&g, "transforms 0=1; tap 1=y");
}

/// CR 732.1: an effect that sets night or day by the one it is, seen from the
/// battlefield and from a graveyard.
#[test]
fn an_artifact_swaps_day_and_night() {
    let mut g = setup(
        &[CELESTUS, PHOENIX, RUFFIAN],
        "any; empty; 0B The Celestus; 0G Sunstreak Phoenix; 1B Tavern Ruffian; 0B Mountain*5; 0H Forest; libs Forest*20",
    );
    check(&g, "can_act 0={3}, {T}: Change day or night=-");
    exec(
        &mut g,
        "act 0; req; chk title 0={3}, {T}: Change day or night; pay 3,4,5; to_choice; chk transforms 2=1; flag y; pay 6,7; to_choice; flag n; settle_stack; recover",
    );
    check(&g, "zone 1=B; tap 1=y; life 0=41");
    exec(
        &mut g,
        "to_main 0; act 0; pay 3,4,5; to_choice; flag n; settle_stack; recover",
    );
    check(&g, "transforms 2=2; life 0=42");
}
