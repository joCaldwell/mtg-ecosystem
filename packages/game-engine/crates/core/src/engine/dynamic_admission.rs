//! Pure gap inspection and finite headless admission.
//! CR 100.2, 702.124 and 903.3–.5: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::match_admission::{
    ConstructionFault, construction_faults, deck_color_violations, physical_match_rosters,
};
use super::*;
use mtg_contracts::{
    bulk_catalog::{
        BulkArtifact, BulkCardFacts, BulkIndexRow, BulkStatus, PartnerAbility, ValidatedCatalog,
        is_oracle_id,
    },
    format::{FormatId, Legality},
};

pub const DYNAMIC_PROFILE: &str = "dynamic-headless";
/// The hosted profile over the same bulk catalog and tier: a match's catalog
/// is the projection of its decks (`validate_pod`).
pub const HOSTED_DYNAMIC_PROFILE: &str = "dynamic";
// Admits every definition whose cells execute (the `Executes` tier):
// no hand-listed capability set gates headless pods. A runtime fault is a
// pod's `RulesFault`; analytics, search and hosting require higher tiers.
pub const ADMISSION_DOMAIN: &str = "dynamic-admission";
/// The tier a definition earns to play in a dynamic headless pod.
pub const HEADLESS_TIER: mtg_contracts::kir::ExecutionTier =
    mtg_contracts::kir::ExecutionTier::Executes;

/// Legality itself is the bulk catalog's, pinned by its manifest.
pub(super) fn dynamic_policy_digest(format: FormatId) -> Result<String, String> {
    digest(&(ADMISSION_DOMAIN, &*format, HEADLESS_TIER))
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeckRole {
    Main,
    Commander,
    Companion,
    /// Beside the deck: counted with it for copies, never for its size.
    Sideboard,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DynamicDeckEntry {
    pub oracle_id: String,
    pub quantity: u32,
    pub role: DeckRole,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DynamicMatchConfig {
    pub format: FormatId,
    pub decks: Seats<Vec<DynamicDeckEntry>>,
    pub starting_player: PlayerId,
    pub seed: [u8; 32],
}
impl DynamicMatchConfig {
    pub fn from_match_config(config: &MatchConfig) -> Self {
        Self {
            format: config.format,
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

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeckGapCode {
    /// More cards than one player can own in a hosted game.
    TooManyCards,
    InvalidDeckSize,
    /// CR 100.4a: more cards beside the deck than its format allows.
    InvalidSideboardSize,
    OutsideWithSideboard,
    UnsupportedCommanderConfiguration,
    InvalidCommanderPair,
    UnsupportedCompanion,
}

#[mtg_de::via_value]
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
    NotLegal,
    Banned,
    /// More than one copy of a restricted card (CR 100.2a).
    Restricted,
    FinitePoolExclusion,
    UnsupportedCommanderType,
    TooManyCopies,
    ColorIdentity,
    BasicLandColor,
    CopyCapacityUnreviewed,
}

#[mtg_de::via_value]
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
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

/// CR 400.11a, 903.5f: the registered supply must be empty for every seat.
/// A player can copy another seat's spell, including one from a sideboard after a split.
pub fn outside_with_sideboard<'a>(
    artifact: &BulkArtifact,
    mut rows: impl Iterator<Item = &'a DynamicDeckEntry> + Clone,
) -> bool {
    rows.clone()
        .any(|r| r.role == DeckRole::Sideboard && r.quantity > 0)
        && rows.any(|r| {
            artifact
                .catalog()
                .catalog()
                .definition_by_oracle_id(&r.oracle_id)
                .is_some_and(Definition::inspects_outside)
        })
}

pub fn inspect_dynamic_deck(
    artifact: &BulkArtifact,
    format: FormatId,
    rows: &[DynamicDeckEntry],
) -> DeckInspection {
    let mut report = DeckInspection::default();
    if outside_with_sideboard(artifact, rows.iter()) {
        report.deck_issues.push(DeckGapCode::OutsideWithSideboard);
    }
    let (beside, main): (Vec<_>, Vec<_>) =
        (rows.iter()).partition(|row| row.role == DeckRole::Sideboard);
    if main.len().max(beside.len()) > capacities::OWNED_LIMIT {
        report.deck_issues.push(DeckGapCode::TooManyCards);
        return report;
    }

    let catalog = artifact.catalog().catalog();
    let mut identities = BTreeMap::<(&str, bool), usize>::new();
    let mut groups = BTreeMap::<(&str, DeckRole), (u64, bool)>::new();
    let mut cards = BTreeMap::<&str, u64>::new();
    let mut sideboard = BTreeMap::<&str, u64>::new();
    for row in rows {
        let id = row.oracle_id.as_str();
        let aside = row.role == DeckRole::Sideboard;
        *identities.entry((id, aside)).or_default() += 1;
        let (quantity, zero) = groups.entry((id, row.role)).or_default();
        *quantity += u64::from(row.quantity);
        *zero |= row.quantity == 0;
        if aside {
            *sideboard.entry(id).or_default() += u64::from(row.quantity);
        } else if row.role != DeckRole::Companion {
            report.total_slots += u64::from(row.quantity);
            *cards.entry(id).or_default() += u64::from(row.quantity);
        }
    }

    let commanders: Vec<_> = rows
        .iter()
        .filter(|r| r.role == DeckRole::Commander)
        .collect();
    let designated: Vec<_> = commanders
        .iter()
        .map(|row| row.oracle_id.as_str())
        .collect();
    let faults = construction_faults(format, &designated, &cards, &sideboard, |id| {
        catalog.definition_by_oracle_id(id)
    });
    let mut over = BTreeSet::new();
    for fault in faults {
        report.deck_issues.push(match fault {
            ConstructionFault::Size => DeckGapCode::InvalidDeckSize,
            ConstructionFault::Sideboard => DeckGapCode::InvalidSideboardSize,
            ConstructionFault::TooManyCards => DeckGapCode::TooManyCards,
            ConstructionFault::Commanders { .. } => DeckGapCode::UnsupportedCommanderConfiguration,
            ConstructionFault::Copies { oracle_id, .. } => {
                over.insert(oracle_id);
                continue;
            }
        });
    }
    let mut paired_background = None;
    if commanders.is_empty()
        || (report.deck_issues).contains(&DeckGapCode::UnsupportedCommanderConfiguration)
    {
        // No commander, no colour identity (CR 903.4f).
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
                    && row.facts.legalities.of(format).allowed()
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
        if includes_zero || quantity > capacities::OWNED_LIMIT as u64 {
            issues.push(CardGapIssue::new(CardGapCode::InvalidQuantity));
        }
        if identities[&(id, role == DeckRole::Sideboard)] != 1 {
            issues.push(CardGapIssue::new(CardGapCode::DuplicateOracleId));
        }
        if over.contains(id) {
            issues.push(CardGapIssue::new(CardGapCode::TooManyCopies));
        }
        if !is_oracle_id(id) {
            issues.push(CardGapIssue::new(CardGapCode::InvalidOracleId));
        } else if let Some(row) = artifact.lookup(id) {
            let copies = |pile: &BTreeMap<&str, u64>| pile.get(id).copied().unwrap_or(0);
            let copies = copies(&cards) + copies(&sideboard);
            inspect_index_row(row, format, checked, copies, &mut issues);
        } else {
            issues.push(CardGapIssue::new(CardGapCode::ArchiveMissing));
        }
        if let Some(definition) = catalog.definition_by_oracle_id(id) {
            if !matches!(role, DeckRole::Companion | DeckRole::Sideboard) {
                report.compiled_slots += quantity;
            }
            inspect_definition(
                definition,
                report.commander_color_identity.as_deref(),
                &mut issues,
            );
        }
        // A card on both sides of the line is one problem, reported for the deck.
        let told = (report.card_gaps.last()).is_some_and(|gap| gap.oracle_id == id);
        if !issues.is_empty() && !(told && role == DeckRole::Sideboard) {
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

/// Every Oracle ID whose card executes, legal in a format or not.
pub fn playable_oracle_ids(artifact: &BulkArtifact) -> Vec<String> {
    let definitions = artifact.catalog().catalog().definitions.iter();
    definitions
        .filter(|d| {
            let row = artifact.lookup(&d.oracle_id);
            row.is_some_and(|row| compile_gap(row).is_none()) && copy_capacity_gap(d).is_none()
        })
        .map(|d| d.oracle_id.clone())
        .collect()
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

fn inspect_index_row(
    row: &BulkIndexRow,
    format: FormatId,
    role: DeckRole,
    quantity: u64,
    issues: &mut Vec<CardGapIssue>,
) {
    issues.extend(compile_gap(row));
    let legality = match row.facts.legalities.of(format) {
        Legality::Restricted if quantity > 1 => Some(CardGapCode::Restricted),
        Legality::Legal | Legality::Restricted => None,
        Legality::NotLegal => Some(CardGapCode::NotLegal),
        Legality::Banned => Some(CardGapCode::Banned),
    };
    issues.extend(legality.map(CardGapIssue::new));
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
    issues: &mut Vec<CardGapIssue>,
) {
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

#[mtg_de::via_value]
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
    InvalidPlayerCount,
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
    DynamicPodTemplate::admit(artifact, config.format, &config.decks)?.prepare(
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
    sideboard: Vec<DynamicDeckEntry>,
}
impl NormalizedDeck {
    pub fn new(rows: &[DynamicDeckEntry]) -> Self {
        let mut commanders = Vec::with_capacity(2);
        let mut cards = Vec::new();
        let mut sideboard = Vec::new();
        for row in rows {
            if row.role == DeckRole::Sideboard {
                sideboard.push(row.clone());
                continue;
            }
            if row.role == DeckRole::Commander {
                commanders.push(row.oracle_id.clone());
            }
            let entry = DeckEntry {
                oracle_id: row.oracle_id.clone(),
                count: row.quantity,
            };
            cards.push(entry);
        }
        commanders.sort_unstable();
        sideboard.sort_unstable_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        cards.sort_unstable_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        let physical = super::match_admission::physical_order(&commanders, &cards);
        Self {
            commanders,
            cards,
            sideboard,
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
    format: FormatId,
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
        format: FormatId,
        decks: Seats<NormalizedDeck>,
        projection: ValidatedCatalog,
        bulk_manifest_sha256: String,
    ) -> Self {
        let policy_digest = dynamic_policy_digest(format).unwrap();
        Self {
            artifact,
            format,
            decks,
            projection,
            bulk_manifest_sha256,
            policy_digest,
        }
    }

    pub fn admit(
        artifact: &'a BulkArtifact,
        format: FormatId,
        decks: &Seats<Vec<DynamicDeckEntry>>,
    ) -> Result<Self, DynamicAdmissionError> {
        if !format.players.seats(decks.len()) {
            return Err(DynamicAdmissionError::InvalidPlayerCount);
        }
        let mut inspections: Vec<_> = (decks.iter())
            .map(|deck| inspect_dynamic_deck(artifact, format, deck))
            .collect();
        if outside_with_sideboard(artifact, decks.iter().flatten()) {
            for inspection in &mut inspections {
                if !inspection
                    .deck_issues
                    .contains(&DeckGapCode::OutsideWithSideboard)
                {
                    inspection
                        .deck_issues
                        .push(DeckGapCode::OutsideWithSideboard);
                }
            }
        }
        if inspections.iter().any(|r| !r.admissible()) {
            return Err(DynamicAdmissionError::DeckGaps { decks: inspections });
        }
        Self::project(artifact, format, decks)
    }

    /// Normalize inspected decks and build their shared projection.
    /// Row order never reaches the template.
    fn project(
        artifact: &'a BulkArtifact,
        format: FormatId,
        decks: &Seats<Vec<DynamicDeckEntry>>,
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
            policy_digest: dynamic_policy_digest(format).map_err(unavailable)?,
            format,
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
        rows[deck_slot].extend_from_slice(&deck.sideboard);
        let mut next = Self::admit(self.artifact, self.format, &rows)?;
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
        self.decks.map_ref(|deck| {
            let mut rows = deck.dynamic_rows();
            rows.extend_from_slice(&deck.sideboard);
            rows
        })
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
            format: self.format,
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
                self.format,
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
