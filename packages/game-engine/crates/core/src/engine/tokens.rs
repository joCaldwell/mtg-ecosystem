//! Token recipe and copiable-value creation, token identity, and cessation.
//! CR 111.1–4, 111.7–8, 122.6, 603.6a, 614.1 and 707.2.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//! - `copies`: token copy views, origin recipes, copy exceptions, and departed original facts.
//! - `create`: token creation batches, entry questions, payments, and replacement stamping.
//! - `validate`: snapshot validation for token identities, copy provenance, counters, and capacity faults.

use super::*;
use mtg_contracts::{TokenRecipe, kir::TokenSpec};

mod copies;
mod create;
mod validate;

pub(super) use copies::{
    creator_program_holds, departed_original, matches_origin_recipe, token_copy_definition,
    token_copy_exceptions,
};
pub(super) use validate::{counter_kinds_valid, counter_stacks_valid, validate_row_counters};

// Generic live-object cap. Physical token identities are never reused,
// including after a token ceases; history is retained independently.
pub(super) const TOKEN_ID_START: u32 = 1 << 31;
pub(super) fn quantity_is_zero(n: &Quantity) -> bool {
    *n == Quantity::zero()
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fault", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuleFault {
    TriggerIdCapacityExceeded {
        next: u64,
        additional: u64,
    },
    StackIdCapacityExceeded {
        next: u32,
        additional: u64,
    },
    HistoryCapacityExceeded {
        capacity: usize,
        requested: usize,
    },
    TokenHistoryCapacityExceeded {
        capacity: usize,
        created: usize,
        requested: u32,
    },
    EventGroupDepthCapacityExceeded {
        capacity: u32,
        requested: u32,
    },
    EffectCapacityExceeded {
        capacity: usize,
        requested: usize,
    },
    DamageCapacityExceeded {
        capacity: usize,
        requested: usize,
    },
    ManaKindCapacityExceeded {
        capacity: usize,
        requested: usize,
    },
    StackCapacityExceeded {
        capacity: usize,
        requested: usize,
    },
    EventGroupCapacityExceeded {
        capacity: usize,
        requested: usize,
    },
    TokenCapacityExceeded {
        capacity: u32,
        created: u32,
        requested: u32,
    },
    RepeatCapacityExceeded {
        capacity: u32,
        requested: u32,
    },
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenIdentity {
    pub source: Option<ObjectId>,
    pub spec: TokenTemplate,
    /// CR 111.1, 603.7c: the committed instruction whose result includes this token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<TokenOrigin>,
    /// CR 614.6: the values whose replacement recipe made this token in
    /// place of, or besides, what its `origin` would have created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<copiable_identity::ValuesKey>,
    // Generated runtime characteristics, not an admitted source card. Keeping
    // this immutable after cessation preserves keyword/damage lookback facts,
    // including every grouped witness member's base power. Token identities
    // are retained under TOKEN_HISTORY_LIMIT, not reclaimed from a witness's
    // single subject(), so a multi-source trigger needs no new LKI archive.
    // CR 723.3c: a prepare copy refers to an admitted inset instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition: Option<Definition>,
}

/// CR 111.1: the instruction and node address
/// ([`mtg_contracts::kir::Node::performed_once_at`]) whose recipe created a
/// token. A top-level creation has an empty path. `key`: the values whose
/// program ran it (CR 113.7a), a copied ability's included.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenOrigin {
    pub stack_id: StackId,
    pub key: emblems::ProgramKey,
    pub instruction: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<u32>,
}

// Preserve the ordinary token template on the wire. A spell copy derives
// its complete definition from a previous physical spell, including when
// the target is itself a copy (CR 707.9b/10).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum TokenTemplate {
    /// CR 111.3-111.4: a token with exactly this recipe's values.
    Recipe(TokenRecipe),
    /// CR 707.12: a copy of a card, made in that card's zone by the
    /// resolving instruction its identity's `origin` names, which alone may
    /// cast it (CR 707.12a). Not a token: it never enters the battlefield
    /// here, and it ceases outside the stack (CR 704.5e). `card_oracle_id`
    /// is the copied card's (CR 707.2); no other form names this field, so
    /// the untagged form reads it unambiguously.
    CardCopy {
        original: ObjectId,
        card_oracle_id: String,
    },
    /// CR 723.2b, 723.3c: source is the prepared permanent. Freeze the
    /// printing of its copiable values before any later copy effect.
    PrepareCopy { prepare_oracle_id: String },
    /// CR 707.2: a token a board was set up with, as a copy of the card with
    /// this Oracle ID, which need not be in the game. Only the board proves
    /// it: no instruction made it, and it has no original object.
    BoardCopy { board_oracle_id: String },
    /// CR 707.2: a copy of a battlefield permanent. `original_face_down`:
    /// the original was a face-down nontoken permanent, so the copy has its
    /// face-down values, face up (CR 708.2, 110.5b). `original_copy`: the
    /// values the original had entered as a copy of (CR 707.3).
    ///
    /// `copied_oracle_id`, on both copy forms: the printed card the copied
    /// values came from, saved as the copy is made and proven on restore
    /// ([`RulesTxn::copied_oracle_id`]); display only (CR 203.1).
    TokenCopy {
        original: ObjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        original_face_down: Option<FaceDown>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        original_copy: Option<CopiedValues>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copied_oracle_id: Option<String>,
    },
    SpellCopy {
        original: ObjectId,
        stack_id: StackId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        original_face_down: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copied_oracle_id: Option<String>,
        /// CR 707.9: what the copy effect changed in the values it copied.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changes: Vec<mtg_contracts::kir::CopyChange>,
    },
}

impl TokenTemplate {
    pub(super) fn creation_recipe(&self) -> Option<TokenSpec> {
        match self {
            Self::Recipe(recipe) => Some(TokenSpec::Recipe(recipe.clone())),
            Self::TokenCopy { .. }
            | Self::SpellCopy { .. }
            | Self::CardCopy { .. }
            | Self::PrepareCopy { .. }
            | Self::BoardCopy { .. } => None,
        }
    }

    /// The printed card a copy shows (CR 707.2); a recipe token has none.
    /// CR 707.3, 707.9b: the exceptions a token copy's values carry from
    /// the copy it was made from, and a spell copy's own.
    pub(super) fn copy_exceptions(&self) -> &[mtg_contracts::kir::CopyChange] {
        match self {
            Self::TokenCopy {
                original_copy: Some(copy),
                ..
            } => copy.changes(),
            Self::SpellCopy { changes, .. } => changes,
            _ => &[],
        }
    }

    pub(super) fn copied_oracle_id(&self) -> Option<&str> {
        match self {
            Self::TokenCopy {
                copied_oracle_id, ..
            }
            | Self::SpellCopy {
                copied_oracle_id, ..
            } => copied_oracle_id.as_deref(),
            Self::CardCopy { card_oracle_id, .. } => Some(card_oracle_id),
            Self::PrepareCopy { prepare_oracle_id } => Some(prepare_oracle_id),
            Self::BoardCopy { board_oracle_id } => Some(board_oracle_id),
            Self::Recipe(_) => None,
        }
    }
}

/// What a generated identity is: a token created on the battlefield, a
/// copy of a spell put on the stack (CR 707.10), or a copy of a card made
/// in its zone (CR 707.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IdentityForm {
    Token,
    SpellCopy,
    CardCopy,
    PrepareCopy,
}

impl TokenIdentity {
    pub(super) fn generated_definition(&self) -> Result<&Definition, String> {
        self.definition
            .as_ref()
            .ok_or_else(|| "missing generated definition".into())
    }
    /// CR 708.2a: a copy of a face-down permanent has no name.
    pub(super) fn shown_name(&self) -> Result<Option<String>, String> {
        let named = !matches!(
            self.spec,
            TokenTemplate::TokenCopy {
                original_face_down: Some(_),
                ..
            }
        );
        let definition = self.generated_definition()?;
        Ok(named.then(|| definition.name.clone()))
    }
    pub(super) fn prepare_source(&self) -> Option<ObjectId> {
        matches!(self.spec, TokenTemplate::PrepareCopy { .. })
            .then_some(self.source)
            .flatten()
    }
    pub(super) fn form(&self) -> IdentityForm {
        match self.spec {
            TokenTemplate::SpellCopy { .. } => IdentityForm::SpellCopy,
            TokenTemplate::CardCopy { .. } => IdentityForm::CardCopy,
            TokenTemplate::PrepareCopy { .. } => IdentityForm::PrepareCopy,
            TokenTemplate::Recipe(_)
            | TokenTemplate::TokenCopy { .. }
            | TokenTemplate::BoardCopy { .. } => IdentityForm::Token,
        }
    }
    pub(super) fn is_copy(&self) -> bool {
        self.form() == IdentityForm::SpellCopy
    }
    /// CR 111.1, 707.10, 707.12: a created token is one; a spell copy
    /// becomes one as it resolves onto the battlefield (or once it has
    /// left the stack); a card copy never is.
    pub(super) fn is_token(&self, object: &Object) -> bool {
        match self.form() {
            IdentityForm::Token => true,
            IdentityForm::SpellCopy => {
                object.zone == Zone::Battlefield || object.id.incarnation == 2
            }
            IdentityForm::CardCopy | IdentityForm::PrepareCopy => false,
        }
    }
    fn valid_incarnation(&self, object: &Object) -> bool {
        use IdentityForm as F;
        let incarnation = object.id.incarnation;
        match (self.form(), object.zone) {
            (F::Token, Zone::Battlefield) | (F::SpellCopy, Zone::Stack) => incarnation == 0,
            (F::Token, Zone::Stack) | (F::CardCopy | F::PrepareCopy, Zone::Battlefield) => false,
            (F::SpellCopy, Zone::Battlefield)
            | (F::Token, _)
            | (F::CardCopy | F::PrepareCopy, Zone::Stack) => incarnation == 1,
            (F::SpellCopy, _) => matches!(incarnation, 1 | 2),
            (F::CardCopy, _) | (F::PrepareCopy, Zone::Exile) => matches!(incarnation, 0 | 2),
            (F::PrepareCopy, _) => incarnation == 2,
        }
    }
}

impl RulesTxn {
    #[inline]
    pub fn typed_fault(&self) -> Option<&RuleFault> {
        typed_fault(self)
    }

    #[inline]
    pub(super) fn capacity_error(&mut self, fault: RuleFault) -> String {
        capacity_error(self, fault)
    }

    #[inline]
    fn occupied_stack_slots(&self) -> usize {
        occupied_stack_slots(self)
    }

    #[inline]
    pub(super) fn remaining_stack_slots(&self) -> usize {
        remaining_stack_slots(self)
    }

    #[inline]
    pub(crate) fn check_stack_capacity(&mut self, additional: usize) -> Result<(), String> {
        check_stack_capacity(self, additional)
    }

    #[inline]
    pub(crate) fn token_capacity(&self) -> u32 {
        token_capacity(self)
    }

    #[inline]
    pub(crate) fn allocated_capacity_count(&self) -> usize {
        allocated_capacity_count(self)
    }

    #[inline]
    pub(crate) fn event_group_limit(&self) -> usize {
        event_group_limit(self)
    }

    #[inline]
    pub(super) fn check_token_capacity(&mut self, requested: u32) -> Result<(), String> {
        check_token_capacity(self, requested)
    }

    #[inline]
    pub(super) fn next_token_card(&self) -> Result<CardId, String> {
        next_token_card(self)
    }

    #[inline]
    pub(super) fn insert_token_definition(
        &mut self,
        card: CardId,
        controller: PlayerId,
        identity: TokenIdentity,
    ) {
        insert_token_definition(self, card, controller, identity)
    }

    // CR 111.7, 704.5d/e: a permanent spell copy is still a spell on the
    // stack. Off it, only its resolved battlefield incarnation survives.
    #[inline]
    pub(super) fn cessation(&self, object: &Object) -> Option<ProposedEvent> {
        cessation(self, object)
    }

    #[inline]
    pub(super) fn apply_token_cessation(
        &mut self,
        object: ObjectId,
        event: &ProposedEvent,
    ) -> Result<EventFacts, String> {
        apply_token_cessation(self, object, event)
    }
}

fn typed_fault(txn: &RulesTxn) -> Option<&RuleFault> {
    txn.state.rules.typed_fault.as_ref()
}

fn capacity_error(txn: &mut RulesTxn, fault: RuleFault) -> String {
    let reason = match fault {
        RuleFault::TriggerIdCapacityExceeded { .. } => "trigger ID resource limit",
        RuleFault::StackIdCapacityExceeded { .. } => "stack ID resource limit",
        RuleFault::HistoryCapacityExceeded { .. } => "history capacity exceeded",
        RuleFault::TokenHistoryCapacityExceeded { .. } => "token history capacity exceeded",
        RuleFault::EventGroupDepthCapacityExceeded { .. } => "event group depth capacity exceeded",
        RuleFault::EffectCapacityExceeded { .. } => "effect capacity exceeded",
        RuleFault::TokenCapacityExceeded { .. } => "token capacity exceeded",
        RuleFault::DamageCapacityExceeded { .. } => "damage capacity exceeded",
        RuleFault::StackCapacityExceeded { .. } => "stack capacity exceeded",
        RuleFault::ManaKindCapacityExceeded { .. } => "restricted mana bucket capacity exceeded",
        RuleFault::EventGroupCapacityExceeded { .. } => "event group capacity exceeded",
        RuleFault::RepeatCapacityExceeded { .. } => "repeat capacity exceeded",
    };
    txn.rules_mut().typed_fault = Some(fault);
    reason.into()
}

fn occupied_stack_slots(txn: &RulesTxn) -> usize {
    txn.state
        .rules
        .stack
        .len()
        .saturating_add(txn.state.rules.pending_triggers.len())
}

fn remaining_stack_slots(txn: &RulesTxn) -> usize {
    txn.stack_limit().saturating_sub(txn.occupied_stack_slots())
}

fn check_stack_capacity(txn: &mut RulesTxn, additional: usize) -> Result<(), String> {
    let requested = txn.occupied_stack_slots().saturating_add(additional);
    if requested > txn.stack_limit() {
        return Err(txn.capacity_error(RuleFault::StackCapacityExceeded {
            capacity: txn.stack_limit(),
            requested,
        }));
    }
    Ok(())
}

fn token_capacity(txn: &RulesTxn) -> u32 {
    txn.state.rules.room
}

fn allocated_capacity_count(txn: &RulesTxn) -> usize {
    {
        txn.state
            .rules
            .objects
            .values()
            .flat_map(Object::components)
            .filter(|id| txn.state.rules.tokens.contains_key(&id.card))
            .count()
    }
}

fn event_group_limit(txn: &RulesTxn) -> usize {
    capacities::PER_ROOM * txn.state.rules.room as usize
}

fn check_token_capacity(txn: &mut RulesTxn, requested: u32) -> Result<(), String> {
    let created =
        u32::try_from(txn.allocated_capacity_count()).map_err(|_| "token count overflow")?;
    let capacity = txn.token_capacity();
    if requested > capacity.saturating_sub(created) {
        return Err(txn.capacity_error(RuleFault::TokenCapacityExceeded {
            capacity,
            created,
            requested,
        }));
    }
    if requested as usize
        > capacities::TOKEN_HISTORY_LIMIT.saturating_sub(txn.state.rules.tokens.len())
    {
        return Err(txn.capacity_error(RuleFault::TokenHistoryCapacityExceeded {
            capacity: capacities::TOKEN_HISTORY_LIMIT,
            created: txn.state.rules.tokens.len(),
            requested,
        }));
    }
    Ok(())
}

fn next_token_card(txn: &RulesTxn) -> Result<CardId, String> {
    let offset =
        u32::try_from(txn.state.rules.tokens.len()).map_err(|_| "token identity overflow")?;
    let card = CardId(
        TOKEN_ID_START
            .checked_add(offset)
            .ok_or("token identity overflow")?,
    );
    if txn.state.rules.cards.contains_key(&card) {
        return Err("token/card identity collision".into());
    }
    Ok(card)
}

fn insert_token_definition(
    txn: &mut RulesTxn,
    card: CardId,
    controller: PlayerId,
    identity: TokenIdentity,
) {
    let shared_before = Arc::ptr_eq(&txn.state.rules.cards, &txn.card_index.cards);
    Arc::make_mut(&mut txn.rules_mut().cards).insert(
        card,
        Card {
            owner: controller,
            oracle_id: format!("token:{}", card.0),
        },
    );
    if shared_before && (card.0 as usize) >= state::CARD_INDEX_LIMIT {
        txn.card_index.cards = txn.state.rules.cards.clone();
    }
    Arc::make_mut(&mut txn.rules_mut().tokens).insert(card, identity);
}

/// How a permanent became live on the battlefield, for the marks it
/// settles with once inserted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    /// A move onto the battlefield; `cast` is the face of the resolving
    /// spell that became it (CR 709.5d), never a copy's.
    Moved {
        cast: Option<CardFace>,
    },
    Created,
    PhasedIn,
}

/// The marks a live permanent settles with as it enters or phases
/// in. CR 709.5d: a Room entering from its half's spell has that door
/// unlocked. CR 723.3a, 723.3c: a permanent that entered or phased in
/// prepared gets its fresh exile copy. An entrant without a prepare spell
/// never gains the mark; a permanent that already has it keeps it.
pub(super) fn settle_entry(txn: &mut RulesTxn, id: ObjectId, entry: Entry) -> Result<(), String> {
    if let Entry::Moved { cast } = entry {
        rooms::settle_doors(txn, id, cast)?;
    }
    let entered = entry != Entry::PhasedIn;
    if entered {
        day_night::settle_entry(txn, id)?;
    }
    if !txn.current(id)?.marks.has(MarkName::Prepared) {
        return Ok(());
    }
    match prepare_spell(txn, id)? {
        Some(spell) => create_prepare_copy(txn, id, spell)?,
        None if entered => marks::take(txn, AttachmentHost::Object(id), MarkName::Prepared),
        None => {}
    }
    Ok(())
}

/// CR 723.2b, 723.3c: the inset follows copiable values, without
/// exceptions to the copying process. Its printing is immutable.
pub(super) fn prepare_spell(txn: &RulesTxn, source: ObjectId) -> Result<Option<String>, String> {
    let values = txn.copiable_values(CopiableView::Live(source))?;
    if values.current()?.layout != FaceLayout::Inset(mtg_contracts::Inset::Preparation) {
        return Ok(None);
    }
    txn.copied_oracle_id(&values)
}

/// CR 723.3c: gaining prepared and phasing in prepared each create a fresh
/// copy, with the [`prepare_spell`] of the card `prepare_oracle_id` names.
pub(super) fn create_prepare_copy(
    txn: &mut RulesTxn,
    source: ObjectId,
    prepare_oracle_id: String,
) -> Result<(), String> {
    let controller = txn.current(source)?.controller;
    txn.check_token_capacity(1)?;
    let card = txn.next_token_card()?;
    txn.insert_token_definition(
        card,
        controller,
        TokenIdentity {
            source: Some(source),
            spec: TokenTemplate::PrepareCopy { prepare_oracle_id },
            origin: None,
            replaced_by: None,
            definition: None,
        },
    );
    let id = ObjectId {
        card,
        face: CardFace::Front,
        incarnation: 0,
    };
    let object = txn.new_zone_object(id, controller, Zone::Exile, None, None, &Default::default());
    txn.rules_mut().objects.insert(card, object);
    // CR 111.1, 723.3c: this is a table result only, never a token creation.
    if let Some(events) = &mut txn.table_events {
        events.prepare_copies.push((controller, id, source));
    }
    Ok(())
}

fn cessation(txn: &RulesTxn, object: &Object) -> Option<ProposedEvent> {
    let identity = txn.state.rules.tokens.get(&object.id.card)?;
    // CR 723.3c, 704.5e: only the original exile incarnation is exempt.
    if object.zone == Zone::Exile
        && object.id.incarnation == 0
        && let Some(source) = identity.prepare_source()
        && txn
            .current(source)
            .is_ok_and(|o| o.present_on_battlefield() && o.marks.has(MarkName::Prepared))
    {
        return None;
    }
    if matches!(object.zone, Zone::Stack | Zone::Battlefield) {
        return None;
    }
    Some(if identity.is_token(object) {
        ProposedEvent::CeaseToken { object: object.id }
    } else {
        ProposedEvent::CeaseCopy { object: object.id }
    })
}

fn apply_token_cessation(
    txn: &mut RulesTxn,
    object: ObjectId,
    event: &ProposedEvent,
) -> Result<EventFacts, String> {
    let current = txn.current(object)?;
    if txn.cessation(current).as_ref() != Some(event) {
        return Err("invalid token cessation".into());
    }
    let from = current.zone;
    txn.retain_source_lki(object, from == Zone::Battlefield)?;
    // CR 704.5d–e: tokens and spell copies can cease in the graveyard.
    txn.remove_graveyard_member(object, from)?;
    txn.rules_mut().objects.remove(&object.card);
    for library in txn.rules_mut().libraries.values_mut() {
        library.retain(|c| *c != object.card);
    }
    Ok(EventFacts {
        object: Some(object),
        ..Default::default()
    })
}
