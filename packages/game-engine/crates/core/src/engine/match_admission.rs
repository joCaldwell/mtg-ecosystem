//! Finite legal-deck construction, separate from injected scenario admission.
//! CR903.3–.7: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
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
    pub profile: String,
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
    SingletonName {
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
            let policy = super::dynamic_admission::policy()?;
            return digest(&(
                &self.match_config.profile,
                catalog_sha256,
                &policy.digest,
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
pub(super) fn commander_eligible(c: &Characteristics) -> bool {
    let subtype = |name: &str| c.subtypes.iter().any(|s| s == name);
    c.legendary
        && (c.kind == CardKind::Creature
            || subtype("Vehicle")
            || subtype("Spacecraft") && c.power.is_some() && c.toughness.is_some())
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
/// The rules a pod is admitted under: a reviewed profile with its fixed pool,
/// or the hosted dynamic profile whose catalog is exactly its decks' projection
/// of the bulk catalog, every definition of which executes.
enum PodRules {
    Profile(&'static MatchProfile),
    Dynamic(&'static super::dynamic_admission::DynamicPolicy),
}
impl PodRules {
    fn of(profile: &str) -> Result<Self, MatchAdmissionError> {
        if profile == super::dynamic_admission::HOSTED_DYNAMIC_PROFILE {
            return super::dynamic_admission::policy()
                .map(Self::Dynamic)
                .map_err(|detail| MatchAdmissionError::InvalidCatalog { detail });
        }
        match_profile(profile)
            .map(Self::Profile)
            .ok_or(MatchAdmissionError::UnsupportedProfile)
    }
    fn ban(&self, player: PlayerId, id: &str) -> Result<(), MatchAdmissionError> {
        let name = match self {
            Self::Profile(p) => p.banned_commander_card(id),
            Self::Dynamic(policy) => policy.banned.get(id).map(String::as_str),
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
            Self::Dynamic(_) => {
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
    let definitions = catalog
        .definitions
        .iter()
        .map(|d| (d.oracle_id.as_str(), d))
        .collect::<BTreeMap<_, _>>();
    let mut normalized = config.clone();
    for (seat, deck) in config.decks.iter().enumerate() {
        let player = PlayerId(seat as u8);
        let designated = &deck.commanders;
        // CR 903.3, 702.124: a reviewed profile designates one commander; a
        // dynamic deck one, or two joined by a partner ability.
        let most = match rules {
            PodRules::Profile(_) => 1,
            PodRules::Dynamic(_) => 2,
        };
        if designated.is_empty()
            || designated.len() > most
            || designated.len() == 2 && designated[0] == designated[1]
        {
            return Err(MatchAdmissionError::CommanderCount {
                player,
                count: designated.len() as u32,
            });
        }
        let mut identity = BTreeSet::new();
        let mut cards = Vec::with_capacity(designated.len());
        for id in designated {
            rules.ban(player, id)?;
            if let PodRules::Profile(profile) = rules
                && !profile.commanders.contains(id)
            {
                // A commander outside the profile is unsupported here, not illegal.
                return Err(MatchAdmissionError::UnsupportedCommander {
                    player,
                    oracle_id: id.clone(),
                });
            }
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
            PodRules::Profile(_) => commander_eligible(&cards[0].characteristics),
            PodRules::Dynamic(_) => super::dynamic_admission::designation_admitted(&cards),
        };
        if !eligible {
            return Err(MatchAdmissionError::UnsupportedCommander {
                player,
                oracle_id: designated[0].clone(),
            });
        }
        let identity = identity.into_iter().collect::<Vec<_>>();
        let mut total = 0u64;
        let mut counts = BTreeMap::<String, u32>::new();
        for row in &deck.cards {
            if row.count == 0 {
                return Err(MatchAdmissionError::InvalidCount {
                    player,
                    oracle_id: row.oracle_id.clone(),
                    count: row.count,
                });
            }
            total = total.checked_add(u64::from(row.count)).ok_or(
                MatchAdmissionError::InvalidDeckSize {
                    player,
                    total: u64::MAX,
                },
            )?;
            if total > 100 {
                return Err(MatchAdmissionError::InvalidDeckSize { player, total });
            }
            rules.ban(player, &row.oracle_id)?;
            let count = counts.entry(row.oracle_id.clone()).or_default();
            *count = count
                .checked_add(row.count)
                .ok_or(MatchAdmissionError::InvalidDeckSize { player, total })?;
        }
        if total != 100 {
            return Err(MatchAdmissionError::InvalidDeckSize { player, total });
        }
        for id in designated {
            let count = counts.get(id).copied().unwrap_or(0);
            if count != 1 {
                return Err(MatchAdmissionError::CommanderCount { player, count });
            }
        }
        let mut names = BTreeSet::new();
        for (id, count) in &counts {
            let d = definitions.get(id.as_str()).ok_or_else(|| {
                MatchAdmissionError::UnsupportedCard {
                    player,
                    oracle_id: id.clone(),
                }
            })?;
            if !d.characteristics.basic && (*count != 1 || !names.insert(&d.name)) {
                return Err(MatchAdmissionError::SingletonName {
                    player,
                    name: d.name.clone(),
                });
            }
            // Both profile kinds apply CR 903.4 (`ColorIdentityPolicy::CommanderSubset`).
            validate_deck_colors(player, id, &d.characteristics, &identity)?;
        }
        normalized.decks[seat].cards = counts
            .into_iter()
            .map(|(oracle_id, count)| DeckEntry { oracle_id, count })
            .collect();
    }
    Ok(ValidatedPod {
        config: physical_match_config(&config.profile, &normalized.decks),
        match_config: normalized,
    })
}

pub(super) fn physical_match_config(profile: &str, decks: &Seats<Decklist>) -> ScenarioConfig {
    let physical = decks.map_ref(|deck| physical_order(&deck.commanders, &deck.cards));
    let seating = decks.seating();
    physical_match_rosters(
        profile,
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
            let id = CardId((seat * 100 + offset) as u32);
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
        Mode::CommanderMatch,
        profile.into(),
        ScenarioInitial {
            turn_step: TurnStep::Untap,
            libraries,
            ..ScenarioInitial::new(decks.seating())
        },
        commanders,
        cards,
    )
}

impl std::error::Error for MatchAdmissionError {}
