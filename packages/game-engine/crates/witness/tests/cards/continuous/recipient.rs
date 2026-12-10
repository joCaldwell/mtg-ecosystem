//! Per-recipient mana value, additive animation and timestamps (CR 202.3, 611.3a, 613.6–8).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const OPALESCENCE: &str = record!("59489b46-9d02-4f3c-bcd0-884e7605e9a5");
const STARFIELD: &str = record!("922d603e-6623-4455-b91f-fad76f94045a");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");
const SPHERE: &str = record!("92f6c063-a740-4c3c-a60a-569fd298854d");
const SUN_CLASP: &str = record!("cb8f5ee4-285a-4c37-adcb-514b3e4bdad3");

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
