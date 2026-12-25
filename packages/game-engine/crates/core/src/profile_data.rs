//! Admission data embedded by build.rs. The same typed loader that runtime lazy
//! initialization uses validates every embedded profile in a unit test.
use mtg_contracts::{Capability, Catalog, digest, kir, sha256, strict_read};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;
/// Data is discovered and embedded at build time; core performs no filesystem I/O.
#[mtg_de::via_value]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommanderPolicy {
    pub color_identity: ColorIdentityPolicy,
    pub banned_list: String,
}
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorIdentityPolicy {
    CommanderSubset,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompletionLayout {
    pub rotate: bool,
    pub homogeneous_seats: [usize; 2],
}
testkit_fields! {
    #[derive(Clone, Debug, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct MatchProfile {
        pub name: String,
        pub catalog_manifest: String,
        pub decks: mtg_view::Seats<Decklist>,
        pub commanders: Vec<String>,
        pub commander_policy: CommanderPolicy,
        pub hosted: bool,
        pub search: bool,
        pub completion: CompletionLayout,
        #[serde(skip)]
        pub catalog_sha256: String,
        #[serde(skip)]
        pub catalog: Option<Arc<Catalog>>,
        #[serde(skip)]
        pub(crate) banned_list_raw: String,
        #[serde(skip)]
        pub(crate) policy_digest_sha256: String,
        #[serde(skip)]
        pub(crate) bans: Vec<BanRecord>,
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeckEntry {
    pub oracle_id: String,
    pub count: u32,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Decklist {
    /// CR 903.3, 702.124: one commander, or two joined by a partner ability.
    /// Each designation is also one of the hundred cards below.
    pub commanders: Vec<String>,
    pub cards: Vec<DeckEntry>,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    Search,
    Hosting,
}
impl Feature {
    /// The tier a definition earns to be admitted to this feature.
    pub fn tier(self) -> kir::ExecutionTier {
        match self {
            Self::Search => kir::ExecutionTier::Search,
            Self::Hosting => kir::ExecutionTier::Hosting,
        }
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum ProfileError {
    InvalidProfile {
        detail: String,
    },
    FeatureNotRequested {
        feature: Feature,
    },
    UnreviewedCapabilities {
        feature: Feature,
        capabilities: BTreeSet<Capability>,
    },
    /// All capabilities earned the tier, but one or more execution paths did not.
    UnqualifiedExecution {
        feature: Feature,
        definitions: BTreeSet<String>,
    },
}
impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ProfileError {}
impl From<String> for ProfileError {
    fn from(detail: String) -> Self {
        Self::InvalidProfile { detail }
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, Deserialize)]
pub struct BanRecord {
    pub name: String,
    pub oracle_id: String,
    pub record_json: String,
    pub record_sha256: String,
    pub source_sha256: String,
}
#[mtg_de::via_value]
#[derive(Deserialize)]
struct OffensivePolicy {
    records: Vec<BanRecord>,
}
#[mtg_de::via_value]
#[derive(Deserialize)]
struct BannedList {
    retrieved_date: String,
    url: String,
    html_sha256: String,
    named_bans: Vec<BanRecord>,
    offensive_policy: OffensivePolicy,
}
pub(crate) fn parse_commander_bans(banned_raw: &str) -> Result<Vec<BanRecord>, ProfileError> {
    let banned: BannedList = strict_read(banned_raw)?;
    if banned.retrieved_date.is_empty() || banned.url.is_empty() || banned.html_sha256.len() != 64 {
        return Err("invalid banned-list source metadata".to_owned().into());
    }
    let bans: Vec<_> = banned
        .named_bans
        .into_iter()
        .chain(banned.offensive_policy.records)
        .collect();
    let mut ids = BTreeSet::new();
    for ban in &bans {
        #[mtg_de::via_value]
        #[derive(Deserialize)]
        struct Record {
            source: Box<serde_json::value::RawValue>,
            #[serde(rename = "oracleIdentity")]
            oracle_id: String,
        }
        let record: Record = strict_read(&ban.record_json)?;
        if !ids.insert(&ban.oracle_id)
            || ban.name.is_empty()
            || sha256(ban.record_json.as_bytes()) != ban.record_sha256
            || sha256(record.source.get().as_bytes()) != ban.source_sha256
            || record.oracle_id != ban.oracle_id
        {
            return Err(format!("invalid banned-list source record: {}", ban.oracle_id).into());
        }
    }
    Ok(bans)
}
impl MatchProfile {
    pub fn load(raw: &str, catalog_raw: &str, banned_raw: &str) -> Result<Self, ProfileError> {
        let mut p: Self = strict_read(raw)?;
        let catalog = Catalog::read(catalog_raw)?;
        if p.name.is_empty()
            || p.commanders.is_empty()
            || p.completion
                .homogeneous_seats
                .iter()
                .any(|i| *i >= p.decks.len())
        {
            return Err(
                "empty profile identity/commanders or invalid completion deck index"
                    .to_owned()
                    .into(),
            );
        }
        p.bans = parse_commander_bans(banned_raw)?;
        p.policy_digest_sha256 = sha256(banned_raw.as_bytes());
        p.banned_list_raw = banned_raw.to_owned();
        p.catalog_sha256 = digest(&catalog)?;
        p.validate_requested_features(&catalog)?;
        p.catalog = Some(Arc::new(catalog));
        Ok(p)
    }
    pub fn catalog(&self) -> &Catalog {
        self.catalog.as_deref().expect("loaded embedded catalog")
    }
    pub fn catalog_arc(&self) -> Arc<Catalog> {
        self.catalog
            .as_ref()
            .expect("loaded embedded catalog")
            .clone()
    }
    pub fn policy_digest(&self) -> String {
        if !self.policy_digest_sha256.is_empty() {
            self.policy_digest_sha256.clone()
        } else {
            sha256(self.banned_list_raw.as_bytes())
        }
    }
    pub fn banned_commander_card(&self, id: &str) -> Option<&str> {
        self.bans
            .iter()
            .find(|b| b.oracle_id == id)
            .map(|b| b.name.as_str())
    }
    /// A hosted or searched profile admits only definitions whose capabilities
    /// and checked execution paths have earned that feature's tier.
    pub fn require_feature(&self, catalog: &Catalog, feature: Feature) -> Result<(), ProfileError> {
        if !match feature {
            Feature::Search => self.search,
            Feature::Hosting => self.hosted,
        } {
            return Err(ProfileError::FeatureNotRequested { feature });
        }
        let tier = feature.tier();
        let mut capabilities = BTreeSet::new();
        let mut definitions = BTreeSet::new();
        for d in &catalog.definitions {
            let (surfaces, unqualified_execution) = kir::unqualified(d, tier)
                .map_err(|e| ProfileError::from(format!("{}: {e}", d.name)))?;
            capabilities.extend(surfaces);
            if unqualified_execution {
                definitions.insert(d.name.clone());
            }
        }
        if !capabilities.is_empty() {
            return Err(ProfileError::UnreviewedCapabilities {
                feature,
                capabilities,
            });
        }
        if !definitions.is_empty() {
            return Err(ProfileError::UnqualifiedExecution {
                feature,
                definitions,
            });
        }
        Ok(())
    }
    pub fn validate_requested_features(&self, catalog: &Catalog) -> Result<(), ProfileError> {
        if self.search {
            self.require_feature(catalog, Feature::Search)?;
        }
        if self.hosted {
            self.require_feature(catalog, Feature::Hosting)?;
        }
        Ok(())
    }
}
