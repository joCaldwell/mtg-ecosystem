//! Scenario and pod admission: the configuration a game is prepared from.
use crate::engine::*;

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardSetup {
    pub id: CardId,
    pub oracle_id: String,
    pub owner: PlayerId,
    pub controller: PlayerId,
    pub zone: Zone,
}
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Scenario,
    Match,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioConfig {
    pub mode: Mode,
    pub players: PlayerCount,
    pub profile: String,
    pub commanders: Vec<CardId>,
    pub cards: Vec<CardSetup>,
    pub initial: ScenarioInitial,
}
/// Scenario inputs; these facts do not enable or disable rules.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioInitial {
    pub life: Seats<Quantity>,
    pub turn_step: TurnStep,
    /// Exact initial library membership and order for each seat.
    pub libraries: BTreeMap<PlayerId, Vec<CardId>>,
    /// The seed of a private board's library shuffles (CR 701.24a). A board
    /// without one has no randomness, and a shuffle there faults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<[u8; 32]>,
}
impl ScenarioInitial {
    /// Every player at 40 life, with an empty library. A match takes its life
    /// from its format, a board from the board.
    pub fn new(seating: Seating) -> Self {
        Self {
            life: seating.seats(|_| Quantity::from(40)),
            turn_step: TurnStep::PostcombatMain,
            libraries: seating.all().map(|seat| (seat, vec![])).collect(),
            seed: None,
        }
    }
    /// One player for each library.
    pub(crate) fn dealt<const N: usize>(libraries: [&[u32]; N]) -> Self {
        let libraries = Seats::from(libraries);
        let mut initial = Self::new(libraries.seating());
        for (seat, cards) in libraries.by_seat() {
            let cards = cards.iter().copied().map(CardId).collect();
            initial.libraries.insert(seat, cards);
        }
        initial
    }
}
impl ScenarioConfig {
    pub fn of(
        mode: Mode,
        profile: String,
        initial: ScenarioInitial,
        commanders: Vec<CardId>,
        cards: Vec<CardSetup>,
    ) -> Self {
        Self {
            mode,
            players: initial.life.seating().count(),
            profile,
            commanders,
            cards,
            initial,
        }
    }
    pub fn seating(&self) -> Seating {
        self.players.into()
    }
    pub fn turns_permanents() -> Self {
        Self::of(
            Mode::Scenario,
            "four-seat-turns-permanents-v1".into(),
            ScenarioInitial::dealt([&[4], &[5], &[6], &[7]]),
            vec![],
            (0..8)
                .map(|id| {
                    let owner = PlayerId(if id < 5 { 0 } else { (id - 4) as u8 });
                    CardSetup {
                        id: CardId(id),
                        oracle_id: if id == 2 { BEARS } else { FOREST }.into(),
                        owner,
                        controller: owner,
                        zone: match id {
                            0 => Zone::Battlefield,
                            1..=3 => Zone::Hand { owner },
                            _ => Zone::Library { owner },
                        },
                    }
                })
                .collect(),
        )
    }

    pub fn casting_reversal() -> Self {
        let mut config = Self::land_return();
        config.profile = "casting-mana-reversal-v1".into();
        config.cards[0].oracle_id = FOREST.into();
        config.cards.push(CardSetup {
            id: CardId(3),
            oracle_id: FOREST.into(),
            owner: PlayerId(0),
            controller: PlayerId(0),
            zone: Zone::Battlefield,
        });
        config
    }
    pub fn stack_response() -> Self {
        let mut config = Self::land_return();
        config.profile = "four-seat-instant-response-v1".into();
        for player in 1..4 {
            let land = CardId(2 * u32::from(player) + 1);
            let spell = CardId(land.0 + 1);
            config.cards.push(CardSetup {
                id: land,
                oracle_id: ISLAND.into(),
                owner: PlayerId(player),
                controller: PlayerId(player),
                zone: Zone::Battlefield,
            });
            config.cards.push(CardSetup {
                id: spell,
                oracle_id: SPELL.into(),
                owner: PlayerId(player),
                controller: PlayerId(player),
                zone: Zone::Hand {
                    owner: PlayerId(player),
                },
            });
        }
        config
    }

    pub fn commander_foundation() -> Self {
        let mut config = Self::land_return();
        config.profile = "commander-foundation-scenario-v1".into();
        config.commanders.push(CardId(3));
        config.cards.push(CardSetup {
            id: CardId(3),
            oracle_id: ISAMARU.into(),
            owner: PlayerId(0),
            controller: PlayerId(0),
            zone: Zone::Command { owner: PlayerId(0) },
        });
        config
    }
    pub fn land_return() -> Self {
        Self::of(
            Mode::Scenario,
            SCENARIO_PROFILE.into(),
            ScenarioInitial::dealt([&[], &[], &[], &[]]),
            vec![],
            vec![
                CardSetup {
                    id: CardId(0),
                    oracle_id: ISLAND.into(),
                    owner: PlayerId(0),
                    controller: PlayerId(0),
                    zone: Zone::Battlefield,
                },
                CardSetup {
                    id: CardId(1),
                    oracle_id: SPELL.into(),
                    owner: PlayerId(0),
                    controller: PlayerId(0),
                    zone: Zone::Hand { owner: PlayerId(0) },
                },
                CardSetup {
                    id: CardId(2),
                    oracle_id: BEARS.into(),
                    owner: PlayerId(1),
                    controller: PlayerId(2),
                    zone: Zone::Battlefield,
                },
            ],
        )
    }
}
#[derive(Clone)]
pub enum PreparedMatch {
    Profile(MatchConfig),
    Dynamic {
        seed: [u8; 32],
        starting_player: PlayerId,
    },
    /// A game under way: no setup, and randomness from `initial.seed`.
    Board(Arc<LoadedBoard>),
}

testkit_fields! {
    #[derive(Clone)]
    pub struct Prepared {
        pub(in crate::engine) match_source: Option<PreparedMatch>,
        pub(in crate::engine) catalog: Arc<Catalog>,
        pub(in crate::engine) listings: std::sync::OnceLock<Vec<Definition>>,
        pub(in crate::engine) catalog_digest: String,
        pub(in crate::engine) config: ScenarioConfig,
        pub(in crate::engine) profile_digest: String,
        pub(in crate::engine) names: Option<super::super::naming::NameTable>,
        #[cfg(feature = "testkit")]
        pub(in crate::engine) stack_limit: Option<usize>,
    }
}
impl RulesTxn {
    /// The seats this game began with, whoever has left (CR 800.1).
    pub fn seating(&self) -> Seating {
        self.prepared.seating()
    }
}
impl Prepared {
    /// The seats this game begins with, whoever leaves later (CR 800.1).
    pub fn seating(&self) -> Seating {
        self.config.seating()
    }
    /// The copies of `oracle_id` that `owner` brought, in the order fixed at
    /// the start, whatever zones they begin in.
    pub fn copies_of(&self, owner: PlayerId, oracle_id: &str) -> impl Iterator<Item = CardId> {
        let cards = self.config.cards.iter();
        cards
            .filter(move |card| card.owner == owner && card.oracle_id == oracle_id)
            .map(|card| card.id)
    }
    /// The card a loaded board's `handle` became.
    pub fn board_card(&self, handle: &BoardHandle) -> Option<CardId> {
        self.loaded_board()?.cards.get(handle).copied()
    }
    pub fn admit_pod(catalog: Catalog, config: MatchConfig) -> Result<Self, MatchAdmissionError> {
        let (pod, verified_digest) = validate_pod_with_digest(&catalog, &config)?;
        let catalog_digest = match verified_digest {
            Some(digest) => digest,
            None => {
                digest(&catalog).map_err(|detail| MatchAdmissionError::InvalidCatalog { detail })?
            }
        };
        let profile_digest = pod
            .identity_digest(&catalog_digest)
            .map_err(|detail| MatchAdmissionError::InvalidCatalog { detail })?;
        Ok(Self {
            listings: Default::default(),
            catalog: Arc::new(catalog),
            catalog_digest,
            config: pod.config,
            profile_digest,
            match_source: Some(PreparedMatch::Profile(pod.match_config)),
            names: None,
            #[cfg(feature = "testkit")]
            stack_limit: None,
        })
    }
    /// Admits a pod against an embedded profile's already-validated shared
    /// catalog without cloning or re-hashing the catalog. Only takes the
    /// shortcut when `profile` is the canonical embedded singleton resolved by
    /// `config.profile`; any cloned or mutated profile falls through to full
    /// catalog validation and hashing.
    pub fn admit_profile(
        profile: &MatchProfile,
        config: MatchConfig,
    ) -> Result<Self, MatchAdmissionError> {
        let Some(canonical) = match_profile(&config.profile) else {
            return Self::admit_pod(profile.catalog().clone(), config);
        };
        if !std::ptr::eq(profile, canonical) {
            return Self::admit_pod(profile.catalog().clone(), config);
        }
        let pod = validate_profile_pod(canonical, &config)?;
        let catalog_digest = canonical.catalog_sha256.clone();
        let profile_digest = pod
            .identity_digest(&catalog_digest)
            .map_err(|detail| MatchAdmissionError::InvalidCatalog { detail })?;
        Ok(Self {
            listings: Default::default(),
            catalog: canonical.catalog_arc(),
            catalog_digest,
            config: pod.config,
            profile_digest,
            match_source: Some(PreparedMatch::Profile(pod.match_config)),
            names: None,
            #[cfg(feature = "testkit")]
            stack_limit: None,
        })
    }
    /// Configuration for a match admitted through a fixed profile.
    pub fn match_config(&self) -> Option<&MatchConfig> {
        match self.match_source.as_ref()? {
            PreparedMatch::Profile(config) => Some(config),
            PreparedMatch::Dynamic { .. } | PreparedMatch::Board(_) => None,
        }
    }
    /// Where setup begins (CR 103); a game from a board is past it.
    pub(in crate::engine) fn match_start(&self) -> Option<([u8; 32], PlayerId)> {
        match self.match_source.as_ref()? {
            PreparedMatch::Profile(config) => Some((config.seed, config.starting_player)),
            PreparedMatch::Dynamic {
                seed,
                starting_player,
            } => Some((*seed, *starting_player)),
            PreparedMatch::Board(_) => None,
        }
    }
    /// Where each pass around the table starts. Not always turn 1's owner: the
    /// first player may leave during setup. Seat 0 without a match, a board
    /// included.
    pub(in crate::engine) fn first_player(&self) -> PlayerId {
        self.match_start().map_or(PlayerId(0), |(_, first)| first)
    }
    pub fn admit(catalog: Catalog, config: ScenarioConfig) -> Result<Self, String> {
        catalog.validate()?;
        if catalog.definitions.iter().any(|definition| {
            definition
                .capabilities
                .contains(&Capability::RandomPlayerDiscardV1)
        }) {
            return Err("random discard requires a seeded match".into());
        }
        // Admission-only exact fixture/pin table. It never selects runtime rules.
        let allowed = [
            (
                vec![
                    ScenarioConfig::land_return(),
                    ScenarioConfig::commander_foundation(),
                    ScenarioConfig::stack_response(),
                    ScenarioConfig::casting_reversal(),
                    ScenarioConfig::turns_permanents(),
                    ScenarioConfig::combat_game(),
                    ScenarioConfig::combat_interactions(),
                ],
                [ALLOWED.as_slice()].concat(),
            ),
            (
                vec![
                    ScenarioConfig::command_casting(),
                    ScenarioConfig::commander_lifecycle(),
                    ScenarioConfig::commander_exile(),
                    ScenarioConfig::commander_damage(),
                    ScenarioConfig::commander_damage_borrowed(),
                    ScenarioConfig::commander_library(),
                    ScenarioConfig::actions(),
                    ScenarioConfig::actions_borrowed(),
                    ScenarioConfig::actions_empty_library(),
                    ScenarioConfig::mixed_mana(),
                ],
                [
                    ALLOWED.as_slice(),
                    &[(PLAINS, PLAINS_DIGEST)],
                    &[(YARGLE, YARGLE_DIGEST)],
                    &[(TIME_EBB, TIME_EBB_DIGEST)],
                    ACTION_EXTRA.as_slice(),
                ]
                .concat(),
            ),
        ]
        .into_iter()
        .find_map(|(candidate, allowed)| {
            candidate
                .iter()
                .any(|candidate| candidate == &config)
                .then_some(allowed)
        })
        .ok_or("configuration is outside the reviewed scenarios; no match admission")?;
        if catalog.definitions.len() != allowed.len() {
            return Err("definition pool is not the closed reviewed scenario pool".into());
        }
        for d in &catalog.definitions {
            let expected = allowed
                .iter()
                .find(|(id, _)| *id == d.oracle_id)
                .ok_or("definition is not admitted")?
                .1;
            if digest(d)? != expected {
                return Err("definition digest is not admitted by this build/profile".into());
            }
        }
        let catalog_digest = digest(&catalog)?;
        let profile_digest = digest(&(SCENARIO_PROFILE, &allowed, &config))?;
        Ok(Self {
            match_source: None,
            listings: Default::default(),
            catalog: Arc::new(catalog),
            catalog_digest,
            config,
            profile_digest,
            names: None,
            #[cfg(feature = "testkit")]
            stack_limit: None,
        })
    }
    pub fn catalog_digest(&self) -> &str {
        &self.catalog_digest
    }
    pub fn profile_digest(&self) -> &str {
        &self.profile_digest
    }
    pub fn config(&self) -> &ScenarioConfig {
        &self.config
    }
}
