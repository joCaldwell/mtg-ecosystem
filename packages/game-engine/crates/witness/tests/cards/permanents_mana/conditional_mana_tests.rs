//! Self-replacement conditional mana production (power>=4, land-played, Tron).
//! CR 106.6-7, 605.3b, 614.15.
use super::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const RAUCOUS: &str = record!("5be6f245-31cf-4294-ace0-ca6ce3463fed");
const ILYSIAN: &str = record!("5f2be3c2-060a-43e1-b63b-9cd3c78ffcb0");
const RIVER: &str = record!("8a83d284-75a0-4901-b7d9-c4b7586ee327");
const TOWER: &str = record!("32fbb638-ab14-4e8b-a07a-d4c44e3496f2");
const MINE: &str = record!("33e85a8a-86df-4cdc-a9cc-8cbabe92c3c0");
const POWER_PLANT: &str = record!("e11966cd-2ee3-4df4-b099-abf42dcdf0db");

/// CR 106.6-7, 614.15: live controlled power>=4 (fixed & any-color), land-played-this-turn
/// (direct & through Reflecting Pool), and assembled Urza's Tron compound conditions.
#[test]
fn conditional_mana_power_land_play_and_tron() {
    run_cases(&[
        (
            "Raucous Audience with own Dreadmaw adds GG",
            &[RAUCOUS],
            "any; 0B Raucous Audience; 0B Colossal Dreadmaw; 0B Grizzly Bears",
            "mana 0; req",
            "mana 0=G:2",
        ),
        (
            "Raucous Audience with opponent Dreadmaw adds G",
            &[RAUCOUS],
            "any; 0B Raucous Audience; 0>1B Colossal Dreadmaw; 0B Grizzly Bears",
            "mana 0; req",
            "mana 0=G:1",
        ),
        (
            "Ilysian Caryatid with own Dreadmaw adds BB",
            &[ILYSIAN],
            "any; 0B Ilysian Caryatid; 0B Colossal Dreadmaw; 0B Grizzly Bears",
            "mana 0; col B; req",
            "mana 0=B:2",
        ),
        (
            "Ilysian Caryatid with opponent Dreadmaw adds B",
            &[ILYSIAN],
            "any; 0B Ilysian Caryatid; 0>1B Colossal Dreadmaw; 0B Grizzly Bears",
            "mana 0; col B; req",
            "mana 0=B:1",
        ),
        (
            "River of Tears direct before land play adds U",
            &[RIVER],
            "any; 0B River of Tears; 0H Forest; 0B Reflecting Pool",
            "mana 0; req",
            "mana 0=U:1",
        ),
        (
            "River of Tears direct after land play adds B",
            &[RIVER],
            "any; 0B River of Tears; 0H Forest; 0B Reflecting Pool",
            "land 1; mana 0; req",
            "mana 0=B:1",
        ),
        (
            "Assembled Tron adds 3 + 2 + 2 colorless",
            &[TOWER, MINE, POWER_PLANT],
            "any; 0B Urza's Tower; 0B Urza's Mine; 0B Urza's Power Plant",
            "mana 0; req; mana 1; req; mana 2; req",
            "mana 0=C:7",
        ),
    ]);

    // Reflecting Pool sees River of Tears's live conditional colors ([U] vs [B, G]).
    for (play, offered, chosen) in [
        (false, &[Color::U][..], "U"),
        (true, &[Color::B, Color::G][..], "B"),
    ] {
        let mut g = setup(
            &[RIVER],
            "any; 0B River of Tears; 0H Forest; 0B Reflecting Pool",
        );
        if play {
            exec(&mut g, "land 1");
        }
        exec(&mut g, "mana 2");
        // A single legal colour is produced without a prompt.
        if offered.len() > 1 {
            assert_eq!(
                g.req().candidates,
                offered
                    .iter()
                    .map(|&color| Candidate::Color { color })
                    .collect::<Vec<_>>()
            );
            exec(&mut g, &format!("col {chosen}"));
        }
        exec(&mut g, "req; recover");
        check(&g, &format!("mana 0={chosen}:1"));
    }
}
