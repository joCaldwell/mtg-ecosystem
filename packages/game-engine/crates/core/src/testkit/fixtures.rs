//! Prebuilt four-seat scenario board configurations for white-box tests.

use super::{FixtureCatalog, oracle_id};
use crate::engine::{
    CardId, CardSetup, Mode, PlayerId, ScenarioConfig, ScenarioInitial, TurnStep, Zone,
};
use mtg_contracts::Quantity;

impl ScenarioConfig {
    pub fn effects() -> Self {
        let cards = (0..46)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=15 => 0,
                    16..=30 => 1,
                    31..=41 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: oracle_id(
                        FixtureCatalog::Match.get(),
                        match id {
                            0 => "Isamaru, Hound of Konda",
                            1 => "Yoked Ox",
                            2 | 18 => "Grizzly Bears",
                            3 => "Grizzly Bears",
                            4 | 19 | 39 | 42 => "Blood Artist",
                            5 | 24 => "Giant Growth",
                            6 => "Giant Growth",
                            7 => "Disfigure",
                            8 | 23 => "Lightning Bolt",
                            9 | 10 | 14 | 27 | 30 | 37 => "Forest",
                            11 | 15 => "Plains",
                            12 => "Swamp",
                            13 | 28 | 33..=36 | 40 | 41 | 43..=45 => "Mountain",
                            16 | 17 | 38 => "Grizzly Bears",
                            20 => "Unsummon",
                            21 => "Unsummon",
                            22 => "Unsummon",
                            31 | 32 => "Giant Growth",
                            _ => "Island",
                        },
                    )
                    .into(),
                    zone: match id {
                        5..=8 | 20..=24 | 31 | 32 => Zone::Hand { owner },
                        14 | 15 | 29 | 30 | 40 | 41 | 44 | 45 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([
                    &[14, 15],
                    &[29, 30],
                    &[40, 41],
                    &[44, 45],
                ]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-effects-v1".into(),
            commanders: vec![CardId(0)],
            cards,
        }
    }

    pub fn triggers() -> Self {
        let cards = (0..38)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=15 => 0,
                    16..=27 => 1,
                    28..=33 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: oracle_id(
                        FixtureCatalog::Match.get(),
                        match id {
                            0 => "Isamaru, Hound of Konda",
                            1 | 2 | 16 | 28 | 34 => "Blood Artist",
                            3 | 17 | 29 => "Essence Warden",
                            4 => "Elvish Visionary",
                            5 => "Grizzly Bears",
                            6 => "Grizzly Bears",
                            18 | 30 => "Grizzly Bears",
                            7 => "Swamp",
                            8 | 9 | 14 | 31 | 32 | 33 | 35 | 36 | 37 => "Forest",
                            10 => "Plains",
                            13 | 23 => "Mountain",
                            19 => "Lightning Bolt",
                            20 => "Unsummon",
                            21 => "Unsummon",
                            22 => "Unsummon",
                            _ => "Island",
                        },
                    )
                    .into(),
                    zone: match id {
                        4 | 19..=22 => Zone::Hand { owner },
                        14 | 15 | 26 | 27 | 32 | 33 | 36 | 37 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([
                    &[14, 15],
                    &[26, 27],
                    &[32, 33],
                    &[36, 37],
                ]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-triggers-v1".into(),
            commanders: vec![CardId(0)],
            cards,
        }
    }

    pub fn damage_life() -> Self {
        let cards = (0..35)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=13 | 34 => 0,
                    14..=25 => 1,
                    26..=30 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: oracle_id(
                        FixtureCatalog::Match.get(),
                        match id {
                            0 | 26 => "Grizzly Bears",
                            1 | 2 => "Swamp",
                            3 | 7 | 17 | 27 => "Mountain",
                            4 | 8 => "Plains",
                            9 => "Soul Feast",
                            10 => "Healing Hands",
                            11 | 20 | 28 => "Lightning Bolt",
                            14 => "Isamaru, Hound of Konda",
                            15 => "Grizzly Bears",
                            16 => "Grizzly Bears",
                            21 => "Unsummon",
                            22 => "Unsummon",
                            23 => "Unsummon",
                            34 => "Sacred Nectar",
                            _ => "Island",
                        },
                    )
                    .into(),
                    zone: match id {
                        9..=11 | 20..=23 | 28 | 34 => Zone::Hand { owner },
                        12 | 13 | 24 | 25 | 29 | 30 | 32 | 33 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([
                    &[12, 13],
                    &[24, 25],
                    &[29, 30],
                    &[32, 33],
                ]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-damage-life-v1".into(),
            commanders: vec![CardId(14)],
            cards,
        }
    }

    pub fn damage_life_low() -> Self {
        let mut c = Self::damage_life();
        c.initial.life = std::array::from_fn(|_| Quantity::from(4));
        c.profile = "four-seat-damage-life-low-v1".into();
        c
    }
}
