//! Shared library search bounds, battlefield entry and hidden projection.
//! CR 401.2, 701.23a: a search offers matching cards in object order,
//! independent of library position. Only its chooser sees the searched
//! library. Entry questions and commits share the same rules transactions
//! as evaluated moves (CR 303.4f-g, 614.1c, 614.12).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `entry`: battlefield entry hosts, entry question offers/answers/validation, and group commits.
//! - `search_group`: grouped library-search offer and answer rules.
use super::super::*;
use mtg_contracts::Keyword;
use mtg_contracts::kir::{CounterKind, SearchGroup, SearchSpec, SelectionZone};

mod entry;
mod search_group;

/// The bounds of a search: the cards that may be found, in object order, and
/// how many must and may be found (CR 701.23b, d).
pub(in crate::engine) struct SearchBounds {
    pub candidates: Vec<ObjectId>,
    pub minimum: usize,
    pub maximum: usize,
    /// The number of cards in the searched library or chosen-from hand.
    pub library: usize,
    /// The zone is public, so only an open choice is asked.
    pub public: bool,
}

impl SearchBounds {
    /// CR 701.23a: the searcher looks at every card of a non-empty library,
    /// even when none matches. Only a search that must find every card,
    /// including an empty library, has nothing to decide. A hand choice is
    /// likewise asked whenever the hand holds a card the choice may leave,
    /// so no other seat learns whether a card matched (CR 402.3). A
    /// graveyard choice is asked only when it leaves something to decide.
    pub fn needs_choice(&self, ordered: bool) -> bool {
        // CR 401.4: taking the entire hand still leaves its order to decide.
        if ordered && self.maximum > 1 {
            return true;
        }
        if self.public {
            return self.minimum < self.candidates.len();
        }
        self.library > 0
            && (self.minimum < self.candidates.len() || self.candidates.len() < self.library)
    }
}

/// What a battlefield search asks next (CR 303.4f, 614.1c). A token copy
/// asks the same questions while it is created (CR 614.12a, 707.5).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "question", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryQuestion {
    /// The host a found Aura enters attached to.
    Attach {
        aura: ObjectId,
        hosts: Vec<AttachmentHost>,
    },
    /// Whether to pay a found entrant's entry life cost.
    Pay { entrant: ObjectId },
    /// Which hand card, if any, to reveal for a found entrant.
    Reveal {
        entrant: ObjectId,
        cards: Vec<ObjectId>,
    },
    /// CR 614.12a: what a player gives an entrant so that it enters.
    Give {
        entrant: ObjectId,
        objects: Vec<ObjectId>,
        cost: mtg_contracts::ChosenObjectCost,
        optional: bool,
    },
    /// CR 614.12a: whether an entrant takes these counters, or has the
    /// keywords instead. `instance` tells apart two abilities that ask the
    /// same.
    Counters {
        entrant: ObjectId,
        counter: CounterKind,
        count: Quantity,
        otherwise: Vec<Keyword>,
        instance: u32,
    },
    /// CR 508.4: what an entrant put onto the battlefield attacking attacks.
    Attack {
        entrant: ObjectId,
        defenders: Vec<AttackDefender>,
    },
}

/// The answer to one [`EntryQuestion`].
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryAnswer {
    Attach { host: AttachmentHost },
    Pay { pays: bool },
    Reveal { card: Option<ObjectId> },
    Give { objects: Vec<ObjectId> },
    Counters { taken: bool },
    Attack { defender: AttackDefender },
}

/// CR 701.20a, 614.12: each asked entrant's reveal, `None` when declined.
pub(in crate::engine) type EntryReveals = Vec<(ObjectId, Option<ObjectId>)>;

impl RulesTxn {
    /// CR 701.23a-d: the cards of `player`'s library matching the search's
    /// printed characteristics, and the found-card bounds.
    #[inline]
    pub(in crate::engine) fn search_bounds(
        &self,
        player: PlayerId,
        search: &SearchSpec,
        maximum: u32,
    ) -> Result<SearchBounds, String> {
        search_bounds(self, player, search, maximum)
    }

    /// CR 107.1b, 701.23d: an evaluated search count. A negative count finds
    /// nothing; a count beyond any library is as many as possible.
    #[inline]
    pub(in crate::engine) fn search_count(count: &Quantity) -> u32 {
        search_count(count)
    }

    /// The zone of `player` a search or card choice selects from.
    #[inline]
    fn selection_zone(from: SelectionZone, player: PlayerId) -> Zone {
        selection_zone(from, player)
    }

    /// The looked-at cards outside `chosen`, top first.
    #[inline]
    pub(in crate::engine) fn rest(looked: &[ObjectId], chosen: &[ObjectId]) -> Vec<ObjectId> {
        rest(looked, chosen)
    }

    /// CR 701.20a/e: a printed reveal before a pending choice publishes
    /// only the revealed cards' Oracle identities, without positions.
    #[inline]
    pub(in crate::engine) fn revealed_library_cards(
        &self,
    ) -> Result<Vec<(PlayerId, String)>, String> {
        revealed_library_cards(self)
    }

    #[inline]
    fn revealed_library_identities(
        &self,
        player: PlayerId,
        found: &[ObjectId],
    ) -> Result<Vec<(PlayerId, String)>, String> {
        revealed_library_identities(self, player, found)
    }

    #[inline]
    pub(in crate::engine) fn active_private_library_prefix(
        &self,
    ) -> Option<(PlayerId, &[ObjectId])> {
        active_private_library_prefix(self)
    }

    /// A library card the viewer is choosing among right now.
    #[inline]
    pub(in crate::engine) fn library_choice_visible(
        &self,
        viewer: PlayerId,
        object: ObjectId,
    ) -> bool {
        library_choice_visible(self, viewer, object)
    }

    /// CR 701.22a, 701.25a: the looked-at cards are distinct cards of the
    /// chooser's own library, at least one and at most the printed amount;
    /// this holds even after the chooser left with that library.
    #[inline]
    pub(in crate::engine) fn valid_looked(
        &self,
        frame: &Resolving,
        player: PlayerId,
        looked: &[ObjectId],
        amount: &mtg_contracts::kir::Amount,
    ) -> Result<bool, String> {
        valid_looked(self, frame, player, looked, amount)
    }

    /// Distinct members of `looked`.
    #[inline]
    pub(in crate::engine) fn subset(looked: &[ObjectId], chosen: &[ObjectId]) -> bool {
        subset(looked, chosen)
    }

    #[inline]
    pub(in crate::engine) fn same_cards(left: &[ObjectId], right: &[ObjectId]) -> bool {
        same_cards(left, right)
    }
}

fn search_count(count: &Quantity) -> u32 {
    if count.is_negative() {
        0
    } else {
        count.to_u32().unwrap_or(u32::MAX)
    }
}

fn search_bounds(
    txn: &RulesTxn,
    player: PlayerId,
    search: &SearchSpec,
    maximum: u32,
) -> Result<SearchBounds, String> {
    let mut candidates = match search.from {
        SelectionZone::Library => txn
            .state
            .rules
            .libraries
            .get(&player)
            .into_iter()
            .flatten()
            .map(|card| txn.object_id(*card).ok_or("missing library card"))
            .collect::<Result<Vec<_>, _>>()?,
        // CR 400.1: the chooser's own hand or graveyard, in object order.
        SelectionZone::Hand | SelectionZone::Graveyard => {
            let zone = RulesTxn::selection_zone(search.from, player);
            txn.state
                .rules
                .objects
                .values()
                .filter(|object| object.zone == zone)
                .map(|object| object.id)
                .collect()
        }
    };
    let library = candidates.len();
    candidates.retain(|id| {
        txn.current(*id).is_ok_and(|object| {
            let facts = txn.object_facts(object);
            crate::query::matches_pred(&facts, player, &search.filter).is_yes()
                && match &search.group {
                    Some(SearchGroup::Separate { slots }) => slots
                        .iter()
                        .any(|slot| crate::query::matches_pred(&facts, player, slot).is_yes()),
                    Some(SearchGroup::DifferentNames | SearchGroup::SharedLandType) | None => true,
                }
        })
    });
    // The order of a library is hidden even from the searcher.
    candidates.sort();
    // CR 608.2h: the caller's maximum was determined once, when the search
    // began, even when counted.
    let maximum = maximum as usize;
    // CR 701.23b, d: a library search for a stated quality may fail to
    // find. A hand or graveyard choice takes as many as it can unless
    // it is optional (CR 608.2d).
    let minimum = match search.from {
        SelectionZone::Library if search.group.is_some() || !search.filter.0.is_empty() => 0,
        SelectionZone::Hand | SelectionZone::Graveyard if search.optional => 0,
        _ => maximum.min(candidates.len()),
    };
    Ok(SearchBounds {
        maximum: maximum.min(candidates.len()),
        candidates,
        minimum,
        library,
        public: search.from == SelectionZone::Graveyard,
    })
}

fn selection_zone(from: SelectionZone, player: PlayerId) -> Zone {
    match from {
        SelectionZone::Library => Zone::Library { owner: player },
        SelectionZone::Hand => Zone::Hand { owner: player },
        SelectionZone::Graveyard => Zone::Graveyard { owner: player },
    }
}

fn rest(looked: &[ObjectId], chosen: &[ObjectId]) -> Vec<ObjectId> {
    looked
        .iter()
        .filter(|o| !chosen.contains(o))
        .copied()
        .collect()
}

fn revealed_library_cards(txn: &RulesTxn) -> Result<Vec<(PlayerId, String)>, String> {
    match txn.revealed_search_cards()? {
        Some((player, found)) => txn.revealed_library_identities(player, found),
        None => Ok(vec![]),
    }
}

fn revealed_library_identities(
    txn: &RulesTxn,
    player: PlayerId,
    found: &[ObjectId],
) -> Result<Vec<(PlayerId, String)>, String> {
    let mut revealed = found
        .iter()
        .map(|object| Ok((player, txn.card_definition(object.card)?.oracle_id.clone())))
        .collect::<Result<Vec<_>, String>>()?;
    revealed.sort();
    Ok(revealed)
}

fn active_private_library_prefix(txn: &RulesTxn) -> Option<(PlayerId, &[ObjectId])> {
    txn.active_kernel_task()?
        .private_library_prefix()
        .filter(|(chooser, _)| txn.is_live(*chooser))
}

fn library_choice_visible(txn: &RulesTxn, viewer: PlayerId, object: ObjectId) -> bool {
    if let Some((chooser, pool)) = txn.active_private_library_prefix() {
        return chooser == viewer && pool.contains(&object);
    }
    txn.search_library_visible(viewer, object)
}

fn valid_looked(
    txn: &RulesTxn,
    frame: &Resolving,
    player: PlayerId,
    looked: &[ObjectId],
    amount: &mtg_contracts::kir::Amount,
) -> Result<bool, String> {
    let amount = txn.kernel_amount(frame, amount)?;
    let count = Quantity::from(i64::try_from(looked.len()).map_err(|_| "look limit")?);
    Ok(!looked.is_empty()
        && count <= amount
        // Distinct physical cards: two incarnations are one card.
        && looked.iter().map(|o| o.card).collect::<BTreeSet<_>>().len() == looked.len()
        && looked.iter().all(|o| {
            txn.state
                .rules
                .cards
                .get(&o.card)
                .is_some_and(|card| card.owner == player)
        }))
}

fn subset(looked: &[ObjectId], chosen: &[ObjectId]) -> bool {
    chosen.iter().collect::<BTreeSet<_>>().len() == chosen.len()
        && chosen.iter().all(|o| looked.contains(o))
}

fn same_cards(left: &[ObjectId], right: &[ObjectId]) -> bool {
    left.len() == right.len()
        && left.iter().collect::<BTreeSet<_>>() == right.iter().collect::<BTreeSet<_>>()
}
