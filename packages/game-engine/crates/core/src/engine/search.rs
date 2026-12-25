//! Capture-authorized hypothetical roots. No real State, seed, hidden identity
//! or opponent Knowledge is accepted by the world builder. P7a is restricted to
//! the sealed P5 construction whitelist and fresh active precombat priority.
use super::*;
pub mod capture;
pub mod projection;
mod sample;
#[cfg(feature = "testkit")]
mod witness;
mod world;
pub use capture::*;
pub use projection::SampledWorldProjection;
pub use sample::*;
#[cfg(feature = "testkit")]
pub use witness::SearchWorldWitness;
pub use world::*;

pub const SEARCH_RECONSTRUCTION: &str = "foundations-fresh-precombat-v1";
pub const SEARCH_INFORMATION: &str = "foundations-open-decklists-v1";
pub const SEARCH_SAMPLER: &str = "foundations-uniform-v2";
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RememberedCard {
    pub memory_ref: String,
    pub oracle_id: String,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum OwnKnowledgeAction {
    HiddenAway,
    LibraryOrdered {
        top: Vec<RememberedCard>,
    },
    /// Another player put cards of this library on its top in an order its
    /// owner doesn't know (CR 701.20e).
    LibraryTopReordered,
    LibrarySelected {
        bottom: Vec<RememberedCard>,
    },
    /// A known number of cards was placed beneath the old library suffix
    /// in an unknown order (CR 401.4, 701.20e).
    LibraryBottomRandomized {
        count: usize,
    },
    Milled {
        count: usize,
    },
    Surveil {
        top: Vec<RememberedCard>,
    },
    Scry {
        top: Vec<RememberedCard>,
        bottom: Vec<RememberedCard>,
    },
    OpeningRedraw,
    OpeningBottom {
        cards: Vec<RememberedCard>,
    },
    Drawn {
        oracle_id: String,
    },
    /// CR 701.24a: the library was shuffled after setup.
    Shuffled,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownHandMemory {
    pub player: PlayerId,
    pub oracle_id: String,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicSearchProfile {
    pub reconstruction_schema: String,
    pub information_policy: String,
    pub engine_build_id: String,
    pub catalog_digest: String,
    pub rules_digest: String,
    pub commander_policy_digest: String,
    pub match_profile: String,
    pub decks: Seats<Decklist>,
    pub starting_player: PlayerId,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapturedSearchContext {
    pub observation: Observation,
    pub permitted_history: PermittedHistory,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchCaptureData {
    pub capture_version: u32,
    pub profile: PublicSearchProfile,
    pub context: CapturedSearchContext,
    pub projection: SampledWorldProjection,
    pub own_knowledge: Vec<OwnKnowledgeAction>,
    pub known_bottom: Vec<RememberedCard>,
    pub known_hands: Vec<KnownHandMemory>,
    /// CR 400.2, 701.20e: library cards this seat remembers, still where
    /// it saw them (1 is the top).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_library_tops: Vec<KnownLibraryPosition>,
}
// No Deserialize or public constructor: a DTO's own hash is not authority.
#[derive(Clone)]
pub struct SearchCapture {
    data: Arc<SearchCaptureData>,
    id: String,
    sampler_identity: String,
    room: u32,
}
impl SearchCapture {
    pub fn data(&self) -> &SearchCaptureData {
        &self.data
    }
    pub fn context_id(&self) -> &str {
        &self.id
    }
    /// Permitted-information entropy identity excludes only executable identity.
    /// Proposals remain separately scoped to the complete current capture ID.
    pub fn sampler_identity(&self) -> &str {
        &self.sampler_identity
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchRejection {
    UnsupportedRoot(String),
    UnsupportedHistory(String),
    InvalidProposal(String),
    StaleWork,
    Invariant(String),
}
fn invalid(s: impl Into<String>) -> SearchRejection {
    SearchRejection::InvalidProposal(s.into())
}
fn invariant(s: impl Into<String>) -> SearchRejection {
    SearchRejection::Invariant(s.into())
}
fn unsupported(s: impl Into<String>) -> SearchRejection {
    SearchRejection::UnsupportedRoot(s.into())
}

impl RulesTxn {
    #[inline]
    pub(super) fn remember_library_action(
        &mut self,
        player: PlayerId,
        action: OwnKnowledgeAction,
    ) -> Result<(), String> {
        remember_library_action(self, player, action)
    }

    #[inline]
    pub(super) fn remember_opening_redraw(&mut self, player: PlayerId) {
        remember_opening_redraw(self, player)
    }

    #[inline]
    pub(super) fn remember_opening_bottom(
        &mut self,
        player: PlayerId,
        objects: &[ObjectId],
    ) -> Result<(), String> {
        remember_opening_bottom(self, player, objects)
    }

    #[inline]
    pub(super) fn remember_draw(&mut self, owner: PlayerId, oracle_id: String) {
        remember_draw(self, owner, oracle_id)
    }
}

fn remember_library_action(
    txn: &mut RulesTxn,
    player: PlayerId,
    action: OwnKnowledgeAction,
) -> Result<(), String> {
    txn.rules_mut().retained_auxiliary_charge = txn
        .state
        .rules
        .retained_auxiliary_charge
        .saturating_add(stored_history::payload_charge(&action));
    txn.check_history_capacity()?;
    txn.state.knowledge.visibility[player.0 as usize]
        .own_knowledge
        .push(action);
    Ok(())
}
fn remember_opening_redraw(txn: &mut RulesTxn, player: PlayerId) {
    txn.state.knowledge.visibility[player.0 as usize]
        .own_knowledge
        .push(OwnKnowledgeAction::OpeningRedraw);
}
fn remember_opening_bottom(
    txn: &mut RulesTxn,
    player: PlayerId,
    objects: &[ObjectId],
) -> Result<(), String> {
    let sequence = txn.state.knowledge.visibility[player.0 as usize]
        .own_knowledge
        .len();
    let cards = objects
        .iter()
        .enumerate()
        .map(|(i, o)| {
            Ok(RememberedCard {
                memory_ref: format!("memory-{sequence}-{i}"),
                oracle_id: txn
                    .state
                    .rules
                    .cards
                    .get(&o.card)
                    .ok_or("bottom memory source")?
                    .oracle_id
                    .clone(),
            })
        })
        .collect::<Result<_, String>>()?;
    txn.state.knowledge.visibility[player.0 as usize]
        .own_knowledge
        .push(OwnKnowledgeAction::OpeningBottom { cards });
    Ok(())
}
fn remember_draw(txn: &mut RulesTxn, owner: PlayerId, oracle_id: String) {
    txn.state.knowledge.visibility[owner.0 as usize]
        .own_knowledge
        .push(OwnKnowledgeAction::Drawn { oracle_id });
}

// Position proof uses completed owner actions, never current hidden library rows.
pub fn known_suffix(
    actions: &[OwnKnowledgeAction],
    current_library: usize,
) -> Result<Vec<RememberedCard>, SearchRejection> {
    let mut bottom: Vec<RememberedCard> = vec![];
    let mut draws: Vec<&str> = vec![];
    for action in actions {
        match action {
            OwnKnowledgeAction::HiddenAway
            | OwnKnowledgeAction::LibraryOrdered { .. }
            | OwnKnowledgeAction::LibraryTopReordered
            | OwnKnowledgeAction::LibrarySelected { .. }
            | OwnKnowledgeAction::Scry { .. }
            | OwnKnowledgeAction::Surveil { .. }
            | OwnKnowledgeAction::Shuffled
            | OwnKnowledgeAction::Milled { .. } => {
                return Err(SearchRejection::UnsupportedHistory(
                    "scry library ordering is outside foundations search".into(),
                ));
            }
            OwnKnowledgeAction::LibraryBottomRandomized { .. } => {
                return Err(SearchRejection::UnsupportedHistory(
                    "random library bottom placement is outside foundations search".into(),
                ));
            }
            OwnKnowledgeAction::OpeningRedraw => {
                if !draws.is_empty() {
                    return Err(SearchRejection::UnsupportedHistory(
                        "post-setup library permutation is outside this schema".into(),
                    ));
                }
                bottom.clear();
            }
            OwnKnowledgeAction::OpeningBottom { cards } => {
                if !draws.is_empty() || cards.len() > 7 {
                    return Err(SearchRejection::UnsupportedHistory(
                        "invalid opening action order".into(),
                    ));
                }
                bottom = cards.clone();
            }
            OwnKnowledgeAction::Drawn { oracle_id } => draws.push(oracle_id),
        }
    }
    let initial = current_library
        .checked_add(draws.len())
        .ok_or_else(|| invariant("draw count overflow"))?;
    if initial != 92 + bottom.len() {
        return Err(SearchRejection::UnsupportedHistory(
            "library count disagrees with completed own setup/draws".into(),
        ));
    }
    for (index, drawn) in draws.into_iter().enumerate() {
        let remaining = initial - index;
        if remaining <= bottom.len() && bottom[bottom.len() - remaining].oracle_id != drawn {
            return Err(SearchRejection::UnsupportedHistory(
                "known bottom draw disagrees with remembered order".into(),
            ));
        }
    }
    Ok(bottom[bottom.len() - bottom.len().min(current_library)..].to_vec())
}
