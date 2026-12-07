//! Immutable frozen catalogs and fresh private boards for white-box witnesses.
use super::*;
use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub enum FixtureCatalog {
    Base,
    Action,
    Match,
    Witness,
}

impl FixtureCatalog {
    pub fn admit(self, config: ScenarioConfig) -> Prepared {
        Prepared::admit(self.get().clone(), config).unwrap()
    }

    pub fn get(self) -> &'static Catalog {
        macro_rules! catalog {
            ($file:literal) => {{
                static CATALOG: OnceLock<Catalog> = OnceLock::new();
                CATALOG.get_or_init(|| {
                    Catalog::read(include_str!(concat!("../../../../tests/fixtures/", $file)))
                        .unwrap()
                })
            }};
        }
        match self {
            Self::Base => catalog!("expected-ir.json"),
            Self::Action => catalog!("expected-action-ir.json"),
            Self::Match => catalog!("expected-match-ir.json"),
            Self::Witness => catalog!("expected-witness-ir.json"),
        }
    }
}

pub fn oracle_id<'a>(catalog: &'a Catalog, name: &str) -> &'a str {
    &catalog
        .definitions
        .iter()
        .find(|d| d.name == name)
        .unwrap_or_else(|| panic!("missing fixture card {name:?}"))
        .oracle_id
}

pub struct Board {
    catalog: Catalog,
    config: ScenarioConfig,
}

impl Board {
    pub fn new(catalog: Catalog, profile: &str) -> Self {
        Self {
            catalog,
            config: ScenarioConfig {
                // No seat's library is stated yet; `prepare` requires all four.
                initial: ScenarioInitial {
                    libraries: BTreeMap::new(),
                    ..ScenarioInitial::default()
                },
                mode: Mode::Scenario,
                players: 4,
                profile: profile.into(),
                cards: Vec::new(),
                commanders: Vec::new(),
            },
        }
    }

    pub fn life(mut self, seat: PlayerId, life: Quantity) -> Self {
        self.config.initial.life[usize::from(seat.0)] = life;
        self
    }

    pub fn step(mut self, step: TurnStep) -> Self {
        self.config.initial.turn_step = step;
        self
    }

    pub fn card(mut self, name: &str, owner: u8, controller: u8, zone: Zone) -> Self {
        let id = CardId(u32::try_from(self.config.cards.len()).unwrap());
        if let Zone::Library { owner } = zone {
            self.config
                .initial
                .libraries
                .entry(owner)
                .or_default()
                .push(id);
        }
        self.config.cards.push(CardSetup {
            id,
            oracle_id: oracle_id(&self.catalog, name).into(),
            owner: PlayerId(owner),
            controller: PlayerId(controller),
            zone,
        });
        self
    }

    pub fn permanent_or_hand(self, name: &str, owner: u8, controller: u8, hand: bool) -> Self {
        self.card(
            name,
            owner,
            controller,
            if hand {
                Zone::Hand {
                    owner: PlayerId(owner),
                }
            } else {
                Zone::Battlefield
            },
        )
    }

    /// `count` copies of `name` in each of the four seats' libraries.
    pub fn libraries(mut self, name: &str, count: usize) -> Self {
        for seat in 0..self.config.players {
            for _ in 0..count {
                self = self.card(
                    name,
                    seat,
                    seat,
                    Zone::Library {
                        owner: PlayerId(seat),
                    },
                );
            }
        }
        self
    }

    /// Seed the board's library shuffles (CR 701.24a).
    pub fn seed(mut self, seed: [u8; 32]) -> Self {
        self.config.initial.seed = Some(seed);
        self
    }

    /// One card on top of `owner`'s library, below any added before it.
    pub fn library_card(self, name: &str, owner: u8) -> Self {
        self.card(
            name,
            owner,
            owner,
            Zone::Library {
                owner: PlayerId(owner),
            },
        )
    }

    pub fn commander(mut self, id: CardId) -> Self {
        self.config.commanders.push(id);
        self
    }

    /// Every seat whose library is not stated yet has an empty one, on
    /// purpose: the witness reaches no draw there, or a draw from it is the
    /// claim (CR 704.5b).
    pub fn empty_libraries(mut self) -> Self {
        for seat in 0..self.config.players {
            self.config
                .initial
                .libraries
                .entry(PlayerId(seat))
                .or_default();
        }
        self
    }

    /// The game is always four seats (`Game::new` seats four players), so each
    /// seat's library must be stated: by `libraries`, a library card, or
    /// `empty_libraries`.
    #[track_caller]
    pub fn prepare(self) -> Prepared {
        for seat in 0..self.config.players {
            assert!(
                self.config.initial.libraries.contains_key(&PlayerId(seat)),
                "seat {seat}'s library is not stated; stock it or call empty_libraries()"
            );
        }
        witness_scenario(self.catalog, self.config)
    }
}
