//! Finite legal-deck construction, separate from injected scenario admission.
//! CR 100.2, 903.3–.7: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::format::FormatId;
use std::fmt;
include!(concat!(env!("OUT_DIR"), "/catalog_sizes.rs"));

pub use crate::profile_data::*;
include!(concat!(env!("OUT_DIR"), "/match_profiles.rs"));
pub fn match_profile(name: &str) -> Option<&'static MatchProfile> {
    if name == super::dynamic_admission::DYNAMIC_PROFILE {
        return None;
    }
    MATCH_PROFILES.iter().find(|p| p.name == name)
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatchConfig {
    /// Which cards: a reviewed pool, or every card that executes.
    pub profile: String,
    /// Which rules of deck construction, starting life and commanders.
    pub format: FormatId,
    pub decks: Seats<Decklist>,
    pub starting_player: PlayerId,
    /// Trusted host input. Never include actual seed/order in player views.
    pub seed: [u8; 32],
}
impl MatchConfig {
    pub fn for_profile(
        name: &str,
        seed: [u8; 32],
        starting_player: PlayerId,
    ) -> Result<Self, MatchAdmissionError> {
        let p = match_profile(name).ok_or(MatchAdmissionError::UnsupportedProfile)?;
        Ok(Self {
            profile: p.name.clone(),
            format: FormatId::of_fixed_profiles(),
            decks: p.decks.clone(),
            starting_player,
            seed,
        })
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case", deny_unknown_fields)]
pub enum MatchAdmissionError {
    UnsupportedProfile,
    InvalidStartingPlayer,
    InvalidPlayerCount {
        players: usize,
    },
    InvalidCatalog {
        detail: String,
    },
    InvalidCount {
        player: PlayerId,
        oracle_id: String,
        count: u32,
    },
    InvalidDeckSize {
        player: PlayerId,
        total: u64,
    },
    BannedCard {
        player: PlayerId,
        oracle_id: String,
        name: String,
    },
    UnsupportedCard {
        player: PlayerId,
        oracle_id: String,
    },
    UnsupportedCommander {
        player: PlayerId,
        oracle_id: String,
    },
    CommanderCount {
        player: PlayerId,
        count: u32,
    },
    TooManyCopies {
        player: PlayerId,
        name: String,
    },
    ColorIdentity {
        player: PlayerId,
        oracle_id: String,
    },
    BasicLandColor {
        player: PlayerId,
        oracle_id: String,
    },
}
impl fmt::Display for MatchAdmissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

testkit_fields! {
    /// Construction is private; successful validation is the only way to produce
    /// this immutable initialization description. It is not deserialized from a client.
    #[derive(Clone, Debug)]
    pub struct ValidatedPod {
        pub(super) config: ScenarioConfig,
        pub(super) match_config: MatchConfig,
    }
}
impl ValidatedPod {
    pub fn normalized_config(&self) -> &MatchConfig {
        &self.match_config
    }
    pub fn physical_config(&self) -> &ScenarioConfig {
        &self.config
    }
    /// `catalog_sha256` is the admitted catalog's digest: a reviewed
    /// profile's pinned pool, or a dynamic pod's projection.
    pub fn identity_digest(&self, catalog_sha256: &str) -> Result<String, String> {
        if self.match_config.profile == super::dynamic_admission::HOSTED_DYNAMIC_PROFILE {
            return digest(&(
                &self.match_config.profile,
                catalog_sha256,
                super::dynamic_admission::dynamic_policy_digest(self.match_config.format)?,
                &self.match_config,
            ));
        }
        let p = match_profile(&self.match_config.profile).ok_or("unknown profile")?;
        digest(&(
            &p.name,
            &p.catalog_sha256,
            p,
            p.policy_digest(),
            &self.match_config,
        ))
    }
}
/// CR 903.3: a commander is a legendary creature card, Vehicle card, or
/// Spacecraft card with a power/toughness box.
pub(super) fn commander_eligible(card: &Definition) -> bool {
    let c = &card.characteristics;
    let subtype = |name: &str| c.subtypes.iter().any(|s| s == name);
    c.legendary
        && (c.kind == CardKind::Creature
            || subtype("Vehicle")
            || subtype("Spacecraft") && card.has_station_box())
}

/// What a deck breaks of its format's construction rules, whatever its cards do.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ConstructionFault<'a> {
    /// CR 100.2a, 903.5a: too few or too many cards for the format.
    Size,
    /// CR 100.4a: more cards in the sideboard than the format allows.
    Sideboard,
    /// More cards than one player can own in a hosted game.
    TooManyCards,
    /// CR 903.3, 903.5: not the format's number of commanders, each one card.
    Commanders { count: u32 },
    /// CR 100.2a, 201.3b, 903.5b: more copies of one English name than allowed.
    Copies { oracle_id: &'a str, name: &'a str },
}

/// `cards` holds every card of the deck with its commanders. Copies are counted
/// over the deck and `sideboard` together (CR 100.4a), for the cards that compiled.
pub(super) fn construction_faults<'a>(
    format: FormatId,
    commanders: &[&str],
    cards: &BTreeMap<&'a str, u64>,
    sideboard: &BTreeMap<&'a str, u64>,
    definition: impl Fn(&str) -> Option<&'a Definition>,
) -> Vec<ConstructionFault<'a>> {
    let mut faults = vec![];
    let total: u64 = cards.values().sum();
    if !format.deck.holds(total) {
        faults.push(ConstructionFault::Size);
    } else if total > capacities::OWNED_LIMIT as u64 {
        faults.push(ConstructionFault::TooManyCards);
    }
    if sideboard.values().sum::<u64>() > u64::from(format.sideboard) {
        faults.push(ConstructionFault::Sideboard);
    }
    let copies = |id: &str| cards.get(id).copied().unwrap_or(0);
    let counted = match &format.commanders {
        Some(rule) => (1..=rule.max).contains(&commanders.len()),
        None => commanders.is_empty(),
    };
    let distinct = commanders.iter().collect::<BTreeSet<_>>().len() == commanders.len();
    if !counted || !distinct {
        let count = commanders.len() as u32;
        faults.push(ConstructionFault::Commanders { count });
    } else if let Some(id) = commanders.iter().find(|id| copies(id) != 1) {
        let count = u32::try_from(copies(id)).unwrap_or(u32::MAX);
        faults.push(ConstructionFault::Commanders { count });
    }
    // CR 100.2a, 113.6n: all printings of an English name share one
    // limit. A missing maximum is unlimited, a missing rule uses the format.
    let mut named = BTreeMap::new();
    for (id, count) in cards.iter().chain(sideboard) {
        let Some(d) = definition(id).filter(|d| !d.characteristics.basic) else {
            continue;
        };
        let cap = d
            .deck_limit
            .map_or(Some(format.copies), |limit| limit.maximum.map(|n| n.get()));
        let (total, limit, ids) =
            named
                .entry(d.name.as_str())
                .or_insert((0u64, cap, BTreeSet::new()));
        *total += count;
        if *limit != cap {
            *limit = Some(0);
        }
        ids.insert(*id);
    }
    for (name, (total, limit, ids)) in named {
        if limit.is_some_and(|cap| total > u64::from(cap)) {
            faults.extend(
                ids.into_iter()
                    .map(|oracle_id| ConstructionFault::Copies { oracle_id, name }),
            );
        }
    }
    faults
}

pub(super) fn deck_color_violations(
    card: &Characteristics,
    commander_colors: &[Color],
) -> (bool, bool) {
    let outside_identity = card
        .color_identity
        .iter()
        .any(|c| !commander_colors.contains(c));
    // CR 903.5d applies independently, including to nonbasic lands.
    let outside_land_colors = card
        .subtypes
        .iter()
        .filter_map(|s| basic_land_color(s))
        .any(|c| !commander_colors.contains(&c));
    (outside_identity, outside_land_colors)
}

fn validate_deck_colors(
    player: PlayerId,
    id: &str,
    card: &Characteristics,
    commander_colors: &[Color],
) -> Result<(), MatchAdmissionError> {
    let (outside_identity, outside_land_colors) = deck_color_violations(card, commander_colors);
    if outside_identity {
        return Err(MatchAdmissionError::ColorIdentity {
            player,
            oracle_id: id.into(),
        });
    }
    if outside_land_colors {
        return Err(MatchAdmissionError::BasicLandColor {
            player,
            oracle_id: id.into(),
        });
    }
    Ok(())
}
/// The cards a pod is admitted with: a reviewed profile with its fixed pool,
/// or the hosted dynamic profile whose catalog is exactly its decks' projection
/// of the bulk catalog, every definition of which executes.
enum PodRules {
    Profile(&'static MatchProfile),
    Dynamic,
}
impl PodRules {
    fn of(profile: &str) -> Result<Self, MatchAdmissionError> {
        if profile == super::dynamic_admission::HOSTED_DYNAMIC_PROFILE {
            return Ok(Self::Dynamic);
        }
        match_profile(profile)
            .map(Self::Profile)
            .ok_or(MatchAdmissionError::UnsupportedProfile)
    }
    fn ban(&self, player: PlayerId, id: &str) -> Result<(), MatchAdmissionError> {
        let name = match self {
            Self::Profile(p) => p.banned_commander_card(id),
            // The bulk catalog's legalities refused it when the match was made.
            Self::Dynamic => None,
        };
        match name {
            Some(name) => Err(MatchAdmissionError::BannedCard {
                player,
                oracle_id: id.into(),
                name: name.into(),
            }),
            None => Ok(()),
        }
    }
    fn check_catalog(
        &self,
        catalog: &Catalog,
        config: &MatchConfig,
    ) -> Result<Option<String>, String> {
        match self {
            Self::Profile(profile) => {
                catalog.validate()?;
                let catalog_digest = digest(catalog)?;
                if catalog_digest != profile.catalog_sha256 {
                    return Err(format!(
                        "catalog differs from reviewed {} pool: expected {} definitions, received {}",
                        profile.name,
                        reviewed_catalog_size(&profile.catalog_sha256)
                            .ok_or("missing reviewed catalog metadata")?,
                        catalog.definitions.len(),
                    ));
                }
                Ok(Some(catalog_digest))
            }
            Self::Dynamic => {
                // Attached: the presentation reads each card's pinned source.
                catalog.validate()?;
                let decks = config
                    .decks
                    .iter()
                    .flat_map(|deck| &deck.cards)
                    .map(|row| row.oracle_id.as_str())
                    .collect::<BTreeSet<_>>();
                let pool = catalog
                    .definitions
                    .iter()
                    .map(|d| d.oracle_id.as_str())
                    .collect::<BTreeSet<_>>();
                if decks != pool || pool.len() != catalog.definitions.len() {
                    return Err("catalog is not the projection of the pod's decks".into());
                }
                Ok(None)
            }
        }
    }
}
pub fn validate_pod(
    catalog: &Catalog,
    config: &MatchConfig,
) -> Result<ValidatedPod, MatchAdmissionError> {
    validate_pod_with_digest(catalog, config).map(|(pod, _)| pod)
}

pub(super) fn validate_pod_with_digest(
    catalog: &Catalog,
    config: &MatchConfig,
) -> Result<(ValidatedPod, Option<String>), MatchAdmissionError> {
    let rules = PodRules::of(&config.profile)?;
    if !config.decks.seating().has(config.starting_player) {
        return Err(MatchAdmissionError::InvalidStartingPlayer);
    }
    let verified_digest = rules
        .check_catalog(catalog, config)
        .map_err(|detail| MatchAdmissionError::InvalidCatalog { detail })?;
    let pod = validate_pod_decks(rules, catalog, config)?;
    Ok((pod, verified_digest))
}

/// Validates a pod config against the canonical embedded profile's
/// already-validated catalog (skipping redundant catalog validation and hashing).
pub(in crate::engine) fn validate_profile_pod(
    profile: &'static MatchProfile,
    config: &MatchConfig,
) -> Result<ValidatedPod, MatchAdmissionError> {
    if config.profile != profile.name {
        return Err(MatchAdmissionError::UnsupportedProfile);
    }
    if !config.decks.seating().has(config.starting_player) {
        return Err(MatchAdmissionError::InvalidStartingPlayer);
    }
    validate_pod_decks(PodRules::Profile(profile), profile.catalog(), config)
}

fn validate_pod_decks(
    rules: PodRules,
    catalog: &Catalog,
    config: &MatchConfig,
) -> Result<ValidatedPod, MatchAdmissionError> {
    let format = config.format;
    if matches!(rules, PodRules::Profile(_)) && format != FormatId::of_fixed_profiles() {
        return Err(MatchAdmissionError::UnsupportedProfile);
    }
    let players = config.decks.len();
    if !format.players.seats(players) {
        return Err(MatchAdmissionError::InvalidPlayerCount { players });
    }
    let definitions = catalog
        .definitions
        .iter()
        .map(|d| (d.oracle_id.as_str(), d))
        .collect::<BTreeMap<_, _>>();
    let mut normalized = config.clone();
    for (seat, deck) in config.decks.iter().enumerate() {
        let player = PlayerId(seat as u8);
        let designated = &deck.commanders;
        // A reviewed profile's decks have one commander each, from its pool.
        if let PodRules::Profile(profile) = rules {
            let [id] = designated.as_slice() else {
                return Err(MatchAdmissionError::CommanderCount {
                    player,
                    count: designated.len() as u32,
                });
            };
            if !profile.commanders.contains(id) {
                return Err(MatchAdmissionError::UnsupportedCommander {
                    player,
                    oracle_id: id.clone(),
                });
            }
        }
        let mut counts = BTreeMap::<&str, u64>::new();
        for row in &deck.cards {
            if row.count == 0 {
                return Err(MatchAdmissionError::InvalidCount {
                    player,
                    oracle_id: row.oracle_id.clone(),
                    count: row.count,
                });
            }
            rules.ban(player, &row.oracle_id)?;
            if !definitions.contains_key(row.oracle_id.as_str()) {
                return Err(MatchAdmissionError::UnsupportedCard {
                    player,
                    oracle_id: row.oracle_id.clone(),
                });
            }
            *counts.entry(&row.oracle_id).or_default() += u64::from(row.count);
        }
        let commanders: Vec<_> = designated.iter().map(String::as_str).collect();
        let definition = |id: &str| definitions.get(id).copied();
        if let Some(fault) =
            construction_faults(format, &commanders, &counts, &BTreeMap::new(), definition).first()
        {
            return Err(match fault {
                // A match knows no sideboard, so none is ever too large here.
                ConstructionFault::Size
                | ConstructionFault::TooManyCards
                | ConstructionFault::Sideboard => MatchAdmissionError::InvalidDeckSize {
                    player,
                    total: counts.values().sum(),
                },
                ConstructionFault::Commanders { count } => MatchAdmissionError::CommanderCount {
                    player,
                    count: *count,
                },
                ConstructionFault::Copies { name, .. } => MatchAdmissionError::TooManyCopies {
                    player,
                    name: (*name).into(),
                },
            });
        }
        let mut identity = BTreeSet::new();
        let mut cards = Vec::with_capacity(designated.len());
        for id in designated {
            let d = definitions.get(id.as_str()).ok_or_else(|| {
                MatchAdmissionError::UnsupportedCommander {
                    player,
                    oracle_id: id.clone(),
                }
            })?;
            // CR 903.4, 702.124c: the commanders' combined colour identity.
            identity.extend(d.characteristics.color_identity.iter().copied());
            cards.push(*d);
        }
        let eligible = match rules {
            PodRules::Profile(_) => commander_eligible(cards[0]),
            PodRules::Dynamic => {
                cards.is_empty() || super::dynamic_admission::designation_admitted(&cards)
            }
        };
        if !eligible {
            return Err(MatchAdmissionError::UnsupportedCommander {
                player,
                oracle_id: designated[0].clone(),
            });
        }
        // CR 903.4: colour identity binds a deck with a commander. Both profile
        // kinds apply it (`ColorIdentityPolicy::CommanderSubset`).
        if format.commanders.is_some() {
            let identity = identity.into_iter().collect::<Vec<_>>();
            for id in counts.keys() {
                validate_deck_colors(player, id, &definitions[id].characteristics, &identity)?;
            }
        }
        normalized.decks[seat].cards = counts
            .into_iter()
            .map(|(oracle_id, count)| DeckEntry {
                oracle_id: oracle_id.into(),
                count: count as u32,
            })
            .collect();
    }
    Ok(ValidatedPod {
        config: physical_match_config(&config.profile, format, &normalized.decks),
        match_config: normalized,
    })
}

pub(super) fn physical_match_config(
    profile: &str,
    format: FormatId,
    decks: &Seats<Decklist>,
) -> ScenarioConfig {
    let physical = decks.map_ref(|deck| physical_order(&deck.commanders, &deck.cards));
    let seating = decks.seating();
    physical_match_rosters(
        profile,
        format,
        &seating.seats(|seat| (decks[seat].commanders.as_slice(), physical[seat].as_slice())),
    )
}

pub(super) fn physical_order(commanders: &[String], cards: &[DeckEntry]) -> Vec<String> {
    commanders
        .iter()
        .cloned()
        .chain(
            cards
                .iter()
                .filter(|row| !commanders.contains(&row.oracle_id))
                .flat_map(|row| std::iter::repeat_n(row.oracle_id.clone(), row.count as usize)),
        )
        .collect()
}

pub(super) fn physical_match_rosters(
    profile: &str,
    format: FormatId,
    decks: &Seats<(&[String], &[String])>,
) -> ScenarioConfig {
    let count = decks.iter().map(|(_, physical)| physical.len()).sum();
    let mut cards = Vec::with_capacity(count);
    let mut commanders = Vec::with_capacity(2 * decks.len());
    let mut libraries = BTreeMap::new();
    for (owner, (designations, physical)) in decks.by_seat() {
        let seat = usize::from(owner.0);
        let mut library = Vec::with_capacity(physical.len());
        for (offset, oracle_id) in physical.iter().enumerate() {
            let id = CardId((seat * capacities::OWNED_LIMIT + offset) as u32);
            let zone = if designations.contains(oracle_id) {
                commanders.push(id);
                Zone::Command { owner }
            } else {
                library.push(id);
                Zone::Library { owner }
            };
            cards.push(CardSetup {
                id,
                oracle_id: oracle_id.clone(),
                owner,
                controller: owner,
                zone,
            });
        }
        libraries.insert(owner, library);
    }
    ScenarioConfig::of(
        Mode::Match,
        profile.into(),
        ScenarioInitial {
            // CR 103.4, 903.7.
            life: decks
                .seating()
                .seats(|_| Quantity::from(i64::from(format.life))),
            turn_step: TurnStep::Untap,
            libraries,
            ..ScenarioInitial::new(decks.seating())
        },
        commanders,
        cards,
    )
}

impl std::error::Error for MatchAdmissionError {}
