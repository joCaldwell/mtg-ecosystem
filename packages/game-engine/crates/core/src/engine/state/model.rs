//! The objects a rules state is made of: identities, zones, players,
//! physical cards, object rows and stack entries.
use crate::engine::*;
use mtg_contracts::kir::{PlayerCounterKind, PlayerCounters};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectId {
    pub card: CardId,
    pub incarnation: u32,
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    pub face: CardFace,
}
/// CR 701.3a: an attachment has exactly one object or player as host.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum AttachmentHost {
    Object(ObjectId),
    Player { player: PlayerId },
}

impl AttachmentHost {
    pub fn object(self) -> Option<ObjectId> {
        match self {
            Self::Object(object) => Some(object),
            Self::Player { .. } => None,
        }
    }

    pub fn player(self) -> Option<PlayerId> {
        match self {
            Self::Player { player } => Some(player),
            Self::Object(_) => None,
        }
    }
}

/// How many of each step have begun in one player's turns, in
/// `BeginningStep` order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StepCounts([u64; BeginningStep::ALL.len()]);
impl StepCounts {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    pub(in crate::engine) fn of(&self, step: BeginningStep) -> u64 {
        self.0[step as usize]
    }
    /// CR 503.1a, 702.30a.
    pub(in crate::engine) fn upkeeps(&self) -> u64 {
        self.of(BeginningStep::Upkeep)
    }
    pub(in crate::engine) fn with_upkeeps(count: u64) -> Self {
        let mut steps = Self::default();
        steps.0[BeginningStep::Upkeep as usize] = count;
        steps
    }
    /// Count the steps that begin as the turn enters `turn`.
    pub(in crate::engine) fn begin(&mut self, turn: &TurnState) {
        for step in BeginningStep::ALL {
            self.0[step as usize] += u64::from(triggers::step_begins(step, turn));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Player {
    #[serde(default, skip_serializing_if = "tokens::quantity_is_zero")]
    pub temptations: Quantity,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub counters: PlayerCounters,
    #[serde(default, skip_serializing_if = "StepCounts::is_empty")]
    pub steps: StepCounts,
    pub failed_draw: bool,
    pub life: Quantity,
    pub mana: BTreeMap<Color, Quantity>,
    /// CR 106.4, 500.5: how many of each colour's units in `mana` are kept
    /// until end of turn. A mark over that pool, never a second pool: each
    /// entry is positive and at most `mana`'s.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kept_mana: BTreeMap<Color, Quantity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restricted_mana: Vec<RestrictedMana>,
    pub status: PlayerStatus,
    pub last_known: Option<PlayerLastKnown>,
}
impl Player {
    pub(in crate::engine) fn counter_count(&self, counter: PlayerCounterKind) -> Quantity {
        self.counters.get(&counter).cloned().unwrap_or_default()
    }

    /// CR 122.1: the caller checked that the player has this many. A kind
    /// with none left has no entry.
    pub(in crate::engine) fn remove_counters(
        &mut self,
        counter: PlayerCounterKind,
        amount: &Quantity,
    ) {
        let mut left = self.counter_count(counter);
        left.subtract(amount);
        if left.is_positive() {
            self.counters.insert(counter, left);
        } else {
            self.counters.remove(&counter);
        }
    }

    /// CR 106.4, 500.5, 514.2: the unrestricted mana the next `ClearMana`
    /// empties as `ending` ends: every unit as a cleanup step ends, otherwise
    /// the units beyond the kept mark. Restricted mana always empties.
    pub(in crate::engine) fn emptying_mana(&self, ending: TurnStep) -> BTreeMap<Color, Quantity> {
        let mut emptying = self.mana.clone();
        if ending != TurnStep::Cleanup {
            for (color, kept) in &self.kept_mana {
                if let Some(amount) = emptying.get_mut(color) {
                    let retained = kept.min(&*amount).clone();
                    amount.subtract(&retained);
                }
            }
            emptying.retain(|color, amount| {
                *amount > Quantity::zero() || !self.kept_mana.contains_key(color)
            });
        }
        emptying
    }

    /// The whole pool, restricted units included and zero colors left out,
    /// that the next `ClearMana` empties as `ending` ends: what passing
    /// priority now would lose. The player view states it so no client
    /// recomputes the kept mark.
    pub(in crate::engine) fn emptying_pool(&self, ending: TurnStep) -> BTreeMap<Color, Quantity> {
        let mut pool = self.emptying_mana(ending);
        for unit in &self.restricted_mana {
            pool.entry(unit.color).or_default().add(&unit.amount);
        }
        pool.retain(|_, amount| *amount > Quantity::zero());
        pool
    }

    /// CR 106.4: spending takes unmarked units first, so the mark drops
    /// only below what remains.
    pub(in crate::engine) fn clamp_kept_mana(&mut self) {
        for (color, kept) in &mut self.kept_mana {
            let remaining = self.mana.get(color).cloned().unwrap_or_default();
            if *kept > remaining {
                *kept = remaining;
            }
        }
        self.kept_mana.retain(|_, kept| *kept > Quantity::zero());
    }

    pub(in crate::engine) fn lose_life(&mut self, amount: &Quantity) -> (Quantity, Quantity) {
        let previous = self.life.clone();
        self.life.subtract(amount);
        (previous, self.life.clone())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub owner: PlayerId,
    pub oracle_id: String,
}
/// A CR 614.1c choice attached to one public battlefield incarnation (internal rules type).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "chosen", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntrySelection {
    Color {
        color: Color,
    },
    CreatureType {
        kind: mtg_contracts::kir::CreatureType,
    },
    Player {
        player: PlayerId,
    },
    Anchor {
        word: String,
    },
}

impl EntrySelection {
    pub fn color(&self) -> Option<Color> {
        match *self {
            Self::Color { color } => Some(color),
            _ => None,
        }
    }

    pub fn chosen_type(&self) -> Option<mtg_contracts::kir::ChosenValue> {
        match *self {
            Self::CreatureType { kind } => {
                Some(mtg_contracts::kir::ChosenValue::CreatureType { kind })
            }
            _ => None,
        }
    }

    /// CR 607.2d: the chosen creature type or color a linked trigger event
    /// reads.
    pub fn event_choice(&self) -> Option<mtg_contracts::kir::ChosenValue> {
        self.chosen_type().or_else(|| {
            Some(mtg_contracts::kir::ChosenValue::Colors {
                colors: vec![self.color()?],
            })
        })
    }

    pub fn to_visible(&self) -> mtg_view::VisibleEntrySelection {
        match self {
            Self::Color { color } => mtg_view::VisibleEntrySelection::Color { color: *color },
            Self::CreatureType { kind } => mtg_view::VisibleEntrySelection::CreatureType {
                kind: kind.name().to_owned(),
            },
            Self::Player { player } => mtg_view::VisibleEntrySelection::Player { player: *player },
            Self::Anchor { word } => mtg_view::VisibleEntrySelection::Anchor { word: word.clone() },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Object {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_selection: Option<EntrySelection>,
    /// CR 400.7d, 607.2i: choices of the spell that became this permanent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_costs: Option<Box<history_query::CompletionCosts>>,
    /// CR 406.3, 406.3a: this card is exiled face down; only `lookers` may
    /// look at it. Leaving exile turns it face up (CR 400.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exiled_face_down: Option<FaceDownExile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phased_out: Option<PhaseReturn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_to: Option<AttachmentHost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_timestamp: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword_timestamp: Option<u64>,
    /// CR 613.7m: the relative order of objects timestamped together, fixed
    /// when assigned by the controller's APNAP position (owner in a graveyard).
    #[serde(default, skip_serializing_if = "is_zero_rank")]
    pub(in crate::engine) keyword_rank: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battlefield_entry_turn: Option<u64>,
    /// The original entry time for haste granted by spell or ability resolution.
    /// Refreshes of the permanent's rules timestamp do not refresh that grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battlefield_entry_timestamp: Option<u64>,
    /// CR 702.30a: on the battlefield, the controller's upkeep count when
    /// this permanent last came under that player's control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) control_upkeeps: Option<u64>,
    #[serde(default, skip_serializing_if = "tokens::quantity_is_zero")]
    pub plus_one_counters: Quantity,
    #[serde(default, skip_serializing_if = "tokens::quantity_is_zero")]
    pub loyalty_counters: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loyalty_used_turn: Option<u64>,
    /// CR 122.1, 613.7c: the other counter kinds on this object, each
    /// positive, in kind order. A zone change starts a new object without
    /// them (CR 122.2, 400.7).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counters: Vec<CounterStack>,
    /// CR 701.27a, 712.15: how many times this permanent has transformed
    /// since it entered; an odd count has its other face up. A zone change
    /// starts a new object at zero (CR 400.7).
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub transforms: u32,
    /// CR 716.3d, 702.143a: who may play this exiled card, and from when,
    /// because a rule exiled it so. Leaving exile ends the permission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exile_permission: Option<ExilePermission>,
    /// CR 708.2a, 702.37c: this spell or permanent is face down, a 2/2
    /// creature with no text, name, subtypes or mana cost, and how it came
    /// to be. A zone change other than resolving onto the battlefield turns
    /// it face up (CR 708.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_down: Option<FaceDown>,
    /// CR 707.2, 707.5: the copiable values this permanent entered as a
    /// copy of, fixed for as long as it stays on the battlefield.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<CopiedValues>,
    /// CR 611.2a, 514.2: `copy` ends in the next cleanup step. Any future
    /// CR 707.4 "becomes a copy" writer of `copy` sets or clears this too
    /// (CR 613.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_ends: Option<CopyEnd>,
    /// CR 731.2: the components of this merged permanent, topmost first and
    /// this object's own card among them; empty while nothing merged with
    /// it. Only this row holds the others, each as the incarnation it was
    /// when it merged. `copy` holds the values they give it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<ObjectId>,
    pub marked_damage: Quantity,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deathtouch_damage: bool,
    /// CR 702.109a, 608.3: haste granted to this incarnation by the resolving spell.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(in crate::engine) entry_haste: bool,
    pub attack_ready: bool,
    pub id: ObjectId,
    pub controller: PlayerId,
    pub default_controller: PlayerId,
    pub zone: Zone,
    #[serde(
        default,
        skip_serializing_if = "mtg_view::ObjectDesignations::is_empty"
    )]
    pub designations: mtg_view::ObjectDesignations,
    pub tapped: bool,
}
impl StackInstance {
    /// CR 113.7a: the face whose program this spell or ability runs.
    pub fn program_face(&self) -> CardFace {
        match self.source_key {
            Some(key) if !self.kind.is_spell() => key.face(),
            _ => self.source.map_or(CardFace::Front, |source| source.face),
        }
    }
}
/// CR 708.2a: how a face-down spell or permanent came to be face down,
/// which decides how it may be turned face up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceDown {
    /// CR 702.37c: cast face down for a printed face-down cost,
    /// or resolved from such a spell.
    Cast,
    /// CR 702.168b: cast with disguise.
    Disguised,
    /// CR 701.58a: cloaked by an effect.
    Cloaked,
    /// CR 701.40a: manifested from a library; turned face up for its mana
    /// cost if it is a creature card (CR 701.40b) or for a printed
    /// face-down cost (CR 701.40c).
    Manifested,
    /// CR 708.2: index into the game's immutable compiled listings.
    Listed(u32),
}

/// CR 122.1, 613.7c: every counter of one kind other than +1/+1 on a
/// permanent shares the timestamp of the latest one put on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterStack {
    pub kind: mtg_contracts::kir::CounterKind,
    pub count: Quantity,
    pub timestamp: u64,
}
impl Object {
    /// CR 301.5, 303.4b: whether this object is attached to `host`, an
    /// exact incarnation. The one attachment relation: a scope's host atom
    /// and a duration's attachment atom both read this record.
    pub(in crate::engine) fn is_attached_to(&self, host: ObjectId) -> bool {
        self.attached_to == Some(AttachmentHost::Object(host))
    }

    pub(in crate::engine) fn clear_damage(&mut self, marked: bool) -> Option<Quantity> {
        self.deathtouch_damage = false;
        (marked && self.marked_damage > Quantity::zero())
            .then(|| std::mem::take(&mut self.marked_damage))
    }

    /// CR 122.1: how many counters of `kind` this object has.
    pub fn counter_count(&self, kind: &mtg_contracts::kir::CounterKind) -> Quantity {
        if *kind == mtg_contracts::kir::CounterKind::PlusOnePlusOne {
            return self.plus_one_counters.clone();
        }
        if *kind == mtg_contracts::kir::CounterKind::Loyalty {
            return self.loyalty_counters.clone();
        }
        self.counters
            .iter()
            .find(|stack| stack.kind == *kind)
            .map_or_else(Quantity::zero, |stack| stack.count.clone())
    }
    /// CR 122.1: how many counters of `kind` this object has, or of every
    /// kind when `kind` is `None` ("with counters on it").
    pub fn counters_of(&self, kind: Option<&mtg_contracts::kir::CounterKind>) -> Quantity {
        let Some(kind) = kind else {
            let mut total = Quantity::zero();
            for kind in self.counter_kinds() {
                total.add(&self.counter_count(&kind));
            }
            return total;
        };
        self.counter_count(kind)
    }
    /// CR 122.1: the kinds of counters this object has, in kind order.
    pub fn counter_kinds(&self) -> impl Iterator<Item = mtg_contracts::kir::CounterKind> + '_ {
        (self.plus_one_counters > Quantity::zero())
            .then_some(mtg_contracts::kir::CounterKind::PlusOnePlusOne)
            .into_iter()
            .chain(
                (self.loyalty_counters > Quantity::zero())
                    .then_some(mtg_contracts::kir::CounterKind::Loyalty),
            )
            .chain(self.counters.iter().map(|stack| stack.kind.clone()))
    }
    /// CR 122.1, 613.7c: a positive placement gives every counter of
    /// that kind `timestamp`. Returns the previous count.
    pub(in crate::engine) fn add_counters(
        &mut self,
        kind: &mtg_contracts::kir::CounterKind,
        amount: &Quantity,
        timestamp: u64,
    ) -> Quantity {
        if *amount == Quantity::zero() {
            return self.counter_count(kind);
        }
        if *kind == mtg_contracts::kir::CounterKind::PlusOnePlusOne {
            let previous = self.plus_one_counters.clone();
            self.plus_one_counters.add(amount);
            return previous;
        }
        if *kind == mtg_contracts::kir::CounterKind::Loyalty {
            let previous = self.loyalty_counters.clone();
            self.loyalty_counters.add(amount);
            return previous;
        }
        match self.counters.binary_search_by(|stack| stack.kind.cmp(kind)) {
            Ok(i) => {
                let stack = &mut self.counters[i];
                let previous = stack.count.clone();
                stack.count.add(amount);
                stack.timestamp = timestamp;
                previous
            }
            Err(i) => {
                self.counters.insert(
                    i,
                    CounterStack {
                        kind: kind.clone(),
                        count: amount.clone(),
                        timestamp,
                    },
                );
                Quantity::zero()
            }
        }
    }
    /// CR 122.1: an effect removes as many of `amount` counters of `kind` as
    /// the object has (never fewer than zero remain); returns the previous
    /// count. A cost uses [`Self::pay_counters`] instead.
    pub(in crate::engine) fn remove_counters(
        &mut self,
        kind: &mtg_contracts::kir::CounterKind,
        amount: &Quantity,
    ) -> Quantity {
        let single = match kind {
            mtg_contracts::kir::CounterKind::PlusOnePlusOne => Some(&mut self.plus_one_counters),
            mtg_contracts::kir::CounterKind::Loyalty => Some(&mut self.loyalty_counters),
            _ => None,
        };
        if let Some(count) = single {
            let previous = count.clone();
            if *amount > Quantity::zero() {
                count.subtract(&std::cmp::min(previous.clone(), amount.clone()));
            }
            return previous;
        }
        let Ok(i) = self.counters.binary_search_by(|stack| stack.kind.cmp(kind)) else {
            return Quantity::zero();
        };
        let previous = self.counters[i].count.clone();
        if *amount <= Quantity::zero() {
            return previous;
        }
        if previous <= *amount {
            self.counters.remove(i);
        } else {
            self.counters[i].count.subtract(amount);
        }
        previous
    }
    /// CR 118.3, 602.2b, 606.4: removing counters as a cost removes exactly
    /// `amount`; a cost the object cannot pay in full is rejected before any
    /// change. Returns the previous count.
    pub(in crate::engine) fn pay_counters(
        &mut self,
        kind: &mtg_contracts::kir::CounterKind,
        amount: &Quantity,
    ) -> Result<Quantity, String> {
        if amount.is_negative() || self.counter_count(kind) < *amount {
            return Err("insufficient counters to pay the cost".into());
        }
        Ok(self.remove_counters(kind, amount))
    }
    /// CR 701.54e: the effective designation does not depend on creature type.
    pub(in crate::engine) fn ring_bearer(&self) -> bool {
        self.present_on_battlefield() && self.designations.ring_bearer
    }
    pub fn present_on_battlefield(&self) -> bool {
        self.zone == Zone::Battlefield && self.phased_out.is_none()
    }
    /// CR 122.1, 702.62a: a permanent, or a card in exile, can have
    /// counters put on or removed from it.
    pub(in crate::engine) fn holds_counters(&self) -> bool {
        self.present_on_battlefield() || self.zone == Zone::Exile
    }
    /// CR 701.27a, 712.6c-d: the face that is up.
    pub fn face(&self) -> CardFace {
        face_after(self.id.face, self.transforms)
    }
}
/// CR 701.27a: each transformation turns the permanent over once.
pub(crate) fn face_after(face: CardFace, transforms: u32) -> CardFace {
    if transforms % 2 == 1 {
        face.other()
    } else {
        face
    }
}
pub(crate) fn is_zero_rank(rank: &u8) -> bool {
    *rank == 0
}
pub(crate) fn is_zero_count(count: &u32) -> bool {
    *count == 0
}
/// CR 614.1a, 702.34a, 702.133a: where a spell goes instead when it would
/// leave the stack, fixed as it is cast.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StackDeparture {
    #[default]
    Unchanged,
    /// An effect that cast it said "if that spell would be put into a
    /// graveyard, exile it instead"; other destinations are unchanged.
    ExileInsteadOfGraveyard,
    /// Flashback and jump-start: exiled wherever it would leave the stack to.
    ExileOnLeaveStack,
}

impl StackDeparture {
    pub(crate) fn is_unchanged(&self) -> bool {
        *self == Self::Unchanged
    }
}

/// CR 106.6a: one entry-counter rider, once per unit spent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaEntryCounters {
    pub kind: mtg_contracts::kir::CounterKind,
    pub amount: mtg_contracts::kir::Amount,
    pub units: Quantity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct PaidPermanent {
    pub object: ObjectId,
    pub handles: [Option<publish::StoredObjectHandle>; 4],
    pub name: Option<String>,
}

/// What a paid cost did that nothing else on the entry keeps. Chosen
/// objects stay in `chosen_payment`, convoke in `convoked_by`, an announced
/// counter removal in `counter_removal`; life and loyalty are the locked terms.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct StackPaymentReceipt {
    /// CR 702.126a: the artifacts tapped to improvise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub improvised: Vec<PaidPermanent>,
    /// CR 118.3, 614.1: what each counter term moved, in term order. A
    /// replacement can change the count; a term that moved none has no row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counters: Vec<PaidCounters>,
}

impl StackPaymentReceipt {
    pub(in crate::engine) fn is_empty(&self) -> bool {
        self.improvised.is_empty() && self.counters.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct PaidCounters {
    /// The counter term's index in the locked cost terms.
    pub term: u8,
    pub count: Quantity,
    /// CR 118.3: the kind the payer chose for a term that names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<mtg_contracts::kir::CounterKind>,
    /// The permanent chosen for the term as it was paid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<PaidPermanent>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackInstance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) target_update: Option<spell_copy::TargetUpdateId>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) target_triggers: Vec<triggers::TargetTriggerDraft>,
    /// Private program key. Repeat declarations use an ordinal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_mask: Option<u8>,
    /// CR 601.2b, 700.2g: only an original cast reads the condition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) mode_condition: Option<ConditionEvidence>,
    /// CR 601.2b: an original cast reads its alternative cost's printed
    /// condition once, as it announces; later reads use this record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) alternative_condition: Option<ConditionEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_lock: Option<costs::CostLock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_colors: Vec<HybridPayment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_additional_costs: Option<Vec<CastOptionKey>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Quantity>,
    /// CR 601.2d, 608.2d: the announced share of each bound target, in
    /// slot order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub divided: Vec<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) counter_removal: Option<CounterRemoval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub death_controller: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) chosen_payment: Vec<chosen_cost::PaidObject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) bound: Option<Box<publish::StackBound>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effect_source_handles: Vec<publish::StoredObjectHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_facts: Option<ObjectBefore>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entity_targets: Vec<TargetEntity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub announced_entity_targets: Vec<Vec<Option<publish::StoredObjectHandle>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stack_targets: Vec<StackId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub announced_stack_targets: Vec<Vec<publish::HandleId<b's'>>>,
    #[serde(default, skip_serializing_if = "StackKind::is_spell")]
    pub kind: StackKind,
    /// CR 113.7a, 712.15: the values whose activated or triggered ability
    /// this is, fixed when it was activated or triggered; `None` for a
    /// spell, which runs its own card's program, and a sourceless ability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_key: Option<copiable_identity::ValuesKey>,
    /// CR 701.27g: the source's transform count when this ability was put
    /// onto the stack.
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub source_transforms: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_targets: Vec<PlayerId>,
    /// CR 601.2c: a per-player pick's player for each `targets` member, in
    /// turn order from the controller; empty for every other program.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_players: Vec<PlayerId>,
    pub id: StackId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ObjectId>,
    pub controller: PlayerId,
    /// CR 707.10: a copy of an ability saves the controller of the ability
    /// it copies, as that ability triggered or was activated; its own `controller` is the
    /// copier. The ability's source and event facts are read against it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<PlayerId>,
    pub targets: Vec<ObjectId>,
    pub announced_targets: Vec<Vec<publish::StoredObjectHandle>>,
    pub paid: Option<ManaCost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) paid_costs: Option<Box<StackPaymentReceipt>>,
    /// CR 702.51c, 707.10: the creatures that convoked this spell, in
    /// payment order; a copy keeps the original's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) convoked_by: Vec<PaidPermanent>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mana_uncounterable: bool,
    /// CR 106.6, 106.6a: the entry-counter riders of the mana that paid
    /// for this cast spell, read as its permanent enters (CR 614.12).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mana_entry_counters: Vec<ManaEntryCounters>,
    /// CR 608.2g, 118.9: what a spell cast during a resolution paid in
    /// place of its mana cost; any but `Printed` is its one alternative
    /// cost (CR 118.9a).
    #[serde(default, skip_serializing_if = "PlayCost::is_printed")]
    pub play_cost: PlayCost,
    /// CR 608.2g: the spells cast during this invocation's resolution,
    /// stacked above it in order while it continues to resolve.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cast_children: Vec<StackId>,
    #[serde(default, skip_serializing_if = "StackDeparture::is_unchanged")]
    pub departure: StackDeparture,
    pub total_cost: ManaCost,
    pub cast_from: Zone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) play_permission: Option<casting::PlayPermissionId>,
}

/// CR 601.2b/h, 602.2b: the activation binds its count before targets and
/// retains the positive payment's actual source before-fact at settlement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct CounterRemoval {
    pub count: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid: Option<ObjectBefore>,
}

impl StackInstance {
    /// An ability that targets nothing and costs nothing, as it is created.
    pub(in crate::engine) fn ability(
        id: StackId,
        controller: PlayerId,
        source: Option<ObjectId>,
        kind: StackKind,
    ) -> Self {
        let zero = zero_mana_cost();
        Self {
            target_update: None,
            target_triggers: vec![],
            mode_mask: None,
            mode_condition: None,
            alternative_condition: None,
            hybrid_colors: vec![],
            cost_lock: None,
            selected_additional_costs: None,
            x: None,
            divided: vec![],
            counter_removal: None,
            death_controller: None,
            chosen_payment: vec![],
            bound: None,
            paid_costs: None,
            convoked_by: vec![],
            effect_source_handles: vec![],
            source_facts: None,
            entity_targets: vec![],
            announced_entity_targets: vec![],
            stack_targets: vec![],
            announced_stack_targets: vec![],
            source_key: None,
            source_transforms: 0,
            kind,
            player_targets: vec![],
            target_players: vec![],
            id,
            source,
            controller,
            copy_of: None,
            targets: vec![],
            announced_targets: vec![vec![]; 4],
            paid: Some(zero.clone()),
            mana_uncounterable: false,
            mana_entry_counters: Vec::new(),
            play_cost: PlayCost::Printed,
            cast_children: vec![],
            departure: StackDeparture::Unchanged,
            total_cost: zero,
            play_permission: None,
            cast_from: Zone::Stack,
        }
    }

    pub(in crate::engine) fn uses_printed_graveyard_route(&self) -> bool {
        matches!(self.cast_from, Zone::Graveyard { .. }) && self.play_permission.is_none()
    }

    pub(crate) fn source_id(&self) -> Result<ObjectId, String> {
        self.source
            .ok_or_else(|| "this invocation has no object source".into())
    }

    /// The event a triggered ability was put on the stack for.
    pub(in crate::engine) fn trigger_witness(&self) -> Option<&triggers::TriggerEventWitness> {
        match &self.kind {
            StackKind::Triggered { witness, .. } => Some(witness),
            _ => None,
        }
    }

    /// A triggered ability's intervening-condition bindings (CR 603.4).
    pub(in crate::engine) fn trigger_instance(&self) -> Option<TriggerInstance<'_>> {
        let StackKind::Triggered {
            ability,
            witness,
            binding,
            ..
        } = &self.kind
        else {
            return None;
        };
        Some(TriggerInstance {
            ability: *ability,
            source: self.source,
            key: self.source_key,
            controller: self.controller,
            source_facts: self.source_facts.as_ref(),
            witness,
            binding,
        })
    }
}
