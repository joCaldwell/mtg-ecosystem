//! Exact reviewed configurations, not arbitrary setup or deck admission.
//! Setup facts are bound by the profile identity and complete config equality.
//! Each seat's library order is part of that identity, including empty libraries.
//! See docs/game-engine-architecture.md#catalogs-and-build-identity and docs/game-engine-evidence.md for source/policy pins.
use super::*;

impl ScenarioConfig {
    pub fn actions() -> Self {
        let cards = (0..23)
            .map(|id| {
                let owner = PlayerId(match id {
                    0 | 1 | 5 | 10 | 11 | 14 | 17 | 18 => 1,
                    12 | 19 | 20 => 2,
                    13 | 21 | 22 => 3,
                    _ => 0,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: match id {
                        0 => ISAMARU,
                        1 => BEARS,
                        2 => SWAMP,
                        3 => FOREST,
                        4 => EDICT,
                        5 => BEARS,
                        6 => TIME_EBB,
                        10 | 17 | 18 => PLAINS,
                        14 => SPELL,
                        _ => ISLAND,
                    }
                    .into(),
                    zone: match id {
                        4 | 6 | 14 => Zone::Hand { owner },
                        15..=22 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([
                    &[15, 16],
                    &[17, 18],
                    &[19, 20],
                    &[21, 22],
                ]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-actions-v1".into(),
            commanders: vec![CardId(0)],
            cards,
        }
    }
    pub fn actions_borrowed() -> Self {
        let mut config = Self::actions();
        config.profile = "four-seat-actions-borrowed-v1".into();
        config.cards[5].owner = PlayerId(2);
        config
    }
    pub fn actions_empty_library() -> Self {
        let mut config = Self::actions();
        config.profile = "four-seat-actions-empty-library-v1".into();
        config
            .cards
            .retain(|card| !matches!(card.id, CardId(17) | CardId(18)));
        config
            .initial
            .libraries
            .get_mut(&PlayerId(1))
            .unwrap()
            .clear();
        config
    }
    pub fn mixed_mana() -> Self {
        let cards = (0..26)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=10 | 18 | 19 => 0,
                    11..=15 | 20 | 21 => 1,
                    16 | 22 | 23 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: match id {
                        0 => YARGLE,
                        1..=4 | 18 => SWAMP,
                        5..=9 | 19 => FOREST,
                        10 => EDICT,
                        11 => ISAMARU,
                        12 => BEARS,
                        13 => BEARS,
                        15 => SPELL,
                        _ => ISLAND,
                    }
                    .into(),
                    zone: match id {
                        0 => Zone::Command { owner },
                        10 | 15 => Zone::Hand { owner },
                        18..=25 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([
                    &[18, 19],
                    &[20, 21],
                    &[22, 23],
                    &[24, 25],
                ]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-mixed-mana-v1".into(),
            commanders: vec![CardId(0), CardId(11)],
            cards,
        }
    }

    pub fn commander_damage() -> Self {
        let cards = (0..14)
            .map(|id| {
                let owner = PlayerId(match id {
                    0 | 1 | 6 | 7 => 0,
                    2 | 3 | 8 | 9 => 1,
                    4 | 10 | 11 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: match id {
                        0 => YARGLE,
                        1 | 6 | 7 => FOREST,
                        3 => SPELL,
                        _ => ISLAND,
                    }
                    .into(),
                    zone: match id {
                        3 => Zone::Hand { owner },
                        6..=13 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([
                    &[6, 7],
                    &[8, 9],
                    &[10, 11],
                    &[12, 13],
                ]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-commander-damage-v1".into(),
            commanders: vec![CardId(0)],
            cards,
        }
    }
    pub fn commander_damage_borrowed() -> Self {
        let mut config = Self::commander_damage();
        config.profile = "four-seat-commander-damage-borrowed-v1".into();
        config.cards[0].controller = PlayerId(1);
        config
    }
    pub fn commander_library() -> Self {
        let cards = (0..17)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=3 | 8 | 9 => 0,
                    4 | 5 | 10 | 11 => 1,
                    6 | 12 | 13 | 16 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: match id {
                        0 => TIME_EBB,
                        4 => ISAMARU,
                        5 | 10 | 11 => PLAINS,
                        16 => BEARS,
                        _ => ISLAND,
                    }
                    .into(),
                    zone: match id {
                        0 => Zone::Hand { owner },
                        8..=15 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([
                    &[8, 9],
                    &[10, 11],
                    &[12, 13],
                    &[14, 15],
                ]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-commander-library-v1".into(),
            commanders: vec![CardId(4)],
            cards,
        }
    }

    pub fn command_casting() -> Self {
        let cards = (0..14)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=5 | 13 => 0,
                    6 | 7 | 10 => 1,
                    8 | 11 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    owner,
                    controller: owner,
                    oracle_id: match id {
                        0 => ISAMARU,
                        1..=5 | 13 => PLAINS,
                        7 => SPELL,
                        _ => ISLAND,
                    }
                    .into(),
                    zone: match id {
                        0 => Zone::Command { owner },
                        7 => Zone::Hand { owner },
                        10..=13 => Zone::Library { owner },
                        _ => Zone::Battlefield,
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([&[13], &[10], &[11], &[12]]),
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-commander-casting-v1".into(),
            commanders: vec![CardId(0)],
            cards,
        }
    }
    pub fn commander_lifecycle() -> Self {
        let mut config = Self::command_casting();
        config.profile = "four-seat-commander-lifecycle-v1".into();
        config.cards[0].zone = Zone::Battlefield;
        config.cards.push(CardSetup {
            id: CardId(14),
            oracle_id: BEARS.into(),
            owner: PlayerId(1),
            controller: PlayerId(1),
            zone: Zone::Battlefield,
        });
        config
    }
    pub fn commander_exile() -> Self {
        let mut config = Self::commander_lifecycle();
        config.profile = "four-seat-commander-exile-v1".into();
        config.cards[0].controller = PlayerId(1);
        config
    }

    pub fn combat_game() -> Self {
        let cards = (0..27)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=6 => 0,
                    7..=10 => 1,
                    11..=16 => 2,
                    _ => 3,
                });
                let oracle_id = match id {
                    1 | 3 | 8 | 12 | 14 => BEARS,
                    9 | 18 => SPELL,
                    7 | 10 | 17 | 19..=26 => ISLAND,
                    _ => FOREST,
                };
                let zone = match id {
                    0 | 1 | 7 | 8 | 11 | 12 | 17 => Zone::Battlefield,
                    4..=6 | 10 | 15 | 16 | 26 => Zone::Library { owner },
                    _ => Zone::Hand { owner },
                };
                CardSetup {
                    id: CardId(id),
                    oracle_id: oracle_id.into(),
                    owner,
                    controller: owner,
                    zone,
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                life: [6, 2, 2, 2].map(Quantity::from),
                turn_step: TurnStep::PrecombatMain,
                libraries: ScenarioInitial::library_orders([&[6, 4, 5], &[10], &[16, 15], &[26]]),
                seed: None,
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-combat-game-v1".into(),
            commanders: vec![],
            cards,
        }
    }

    pub fn combat_interactions() -> Self {
        let cards = (0..8)
            .map(|id| {
                let owner = PlayerId(match id {
                    0..=2 => 0,
                    3 | 4 => 1,
                    5 => 2,
                    _ => 3,
                });
                CardSetup {
                    id: CardId(id),
                    oracle_id: match id {
                        6 => ISLAND,
                        7 => SPELL,
                        _ => BEARS,
                    }
                    .into(),
                    owner,
                    controller: owner,
                    zone: if id == 7 {
                        Zone::Hand { owner }
                    } else {
                        Zone::Battlefield
                    },
                }
            })
            .collect();
        Self {
            initial: ScenarioInitial {
                life: [6, 2, 2, 2].map(Quantity::from),
                turn_step: TurnStep::PrecombatMain,
                ..ScenarioInitial::default()
            },
            mode: Mode::Scenario,
            players: 4,
            profile: "four-seat-combat-interactions-v1".into(),
            commanders: vec![],
            cards,
        }
    }

    pub(super) fn initial_life(&self, player: PlayerId) -> Quantity {
        self.initial.life[player.0 as usize].clone()
    }

    pub(super) fn initial_turn_step(&self) -> TurnStep {
        self.initial.turn_step
    }

    pub(super) fn initial_library_sizes(&self) -> [u32; 4] {
        std::array::from_fn(|seat| {
            self.initial
                .libraries
                .get(&PlayerId(seat as u8))
                .map_or(0, |cards| cards.len() as u32)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        Catalog::read(include_str!("../../../../tests/fixtures/expected-ir.json")).unwrap()
    }

    #[test]
    fn frozen_combat_setup_has_explicit_order_and_monochromatic_mana() {
        let catalog = catalog();
        for config in [
            ScenarioConfig::combat_game(),
            ScenarioConfig::combat_interactions(),
        ] {
            assert_eq!(config.initial_turn_step(), TurnStep::PrecombatMain);
            assert!(config.commanders.is_empty());
            let libraries = &config.initial.libraries;
            for seat in 0..4 {
                let player = PlayerId(seat);
                assert_eq!(
                    config.initial_life(player),
                    Quantity::from(if seat == 0 { 6 } else { 2 })
                );
                let owned = config
                    .cards
                    .iter()
                    .filter(|card| card.owner == player)
                    .collect::<Vec<_>>();
                assert!(owned.len() <= 16);
                assert!(owned.iter().all(|card| card.controller == player));
                let actual = owned
                    .iter()
                    .filter(|card| card.zone == (Zone::Library { owner: player }))
                    .map(|card| card.id)
                    .collect::<BTreeSet<_>>();
                let explicit = libraries[&player].iter().copied().collect::<BTreeSet<_>>();
                assert_eq!(actual, explicit);
                assert_eq!(explicit.len(), libraries[&player].len());
                let colors = owned
                    .iter()
                    .filter_map(|card| {
                        let definition = catalog
                            .definitions
                            .iter()
                            .find(|d| d.oracle_id == card.oracle_id)
                            .unwrap();
                        (definition.characteristics.kind == CardKind::Land).then(|| {
                            basic_land_color(&definition.characteristics.subtypes[0]).unwrap()
                        })
                    })
                    .collect::<BTreeSet<_>>();
                assert!(
                    colors.len() <= 1,
                    "generic payment must have no color choice"
                );
                assert!(
                    colors
                        .iter()
                        .all(|color| *color == if seat % 2 == 0 { Color::G } else { Color::U })
                );
            }
        }
        let game = ScenarioConfig::combat_game();
        assert_eq!(game.cards.len(), 27);
        assert_eq!(
            game.initial.libraries[&PlayerId(0)],
            vec![CardId(6), CardId(4), CardId(5)]
        );
        assert_eq!(
            game.initial.libraries[&PlayerId(2)],
            vec![CardId(16), CardId(15)]
        );
        assert_eq!(ScenarioConfig::combat_interactions().cards.len(), 8);
    }

    #[test]
    fn combat_admission_binds_the_reviewed_library_order() {
        let mut config = ScenarioConfig::combat_game();
        config
            .initial
            .libraries
            .get_mut(&PlayerId(0))
            .unwrap()
            .swap(0, 1);
        assert!(Prepared::admit(catalog(), config).is_err());
    }

    #[test]
    fn combat_admission_rejects_every_unreviewed_setup_mutation() {
        for config in [
            ScenarioConfig::combat_game(),
            ScenarioConfig::combat_interactions(),
        ] {
            assert!(Prepared::admit(catalog(), config.clone()).is_ok());
            type Mutation = fn(&mut ScenarioConfig);
            let mutations: Vec<Mutation> = vec![
                |c| c.mode = Mode::CommanderMatch,
                |c| c.players = 3,
                |c| c.profile.push_str("-unreviewed"),
                |c| c.commanders.push(CardId(1)),
                |c| c.cards[0].controller = PlayerId(1),
                |c| c.cards[0].owner = PlayerId(1),
                |c| c.cards[0].zone = Zone::Hand { owner: PlayerId(0) },
                |c| c.cards[0].oracle_id = ISLAND.into(),
                |c| c.cards[0].id = CardId(99),
                |c| {
                    c.cards.pop();
                },
                |c| c.cards.push(c.cards[0].clone()),
                |c| c.cards.reverse(),
                |c| {
                    c.initial.libraries.remove(&PlayerId(0));
                },
            ];
            for mutation in mutations {
                let mut changed = config.clone();
                mutation(&mut changed);
                assert!(Prepared::admit(catalog(), changed).is_err());
            }
            let mut changed_catalog = catalog();
            let bears = changed_catalog
                .definitions
                .iter_mut()
                .find(|d| d.oracle_id == BEARS)
                .unwrap();
            bears.characteristics.power = Some(Quantity::from(3));
            // Structurally valid lowering is not exact-definition admission.
            changed_catalog.validate().unwrap();
            assert!(Prepared::admit(changed_catalog, config).is_err());
        }
    }
}
