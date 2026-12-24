//! What mana was spent on a spell, and what becomes of unspent mana.
//! CR 106.4, 400.7d, 500.5, 601.2h, 603.4, 614.12, 707.10.
use mtg_witness::{record, run_cases};

const BERG: &str = record!("9bdd68e7-7787-4579-a128-09e78fdbf0e2");
const BOLT: &str = record!("4457ed35-7c10-48c8-9776-456485fdf070");
const COLONY: &str = record!(witness_only "20f3388f-0931-4a09-bcda-96deb01e1787");
const DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const HENGE: &str = record!("d4c13349-2faa-46ec-bd8e-80a4e59ef407");
const KALAIN: &str = record!("4fca09ac-8134-43d9-a84b-686db5e2bf69");
const KLAUTH: &str = record!("8cefa5d6-5151-4e75-8b72-f210a4c751ea");
const KRUPHIX: &str = record!("b2cefcd6-4b81-479c-86ff-1695b836972c");
const MARUT: &str = record!("4ba37a9e-6b80-4099-bd79-736123d0554b");
const MIRROR: &str = record!("08aaafc7-5fc0-4c28-a361-2a22536ec080");
const MYTHOS: &str = record!("16da72a3-d980-4dd8-99f2-8191cce00978");
const NIX: &str = record!("fe1a9af0-1774-4d54-b59f-f42dc8afcbe9");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const RING: &str = record!("6ad8011d-3471-4369-9d68-b264cc027487");
const ROKU: &str = record!("9eb9e4c1-fabf-45ff-a584-fbe4b94fb41c");
const SHORT: &str = record!("48207d1c-448a-4e1b-974a-642dfea75933");
const SNOW: &str = record!("5b2460a5-6ae5-4cad-ba94-1a9e98e6e4c0");
const STUDENT: &str = record!("1ad3be51-f68b-46d6-b58e-400b50e384f1");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const UPWELLING: &str = record!("420ff0f4-6056-4b40-9a28-fd4c23d6b81c");
const WASTES: &str = record!("05d24b0c-904a-46b6-b42a-96a4d91a0dd4");
const ZUKO: &str = record!("3231ce2e-d4f8-44fc-872d-aeafa59aed4b");

#[test]
fn spells_read_the_mana_spent_to_cast_them() {
    run_cases(&[
        (
            "CR 601.2h, 707.10: both colors were spent on the spell; nothing on its copy",
            &[MYTHOS, TWINCAST, RING],
            "any; 0H Mythos of Nethroi; 0H Twincast; 1B Sol Ring*2; 0B Swamp; 0B Forest; \
             0B Plains; 0B Island*2",
            "cast 0; t 2; pay 4,5,6; cast 1; t s0; pay 7,8; pass 4; req; t 3; settle",
            "zone 2=G1; zone 3=B; stack=0",
        ),
        (
            "CR 601.2h: one of the two colors is missing",
            &[MYTHOS, RING],
            "any; 0H Mythos of Nethroi; 1B Sol Ring; 0B Swamp; 0B Forest*2",
            "cast 0; t 1; pay 2,3,4; settle",
            "zone 0=G0; zone 1=B",
        ),
        (
            "CR 105.1, 614.12: three of one color, and colorless is no color",
            &[HENGE, WASTES],
            "any; 0H Henge Walker*2; 0B Island*3; 0B Wastes*3",
            "cast 0; pay 2,3,4; settle; cast 1; pay 5,6,7; settle",
            "ctr 0:+1/+1=1; ctr 1:+1/+1=0",
        ),
        (
            "CR 106.3, 400.7d: each mana from a Treasure, read by the card and by Kalain",
            &[DRAGON, MARUT, KALAIN],
            "any; 0B Kalain, Reclusive Painter; 0H Rapacious Dragon; 0H Marut; 0B Mountain*11",
            "cast 1; pay 3..=7; settle; chk tok 0=2; chk ctr 1:+1/+1=0; \
             cast 2; mana T0; col B; req; mana T1; col G; req; pay 8..=13; restore; settle",
            "tok 0=2; ctr 2:+1/+1=2",
        ),
        (
            "CR 106.3: mana from a snow source keeps the creature tapped, other mana doesn't",
            &[BERG, SNOW],
            "any; 0H Berg Strider*2; 1B Grizzly Bears*2; 0B Snow-Covered Island; 0B Island*9; libs Forest*6",
            "cast 0; pay 4..=8; to_choice; t 2; settle; cast 1; pay 9..=13; to_choice; t 3; settle; to_turn 1; to Main",
            "tap 2=y; tap 3=n",
        ),
        (
            "CR 601.2h: countered for want of any mana, not of colored mana",
            &[NIX, ORNITHOPTER],
            "any; 0H Ornithopter; 0H Grizzly Bears; 0H Nix*2; 0B Forest*2; 0B Island*2",
            "cast 0; cast 2; t s0; pay 6; settle; cast 1; pay 4,5; cast 3; t s0; pay 7; settle",
            "zone 0=G0; zone 1=B",
        ),
        (
            "CR 603.4: the trigger asks about the spell that was cast",
            &[MIRROR, ORNITHOPTER],
            "any; 1B Void Mirror; 0H Ornithopter; 0H Grizzly Bears; 0B Forest*2",
            "cast 1; settle; cast 2; pay 3,4; settle",
            "zone 1=G0; zone 2=B",
        ),
        (
            "CR 702.191a: more mana than its power or toughness",
            &[COLONY],
            "any; 0B Cuboid Colony; 0H Grizzly Bears*2; 0B Forest*4",
            "cast 1; pay 3,4; settle; chk pt 0=2/2; cast 2; pay 5,6; settle",
            "pt 0=2/2",
        ),
    ]);
}

#[test]
fn unspent_mana_stays_changes_or_is_lost() {
    run_cases(&[
        (
            "CR 500.5: until end of combat, through the combat steps and no further",
            &[ROKU],
            "any; 0B Avatar Roku, Firebender; 0B Grizzly Bears",
            "to Attackers; atk 1->1; settle; chk mana 0=R:6; to Blockers; recover; chk mana 0=R:6; to Main2",
            "mana 0=-",
        ),
        (
            "CR 702.189a: firebending 3 helps pay in the blockers step, and the rest goes after combat",
            &[ZUKO],
            "any; 0B Zuko, Exiled Prince; 0B Mountain; libs Forest*6",
            "to Attackers; atk 0->1; settle; chk mana 0=R:3; to Blockers; blk -; recover; chk mana 0=R:3; act 0; pay 1; \
             settle; chk mana 0=R:1; to Main2",
            "mana 0=-",
        ),
        (
            "CR 107.3, 702.189a: firebending X counts its power as the trigger resolves",
            &[STUDENT, BOLT],
            "any; 0B Firebending Student; 0H Lightning Bolt; 0B Mountain",
            "to Attackers; atk 0->1; cast 1; t p1; pay 2; settle",
            "mana 0=R:2",
        ),
        (
            "CR 106.4, 500.5: nobody loses it, turn after turn",
            &[UPWELLING],
            "any; 1B Upwelling; 0B Forest; libs Forest*6",
            "mana 1; req; to_turn 1; to Main; recover",
            "mana 0=G:1",
        ),
        (
            "CR 106.4, 614.1a: told to lose it, or at the end of the step, it becomes colorless",
            &[SHORT, KRUPHIX],
            "any; 0B Kruphix, God of Horizons; 0B Forest; 0B Island*4; 0H Mana Short",
            "mana 1; req; cast 6; t p0; pay 2,3,4; settle; chk tap 5=y; chk mana 0=C:1; to Main2; restore",
            "mana 0=C:1",
        ),
        (
            "CR 106.4: a player loses all unspent mana",
            &[SHORT],
            "any; 0H Mana Short; 0B Forest; 0B Island*4",
            "mana 1; req; cast 0; t p0; pay 2,3,4; settle",
            "tap 5=y; mana 0=-",
        ),
        (
            "CR 106.6, 514.2: X mana for spells only, until end of turn",
            &[KLAUTH],
            "any; 0B Klauth, Unrivaled Ancient; 0H Grizzly Bears; 0B Grizzly Bears",
            "to Attackers; atk 0->1,2->1; to_choice; col G,G,G,G,G,G; settle; to Main2; cast 1; finish; settle",
            "zone 1=B; stack=0",
        ),
    ]);
}
