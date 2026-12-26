//! Temporary combat prohibitions, fixed-color protection, static keyword grants, and continuous layers.
//! CR 107.3, 302.6, 508.1c, 509.1b, 514.2, 611.2a-d, 611.3a, 613.1d-f, 613.2/4b-c/7b/11, 702.12b/16, 800.4a.
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{record, run_cases};

const DRAGON_TEMPEST: &str = record!("b9bacb46-fd1d-459b-81c2-d7d08fe73848");
const FALTER: &str = record!("d4b50749-a016-4aff-8d70-a1707cabf57b");
const AKROMA: &str = record!("107f204c-9fd3-490d-8887-be63d14fc6a4");
const AVACYN: &str = record!("216cb26e-8da9-478b-bfbc-8030f7adee72");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
const INVOKE_THE_WINDS: &str = record!("721c3255-953c-49cd-a5dd-852c3d09eae4");
const DEATH_WIND: &str = record!("a636b62a-340b-444d-9161-f6d3367b745c");
const NATURAL_AFFINITY: &str = record!("09a1ab1b-d9f0-4a2a-a448-3190f85006e4");
const HYDROFORM: &str = record!("d8b6ea82-da4e-4763-84b1-4caa214ed945");
const DARKEST_HOUR: &str = record!("5667376e-e59c-4b17-b096-5d92cdfe3db1");
const EXPLORE: &str = record!("b8f566ea-8283-4afa-9ac8-737e26419283");
pub(super) const MIRROR_ENTITY: &str = record!("17e905ca-c0bd-473d-95a7-e180ba5fea43");
const VEDALKEN_HUMILIATOR: &str = record!("17c3a888-84d2-4c21-8fa3-d2d825dd7601");
const GLORIOUS_CHARGE: &str = record!("754d5009-7887-4293-b554-b3decddb33f7");
const SYLVAN_AWAKENING: &str = record!("66b46257-b64c-4672-bf47-12bf0bcd6f8f");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
const THUNDERFOOT_BALOTH: &str = record!("f55334d9-1ec2-4667-bf28-5a0384d6f053");
const ANGELIC_FIELD_MARSHAL: &str = record!("502575f4-7c56-44bc-a77f-ae28d66c8e1f");

const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");

mod affected_set;
mod attached_statics;
mod durations;
mod recipient;
mod record;
mod static_control;
mod zoned_statics;

fn attackers(g: &mut Game) -> Decision<Rules> {
    let d = g.next_choice();
    assert_eq!(d.reason, Reason::Attackers, "{d:?}");
    d
}

#[test]
fn live_rule_subjects() {
    run_cases(&[
        (
            "a defender without untapped land can still be attacked",
            &[record!("77a963a3-473a-4c34-bc46-8ef016a92c0c")],
            "0B Veteran Brawlers; 1B Forest; libs Forest*6",
            "atk 0->2; to Main2; recover",
            "life 2=36; life 1=40",
        ),
        (
            "Hobble checks the color of its host",
            &[record!("c2398875-0912-4210-90bd-b2d568a580cf")],
            "0H Hobble; 0B Plains*3; 0B Grizzly Bears; 1B Typhoid Rats; libs Forest*6",
            "play 0 t=5 pay=1..=3 check",
            "blocks 5=!4",
        ),
        (
            "the artifact keeps its layer-four membership through its setter",
            &[record!("2dd7a4dc-902a-4e85-8a3b-c96a898fba86")],
            "0H Animate Artifact; 0B Sol Ring; 0B Island*4; libs Forest*6",
            "play 0 t=1 pay=2..=5 check",
            "pt 1=1/1",
        ),
        (
            "entry history expires with the turn",
            &[record!("0cca60c3-f0be-494d-8c2c-9b135ef83165")],
            "0H Crew Captain; 0B Swamp; 0B Mountain; 0B Forest; libs Forest*6",
            "play 0 pay=1..=3 check; chk has_kw 0=indestructible; next_turn",
            "no_kw 0=indestructible",
        ),
    ]);
}

#[test]
fn continuous_layers_expiry_control_protection_and_lieutenants() {
    run_cases(&[
        (
            "only the entering flyer gains haste until cleanup",
            &[DRAGON_TEMPEST],
            "0B Dragon Tempest; 0H Storm Crow; 0B Storm Crow; 0B Island*2",
            "play 1 pay=3,4 check; chk has_kw 1=haste; chk no_kw 2=haste; next_turn",
            "no_kw 1=haste",
        ),
        (
            "sylvan awakening expires at creator next turn",
            &[SYLVAN_AWAKENING],
            "0H Sylvan Awakening; 0B Forest*3; 0H Forest; libs Forest*6",
            "play 0 pay=1..=3 check; chk pt 1=2/2; chk has_kw 1=reach; land 4; settle; chk kind 4=Land; next_turn; chk pt 1=2/2; recover; next_turn; chk pt 1=2/2; next_turn; chk pt 1=2/2; next_turn",
            "kind 1=Land; no_pt 1=y; no_kw 1=reach",
        ),
        (
            "Treasure Nabber keeps the artifact through its controller's next end step",
            &[record!("20a6d576-a5b2-43b4-8be9-75be001e567d")],
            "0B Treasure Nabber; 1B Sol Ring; libs Forest*3",
            "pass; mana 1; settle; chk ctrl 1=0; next_turn; chk ctrl 1=0; next_turn; chk ctrl 1=0; \
             next_turn; chk ctrl 1=0; next_turn; to End; chk ctrl 1=0; recover; next_turn",
            "ctrl 1=1",
        ),
        (
            "explore grants one extra land play and expires next turn",
            &[EXPLORE],
            "0H Explore; 0H Forest*3; 0B Forest*2; libs Forest*6",
            "land 1; settle; chk can_land 2=n; play 0 pay=4,5 check; chk can_land 2=y; land 2; settle; chk can_land 3=n; next_turn",
            "stack=0",
        ),
        (
            "natural affinity hydroform and giant growth layer and expire",
            &[NATURAL_AFFINITY, HYDROFORM],
            "0H Natural Affinity; 0H Hydroform; 0H Giant Growth; 1B Forest; 0H Forest; 0B Forest*5; 0B Island; libs Forest*6",
            "play 0 pay=5..=7 check; chk pt 3=2/2; play 2 t=3 pay=8 check; play 1 t=3 pay=9,10 check; chk has_type 3=Creature; chk has_type 3=Land; chk pt 3=6/6; chk subtypes 3=Forest,Elemental; chk has_kw 3=flying; land 4; settle; chk kind 4=Land; next_turn",
            "kind 3=Land; no_pt 3=y",
        ),
        (
            "a trigger animates its own Vehicle with its printed stats until end of turn (CR 301.7b)",
            &[record!("9b0abb58-4e2c-45dc-99b1-61a4cb79354b")],
            "0B The Fantasticar; 0H Lightning Bolt; 0B Mountain; libs Forest*6",
            "chk no_pt 0=y; play 1 t=p1 pay=2 prio; to_choice; opt y; settle; chk has_type 0=Creature; chk pt 0=4/4; next_turn",
            "kind 0=Artifact; no_pt 0=y",
        ),
        (
            "avacyn grants indestructible to other own permanents including lands",
            &[AVACYN],
            "0B Avacyn, Angel of Hope; 0H Murder; 0B Grizzly Bears; 1B Grizzly Bears; 0B Swamp*3; libs Forest*6",
            "chk kw_changes 0=-; chk kw_changes 2=indestructible/-; chk kw 4=indestructible; chk no_kw 3=indestructible; play 1 t=2 pay=4..=6 check",
            "zone 2=B",
        ),
        (
            "lieutenants follow control of commander across steal and return",
            &[THUNDERFOOT_BALOTH, ANGELIC_FIELD_MARSHAL, ACT_OF_TREASON],
            "profile=lieutenants; 0B Thunderfoot Baloth; 0B Angelic Field Marshal; 0B Grizzly Bears; 0B! Isamaru, Hound of Konda; 1H Act of Treason; 1B Mountain*3; libs Forest*6",
            "chk pt 0=7/7; chk pt 1=7/7; chk statics 0=0+; chk statics 0@1=0+; chk pt 2=4/4; chk pt 3=4/4; chk has_kw 2=trample; chk has_kw 2=vigilance; to_main 1; play 4 t=3 pay=5..=7 check; chk ctrl 3=1; chk statics 0=0-; chk statics 0@1=0-; chk pt 0=5/5; chk pt 1=3/3; chk pt 2=2/2; chk pt 3=2/2; chk no_kw 2=trample; chk no_kw 2=vigilance; next_turn",
            "ctrl 3=0; pt 0=7/7; pt 1=7/7; pt 2=4/4; pt 3=4/4; has_kw 2=trample; has_kw 2=vigilance",
        ),
        (
            "a face-down permanent may be the commander, so only its controller is told if a lieutenant's condition holds (CR 708.5)",
            &[THUNDERFOOT_BALOTH, HERMIT],
            "any; 0B Thunderfoot Baloth; 0C! Thelonite Hermit; 0B Forest*8; libs Forest*6",
            "chk statics 0@1=0-; cast_down 1; pay 2..=4; settle_stack; chk statics 0=0+; chk statics 0@1=0?; face_up 1; pay 5..=9; settle_stack",
            "statics 0@1=0+",
        ),
        (
            "mirror entity base-setter keeps earlier glorious charge pump",
            &[GLORIOUS_CHARGE, MIRROR_ENTITY],
            "0H Glorious Charge; 0B Mirror Entity; 0B Grizzly Bears; 0H Grizzly Bears; 0B Plains; 0B Forest*6; libs Forest*6",
            "play 0 pay=4,5 check; chk pt 2=3/3; play 3 pay=6,7 check; chk pt 3=2/2; use 1 x=3 pay=8..=10 check; chk pt 2=4/4; chk pt 3=3/3; next_turn",
            "pt 2=2/2",
        ),
        (
            "fixed-color protection blocks bolt targeting",
            &[AKROMA],
            "0H Lightning Bolt; 1B Akroma, Angel of Wrath; 1B Grizzly Bears; 0B Mountain; libs Forest*6",
            "cast 0; req; chk reason=Targets; chk no_offer=1",
            "has_offer=2",
        ),
        (
            "control layering across invoke the winds, act of treason, expiry, and concede",
            &[ACT_OF_TREASON, INVOKE_THE_WINDS],
            "0H Invoke the Winds; 1H Act of Treason; 2B Grizzly Bears; 0B Island*5; 1B Mountain*3; libs Forest*6",
            "play 0 t=2 pay=3..=7 check; chk ctrl 2=0; to_main 1; play 1 t=2 pay=8..=10 check; chk ctrl 2=1; chk has_kw 2=haste; next_turn; chk ctrl 2=0; chk no_kw 2=haste; concede 0; req; recover",
            "ctrl 2=2",
        ),
        (
            "signed announced X applies -X/-X until end of turn",
            &[DEATH_WIND],
            "0H Death Wind; 1B Grizzly Bears; 0B Swamp*2; libs Forest*6",
            "cast 0; req; chk reason=AnnounceX; x 1; t 1; pay 2,3; settle; chk pt 1=1/1; next_turn; recover",
            "pt 1=2/2",
        ),
        (
            "falter prohibits non-flyers from blocking while flyers remain legal",
            &[FALTER],
            "0H Falter; 0B Grizzly Bears; 1B Grizzly Bears; 1B Vampire Nighthawk; 0B Mountain*2; libs Forest*6",
            "play 0 pay=4,5 check; atk 1->1; to Blockers; chk no_offer=2; chk has_offer=3; blk -; next_turn; recover",
            "life 1=38",
        ),
    ]);
}

/// CR 106.1a, 601.2f, 611.3c, 702.6c, 702.16a, 903.4f.
#[test]
fn colors_among_permanents_and_outside_commander_identity() {
    const PLATE: &str = record!(witness_only "cae166de-e681-40a0-83a8-3c17cf40e2fc");
    run_cases(&[
        (
            "a lost enchantment removes red from both the bonus and the next bundle",
            &[
                record!(witness_only "70a6f08e-854d-4e2f-9d8c-c45ec3231157"),
                record!(witness_only "0c23fefe-9891-4dd8-9bb1-eebdb3274e31"),
                DRAGON_TEMPEST,
                DISENCHANT,
            ],
            "any; 0B Faeburrow Elder; 0B Bloom Tender; 0B Dragon Tempest; 0H Disenchant; 0B Plains*2; 1B Storm Crow",
            "chk pt 0=3/3; mana 1; req; chk mana 0=W:1,R:1,G:1; recover; play 3 t=2 pay=4,5; mana 0; req",
            "pt 0=2/2; mana 0=W:2,R:1,G:2",
        ),
        (
            "the cost sees the layer-five color of both creatures",
            &[
                record!(witness_only "6c34674f-856b-4062-87d5-6ed73d9a9855"),
                DARKEST_HOUR,
            ],
            "any; 0H Wildvine Pummeler; 0B Darkest Hour; 0B Grizzly Bears; 0B Storm Crow; 0B Forest*6",
            "cast 0; req; chk cost=5+G; pay 4..=9; settle_stack",
            "zone 0=B",
        ),
        (
            "equip a controlled commander of another owner and change the Plate controller",
            &[
                PLATE,
                INVOKE_THE_WINDS,
                record!("6734497c-16f0-4c4b-ba24-337333511fc6"),
            ],
            "any; 0B Commander's Plate; 1>0B! Ezuri, Renegade Leader; 0B Grizzly Bears; 0C! Isamaru, Hound of Konda; 0B Plains*3; 1H Invoke the Winds; 1B Island*5; libs Forest*6",
            "act 0; req; chk no_offer=2; t 1; pay 4,5,6; settle_stack; chk has_kw 1=protection_from_green; chk no_kw 1=protection_from_white; recover; to_main 1; play 7 t=0 pay=8..=12; restore",
            "ctrl 0=1; attach 0=1; has_kw 1=protection_from_white; no_kw 1=protection_from_green",
        ),
    ]);
}
