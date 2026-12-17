//! Immutable frozen catalogs and fresh private boards for white-box witnesses.
use super::*;
use std::sync::OnceLock;

/// Frozen fixture catalogs embedded in `mtg-core` for deterministic tests.
#[derive(Clone, Copy)]
pub enum FixtureCatalog {
    Base,
    Action,
    Match,
    Witness,
}

impl FixtureCatalog {
    /// Admit a scenario configuration against this frozen catalog.
    pub fn admit(self, config: ScenarioConfig) -> Prepared {
        Prepared::admit(self.get().clone(), config).unwrap()
    }

    /// Borrow the lazily parsed frozen catalog.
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

    fn prepared(self) -> PreparedCatalog {
        macro_rules! prepared {
            ($variant:expr) => {{
                static PREPARED: OnceLock<PreparedCatalog> = OnceLock::new();
                PREPARED
                    .get_or_init(|| PreparedCatalog::new($variant.get().clone()))
                    .clone()
            }};
        }
        match self {
            Self::Base => prepared!(Self::Base),
            Self::Action => prepared!(Self::Action),
            Self::Match => prepared!(Self::Match),
            Self::Witness => prepared!(Self::Witness),
        }
    }
}

/// Look up a card's oracle ID by exact name in `catalog`.
pub fn oracle_id<'a>(catalog: &'a Catalog, name: &str) -> &'a str {
    &catalog
        .definitions
        .iter()
        .find(|d| d.name == name)
        .unwrap_or_else(|| panic!("missing fixture card {name:?}"))
        .oracle_id
}

/// Fluent four-seat private scenario builder assigning sequential `CardId`s.
pub struct Board {
    catalog: PreparedCatalog,
    config: ScenarioConfig,
}

impl Board {
    /// Start an empty four-seat board with `catalog` and `profile`.
    pub fn new(catalog: impl Into<PreparedCatalog>, profile: &str) -> Self {
        Self {
            catalog: catalog.into(),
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

    /// Start a precombat-main board with `catalog` and `profile`.
    pub fn from_catalog(catalog: impl Into<PreparedCatalog>, profile: &str) -> Self {
        Self::new(catalog, profile).step(TurnStep::PrecombatMain)
    }

    /// Start a precombat-main board backed by `FixtureCatalog::Witness`.
    pub fn witness(profile: &str) -> Self {
        Self::from_catalog(FixtureCatalog::Witness.prepared(), profile)
    }

    /// Set `seat`'s starting life total.
    pub fn life(mut self, seat: PlayerId, life: Quantity) -> Self {
        self.config.initial.life[usize::from(seat.0)] = life;
        self
    }

    /// Set the starting turn step.
    pub fn step(mut self, step: TurnStep) -> Self {
        self.config.initial.turn_step = step;
        self
    }

    /// Place one card in `zone` with explicit `owner` and `controller`.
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
            oracle_id: oracle_id(self.catalog.catalog(), name).into(),
            owner: PlayerId(owner),
            controller: PlayerId(controller),
            zone,
        });
        self
    }

    /// Place `name` in `seat`'s hand (owned and controlled by `seat`).
    pub fn hand(self, seat: u8, name: &str) -> Self {
        self.card(
            name,
            seat,
            seat,
            Zone::Hand {
                owner: PlayerId(seat),
            },
        )
    }

    /// Place `name` on the battlefield owned and controlled by `seat`.
    pub fn battlefield(self, seat: u8, name: &str) -> Self {
        self.card(name, seat, seat, Zone::Battlefield)
    }

    /// Place `count` copies of `name` on the battlefield under `seat`.
    pub fn battlefield_n(mut self, seat: u8, name: &str, count: usize) -> Self {
        for _ in 0..count {
            self = self.battlefield(seat, name);
        }
        self
    }

    /// Place `name` in `owner`'s hand when `hand` is true, else battlefield.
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

    /// Place `count` copies of `name` in each of the four seats' libraries.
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

    /// Place one card on top of `owner`'s library, below any added before it.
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

    /// Mark `id` as a commander in this scenario.
    pub fn commander(mut self, id: CardId) -> Self {
        self.config.commanders.push(id);
        self
    }

    /// Leave every seat without stated library cards with an empty library.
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

    /// Validate all four libraries are stated and construct `Prepared`.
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

    /// Prepare this board and construct a `Game` in `mode`.
    #[track_caller]
    pub fn game(self, mode: TraceMode) -> Game {
        Game::with_trace(self.prepare(), mode)
    }

    /// Prepare a `Detailed` game and advance to its first decision.
    #[track_caller]
    pub fn start(self) -> Game {
        let mut game = self.game(TraceMode::Detailed);
        Driver::request(&mut game, u64::MAX);
        game
    }
}
