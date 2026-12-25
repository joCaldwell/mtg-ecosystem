//! Pure gap inspection and finite headless admission.
//! CR 702.124 and 903.3–.5: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::match_admission::{deck_color_violations, physical_match_rosters};
use super::*;
use crate::profile_data::parse_commander_bans;
use mtg_contracts::bulk_catalog::{
    BulkArtifact, BulkCardFacts, BulkIndexRow, BulkStatus, CommanderLegality, PartnerAbility,
    ValidatedCatalog, is_oracle_id,
};
use std::sync::LazyLock;

pub const DYNAMIC_PROFILE: &str = "commander-dynamic-headless-v1";
/// The hosted profile over the same bulk catalog and tier: a match's catalog
/// is the projection of its decks (`validate_pod`).
pub const HOSTED_DYNAMIC_PROFILE: &str = "commander-dynamic";
// v4 admits every definition whose cells execute (the `Executes` tier):
// no hand-listed capability set gates headless pods. A runtime fault is a
// pod's `RulesFault`; analytics, search and hosting require higher tiers.
pub const ADMISSION_DOMAIN: &str = "commander-dynamic-pair-admission-v4";
/// The tier a definition earns to play in a dynamic headless pod.
pub const HEADLESS_TIER: mtg_contracts::kir::ExecutionTier =
    mtg_contracts::kir::ExecutionTier::Executes;
pub const DYNAMIC_MAX_DECK_ROWS: usize = 100;
const DECK_SIZE: u64 = 100;
pub const POLICY_SHA256: &str = "71b1aa15189c83820fe654933e5ad28d79897b7e46c3f71155a16cd3430424da";
const POLICY: &str = include_str!("../../../../tests/fixtures/commander-banned-2026-10-15.json");

pub struct DynamicPolicy {
    /// Banned Oracle ID to printed name.
    pub(super) banned: BTreeMap<String, String>,
    pub digest: String,
}
static POLICY_STATE: LazyLock<Result<DynamicPolicy, String>> = LazyLock::new(|| {
    if sha256(POLICY.as_bytes()) != POLICY_SHA256 {
        return Err("dynamic Commander ban policy pin mismatch".into());
    }
    let banned = parse_commander_bans(POLICY)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|ban| (ban.oracle_id, ban.name))
        .collect();
    let digest = digest(&(ADMISSION_DOMAIN, POLICY_SHA256, HEADLESS_TIER))?;
    Ok(DynamicPolicy { banned, digest })
});
pub fn policy() -> Result<&'static DynamicPolicy, String> {
    POLICY_STATE.as_ref().map_err(Clone::clone)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeckRole {
    Main,
    Commander,
    Companion,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DynamicDeckEntry {
    pub oracle_id: String,
    pub quantity: u32,
    pub role: DeckRole,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DynamicMatchConfig {
    pub decks: Seats<Vec<DynamicDeckEntry>>,
    pub starting_player: PlayerId,
    pub seed: [u8; 32],
}
impl DynamicMatchConfig {
    pub fn from_match_config(config: &MatchConfig) -> Self {
        Self {
            decks: config.decks.map_ref(|deck| {
                deck.cards
                    .iter()
                    .map(|row| DynamicDeckEntry {
                        oracle_id: row.oracle_id.clone(),
                        quantity: row.count,
                        role: if deck.commanders.contains(&row.oracle_id) {
                            DeckRole::Commander
                        } else {
                            DeckRole::Main
                        },
                    })
                    .collect()
            }),
            starting_player: config.starting_player,
            seed: config.seed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeckGapCode {
    TooManyRows,
    InvalidDeckSize,
    UnsupportedCommanderConfiguration,
    InvalidCommanderPair,
    UnsupportedCompanion,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CardGapCode {
    InvalidOracleId,
    InvalidQuantity,
    DuplicateOracleId,
    ArchiveMissing,
    ArchiveExcluded,
    Unparsed,
    CompilerUnsupported,
    CompilerInvalid,
    NotCommanderLegal,
    Banned,
    FinitePoolExclusion,
    UnsupportedCommanderType,
    SingletonName,
    UnsupportedRepeatQuantity,
    ColorIdentity,
    BasicLandColor,
    CopyCapacityUnreviewed,
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct CardGapIssue {
    pub code: CardGapCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<Capability>,
}
impl CardGapIssue {
    pub(super) fn new(code: CardGapCode) -> Self {
        Self {
            code,
            reason_code: None,
            capabilities: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CardGaps {
    pub oracle_id: String,
    pub role: DeckRole,
    pub quantity: u64,
    pub issues: Vec<CardGapIssue>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommanderPairing {
    Partner,
    PartnerWith,
    Background,
    DoctorsCompanion,
}
/// CR 903.3, 702.124a: two commanders need a pairing; a pair of commander
/// cards with none is refused, and one with a non-commander is left to the
/// role check.
pub fn commander_pair(
    first: &BulkCardFacts,
    second: &BulkCardFacts,
) -> Result<Option<CommanderPairing>, DeckGapCode> {
    match pairing(first, second).or_else(|| pairing(second, first)) {
        None if first.commander && second.commander => Err(DeckGapCode::InvalidCommanderPair),
        paired => Ok(paired),
    }
}

/// CR 903.3, 702.124: the printed facts of each definition's attached source
/// admit these one or two cards as one deck's commanders.
pub(super) fn designation_admitted(cards: &[&Definition]) -> bool {
    let Some(facts) = cards
        .iter()
        .map(|d| {
            let source = serde_json::from_str(&d.provenance.source_json).ok()?;
            BulkCardFacts::from_source(&source).ok()
        })
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    match facts.as_slice() {
        [one] => one.commander,
        [a, b] => matches!(commander_pair(a, b), Ok(Some(paired)) if [a, b].iter().all(|f| {
            f.commander || paired == CommanderPairing::Background && f.background
        })),
        _ => false,
    }
}

/// CR 702.124f-m: the partner ability of `first` that `second` satisfies.
/// Abilities never combine; the facts already require commander cards, and
/// Doctor's companion a legendary creature card.
pub fn pairing(first: &BulkCardFacts, second: &BulkCardFacts) -> Option<CommanderPairing> {
    first.partners.iter().find_map(|ability| match ability {
        PartnerAbility::Partner | PartnerAbility::Variant { .. }
            if second.partners.contains(ability) =>
        {
            Some(CommanderPairing::Partner)
        }
        PartnerAbility::With { name }
            if *name == second.name
                && second.partners.contains(&PartnerAbility::With {
                    name: first.name.clone(),
                }) =>
        {
            Some(CommanderPairing::PartnerWith)
        }
        PartnerAbility::ChooseABackground if second.background => {
            Some(CommanderPairing::Background)
        }
        PartnerAbility::DoctorsCompanion if second.time_lord_doctor => {
            Some(CommanderPairing::DoctorsCompanion)
        }
        _ => None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeckInspection {
    pub total_slots: u64,
    pub compiled_slots: u64,
    pub deck_issues: Vec<DeckGapCode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commander_pairing: Option<CommanderPairing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commander_color_identity: Option<Vec<Color>>,
    pub card_gaps: Vec<CardGaps>,
}
impl DeckInspection {
    pub fn admissible(&self) -> bool {
        self.deck_issues.is_empty() && self.card_gaps.is_empty()
    }
}

pub fn inspect_dynamic_deck(
    artifact: &BulkArtifact,
    rows: &[DynamicDeckEntry],
) -> Result<DeckInspection, String> {
    Ok(inspect(artifact, rows, policy()?))
}

fn inspect(
    artifact: &BulkArtifact,
    rows: &[DynamicDeckEntry],
    policy: &DynamicPolicy,
) -> DeckInspection {
    let mut report = DeckInspection {
        total_slots: 0,
        compiled_slots: 0,
        deck_issues: Vec::new(),
        commander_pairing: None,
        commander_color_identity: None,
        card_gaps: Vec::new(),
    };
    if rows.len() > DYNAMIC_MAX_DECK_ROWS {
        report.deck_issues.push(DeckGapCode::TooManyRows);
        return report;
    }

    let catalog = artifact.catalog().catalog();
    let mut identities = BTreeMap::<&str, usize>::new();
    let mut groups = BTreeMap::<(&str, DeckRole), (u64, bool)>::new();
    let mut names = BTreeMap::<&str, BTreeSet<&str>>::new();
    for row in rows {
        let id = row.oracle_id.as_str();
        *identities.entry(id).or_default() += 1;
        let (quantity, zero) = groups.entry((id, row.role)).or_default();
        *quantity += u64::from(row.quantity);
        *zero |= row.quantity == 0;
        if row.role != DeckRole::Companion {
            report.total_slots += u64::from(row.quantity);
        }
        if let Some(d) = catalog.definition_by_oracle_id(id)
            && !d.characteristics.basic
        {
            names.entry(&d.name).or_default().insert(id);
        }
    }

    if report.total_slots != DECK_SIZE {
        report.deck_issues.push(DeckGapCode::InvalidDeckSize);
    }
    let commanders: Vec<_> = rows
        .iter()
        .filter(|r| r.role == DeckRole::Commander)
        .collect();
    let mut paired_background = None;
    if !(1..=2).contains(&commanders.len())
        || commanders
            .iter()
            .any(|row| row.quantity != 1 || identities[row.oracle_id.as_str()] != 1)
    {
        report
            .deck_issues
            .push(DeckGapCode::UnsupportedCommanderConfiguration);
    } else if let Some(records) = commanders
        .iter()
        .map(|row| artifact.lookup(&row.oracle_id))
        .collect::<Option<Vec<_>>>()
    {
        let allowed_pair = if let [first, second] = records.as_slice() {
            match commander_pair(&first.facts, &second.facts) {
                Ok(paired) => report.commander_pairing = paired,
                Err(code) => report.deck_issues.push(code),
            }
            report.commander_pairing.is_some()
        } else {
            true
        };
        // CR 702.124k: a legendary Background enchantment card is a
        // commander only beside a "choose a Background" commander.
        if report.commander_pairing == Some(CommanderPairing::Background) {
            paired_background = records
                .iter()
                .find(|row| row.facts.background)
                .map(|row| row.oracle_id.as_str());
        }
        if allowed_pair
            && records.iter().all(|row| {
                (row.facts.commander || paired_background == Some(row.oracle_id.as_str()))
                    && !policy.banned.contains_key(&row.oracle_id)
                    && row.facts.commander_legality == CommanderLegality::Legal
                    && !row.facts.conspiracy
                    && !row.facts.ante
            })
        {
            report.commander_color_identity = Some(
                records
                    .iter()
                    .flat_map(|row| row.facts.color_identity.iter().copied())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
            );
        }
    }
    if rows.iter().any(|r| r.role == DeckRole::Companion) {
        report.deck_issues.push(DeckGapCode::UnsupportedCompanion);
    }

    for ((id, role), (quantity, includes_zero)) in groups {
        let mut issues = Vec::new();
        // The paired Background answers to no commander-type check.
        let checked = if paired_background == Some(id) {
            DeckRole::Main
        } else {
            role
        };
        if includes_zero || quantity > DECK_SIZE {
            issues.push(CardGapIssue::new(CardGapCode::InvalidQuantity));
        }
        if identities[id] != 1 {
            issues.push(CardGapIssue::new(CardGapCode::DuplicateOracleId));
        }
        if policy.banned.contains_key(id) {
            issues.push(CardGapIssue::new(CardGapCode::Banned));
        }
        if !is_oracle_id(id) {
            issues.push(CardGapIssue::new(CardGapCode::InvalidOracleId));
        } else if let Some(row) = artifact.lookup(id) {
            inspect_index_row(row, checked, &mut issues);
        } else {
            issues.push(CardGapIssue::new(CardGapCode::ArchiveMissing));
        }
        if let Some(definition) = catalog.definition_by_oracle_id(id) {
            if role != DeckRole::Companion {
                report.compiled_slots += quantity;
            }
            inspect_definition(
                definition,
                report.commander_color_identity.as_deref(),
                quantity,
                &names,
                &mut issues,
            );
        }
        if !issues.is_empty() {
            issues.sort_unstable();
            issues.dedup();
            report.card_gaps.push(CardGaps {
                // Preserve identity for valid IDs and bound invalid input strings in diagnostics.
                oracle_id: id.chars().take(36).collect(),
                role,
                quantity,
                issues,
            });
        }
    }
    report
}

/// Every Oracle ID a deck may hold on its own merits: it executes, is
/// Commander-legal and unbanned. Deck rules (size, singleton, colors) still apply.
pub fn playable_oracle_ids(artifact: &BulkArtifact) -> Result<Vec<String>, String> {
    let policy = policy()?;
    Ok(artifact
        .catalog()
        .catalog()
        .definitions
        .iter()
        .filter(|d| {
            let mut issues = Vec::new();
            match artifact.lookup(&d.oracle_id) {
                Some(row) => inspect_index_row(row, DeckRole::Main, &mut issues),
                None => return false,
            }
            inspect_definition(d, None, 1, &BTreeMap::new(), &mut issues);
            issues.is_empty() && !policy.banned.contains_key(&d.oracle_id)
        })
        .map(|d| d.oracle_id.clone())
        .collect())
}

/// Why the row compiled to nothing that executes.
fn compile_gap(row: &BulkIndexRow) -> Option<CardGapIssue> {
    let code = match row.status {
        BulkStatus::LoweredValidated => return None,
        BulkStatus::Unsupported => CardGapCode::CompilerUnsupported,
        BulkStatus::Invalid => CardGapCode::CompilerInvalid,
        BulkStatus::Unparsed
            if row
                .reason_code
                .as_deref()
                .is_some_and(|s| s.starts_with("archive_excluded:")) =>
        {
            CardGapCode::ArchiveExcluded
        }
        BulkStatus::Unparsed => CardGapCode::Unparsed,
    };
    Some(CardGapIssue {
        code,
        reason_code: row.reason_code.clone(),
        capabilities: Vec::new(),
    })
}

/// A card's definition by its compile alone, no deck rule asked.
pub(super) fn compiled_definition<'a>(
    artifact: &'a BulkArtifact,
    id: &str,
) -> Result<&'a Definition, CardGapIssue> {
    let missing = || CardGapIssue::new(CardGapCode::ArchiveMissing);
    if !is_oracle_id(id) {
        return Err(CardGapIssue::new(CardGapCode::InvalidOracleId));
    }
    if let Some(issue) = compile_gap(artifact.lookup(id).ok_or_else(missing)?) {
        return Err(issue);
    }
    let catalog = artifact.catalog().catalog();
    catalog.definition_by_oracle_id(id).ok_or_else(missing)
}

fn inspect_index_row(row: &BulkIndexRow, role: DeckRole, issues: &mut Vec<CardGapIssue>) {
    issues.extend(compile_gap(row));
    match row.facts.commander_legality {
        CommanderLegality::Legal => {}
        CommanderLegality::NotLegal => {
            issues.push(CardGapIssue::new(CardGapCode::NotCommanderLegal))
        }
        CommanderLegality::Banned => issues.push(CardGapIssue::new(CardGapCode::Banned)),
    }
    if row.facts.ante || row.facts.conspiracy {
        issues.push(CardGapIssue::new(CardGapCode::FinitePoolExclusion));
    }
    if role == DeckRole::Commander && !row.facts.commander {
        issues.push(CardGapIssue::new(CardGapCode::UnsupportedCommanderType));
    }
}

pub fn inspect_definition(
    d: &Definition,
    commander_colors: Option<&[Color]>,
    quantity: u64,
    names: &BTreeMap<&str, BTreeSet<&str>>,
    issues: &mut Vec<CardGapIssue>,
) {
    if !d.characteristics.basic {
        if quantity > 1 {
            issues.push(CardGapIssue::new(CardGapCode::UnsupportedRepeatQuantity));
        }
        if names.get(d.name.as_str()).is_some_and(|ids| ids.len() > 1) {
            issues.push(CardGapIssue::new(CardGapCode::SingletonName));
        }
    }
    if let Some(colors) = commander_colors {
        let (identity, land) = deck_color_violations(&d.characteristics, colors);
        if identity {
            issues.push(CardGapIssue::new(CardGapCode::ColorIdentity));
        }
        if land {
            issues.push(CardGapIssue::new(CardGapCode::BasicLandColor));
        }
    }
    issues.extend(copy_capacity_gap(d));
}

/// Every validated definition executes (CR 113.3: each ability is a cell
/// with an executor), so the headless tier adds no card gap of its own.
pub(super) fn copy_capacity_gap(d: &Definition) -> Option<CardGapIssue> {
    let copies: Vec<_> = d
        .requirements()
        .into_iter()
        .filter(|c| copy_capacity_unreviewed(*c))
        .collect();
    (!copies.is_empty()).then_some(CardGapIssue {
        code: CardGapCode::CopyCapacityUnreviewed,
        reason_code: None,
        capabilities: copies,
    })
}

/// `catalog` with only the cards of `ids`.
pub(super) fn project_catalog(catalog: &Catalog, ids: BTreeSet<&str>) -> Result<Catalog, String> {
    let definitions = ids.into_iter().map(|id| {
        let definition = catalog.definition_by_oracle_id(id);
        definition.cloned().ok_or("validated definition vanished")
    });
    Ok(Catalog {
        schema_version: catalog.schema_version,
        rules_edition: catalog.rules_edition.clone(),
        rules_sha256: catalog.rules_sha256.clone(),
        definitions: definitions.collect::<Result<_, _>>()?,
    })
}

fn copy_capacity_unreviewed(capability: Capability) -> bool {
    matches!(capability, Capability::ControlledCreatureSpellCopyV1)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DynamicAdmissionIdentity {
    pub bulk_manifest_sha256: String,
    pub policy_digest: String,
    pub catalog_digest: String,
    pub admission_digest: String,
}

pub struct DynamicPod {
    pub prepared: Prepared,
    pub identity: DynamicAdmissionIdentity,
    normalized: DynamicMatchConfig,
}
impl DynamicPod {
    pub fn normalized_config(&self) -> &DynamicMatchConfig {
        &self.normalized
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum DynamicAdmissionError {
    InvalidStartingPlayer,
    InvalidSeatRotation,
    DeckGaps { decks: Vec<DeckInspection> },
    PodCapacity,
    Unavailable { detail: String },
}
impl std::fmt::Display for DynamicAdmissionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

fn unavailable(detail: String) -> DynamicAdmissionError {
    DynamicAdmissionError::Unavailable { detail }
}

pub fn admit_dynamic_pod(
    artifact: &BulkArtifact,
    config: &DynamicMatchConfig,
) -> Result<DynamicPod, DynamicAdmissionError> {
    if !config.decks.seating().has(config.starting_player) {
        return Err(DynamicAdmissionError::InvalidStartingPlayer);
    }
    DynamicPodTemplate::admit(artifact, &config.decks)?.prepare(
        config.starting_player,
        config.seed,
        0,
    )
}

#[derive(Default)]
pub struct NormalizedDeck {
    physical: Vec<String>,
    commanders: Vec<String>,
    cards: Vec<DeckEntry>,
}
impl NormalizedDeck {
    pub fn new(rows: &[DynamicDeckEntry]) -> Self {
        let mut commanders = Vec::with_capacity(2);
        let mut cards = Vec::with_capacity(rows.len());
        for row in rows {
            if row.role == DeckRole::Commander {
                commanders.push(row.oracle_id.clone());
            }
            cards.push(DeckEntry {
                oracle_id: row.oracle_id.clone(),
                count: row.quantity,
            });
        }
        commanders.sort_unstable();
        cards.sort_unstable_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        let physical = super::match_admission::physical_order(&commanders, &cards);
        Self {
            commanders,
            cards,
            physical,
        }
    }

    fn dynamic_rows(&self) -> Vec<DynamicDeckEntry> {
        self.cards
            .iter()
            .map(|row| DynamicDeckEntry {
                oracle_id: row.oracle_id.clone(),
                quantity: row.count,
                role: if self.commanders.contains(&row.oracle_id) {
                    DeckRole::Commander
                } else {
                    DeckRole::Main
                },
            })
            .collect()
    }
}

/// Validated immutable rosters and their shared executable projection. Rotation
/// only changes seat assignment, so it cannot change the vetted capability
/// set or physical multiplicities.
pub struct DynamicPodTemplate<'a> {
    artifact: &'a BulkArtifact,
    decks: Seats<NormalizedDeck>,
    projection: ValidatedCatalog,
    bulk_manifest_sha256: String,
    policy_digest: String,
}

impl<'a> DynamicPodTemplate<'a> {
    #[cfg(feature = "testkit")]
    #[doc(hidden)]
    pub fn new_for_test(
        artifact: &'a BulkArtifact,
        decks: Seats<NormalizedDeck>,
        projection: ValidatedCatalog,
        bulk_manifest_sha256: String,
        policy_digest: String,
    ) -> Self {
        Self {
            artifact,
            decks,
            projection,
            bulk_manifest_sha256,
            policy_digest,
        }
    }

    pub fn admit(
        artifact: &'a BulkArtifact,
        decks: &Seats<Vec<DynamicDeckEntry>>,
    ) -> Result<Self, DynamicAdmissionError> {
        let policy = policy().map_err(unavailable)?;
        let inspections: Vec<_> = (decks.iter())
            .map(|deck| inspect(artifact, deck, policy))
            .collect();
        if inspections.iter().any(|r| !r.admissible()) {
            return Err(DynamicAdmissionError::DeckGaps { decks: inspections });
        }
        Self::project(artifact, decks, policy)
    }

    /// Normalize inspected decks and build their shared projection.
    /// Row order never reaches the template.
    fn project(
        artifact: &'a BulkArtifact,
        decks: &Seats<Vec<DynamicDeckEntry>>,
        policy: &DynamicPolicy,
    ) -> Result<Self, DynamicAdmissionError> {
        let catalog = artifact.catalog().catalog();
        let decks = decks.map_ref(|rows| NormalizedDeck::new(rows));
        let selected =
            (decks.iter().flat_map(|deck| &deck.cards)).map(|row| row.oracle_id.as_str());
        let projection = project_catalog(catalog, selected.collect()).map_err(unavailable)?;
        Ok(Self {
            decks,
            projection: ValidatedCatalog::detached(projection).map_err(unavailable)?,
            artifact,
            bulk_manifest_sha256: artifact.manifest_sha256().into(),
            policy_digest: policy.digest.clone(),
        })
    }

    /// Replace one physical copy, preserving the role of that copy. Recheck
    /// legality and projection against the authenticated bulk input.
    pub fn substitute(
        &self,
        deck_slot: usize,
        remove: &str,
        add: &str,
    ) -> Result<Self, DynamicAdmissionError> {
        self.substitute_many(deck_slot, &[(remove, add)])
    }

    /// All removals name distinct copies of the original roster. Validate the
    /// resulting deck once, including when swaps exchange commander roles.
    pub fn substitute_many(
        &self,
        deck_slot: usize,
        swaps: &[(&str, &str)],
    ) -> Result<Self, DynamicAdmissionError> {
        let deck = self
            .decks
            .get(deck_slot)
            .ok_or_else(|| unavailable("invalid deck slot".into()))?;
        let mut replacements = BTreeMap::new();
        for &(remove, add) in swaps {
            let offset = deck
                .physical
                .iter()
                .enumerate()
                .find(|(i, id)| id.as_str() == remove && !replacements.contains_key(i))
                .map(|(i, _)| i)
                .ok_or_else(|| unavailable(format!("removed copy of {remove} absent")))?;
            replacements.insert(offset, add);
        }
        let mut physical = deck.physical.clone();
        let mut counts = BTreeMap::new();
        for (offset, id) in physical.iter_mut().enumerate() {
            let role = if deck.commanders.contains(id) {
                DeckRole::Commander
            } else {
                DeckRole::Main
            };
            if let Some(&add) = replacements.get(&offset) {
                *id = add.to_owned();
            }
            *counts.entry((id.clone(), role)).or_insert(0) += 1;
        }
        let mut rows = self.rows();
        rows[deck_slot] = counts
            .into_iter()
            .map(|((oracle_id, role), quantity)| DynamicDeckEntry {
                oracle_id,
                role,
                quantity,
            })
            .collect();
        let mut next = Self::admit(self.artifact, &rows)?;
        for (target, original) in next.decks.iter_mut().zip(&self.decks) {
            target.physical.clone_from(&original.physical);
        }
        next.decks[deck_slot].physical = physical;
        Ok(next)
    }

    pub fn seating(&self) -> Seating {
        self.decks.seating()
    }
    pub fn rows(&self) -> Seats<Vec<DynamicDeckEntry>> {
        self.decks.map_ref(NormalizedDeck::dynamic_rows)
    }
    pub fn catalog(&self) -> &ValidatedCatalog {
        &self.projection
    }
    pub fn policy_digest(&self) -> &str {
        &self.policy_digest
    }
    pub fn prepare(
        &self,
        starting_player: PlayerId,
        seed: [u8; 32],
        rotation: usize,
    ) -> Result<DynamicPod, DynamicAdmissionError> {
        if !self.decks.seating().has(starting_player) {
            return Err(DynamicAdmissionError::InvalidStartingPlayer);
        }
        if rotation >= self.decks.len() {
            return Err(DynamicAdmissionError::InvalidSeatRotation);
        }
        let mut slots = self.decks.seating().seats(|seat| usize::from(seat.0));
        slots.rotate_right(rotation);

        let normalized = DynamicMatchConfig {
            decks: slots.map(|slot| self.decks[slot].dynamic_rows()),
            starting_player,
            seed,
        };
        let admission_digest = digest(&(
            ADMISSION_DOMAIN,
            &self.bulk_manifest_sha256,
            &self.policy_digest,
            self.projection.digest(),
            &normalized,
        ))
        .map_err(unavailable)?;
        // Ordinary rosters retain their admission identity. A noncanonical
        // physical order also binds the permutation used by replay.
        let admission_digest = if self.decks.iter().all(|deck| {
            deck.physical.starts_with(&deck.commanders)
                && deck.physical[deck.commanders.len()..].is_sorted()
        }) {
            admission_digest
        } else {
            digest(&(
                "physical-slots-v1",
                admission_digest,
                slots.map(|slot| self.decks[slot].physical.as_slice()),
            ))
            .map_err(unavailable)?
        };
        let identity = DynamicAdmissionIdentity {
            bulk_manifest_sha256: self.bulk_manifest_sha256.clone(),
            policy_digest: self.policy_digest.clone(),
            catalog_digest: self.projection.digest().into(),
            admission_digest,
        };
        let prepared = Prepared {
            config: physical_match_rosters(
                DYNAMIC_PROFILE,
                &slots.map(|slot| {
                    let deck = &self.decks[slot];
                    (deck.commanders.as_slice(), deck.physical.as_slice())
                }),
            ),
            match_source: Some(PreparedMatch::Dynamic {
                seed,
                starting_player,
            }),
            listings: Default::default(),
            catalog: self.projection.shared_catalog(),
            catalog_digest: identity.catalog_digest.clone(),
            profile_digest: identity.admission_digest.clone(),
            names: None,
            #[cfg(feature = "testkit")]
            stack_limit: None,
        };
        Ok(DynamicPod {
            prepared,
            identity,
            normalized,
        })
    }
}

impl std::error::Error for DynamicAdmissionError {}
