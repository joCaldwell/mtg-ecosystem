//! Face-down spells and permanents: casting with morph, megamorph or disguise and the
//! turn-face-up special action (CR 702.37, 708, 116.2b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::face_down_definition;
use mtg_contracts::kir::{Amount, Cost, CostX, ManaPrice, PricedAction};
use std::sync::LazyLock;

// CR 701.58a, 702.168b: the ward is copiable (CR 708.2).
static WARDED: LazyLock<Definition> = LazyLock::new(|| Definition {
    keywords: vec![KeywordAbility::Ward.into()],
    triggered: vec![mtg_contracts::TriggeredAbility::ward(
        ManaCost::new(2, vec![]).into(),
        0,
    )],
    ..face_down_definition().clone()
});

// CR 708.2: intern only listings in checked programs of the cards with text
// in this game. Scenario and catalog identity pin their order on recovery.
// A copy may outlive both the producer and the face-down permanent.
fn listings(txn: &RulesTxn) -> &[Definition] {
    use mtg_contracts::kir::{Destination, FaceTurn, Node, Verb};
    txn.prepared.listings.get_or_init(|| {
        let programs = (txn.prepared.cards_with_text().into_iter())
            .filter_map(|id| txn.prepared.catalog.definition_by_oracle_id(id))
            .flat_map(|root| std::iter::once(root).chain(root.back_face.as_deref()))
            .flat_map(Definition::face_programs);
        let mut definitions = Vec::new();
        for Instruction::Kernel { node, .. } in programs.flat_map(|p| &p.instructions) {
            node.each_node(&mut |step| {
                let entry = match step {
                    Node::Do(Verb::Move {
                        to: Destination::Battlefield { face, .. },
                        ..
                    }) => face.face_down(),
                    Node::Do(Verb::ChangeFace {
                        to: FaceTurn::Down(entry),
                        ..
                    }) => Some(entry),
                    _ => None,
                };
                let Some(listing) = entry.and_then(|entry| entry.listing.as_deref()) else {
                    return;
                };
                let characteristics = listed_characteristics(listing);
                if !definitions
                    .iter()
                    .any(|d: &Definition| d.characteristics == characteristics)
                {
                    definitions.push(Definition {
                        characteristics,
                        spell: None,
                        ..face_down_definition().clone()
                    });
                }
            });
        }
        definitions
    })
}

fn listed_characteristics(listing: &mtg_contracts::kir::FaceDownListing) -> Characteristics {
    // The KIR checker requires a nonempty permanent type line.
    Characteristics {
        kind: listing.types[0],
        additional_types: listing.types[1..].to_vec(),
        subtypes: listing.subtypes.clone(),
        power: listing.power.clone(),
        toughness: listing.toughness.clone(),
        ..face_down_definition().characteristics.clone()
    }
}

pub(super) fn entry_origin(
    txn: &RulesTxn,
    entry: &mtg_contracts::kir::FaceDownEntry,
) -> Result<FaceDown, String> {
    let Some(listing) = &entry.listing else {
        return Ok(match (entry.ward, entry.mana_turn_up) {
            (true, _) => FaceDown::Cloaked,
            (false, true) => FaceDown::Manifested,
            (false, false) => FaceDown::Turned,
        });
    };
    let characteristics = listed_characteristics(listing);
    listings(txn)
        .iter()
        .position(|d| d.characteristics == characteristics)
        .and_then(|i| u32::try_from(i).ok())
        .map(FaceDown::Listed)
        .ok_or_else(|| "face-down entry has no compiled listing".into())
}

/// CR 701.40a, 708.3: `cards` enter together face down under `controller`,
/// with the effect's characteristics from before they enter. No front face
/// is read (CR 701.40g), so none of them is asked an entry question or kept
/// out, whichever zone it leaves.
pub(super) fn commit_entry(
    txn: &mut RulesTxn,
    cause: BatchCause,
    controller: PlayerId,
    entry: &mtg_contracts::kir::FaceDownEntry,
    cards: &[ObjectId],
) -> Result<CommittedBatch, String> {
    let origin = entry_origin(txn, entry)?;
    let entries: Vec<_> = cards
        .iter()
        .map(|object| {
            let owner = txn.state.rules.cards[&object.card].owner;
            (
                *object,
                events::EntryOverride {
                    controller: Some(controller).filter(|player| owner != *player),
                    face: faces::EnteringFace::Down(origin),
                    ..Default::default()
                },
            )
        })
        .collect();
    let occurrences = cards
        .iter()
        .map(|object| ProposedEvent::Move {
            object: *object,
            destination: Zone::Battlefield,
        })
        .collect();
    txn.commit_entry_batch(cause, EventGroup::Simultaneous { occurrences }, &entries)
}

pub(super) const WARD_LABEL: &str = "Ward {2}";
/// CR 708.2a, 708.4: a face-down spell has no name, for any seat.
pub(super) const SPELL_LABEL: &str = "Face-down spell";

impl FaceDown {
    /// CR 113.7a: the frozen ability survives both turn-up and departure.
    pub(super) fn trigger(
        self,
        txn: &RulesTxn,
        index: u32,
    ) -> Result<&mtg_contracts::TriggeredAbility, String> {
        self.definition(txn)?
            .triggered
            .get(index as usize)
            .ok_or_else(|| "invalid face-down trigger".into())
    }

    /// The face-down values that give `live` its triggered ability `index`,
    /// and its index among them; none for one a card or token prints.
    /// CR 707.2-3: follow token copies through their saved original values,
    /// and a merged permanent to the ability's component (CR 702.140e). An
    /// ability a copy's exceptions add (CR 707.9a) follows the ones it copied,
    /// and is the copy's own.
    pub(super) fn ability_origin(
        txn: &RulesTxn,
        live: &Object,
        mut index: u32,
    ) -> Result<Option<(Self, u32)>, String> {
        use copiable_identity::{AbilityList, ComponentValues, CopiableView};
        let mut card = live.id.card;
        let mut down = live.face_down;
        let mut copy = txn.effective_copy(live);
        let mut view = CopiableView::Live(live.id);
        for _ in 0..=txn.state.rules.tokens.len() {
            if let Some(origin) = Self::values(down, copy) {
                let given = origin.definition(txn)?.triggered.len();
                return Ok(((index as usize) < given).then_some((origin, index)));
            }
            match copy {
                Some(CopiedValues::Card { key, .. }) => card = key.card(),
                Some(CopiedValues::Merged { .. }) => {
                    let values = txn.copiable_values(view)?;
                    if index as usize >= values.definition.triggered.len() {
                        return Ok(None);
                    }
                    match values.component(AbilityList::Triggered, index)? {
                        (ComponentValues::FaceDown(origin), index) => {
                            return Ok(Some((origin, index)));
                        }
                        (ComponentValues::Printed(key), at) => (card, index) = (key.card(), at),
                    }
                }
                _ => {}
            }
            let Some(token) = txn.state.rules.tokens.get(&card) else {
                return Ok(None);
            };
            let original = match &token.spec {
                tokens::TokenTemplate::TokenCopy {
                    original,
                    original_face_down,
                    original_copy,
                    ..
                } => {
                    down = *original_face_down;
                    copy = original_copy.as_ref();
                    *original
                }
                // CR 707.10: the copy is face up but has the spell's copiable values.
                tokens::TokenTemplate::SpellCopy {
                    original,
                    original_face_down,
                    ..
                } => {
                    down = Self::cast(txn, original.card, *original_face_down)?;
                    copy = None;
                    *original
                }
                _ => return Ok(None),
            };
            if original.card >= card {
                return Err("unordered token copy provenance".into());
            }
            card = original.card;
            view = CopiableView::Fact {
                source: original,
                transforms: 0,
                face_down: down,
                copy,
                lock: None,
            };
        }
        Err("cyclic token copy provenance".into())
    }

    /// Whether face-down values give `live` any triggered ability.
    pub(super) fn gives_abilities(txn: &RulesTxn, live: &Object) -> Result<bool, String> {
        for index in 0..txn.copiable_definition(live.id)?.triggered.len() {
            let index = u32::try_from(index).map_err(|_| "trigger ability index limit")?;
            if Self::ability_origin(txn, live, index)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// CR 708.4: proposals, quotes and the stack all use the printed permission.
    pub(super) fn cast(txn: &RulesTxn, card: CardId, down: bool) -> Result<Option<Self>, String> {
        if !down {
            return Ok(None);
        }
        let permission = txn
            .physical_definition(card)?
            .face_down
            .as_ref()
            .ok_or("missing face-down cast permission")?;
        Ok(Some(match permission.kind {
            FaceDownKind::Morph | FaceDownKind::Megamorph => Self::Cast,
            FaceDownKind::Disguise => Self::Disguised,
        }))
    }

    /// CR 701.40b, 701.58b: independent of any printed turn-up permission.
    pub(super) fn mana_turn_up(self, front: &Characteristics) -> bool {
        match self {
            Self::Cloaked | Self::Manifested => {
                front.has_type(CardKind::Creature) && front.payable_cost().is_some()
            }
            Self::Cast | Self::Disguised | Self::Turned | Self::Listed(_) => false,
        }
    }

    pub(super) fn definition(self, txn: &RulesTxn) -> Result<&Definition, String> {
        match self {
            Self::Cloaked | Self::Disguised => Ok(&WARDED),
            Self::Cast | Self::Manifested | Self::Turned => Ok(face_down_definition()),
            Self::Listed(i) => listings(txn)
                .get(i as usize)
                .ok_or_else(|| "unknown face-down listing".into()),
        }
    }

    // CR 708.10: face-down status overrides any underlying copy effect.
    pub(super) fn values(origin: Option<Self>, copy: Option<&CopiedValues>) -> Option<Self> {
        origin.or(match copy {
            Some(CopiedValues::FaceDown { origin, .. }) => Some(*origin),
            _ => None,
        })
    }
}

/// CR 708.10, 731.2f: `object` as it would be face up: its own copiable
/// values, those of anything it became a copy of, and every component's.
pub(super) fn as_face_up(txn: &RulesTxn, object: ObjectId) -> Result<RulesTxn, String> {
    let mut face_up = txn.fork();
    show_front(&mut face_up, object)?;
    Ok(face_up)
}

/// The row changes of turning `object` face up.
pub(super) fn show_front(txn: &mut RulesTxn, object: ObjectId) -> Result<(), String> {
    let own = copiable_identity::own_gained(txn, object.card).to_vec();
    let row = (txn.rules_mut().objects.get_mut(&object.card)).ok_or("missing face-down object")?;
    row.face_down = None;
    if let Some(copy) = &mut row.copy {
        copy.turn_components(None, &own);
    }
    Ok(())
}

/// The row changes of turning `object` face down.
pub(super) fn hide_front(
    txn: &mut RulesTxn,
    object: ObjectId,
    origin: FaceDown,
) -> Result<(), String> {
    let own = copiable_identity::own_gained(txn, object.card).to_vec();
    let row = (txn.rules_mut().objects.get_mut(&object.card)).ok_or("missing face-up object")?;
    row.face_down = Some(origin);
    if let Some(copy) = &mut row.copy {
        copy.turn_components(Some(origin), &own);
    }
    Ok(())
}

/// CR 708.2b, 712.13, 731.2j: whether an effect can turn it face down.
pub(super) fn turns_down(txn: &RulesTxn, object: &Object) -> Result<bool, String> {
    if !object.present_on_battlefield() || object.face_down.is_some() {
        return Ok(false);
    }
    for part in object.components() {
        if txn.physical_definition(part.card)?.transforms() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// CR 701.40g, 731.2g: whether a face-down permanent can turn face up, not
/// having an instant or sorcery card in it.
pub(super) fn turns_up(txn: &RulesTxn, object: &Object) -> Result<bool, String> {
    for part in object.components() {
        let kind = txn.physical_definition(part.card)?.characteristics.kind;
        if matches!(kind, CardKind::Instant | CardKind::Sorcery) {
            return Ok(false);
        }
    }
    Ok(object.present_on_battlefield() && object.face_down.is_some())
}

impl RulesTxn {
    /// CR 708.2: whether this exact incarnation is face down now.
    #[inline]
    pub(crate) fn is_face_down(&self, id: ObjectId) -> bool {
        is_face_down(self, id)
    }
}

fn is_face_down(txn: &RulesTxn, id: ObjectId) -> bool {
    txn.state
        .rules
        .objects
        .get(&id.card)
        .is_some_and(|o| o.id == id && o.face_down.is_some())
}

/// CR 116.2b: a special action that costs mana. It uses no stack; the
/// player receives priority afterwards (CR 117.3c).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecialActionKind {
    /// CR 702.37e, 701.40b: turning a face-down permanent face up by the
    /// named permission.
    TurnFaceUp { route: FaceUpRoute },
    /// CR 702.143a: exiling a card from hand face down during its owner's
    /// turn (foretell).
    ExileFromHand,
    /// CR 709.5e: unlocking a locked door of a Room.
    Unlock { half: mtg_contracts::kir::SplitHalf },
}

/// CR 116.2: a special action its player is paying for.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecialAction {
    pub kind: SpecialActionKind,
    pub object: ObjectId,
    /// CR 601.2f by analogy: its cost as it began.
    pub(super) price: Cost,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) look_tops: Vec<(PlayerId, ObjectId)>,
}

impl SpecialAction {
    /// Whether it can still be done at the same cost.
    pub(super) fn stands(&self, txn: &RulesTxn, player: PlayerId) -> bool {
        let now = special_action_cost(txn, self.kind, player, self.object);
        now.as_ref() == Ok(&self.price)
    }

    pub(super) fn completes(
        &self,
        player: PlayerId,
        x: Option<&Quantity>,
    ) -> (BatchCause, Vec<ProposedEvent>) {
        let &Self { kind, object, .. } = self;
        let event = match kind {
            SpecialActionKind::TurnFaceUp { .. } => ProposedEvent::ChangeFace {
                object,
                change: FaceChange::TurnUp,
                x: x.cloned(),
            },
            SpecialActionKind::ExileFromHand => ProposedEvent::Move {
                object,
                destination: Zone::Exile,
            },
            SpecialActionKind::Unlock { half } => ProposedEvent::Mark {
                holder: AttachmentHost::Object(object),
                mark: Mark::unlocked(half),
                by: player,
            },
        };
        let cause = BatchCause::SpecialAction {
            player,
            object,
            kind,
        };
        (cause, vec![event])
    }

    /// Snapshot invariant: the payment names a legal special action. A nested
    /// mana ability may have removed its object.
    pub(super) fn validate(&self, txn: &RulesTxn, payment: &Paying) -> Result<(), String> {
        let open = txn.paying() == Some(payment) && payment.stage != PayStage::Spend;
        if !txn.valid_look_tops(&self.look_tops, None, &payment.receipts)?
            || open && !self.stands(txn, payment.payer)
        {
            return Err("special action payment names no legal special action".into());
        }
        Ok(())
    }
}

/// The mana of a printed mana cost, each {X} zero (CR 107.3g).
fn mana_of(face: &mtg_contracts::Characteristics) -> Cost {
    let mana = ManaPrice {
        base: face.mana_cost.clone(),
        hybrid: face.hybrid_mana.clone(),
        xs: face.mana_cost_x,
        ..ManaPrice::default()
    };
    Cost {
        x: (mana.xs > 0).then(|| CostX::Is(Amount::fixed(0))),
        mana: Some(mana),
        ..Cost::default()
    }
}

/// What turning this permanent face up costs now; none while a hybrid symbol
/// leaves it open.
pub(super) fn turn_up_price(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    route: FaceUpRoute,
) -> Option<ManaCost> {
    let kind = SpecialActionKind::TurnFaceUp { route };
    let mana = txn.special_action_cost(kind, player, object).ok()?.mana?;
    mana.hybrid.is_empty().then_some(mana.base)
}

impl RulesTxn {
    /// The cost `player` pays for the special action `kind` on `object`.
    #[inline]
    pub(super) fn special_action_cost(
        &self,
        kind: SpecialActionKind,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<Cost, String> {
        special_action_cost(self, kind, player, object)
    }

    /// CR 116.2b: any time the player has priority.
    #[inline]
    pub(super) fn validate_special_action(
        &self,
        kind: SpecialActionKind,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<(), String> {
        validate_special_action(self, kind, player, object)
    }

    #[inline]
    pub(crate) fn begin_special_action(
        &mut self,
        kind: SpecialActionKind,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<(), String> {
        begin_special_action(self, kind, player, object)
    }
}

/// CR 702.37e: the ability whose cost `object` would have face up.
pub(super) fn turn_up_kind(txn: &RulesTxn, object: ObjectId) -> Option<FaceDownKind> {
    let face_up = as_face_up(txn, object).ok()?;
    let ability = face_up
        .copiable_definition(object)
        .ok()?
        .face_down
        .as_ref()?;
    Some(ability.kind)
}

/// CR 701.40b: the manifested permanent whose mana cost is being paid to
/// turn it face up, in the current frame or one a nested mana ability
/// resumes. It is shown to every player until the action ends; a morph
/// payment shows only its cost (CR 702.37e).
pub(crate) fn turning_face_up(rules: &RulesTables) -> Option<ObjectId> {
    rules.all_frames().find_map(|frame| match frame {
        Frame::Paying { payment } => {
            let action = payment.action()?;
            let route = FaceUpRoute::ManaCost;
            (action.kind == SpecialActionKind::TurnFaceUp { route }).then_some(action.object)
        }
        _ => None,
    })
}

fn special_action_cost(
    txn: &RulesTxn,
    kind: SpecialActionKind,
    player: PlayerId,
    object: ObjectId,
) -> Result<Cost, String> {
    let o = txn.current(object)?;
    let definition = txn.physical_definition(object.card)?;
    match kind {
        SpecialActionKind::TurnFaceUp { route } => {
            if !o.present_on_battlefield() || o.face_down.is_none() || o.controller != player {
                return Err("turning face up needs a face-down permanent you control".into());
            }
            match route {
                // CR 702.37e, 702.168d: its face-up characteristics have
                // a printed cost after every ability change (CR 613.1f).
                FaceUpRoute::Morph => {
                    let face_up = as_face_up(txn, object)?;
                    let morph = face_up.copiable_definition(object)?.face_down.as_ref();
                    let morph = morph.ok_or(
                        "a face-down permanent without a printed cost cannot turn face up",
                    )?;
                    if face_up.printed_abilities_lost(object)? {
                        return Err("its face-up permanent would have no turn-up ability".into());
                    }
                    let cost = morph.cost.clone();
                    match morph.kind {
                        // CR 702.37b: a megamorph cost is a morph cost.
                        FaceDownKind::Morph | FaceDownKind::Megamorph => {
                            changed_action(txn, player, PricedAction::Morph, cost)
                        }
                        _ => Ok(cost),
                    }
                }
                // CR 701.40b, 701.58b, 107.3g: a manifested or cloaked creature card's mana cost,
                // each X zero.
                FaceUpRoute::ManaCost => {
                    let front = &definition.characteristics;
                    if !o.face_down.is_some_and(|origin| origin.mana_turn_up(front)) {
                        return Err(
                            "only a manifested or cloaked creature card turns up for its mana cost"
                                .into(),
                        );
                    }
                    Ok(mana_of(front))
                }
            }
        }
        // CR 702.143a: foretell, from its owner's hand during their turn.
        // CR 702.62a: suspend, any time its owner could begin to cast it.
        // CR 702.170a: plot, in their main phase while the stack is empty.
        SpecialActionKind::ExileFromHand => {
            let action = definition
                .hand_exile
                .as_ref()
                .ok_or("this card has no exile-from-hand action")?;
            if o.zone != (Zone::Hand { owner: player }) {
                return Err("exile action requires a card in your hand".into());
            }
            // CR 116.2f: check casting permission as the action starts.
            // Paying for it already holds the priority frame (CR 116.3).
            if matches!(txn.state.rules.frame, Frame::Priority) {
                match action.timing {
                    HandExileTiming::OwnersTurn if txn.active_player() != Some(player) => {
                        return Err("exile action requires its owner's turn".into());
                    }
                    HandExileTiming::OwnersTurn => {}
                    HandExileTiming::OwnersMainPhase => {
                        if !txn.main_phase_action(player) {
                            return Err(casting::OUT_OF_TIME.into());
                        }
                    }
                    HandExileTiming::CouldBeginToCast => {
                        txn.validate_cast_permission(player)?;
                        let face = (CardFace::Front, false);
                        casting::begin_cast_values(txn, player, o, face, definition)
                            .map_err(|error| error.to_string())?;
                        if !casting::in_time(txn, player, o, face, definition)? {
                            return Err(casting::OUT_OF_TIME.into());
                        }
                    }
                }
            }
            let cost = Cost::mana(action.cost.clone());
            match action.timing {
                HandExileTiming::OwnersMainPhase => {
                    changed_action(txn, player, PricedAction::Plot, cost)
                }
                _ => Ok(cost),
            }
        }
        SpecialActionKind::Unlock { half } => {
            let half = rooms::unlock_cost(txn, half, player, object)?;
            changed_action(
                txn,
                player,
                PricedAction::Unlock,
                mana_of(&half.characteristics),
            )
        }
    }
}

/// CR 601.2f by analogy: `cost` after the changes to what `action` costs.
fn changed_action(
    txn: &RulesTxn,
    player: PlayerId,
    action: PricedAction,
    mut cost: Cost,
) -> Result<Cost, String> {
    let changes = txn.static_action_changes(player, action)?;
    if let (Some(mana), false) = (&mut cost.mana, changes.is_empty()) {
        let lock = costs::CostLock::activation(changes);
        mana.base = costs::locked_activation_total(std::mem::take(&mut mana.base), Some(&lock))?;
    }
    Ok(cost)
}
fn validate_special_action(
    txn: &RulesTxn,
    kind: SpecialActionKind,
    player: PlayerId,
    object: ObjectId,
) -> Result<(), String> {
    if !matches!(txn.state.rules.frame, Frame::Priority) || txn.state.rules.priority != player {
        return Err("a special action requires priority".into());
    }
    let cost = txn.special_action_cost(kind, player, object)?;
    // CR 118.3: the mana may still be made; the rest has to be there.
    if !cost.terms.is_empty() && !payment::price::can_do(txn, player, object, &cost)? {
        return Err("a cost of the special action can't be paid".into());
    }
    Ok(())
}
fn begin_special_action(
    txn: &mut RulesTxn,
    kind: SpecialActionKind,
    player: PlayerId,
    object: ObjectId,
) -> Result<(), String> {
    txn.validate_special_action(kind, player, object)?;
    let action = Box::new(SpecialAction {
        kind,
        object,
        price: txn.special_action_cost(kind, player, object)?,
        look_tops: txn.look_tops(None)?,
    });
    payment::paying::begin_own(txn, PayFor::Action(action), player)
}
