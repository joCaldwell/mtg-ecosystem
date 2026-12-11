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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatchConfig {
    pub profile: String,
    pub decks: [Decklist; 4],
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
    fn check_catalog(&self, catalog: &Catalog, config: &MatchConfig) -> Result<(), String> {
        match self {
            Self::Profile(profile) => {
                catalog.validate()?;
                if digest(catalog)? != profile.catalog_sha256 {
                    return Err(format!(
                        "catalog differs from reviewed {} pool: expected {} definitions, received {}",
                        profile.name,
                        reviewed_catalog_size(&profile.catalog_sha256)
                            .ok_or("missing reviewed catalog metadata")?,
                        catalog.definitions.len(),
                    ));
                }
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
            }
        }
        Ok(())
    }
}
pub fn validate_pod(
    catalog: &Catalog,
    config: &MatchConfig,
) -> Result<ValidatedPod, MatchAdmissionError> {
    let rules = PodRules::of(&config.profile)?;
    if config.starting_player.0 >= 4 {
        return Err(MatchAdmissionError::InvalidStartingPlayer);
    }
    rules
        .check_catalog(catalog, config)
        .map_err(|detail| MatchAdmissionError::InvalidCatalog { detail })?;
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

pub(super) fn physical_match_config(profile: &str, decks: &[Decklist; 4]) -> ScenarioConfig {
    let physical = decks
        .each_ref()
        .map(|deck| physical_order(&deck.commanders, &deck.cards));
    physical_match_rosters(
        profile,
        std::array::from_fn(|i| (decks[i].commanders.as_slice(), physical[i].as_slice())),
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
    decks: [(&[String], &[String]); 4],
) -> ScenarioConfig {
    let mut cards = Vec::with_capacity(400);
    let mut commanders = Vec::with_capacity(8);
    let mut libraries = BTreeMap::new();
    for (seat, (designations, physical)) in decks.into_iter().enumerate() {
        let owner = PlayerId(seat as u8);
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
    ScenarioConfig {
        initial: ScenarioInitial {
            turn_step: TurnStep::Untap,
            libraries,
            ..ScenarioInitial::default()
        },
        mode: Mode::CommanderMatch,
        players: 4,
        profile: profile.into(),
        commanders,
        cards,
    }
}

impl std::error::Error for MatchAdmissionError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pod_admission_normalizes_valid_pods_and_rejects_violations() {
        let c = Catalog::read(include_str!(
            "../../../../tests/fixtures/expected-match-ir.json"
        ))
        .unwrap();
        let input =
            MatchConfig::for_profile("commander-foundations-v1", [7; 32], PlayerId(3)).unwrap();
        let pod = validate_pod(&c, &input).unwrap();
        assert!(pod.config.cards.len() == 400 && pod.config.mode == Mode::CommanderMatch);
        assert_eq!(pod.config.commanders, [0, 100, 200, 300].map(CardId));
        for s in 0..4 {
            let o = PlayerId(s);
            let own: Vec<_> = pod.config.cards.iter().filter(|x| x.owner == o).collect();
            let cnt = |z| own.iter().filter(|x| x.zone == z).count();
            assert!(
                own.len() == 100
                    && cnt(Zone::Command { owner: o }) == 1
                    && cnt(Zone::Library { owner: o }) == 99
                    && own.iter().all(|x| x.controller == o)
            );
        }
        let mut reord = input.clone();
        for d in &mut reord.decks {
            d.cards.reverse();
            let row = d.cards.iter_mut().find(|r| r.count > 1).unwrap();
            row.count -= 1;
            let oracle_id = row.oracle_id.clone();
            d.cards.push(DeckEntry {
                oracle_id,
                count: 1,
            });
        }
        let eq = validate_pod(&c, &reord).unwrap();
        assert!(pod.match_config == eq.match_config && pod.config == eq.config);
        assert_eq!(
            pod.identity_digest("").unwrap(),
            eq.identity_digest("").unwrap()
        );
        let flips: [fn(&mut MatchConfig); 2] =
            [|x| x.seed[0] ^= 1, |x| x.starting_player = PlayerId(2)];
        for f in flips {
            let mut ch = input.clone();
            f(&mut ch);
            assert_ne!(
                pod.identity_digest("").unwrap(),
                validate_pod(&c, &ch).unwrap().identity_digest("").unwrap()
            );
        }
        let prof = match_profile("commander-foundations-v1").unwrap();
        for d in &prof.decks[..2] {
            let mut m = input.clone();
            m.decks = std::array::from_fn(|_| d.clone());
            assert!(validate_pod(&c, &m).is_ok());
        }
        let base =
            MatchConfig::for_profile("commander-foundations-v1", [0; 32], PlayerId(0)).unwrap();
        fn row<'a>(x: &'a mut MatchConfig, id: &str) -> &'a mut DeckEntry {
            x.decks[0]
                .cards
                .iter_mut()
                .find(|r| r.oracle_id == id)
                .unwrap()
        }
        use MatchAdmissionError as E;
        #[allow(clippy::type_complexity)]
        let bad: [(fn(&mut MatchConfig), fn(&E) -> bool); 11] = [
            (
                |x| x.decks[0].cards[0].count = 0,
                |e| matches!(e, E::InvalidCount { .. }),
            ),
            (
                |x| x.decks[0].cards[0].count = u32::MAX,
                |e| matches!(e, E::InvalidDeckSize { .. }),
            ),
            (
                |x| row(x, PLAINS).count -= 1,
                |e| matches!(e, E::InvalidDeckSize { total: 99, .. }),
            ),
            (
                |x| {
                    row(x, PLAINS).count -= 1;
                    x.decks[0].cards.push(DeckEntry {
                        oracle_id: OX.into(),
                        count: 1,
                    });
                },
                |e| matches!(e, E::SingletonName { .. }),
            ),
            (
                |x| row(x, OX).oracle_id = FOREST.into(),
                |e| matches!(e, E::ColorIdentity { .. }),
            ),
            (
                |x| row(x, OX).oracle_id = "unknown-oracle".into(),
                |e| matches!(e, E::UnsupportedCard { .. }),
            ),
            (
                |x| x.decks[0].commanders = vec![BEARS.into()],
                |e| matches!(e, E::UnsupportedCommander { .. }),
            ),
            (
                |x| row(x, ISAMARU).oracle_id = PLAINS.into(),
                |e| matches!(e, E::CommanderCount { count: 0, .. }),
            ),
            (
                |x| {
                    row(x, PLAINS).count -= 1;
                    x.decks[0].cards.push(DeckEntry {
                        oracle_id: ISAMARU.into(),
                        count: 1,
                    });
                },
                |e| matches!(e, E::CommanderCount { count: 2, .. }),
            ),
            (
                |x| x.profile = "unreviewed".into(),
                |e| matches!(e, E::UnsupportedProfile),
            ),
            (
                |x| x.starting_player = PlayerId(4),
                |e| matches!(e, E::InvalidStartingPlayer),
            ),
        ];
        for (f, ok) in bad {
            let mut x = base.clone();
            f(&mut x);
            assert!(ok(&validate_pod(&c, &x).unwrap_err()));
        }
    }
}
