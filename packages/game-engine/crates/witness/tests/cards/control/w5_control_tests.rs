//! CR 118.12, 603.3, 608.2c–d, 614.15: optional triggers, unless-pays, pay-if-you-do, and conditional replacements.
use mtg_witness::{record, run_cases};

const CORAL_ATOLL: &str = record!("3f347ebf-e0d2-4ae0-ad84-df7a460404e0");
const QUICKLING: &str = record!("109899e1-abd7-4582-8b67-b0852755bf75");
const COMPULSIVE_RESEARCH: &str = record!("f947808c-a1cc-41ea-9d06-e1279a0da527");
const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const TYRANNIZE: &str = record!("27da0af7-85d3-42aa-9426-b86c5e464f81");

#[test]
fn optional_triggers_unless_pays_and_conditional_moves() {
    const PREDATORS: &[&str] = &[record!(witness_only "15fbb7b1-c62d-4f82-9f35-2c10299779f4")];
    const RESHAPER: &[&str] = &[record!(witness_only "38538aff-b6f9-4c30-992e-7fd78da3c44a")];
    run_cases(&[
        (
            "rhystic study: declining payment lets controller draw",
            &[],
            "life 0=20; life 1=20; 0H Grizzly Bears; 0B Forest*2; 1B Rhystic Study; 0B Forest; libs Forest*4",
            "play 0 pay=1..=2 prio; to_choice; chk reason=0:OptionalEffect; flag n; to_choice; chk reason=1:OptionalEffect; flag y; settle_stack; recover",
            "hand 1=1",
        ),
        (
            "rhystic study: paying prevents controller draw",
            &[],
            "life 0=20; life 1=20; 0H Grizzly Bears; 0B Forest*2; 1B Rhystic Study; 0B Forest; libs Forest*4",
            "play 0 pay=1..=2 prio; to_choice; flag y; pay 4; settle_stack; recover",
            "hand 1=0",
        ),
        (
            "Eldrazi Monument sacrifices itself only on the upkeep without a creature",
            &[record!(witness_only "c7ee1b21-d02e-49ef-95d6-d6dbf2f886ae")],
            "step=Untap; 0B Eldrazi Monument; 0B Grizzly Bears; libs Forest*4",
            "to Upkeep; to_choice; chk offer_count=1; recover; pickc 1; settle_stack; chk zone 1=G0; chk zone 0=B; to_turn 0",
            "zone 0=G0",
        ),
        (
            "a land returns an untapped Island, not a tapped one",
            &[CORAL_ATOLL],
            "empty; 0H Coral Atoll; 0B Island*2; libs Island*4",
            "mana 2; land 0; to_choice; chk reason=0:OptionalEffect; chk offer_objs=1; pickc 1; settle",
            "zone 1=H0; zone 0=B; zone 2=B",
        ),
        (
            "the target player pays with a land from their own hand",
            &[COMPULSIVE_RESEARCH],
            "empty; 0H Compulsive Research; 0B Island*3; 1H Forest; 1H Grizzly Bears; libs Grizzly Bears*4",
            "play 0 t=p1 pay=1..=3 prio; to_choice; chk reason=1:OptionalEffect; chk offer_objs=4; pickc 4; settle",
            "zone 4=G1; hand 1=4",
        ),
        (
            "the target pays seven life to keep their hand",
            &[TYRANNIZE],
            "empty; 0H Tyrannize; 0B Swamp*5; 1H Forest*2; libs Island*4",
            "cast 0; hyb B,B; t p1; pay 1..=5; to_choice; chk reason=1:OptionalEffect; flag y; settle",
            "life 1=33; hand 1=2",
        ),
        (
            "a token pays a return and ceases to exist",
            &[QUICKLING, RAISE_THE_ALARM],
            "any; empty; 0H Raise the Alarm; 0H Quickling; 0B Plains*2; 0B Island*2; libs Island*4",
            "cast 0; pay 2..=3; settle; cast 1; pay 4..=5; to_choice; chk offer_objs=T0,T1; pickc T0; settle",
            "zone 1=B; tok 0=1",
        ),
        (
            "dega sanctuary inner replacement gains 4 life with black and red",
            &[],
            "step=Untap; life 0=20; 0B Dega Sanctuary; 0B Royal Assassin; 0B Kamahl, Pit Fighter; libs Forest*4",
            "to Upkeep; chk stack=1; settle_stack; recover",
            "life 0=24; step=Upkeep",
        ),
        (
            "lurking predators puts revealed creature directly onto battlefield",
            PREDATORS,
            "any; 0H Grizzly Bears; 0B Forest*2; 1B Lurking Predators; 1L Grizzly Bears",
            "play 0 pay=1,2 prio; settle_stack",
            "zone 4=B; ctrl 4=1",
        ),
        (
            "matter reshaper puts permanent MV<=3 onto battlefield when accepted",
            RESHAPER,
            "any; 0H Lightning Bolt; 0B Mountain; 0B Matter Reshaper; 0L Sol Ring",
            "play 0 t=2 pay=1 prio; to_choice; chk reason=0:OptionalEffect; recover; flag y; settle_stack",
            "zone 3=B",
        ),
        (
            "chaos warp shuffles under owner and puts revealed permanent into play",
            &[record!(witness_only "07a0cba9-8768-4fd9-a3d5-b0f83b4bf8e8")],
            "any; 0H Chaos Warp; 0B Mountain*3; 1>2B Grizzly Bears; 1L Sol Ring",
            "play 0 t=4 pay=1..=3 prio; settle_stack; chk shuffles 1=1",
            "zone 5=B; ctrl 5=1; lib_order 1=4",
        ),
    ]);
}
