//! Face-down spells and permanents: casting with morph, megamorph or disguise and the
//! turn-face-up special action (CR 702.37, 708, 116.2b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use std::sync::LazyLock;

/// CR 708.2a, 702.37a: "a 2/2 face-down creature with no text, no name, no
/// subtypes, and no mana cost". These are its copiable values (CR 707.2); with
/// no mana cost or color indicator it is colorless (CR 105.2c, 202.2). As a
/// spell it is an ordinary creature spell (CR 702.37c, 708.4).
static FACE_DOWN: LazyLock<Definition> = LazyLock::new(|| Definition {
    layout: FaceLayout::Single,
    back_face: None,
    fused: None,
    room: None,
    source_labels: None,
    flashback: None,
    graveyard_costs: vec![],
    alternative_cost: None,
    alternative_spell: None,
    opening_hand_action: None,
    hand_exile: None,
    face_down: None,
    // CR 708.2a: no text, so no delve, convoke or improvise.
    delve: false,
    convoke: false,
    improvise: false,
    retrace: false,
    aftermath: false,
    rebound: None,
    escape: None,
    oracle_id: String::new(),
    name: String::new(),
    characteristics: Characteristics {
        kind: CardKind::Creature,
        additional_types: vec![],
        subtypes: vec![],
        all_creature_types: false,
        basic: false,
        legendary: false,
        snow: false,
        hybrid_mana: vec![],
        mana_cost: ManaCost {
            generic: Quantity::zero(),
            colored: vec![],
        },
        colors: vec![],
        color_identity: vec![],
        power: Some(Quantity::from(2)),
        toughness: Some(Quantity::from(2)),
        loyalty: None,
        mana_cost_x: 0,
        front_face_mana_value: None,
    },
    intrinsic_zone: None,
    spell: Some(SpellProgram::permanent(SpellTiming::MainPhase)),
    modal_spell: None,
    activated: vec![],
    mana_abilities: vec![],
    triggered: vec![],
    static_abilities: vec![],
    keywords: vec![],
    protection_qualities: vec![],
    capabilities: BTreeSet::new(),
    provenance: SourceProvenance {
        printing_id: String::new(),
        source_index: 0,
        source_sha256: String::new(),
        ast_sha256: String::new(),
        archive_manifest_sha256: String::new(),
        parser_sha256: String::new(),
        source_json: String::new(),
        abilities_json: String::new(),
    },
});

/// CR 708.2a: default values for a face-down cast or manifest.
pub(crate) fn face_down_definition() -> &'static Definition {
    &FACE_DOWN
}

// CR 701.58a, 702.168b: the ward is copiable (CR 708.2).
static WARDED: LazyLock<Definition> = LazyLock::new(|| Definition {
    triggered: vec![mtg_contracts::TriggeredAbility::ward(
        mtg_contracts::kir::ResolutionCost::mana(ManaCost {
            generic: 2.into(),
            colored: vec![],
        }),
        0,
    )],
    ..FACE_DOWN.clone()
});

// CR 708.2: intern only listings in checked programs of this game's
// cards. Scenario and catalog identity pin their order on recovery.
// A copy may outlive both the producer and the face-down permanent.
fn listings(txn: &RulesTxn) -> &[Definition] {
    use mtg_contracts::kir::{Destination, FaceDownEntry, Node, Verb};
    txn.prepared.listings.get_or_init(|| {
        let cards: BTreeSet<_> = txn
            .prepared
            .config
            .cards
            .iter()
            .map(|c| &c.oracle_id)
            .collect();
        let programs = cards
            .into_iter()
            .filter_map(|id| txn.prepared.catalog.definition_by_oracle_id(id))
            .flat_map(|root| std::iter::once(root).chain(root.back_face.as_deref()))
            .flat_map(Definition::face_programs);
        let mut definitions = Vec::new();
        for Instruction::Kernel { node, .. } in programs.flat_map(|p| &p.instructions) {
            node.each_node(&mut |step| {
                if let Node::Do(Verb::Move {
                    to:
                        Destination::Battlefield {
                            face_down:
                                Some(FaceDownEntry {
                                    listing: Some(listing),
                                    ward: false,
                                }),
                            ..
                        },
                    ..
                }) = step
                {
                    let characteristics = listed_characteristics(listing);
                    if !definitions
                        .iter()
                        .any(|d: &Definition| d.characteristics == characteristics)
                    {
                        definitions.push(Definition {
                            characteristics,
                            spell: None,
                            ..FACE_DOWN.clone()
                        });
                    }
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
        ..FACE_DOWN.characteristics.clone()
    }
}

fn entry_origin(
    txn: &RulesTxn,
    entry: &mtg_contracts::kir::FaceDownEntry,
) -> Result<FaceDown, String> {
    let Some(listing) = &entry.listing else {
        return Ok(if entry.ward {
            FaceDown::Cloaked
        } else {
            FaceDown::Manifested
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
                    face_down: Some(origin),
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
    /// and a merged permanent to the ability's component (CR 702.140e).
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
                return Ok(Some((origin, index)));
            }
            match copy {
                Some(CopiedValues::Card { key, .. }) => card = key.card(),
                Some(CopiedValues::Merged { .. }) => {
                    let values = txn.copiable_values(view)?;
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
                front.has_type(CardKind::Creature) && !front.has_type(CardKind::Land)
            }
            Self::Cast | Self::Disguised | Self::Listed(_) => false,
        }
    }

    pub(super) fn definition(self, txn: &RulesTxn) -> Result<&Definition, String> {
        match self {
            Self::Cloaked | Self::Disguised => Ok(&WARDED),
            Self::Cast | Self::Manifested => Ok(face_down_definition()),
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

/// CR 702.37e: the stage of paying a morph cost to turn a permanent face up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecialStage {
    /// CR 118.13, 107.4e–f: the payer announces how each printed hybrid or
    /// Phyrexian symbol is paid before mana abilities (as CR 601.2f).
    Hybrid,
    /// Mana abilities may be activated (CR 605.3a).
    Mana,
    Spend,
}

/// CR 116.2b: a special action that costs mana. It uses no stack; the
/// player receives priority afterwards (CR 117.3c).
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

/// CR 116.2b: `player` paying `cost` for the special action `kind` on
/// `object`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecialPayment {
    /// CR 401.5: the same top-card boundary as casting and activating.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) look_tops: Vec<(PlayerId, ObjectId)>,
    pub player: PlayerId,
    pub kind: SpecialActionKind,
    pub object: ObjectId,
    pub cost: ManaCost,
    pub stage: SpecialStage,
    /// CR 107.4e–f: one announced payment per printed hybrid symbol.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) hybrid: Vec<HybridPayment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) receipts: Vec<ManaActivationReceipt>,
}

impl SpecialPayment {
    /// CR 601.2f by analogy: the quoted cost plus each announced symbol.
    fn due(&self) -> ManaCost {
        let mut due = self.cost.clone();
        for payment in &self.hybrid {
            payment.add_to(&mut due);
        }
        due
    }

    /// CR 119.4: the life its Phyrexian symbols pay.
    fn life(&self) -> Quantity {
        payments::phyrexian_life(&self.hybrid)
    }
}

/// CR 701.40b, 107.4e–f: the printed hybrid symbols of the cost `kind`
/// pays; only the creature card's mana cost has any.
fn printed_hybrid(
    txn: &RulesTxn,
    kind: SpecialActionKind,
    object: ObjectId,
) -> Result<&[ColorHybridSymbol], String> {
    Ok(match kind {
        SpecialActionKind::TurnFaceUp {
            route: FaceUpRoute::ManaCost,
        } => {
            &txn.physical_definition(object.card)?
                .characteristics
                .hybrid_mana
        }
        // CR 709.5e: the door's own printed symbols.
        SpecialActionKind::Unlock { half } => {
            &rooms::door(txn, object, half)?.characteristics.hybrid_mana
        }
        _ => &[],
    })
}

/// CR 106.6, 702.37e, 702.143a: a special action's cost is paid by neither
/// a spell nor an ability, so it spends mana as a resolution payment does.
/// CR 107.3: only a manifested card's own mana cost can have an {X}; keyword
/// costs with one do not compile.
pub(super) fn special_action_use(
    txn: &RulesTxn,
    kind: SpecialActionKind,
    object: ObjectId,
) -> Result<payments::ManaUse, String> {
    let x_cost = match kind {
        SpecialActionKind::TurnFaceUp {
            route: FaceUpRoute::ManaCost,
        } => {
            txn.physical_definition(object.card)?
                .characteristics
                .mana_cost_x
                > 0
        }
        SpecialActionKind::Unlock { half } => {
            rooms::door(txn, object, half)?.characteristics.mana_cost_x > 0
        }
        _ => false,
    };
    Ok(payments::ManaUse::Resolution { x_cost })
}

impl RulesTxn {
    /// The mana cost `player` pays for the special action `kind` on `object`.
    #[inline]
    pub(super) fn special_action_cost(
        &self,
        kind: SpecialActionKind,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<ManaCost, String> {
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

    #[inline]
    pub(super) fn special_action_request(
        &self,
        payment: &SpecialPayment,
    ) -> Result<Decision<Rules>, String> {
        special_action_request(self, payment)
    }

    /// CR 734.1: an abandoned special action reverses its mana activations
    /// where they can be reversed, and the player keeps priority.
    #[inline]
    pub(super) fn abandon_special_action(
        &mut self,
        payment: &SpecialPayment,
    ) -> Result<(), String> {
        abandon_special_action(self, payment)
    }

    #[inline]
    pub(super) fn special_action_step(&mut self, payment: SpecialPayment) -> Result<(), String> {
        special_action_step(self, payment)
    }

    /// Snapshot invariant: the payment names a legal special action.
    #[inline]
    pub(crate) fn validate_special_payment(&self, payment: &SpecialPayment) -> Result<(), String> {
        validate_special_payment(self, payment)
    }

    /// A departure during the payment (a concession) abandons the action.
    #[inline]
    pub(super) fn revalidate_special_action_departure(&mut self) -> Result<(), String> {
        revalidate_special_action_departure(self)
    }
}

/// CR 701.40b: the manifested permanent whose mana cost is being paid to
/// turn it face up, in the current frame or one a nested mana ability
/// resumes. It is shown to every player until the action ends; a morph
/// payment shows only its cost (CR 702.37e).
pub(crate) fn turning_face_up(rules: &RulesTables) -> Option<ObjectId> {
    std::iter::once(&rules.frame)
        .chain(rules.frames.iter())
        .find_map(|frame| match frame {
            Frame::SpecialAction { payment }
                if matches!(
                    payment.kind,
                    SpecialActionKind::TurnFaceUp {
                        route: FaceUpRoute::ManaCost
                    }
                ) =>
            {
                Some(payment.object)
            }
            _ => None,
        })
}

fn special_action_cost(
    txn: &RulesTxn,
    kind: SpecialActionKind,
    player: PlayerId,
    object: ObjectId,
) -> Result<ManaCost, String> {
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
                    let morph = definition.face_down.as_ref().ok_or(
                        "a face-down permanent without a printed cost cannot turn face up",
                    )?;
                    let mut face_up = txn.fork();
                    face_up
                        .rules_mut()
                        .objects
                        .get_mut(&object.card)
                        .ok_or("missing face-down object")?
                        .face_down = None;
                    if face_up.printed_abilities_lost(object)? {
                        return Err("its face-up permanent would have no turn-up ability".into());
                    }
                    Ok(morph.cost.clone())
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
                    Ok(front.mana_cost.clone())
                }
            }
        }
        // CR 702.143a: foretell, from its owner's hand during their turn.
        // CR 702.62a: suspend, any time its owner could begin to cast it.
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
                    HandExileTiming::CouldBeginToCast => {
                        txn.validate_cast_permission(player)?;
                        casting::begin_cast_values(txn, player, o, CardFace::Front, definition)
                            .map_err(|error| error.to_string())?;
                    }
                }
            }
            Ok(action.cost.clone())
        }
        SpecialActionKind::Unlock { half } => Ok(rooms::unlock_cost(txn, half, player, object)?
            .characteristics
            .mana_cost
            .clone()),
    }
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
    txn.special_action_cost(kind, player, object).map(|_| ())
}
fn begin_special_action(
    txn: &mut RulesTxn,
    kind: SpecialActionKind,
    player: PlayerId,
    object: ObjectId,
) -> Result<(), String> {
    txn.validate_special_action(kind, player, object)?;
    let cost = txn.special_action_cost(kind, player, object)?;
    let stage = if printed_hybrid(txn, kind, object)?.is_empty() {
        SpecialStage::Mana
    } else {
        SpecialStage::Hybrid
    };
    txn.rules_mut().frame = Frame::SpecialAction {
        payment: SpecialPayment {
            look_tops: txn.look_tops(None)?,
            player,
            kind,
            object,
            cost,
            stage,
            hybrid: vec![],
            receipts: vec![],
        },
    };
    Ok(())
}
fn special_action_request(
    txn: &RulesTxn,
    payment: &SpecialPayment,
) -> Result<Decision<Rules>, String> {
    if payment.stage == SpecialStage::Hybrid {
        let symbols = printed_hybrid(txn, payment.kind, payment.object)?;
        return txn.hybrid_pick(payment.player, symbols);
    }
    // CR 116.2b, 709.5e: a special action uses no stack.
    txn.payment_decision(
        payment.player,
        Some(PaymentAnchor::Object {
            object: payment.object,
        }),
        payment.due(),
        Some(payment.life()),
        None,
        payment.stage == SpecialStage::Mana,
    )
}
fn abandon_special_action(txn: &mut RulesTxn, payment: &SpecialPayment) -> Result<(), String> {
    if txn.is_live(payment.player) {
        txn.undo_mana_receipts(payment.player, &payment.receipts)?;
    }
    txn.rules_mut().frame = Frame::Priority;
    Ok(txn.stabilize()?)
}
fn special_action_step(txn: &mut RulesTxn, mut payment: SpecialPayment) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing special action input")?;
    if input.player != payment.player {
        return Err("special action input from another player".into());
    }
    match (&input.answer, payment.stage) {
        (_, SpecialStage::Hybrid) => {
            let symbols = printed_hybrid(txn, payment.kind, payment.object)?;
            let colors = input.hybrid_colors(symbols)?;
            stack_costs::validate_hybrid_choice(symbols, &colors)?;
            payment.hybrid = colors;
            payment.stage = SpecialStage::Mana;
        }
        (
            Answer::Pay {
                pay: PayAnswer::Activate { source, .. },
            },
            SpecialStage::Mana,
        ) => {
            let object = input.mana_source(*source)?;
            return txn.begin_payment_mana(&input, object, Frame::SpecialAction { payment });
        }
        (
            Answer::Pay {
                pay:
                    PayAnswer::Finish {
                        undo_on_failure: undo_mana,
                    },
            },
            SpecialStage::Mana,
        ) => {
            // CR 119.4: life and mana are both payable as payment begins.
            if !txn.can_pay_for(
                payment.player,
                &payment.due(),
                special_action_use(txn, payment.kind, payment.object)?,
            )? || !txn.can_pay_life(payment.player, &payment.life())?
            {
                if *undo_mana {
                    return txn.abandon_special_action(&payment);
                }
                txn.rules_mut().frame = Frame::Priority;
                return Ok(txn.stabilize()?);
            }
            payment.stage = SpecialStage::Spend;
        }
        (Answer::Pay { pay }, SpecialStage::Spend) => {
            // A mana ability's cost can have removed the permanent.
            if txn
                .special_action_cost(payment.kind, payment.player, payment.object)
                .as_ref()
                != Ok(&payment.cost)
            {
                return txn.abandon_special_action(&payment);
            }
            let (unrestricted, restricted) = pay.spending().ok_or("expected mana allocation")?;
            let use_on = special_action_use(txn, payment.kind, payment.object)?;
            let restricted =
                txn.resolve_restricted_spend(payment.player, use_on.clone(), restricted)?;
            let due = payment.due();
            txn.validate_spending(payment.player, &due, use_on, unrestricted, &restricted)?;
            txn.commit_batch(
                BatchCause::SpecialAction {
                    player: payment.player,
                    object: payment.object,
                    kind: payment.kind,
                },
                EventGroup::Ordered {
                    children: vec![EventGroup::Occurrence {
                        proposed: ProposedEvent::PayManaSelected {
                            player: payment.player,
                            cost: due,
                            spending: unrestricted.clone(),
                            restricted,
                        },
                    }]
                    .into_iter()
                    // CR 119.4, 601.2h by analogy: Phyrexian life is paid
                    // with the mana.
                    .chain(
                        (payment.life() > Quantity::zero()).then(|| EventGroup::Occurrence {
                            proposed: activation_payment::life_cost_event(
                                payment.player,
                                payment.life(),
                            ),
                        }),
                    )
                    .chain([EventGroup::Occurrence {
                        proposed: match payment.kind {
                            SpecialActionKind::TurnFaceUp { .. } => ProposedEvent::ChangeFace {
                                object: payment.object,
                                change: mtg_contracts::kir::FaceChange::RevealFront,
                            },
                            SpecialActionKind::ExileFromHand => ProposedEvent::Move {
                                object: payment.object,
                                destination: Zone::Exile,
                            },
                            SpecialActionKind::Unlock { half } => ProposedEvent::DesignateObject {
                                object: payment.object,
                                designation: mtg_contracts::kir::ObjectDesignation::Unlocked {
                                    half,
                                },
                                controller: payment.player,
                            },
                        },
                    }])
                    .collect(),
                },
            )?;
            // CR 117.3c: the player receives priority again.
            txn.rules_mut().passes.clear();
            txn.rules_mut().priority = payment.player;
            txn.rules_mut().frame = Frame::Priority;
            return Ok(txn.stabilize()?);
        }
        _ => return Err("special action input invariant".into()),
    }
    txn.rules_mut().frame = Frame::SpecialAction { payment };
    Ok(())
}
fn validate_special_payment(txn: &RulesTxn, payment: &SpecialPayment) -> Result<(), String> {
    // The card's printed symbols, read without presence: a nested mana
    // ability may have removed the permanent.
    let symbols = printed_hybrid(txn, payment.kind, payment.object)?;
    let announced = match payment.stage {
        SpecialStage::Hybrid => {
            payment.hybrid.is_empty() && payment.receipts.is_empty() && !symbols.is_empty()
        }
        _ if symbols.is_empty() => payment.hybrid.is_empty(),
        _ => stack_costs::validate_hybrid_choice(symbols, &payment.hybrid).is_ok(),
    };
    if !announced
        || !txn.valid_look_tops(&payment.look_tops, None, &payment.receipts)?
        || payment.player.0 >= 4
        || payment.cost.generic.is_negative()
        || payment.receipts.iter().any(|r| r.player != payment.player)
        || (payment.stage == SpecialStage::Spend
            && !(txn.can_pay_for(
                payment.player,
                &payment.due(),
                special_action_use(txn, payment.kind, payment.object)?,
            )? && txn.can_pay_life(payment.player, &payment.life())?))
    {
        return Err("special action payment invariant".into());
    }
    txn.validate_mana_receipt_conditions(&payment.receipts)?;
    if matches!(txn.state.rules.frame, Frame::SpecialAction { .. })
        && payment.stage != SpecialStage::Spend
        && txn.special_action_cost(payment.kind, payment.player, payment.object)? != payment.cost
    {
        return Err("special action payment names no legal special action".into());
    }
    Ok(())
}
fn revalidate_special_action_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::SpecialAction { payment } = &txn.state.rules.frame else {
        return Ok(());
    };
    if txn.is_live(payment.player)
        && txn
            .special_action_cost(payment.kind, payment.player, payment.object)
            .as_ref()
            == Ok(&payment.cost)
    {
        return Ok(());
    }
    let payment = payment.clone();
    txn.rules_mut().pending = None;
    txn.abandon_special_action(&payment)
}
