//! Battlefield entry and private looks at a library's top.
//! Entry questions and commits share the same rules transactions
//! as evaluated moves (CR 303.4f-g, 614.1c, 614.12).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `entry`: battlefield entry hosts, entry question offers/answers/validation, and group commits.
use super::super::*;
use mtg_contracts::Keyword;
use mtg_contracts::kir::CounterKind;

mod entry;

pub(crate) use entry::EntryTerms;

/// What an arrival asks next (CR 303.4f, 614.1c). A token copy
/// asks the same questions while it is created (CR 614.12a, 707.5).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "question", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryQuestion {
    /// The host a entering Aura enters attached to.
    Attach {
        aura: ObjectId,
        hosts: Vec<AttachmentHost>,
    },
    /// Whether to pay an entrant's entry life cost.
    Pay { entrant: ObjectId },
    /// Which hand card, if any, to reveal for an entrant.
    Reveal {
        entrant: ObjectId,
        cards: Vec<ObjectId>,
    },
    /// CR 614.12a: what a player gives an entrant so that it enters.
    Give {
        entrant: ObjectId,
        objects: Vec<ObjectId>,
        cost: mtg_contracts::kir::Things,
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
        /// The token being created; none for a card.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<AttackingToken>,
        defenders: Vec<AttackDefender>,
    },
}

/// A token that enters attacking, as its creator is asked about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttackingToken {
    /// None for a copy of a face-down permanent (CR 708.2a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its place among those created with it.
    pub place: mtg_view::TokenOf,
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
    /// The looked-at cards outside `chosen`, top first.
    #[inline]
    pub(in crate::engine) fn rest(looked: &[ObjectId], chosen: &[ObjectId]) -> Vec<ObjectId> {
        rest(looked, chosen)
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

fn rest(looked: &[ObjectId], chosen: &[ObjectId]) -> Vec<ObjectId> {
    looked
        .iter()
        .filter(|o| !chosen.contains(o))
        .copied()
        .collect()
}

fn active_private_library_prefix(txn: &RulesTxn) -> Option<(PlayerId, &[ObjectId])> {
    txn.active_kernel_task()?
        .private_library_prefix()
        .filter(|(chooser, _)| txn.is_live(*chooser))
}

fn library_choice_visible(txn: &RulesTxn, viewer: PlayerId, object: ObjectId) -> bool {
    (txn.active_private_library_prefix())
        .is_some_and(|(chooser, pool)| chooser == viewer && pool.contains(&object))
}

fn valid_looked(
    txn: &RulesTxn,
    frame: &Resolving,
    player: PlayerId,
    looked: &[ObjectId],
    amount: &mtg_contracts::kir::Amount,
) -> Result<bool, String> {
    let amount = Binder::resolving(txn, frame, None)?.amount(txn, amount)?;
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
