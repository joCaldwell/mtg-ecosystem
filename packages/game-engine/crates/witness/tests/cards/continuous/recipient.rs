//! Per-recipient mana value, additive animation and timestamps (CR 202.3, 205.1b, 608.2d, 611.3a, 613.6–8).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const OPALESCENCE: &str = record!("59489b46-9d02-4f3c-bcd0-884e7605e9a5");
const STARFIELD: &str = record!("922d603e-6623-4455-b91f-fad76f94045a");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");
const SPHERE: &str = record!("92f6c063-a740-4c3c-a60a-569fd298854d");
const SUN_CLASP: &str = record!("cb8f5ee4-285a-4c37-adcb-514b3e4bdad3");
const RISHKAR: &str = record!("761021ce-4559-464e-aa03-85c2fe78e267");
const HIVE_TYRANT: &str = record!("6f0d8900-8460-4b31-8b67-eb4e470c3317");
const GRAVITATIONAL_SHIFT: &str = record!("0411aead-9f77-435d-a343-635f23221cf7");
const PARADISE_DRUID: &str = record!("e119869d-1f66-402b-8251-d351965cf0d3");
const LOKIS_SCEPTER: &str = record!("5f8941d8-f8f7-4ec3-86c3-88af8829080b");
const EMBODIMENT: &str = record!("ee1c7532-dc97-432d-964f-1c4087ab5248");

#[test]
fn opalescence_sizes_each_other_non_aura_and_obeys_timestamps() {
    run_cases(&[
        (
            "recipient mana value, source and Aura exclusions",
            &[OPALESCENCE, SCALES, SPHERE, SUN_CLASP],
            "0B Opalescence; 0B Hardened Scales; 0B Rhystic Study; 0B Sphere of Safety; \
             0H Sun Clasp; 0B Grizzly Bears; 0B Plains*2; libs Forest*6",
            "play 4 t=5 pay=6,7 check",
            "has_type 1=Creature; has_type 2=Creature; has_type 3=Creature; pt 1=1/1; pt 2=3/3; pt 3=5/5; \
             kind 0=Enchantment; kind 4=Enchantment; zone 0=B; zone 4=B; pt 5=3/5",
        ),
        (
            "Humility later",
            &[OPALESCENCE, HUMILITY],
            "0B Opalescence; 0H Humility; 0B Rhystic Study; 0B Grizzly Bears; 0B Plains*4; libs Forest*6",
            "play 1 pay=4,5,6,7 check",
            "kind 0=Enchantment; has_type 1=Creature; has_type 1=Enchantment; has_type 2=Creature; \
             has_type 3=Creature; pt 1=1/1; pt 2=1/1; pt 3=1/1",
        ),
        (
            "Opalescence later",
            &[OPALESCENCE, HUMILITY],
            "0B Humility; 0H Opalescence; 0B Rhystic Study; 0B Grizzly Bears; 0B Plains*4; libs Forest*6",
            "play 1 pay=4,5,6,7 check",
            "pt 0=4/4; pt 2=3/3; pt 3=1/1; kind 1=Enchantment",
        ),
    ]);
}

#[test]
fn starfield_counts_itself_towards_five_enchantments() {
    let mut g = setup(
        &[STARFIELD, SCALES, SPHERE, DARKEST_HOUR],
        "0B Starfield of Nyx; 0B Rhystic Study; 0B Sphere of Safety; 0B Darkest Hour; 0H Hardened Scales; \
         0B Forest; libs Forest*6",
    );
    check(
        &g,
        "kind 0=Enchantment; kind 1=Enchantment; kind 2=Enchantment; kind 3=Enchantment",
    );
    exec(&mut g, "play 4 pay=5 check");
    check(
        &g,
        "kind 0=Enchantment; has_type 1=Creature; has_type 2=Creature; has_type 3=Creature; \
               has_type 4=Creature; pt 1=3/3; pt 2=5/5; pt 3=1/1; pt 4=1/1",
    );
}

/// CR 122.1, 613.1f-g, 613.4c, 702.10b: counter grants feed P/T and
/// activation. CR 110.5: Druid's hexproof follows its tap status.
#[test]
fn counters_flying_and_untapped_source_gate_continuous_effects() {
    run_cases(&[
        (
            "granted flying and haste",
            &[RISHKAR, HIVE_TYRANT, GRAVITATIONAL_SHIFT],
            "any; 0H Rishkar, Peema Renegade; 0B Forest*3; 0B Grizzly Bears; 0B Winged Hive Tyrant; \
             0B Gravitational Shift; 1B Storm Crow; 1B Grizzly Bears",
            "chk pt 4=0/2; chk pt 8=0/2; play 0 pay=1..=3 prio; to_choice; t 0,4; settle; recover",
            "pt 0=5/3; has_kw 0=haste; can_mana 0=y; mana_abils 4=G; pt 4=5/3; pt 5=6/4; pt 7=3/2; \
             pt 8=0/2; no_kw 8=flying",
        ),
        (
            "untapped",
            &[PARADISE_DRUID],
            "any; 0B Paradise Druid",
            "chk has_kw 0=hexproof; mana 0; col G",
            "tap 0=y; no_kw 0=hexproof",
        ),
    ]);
}

#[test]
fn creature_types_in_addition_and_optional_animation() {
    const EMB: &str = "0B Embodiment of Insight; 0H Forest; 0B Island; libs Forest*6";
    run_cases(&[
        (
            "a Villain in addition, with haste, until end of turn",
            &[LOKIS_SCEPTER],
            "0H Loki's Scepter; 1B Grizzly Bears; 0B Mountain*3; libs Forest*6",
            "play 0 pay=2..=4 prio; to_choice; t 1; settle; chk ctrl 1=0; \
             chk subtypes 1=Bear,Villain; chk has_kw 1=haste; recover; next_turn",
            "ctrl 1=1; subtypes 1=Bear; no_kw 1=haste",
        ),
        (
            "you may have the land become a creature: accepted",
            &[EMBODIMENT],
            EMB,
            "land 1; to_choice; t 2; to_choice; chk reason=0:OptionalEffect; recover; opt y; settle",
            "pt 2=3/3; has_type 2=Land; has_type 2=Creature; subtypes 2=Island,Elemental; has_kw 2=haste",
        ),
        (
            "declined",
            &[EMBODIMENT],
            EMB,
            "land 1; to_choice; t 2; to_choice; opt n; settle",
            "kind 2=Land; no_pt 2=y; subtypes 2=Island",
        ),
    ]);
}
