//! Token recipe and copiable-value creation, token identity, and cessation.
//! CR 111.1–4, 111.7–8, 122.6, 603.6a, 614.1 and 707.2.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::{
    TokenRecipe,
    kir::{TokenPart, TokenSpec},
};

// Generic live-object cap. Physical token identities are never reused,
// including after a token ceases; history is retained independently.
pub const TOKEN_CAPACITY: u32 = capacities::TOKEN_CAPACITY;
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
    RestrictedManaBucketCapacityExceeded {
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenIdentity {
    pub source: ObjectId,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenOrigin {
    pub stack_id: StackId,
    pub key: copiable_identity::ValuesKey,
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
    /// the copy it was made from.
    pub(super) fn copy_exceptions(&self) -> &[mtg_contracts::kir::CopyException] {
        match self {
            Self::TokenCopy {
                original_copy: Some(copy),
                ..
            } => copy.changes(),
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
    pub(super) fn prepare_source(&self) -> Option<ObjectId> {
        matches!(self.spec, TokenTemplate::PrepareCopy { .. }).then_some(self.source)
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

/// CR 111.1: the parts a token's origin addresses in `program`: the
/// instruction at its cursor, performed at its path.
pub(super) fn origin_parts<'p>(
    program: &'p SpellProgram,
    origin: &TokenOrigin,
) -> Option<&'p [TokenPart]> {
    program
        .instructions
        .get(origin.instruction as usize)?
        .token_parts_at(&origin.path)
}

/// CR 111.1, 608.2h: whether a recipe at `origin` made a token whose
/// saved spec is `created` ([`TokenSpec::made`]).
pub(super) fn matches_origin_recipe(
    program: &SpellProgram,
    origin: &TokenOrigin,
    created: &TokenSpec,
) -> bool {
    origin_parts(program, origin)
        .is_some_and(|parts| parts.iter().any(|part| part.token.made(created)))
}

/// CR 707.9, 111.1: the exceptions a token copy's own recipe made it with,
/// re-derived from the `Copy` recipe at its origin (none is saved): the
/// one that turns `base`, the copied values, into the token's definition,
/// else the first, which restore then refuses as a different definition.
/// A token with no origin recipe has none.
pub(super) fn own_copy_exceptions(
    txn: &RulesTxn,
    id: CardId,
    token: &TokenIdentity,
    base: &Definition,
) -> Result<Vec<mtg_contracts::kir::CopyException>, String> {
    let mut candidates = origin_copy_exceptions(txn, token)?;
    let at = candidates
        .iter()
        .position(|exceptions| {
            let mut definition = base.clone();
            copiable_identity::change_definition(&mut definition, exceptions);
            Some(token_copy_definition(&definition, id)) == token.definition
        })
        .unwrap_or(0);
    Ok(if candidates.is_empty() {
        vec![]
    } else {
        candidates.swap_remove(at)
    })
}

/// CR 707.2: resolve a copy only at its recorded instruction and node.
fn origin_copy<'p>(
    program: &'p SpellProgram,
    origin: Option<&TokenOrigin>,
) -> Option<&'p TokenSpec> {
    TokenPart::sole_copy(origin_parts(program, origin?)?)
}

/// The distinct exception lists of the `Copy` recipes a token's origin
/// addresses in its creator's programs.
fn origin_copy_exceptions(
    txn: &RulesTxn,
    token: &TokenIdentity,
) -> Result<Vec<Vec<mtg_contracts::kir::CopyException>>, String> {
    let mut candidates = Vec::new();
    if let Some(origin) = token.origin.as_ref() {
        creator_program_holds(txn, Some(origin), &mut |program| {
            if let Some(TokenSpec::Copy { exceptions, .. }) = origin_copy(program, Some(origin))
                && !candidates.contains(exceptions)
            {
                candidates.push(exceptions.clone());
            }
            false
        })?;
    }
    Ok(candidates)
}

/// CR 707.9: every exception a token copy's values carry, for display: the
/// copy effect its original had (CR 707.9b, 707.3) and its own recipe's.
pub(super) fn token_copy_exceptions(
    txn: &RulesTxn,
    id: CardId,
    token: &TokenIdentity,
) -> Result<Vec<mtg_contracts::kir::CopyException>, String> {
    let TokenTemplate::TokenCopy {
        original,
        original_face_down,
        original_copy,
        ..
    } = &token.spec
    else {
        return Ok(vec![]);
    };
    let mut exceptions = token.spec.copy_exceptions().to_vec();
    if origin_copy_exceptions(txn, token)?
        .iter()
        .any(|candidate| !candidate.is_empty())
    {
        let base = txn
            .copied_definition(*original, *original_face_down, original_copy.as_ref())?
            .changed_definition();
        exceptions.extend(own_copy_exceptions(txn, id, token, &base)?);
    }
    Ok(exceptions)
}

// CR 707.2: the immutable definition excludes counters, marked damage,
// temporary characteristics, controller and status.
pub(super) fn token_copy_definition(original: &Definition, id: CardId) -> Definition {
    let mut definition = original.clone();
    definition.oracle_id = format!("token:{}", id.0);
    definition
}

/// See [`RulesTxn::token_copy_view`].
fn token_copy_view(txn: &RulesTxn, original: ObjectId) -> Result<TokenCopyView, String> {
    let view = |values: CopiableValues<'_, '_>, face_down, copy| {
        Ok(TokenCopyView {
            copied_oracle_id: txn.copied_oracle_id(&values)?,
            definition: values.changed_definition(),
            face: values.face,
            face_down,
            copy,
        })
    };
    if let Ok(live) = txn.current(original) {
        return view(
            txn.copiable_values(CopiableView::Live(original))?,
            live.face_down,
            txn.effective_copy(live)
                .map(|copy| txn.frozen_copy(CopiableView::Live(original), copy))
                .transpose()?,
        );
    }
    let facts = departed_original(txn, original)?;
    let values = facts.view();
    let kept = (facts.copy.as_ref())
        .map(|copy| txn.frozen_copy(values, copy))
        .transpose()?;
    view(txn.copiable_values(values)?, facts.face_down, kept)
}

/// A copy's original that is no longer there, as it last was.
pub(super) struct DepartedOriginal {
    object: ObjectId,
    transforms: u32,
    pub(super) face_down: Option<FaceDown>,
    pub(super) copy: Option<CopiedValues>,
}

impl DepartedOriginal {
    pub(super) fn view(&self) -> CopiableView<'_> {
        CopiableView::Fact {
            source: self.object,
            transforms: self.transforms,
            face_down: self.face_down,
            copy: self.copy.as_ref(),
            // CR 709.5b: a copy of a Room has both doors.
            lock: None,
        }
    }
}

/// CR 608.2h, 603.10a: the original's last appearance on the battlefield, or
/// for a resolving source that has none, its kept facts; never the object it
/// became (CR 400.7).
pub(super) fn departed_original(
    txn: &RulesTxn,
    original: ObjectId,
) -> Result<DepartedOriginal, String> {
    let last = txn.state.rules.history.departed_object(original);
    let (transforms, face_down, copy) = if let Some(last) = last {
        (last.transforms, last.face_down, last.copy.clone())
    } else {
        let facts = txn.source_facts(txn.entry(txn.kernel_root()?.stack_id)?)?;
        if facts.object != original {
            return Err("copied original has no last known facts".into());
        }
        (facts.transforms, facts.face_down, facts.copy)
    };
    Ok(DepartedOriginal {
        object: original,
        transforms,
        face_down,
        copy,
    })
}

/// What a token copy of an original takes (CR 707.2, 707.8a, 707.9): the
/// copied definition with its exceptions applied, the face that was up,
/// whether the original was face down, its copy effect, and the printed
/// card the values came from.
pub(super) struct TokenCopyView {
    pub(super) definition: Definition,
    pub(super) face: CardFace,
    pub(super) face_down: Option<FaceDown>,
    pub(super) copy: Option<CopiedValues>,
    pub(super) copied_oracle_id: Option<String>,
}

/// CR 111.1, 113.7a: whether a program of the values that created a token
/// (its origin's key) satisfies `holds`. A copied ability runs the copied
/// card's program, so the creator's own card, face, zone and face-down
/// status never change the answer (CR 707.2, 708.2a, 712.15).
pub(super) fn creator_program_holds(
    txn: &RulesTxn,
    origin: Option<&TokenOrigin>,
    holds: &mut dyn FnMut(&SpellProgram) -> bool,
) -> Result<bool, String> {
    let Some(origin) = origin else {
        return Ok(false);
    };
    let face = txn.face_definition(origin.key)?;
    Ok(face
        .spell_programs()
        .chain(face.triggered.iter().flat_map(|a| a.programs()))
        .chain(face.activated.iter().flat_map(|a| a.programs()))
        .any(&mut *holds)
        || face
            .replacement_bodies()
            .into_iter()
            .any(|body| holds(&SpellProgram::body(body.clone(), 0))))
}
impl RulesTxn {
    /// CR 707.2, 608.2b, 608.2h, 400.7: what a token copy's original is
    /// read as, and whether it was face down. A present object, a card in a
    /// graveyard or exile included, is read as it is now. A departed resolving source is read
    /// from the facts its stack entry keeps, and any other departed original
    /// as it last existed on the battlefield: a departure, phasing out or a
    /// new incarnation leaves those facts, never a later object.
    #[inline]
    pub(super) fn token_copy_view(&self, original: ObjectId) -> Result<TokenCopyView, String> {
        token_copy_view(self, original)
    }

    /// CR 707.8a: a token enters front face up, unless it copies a two-faced
    /// card whose back face was up. Restore, the state invariants and the
    /// created-token match all read this one rule.
    #[inline]
    pub(super) fn token_face_admitted(&self, id: ObjectId) -> bool {
        token_face_admitted(self, id)
    }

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

    #[inline]
    fn enter_token(
        &mut self,
        arg0: (&Self, u64),
        card: CardId,
        controller: PlayerId,
        identity: TokenIdentity,
        entry: (CardFace, bool, Option<EntryAttack>),
        paying: &mut Quantity,
    ) -> Result<Option<(ObjectId, Option<AttackDefender>)>, String> {
        enter_token(self, arg0, card, controller, identity, entry, paying)
    }

    // CR 111.7, 704.5d/e: a permanent spell copy is still a spell on the
    // stack. Off it, only its resolved battlefield incarnation survives.
    #[inline]
    pub(super) fn cessation(&self, object: &Object) -> Option<ProposedEvent> {
        cessation(self, object)
    }

    /// CR 111.1–2, 608.2f: each creator's share is a separate occurrence
    /// in the same batch. A zero count leaves no creation occurrence.
    #[inline]
    pub(super) fn create_evaluated_tokens(
        &mut self,
        occurrences: Vec<ProposedEvent>,
        cause: (BatchCause, &kir::Task),
    ) -> Result<Vec<(OccurrenceId, EventFacts)>, String> {
        create_evaluated_tokens(self, occurrences, cause)
    }

    /// CR 111.1–3, 614.1, 614.16: replace the creation as a whole before
    /// allocating any identities. All entrants read the same prior and share
    /// one timestamp. The creating player owns and controls them.
    #[inline]
    pub(super) fn apply_token_creation(
        &mut self,
        controller: PlayerId,
        source: ObjectId,
        count: u32,
        spec: &TokenCreationSpec,
        entry: (bool, Option<EntryAttack>),
        common: Option<&Self>,
    ) -> Result<EventFacts, String> {
        apply_token_creation(self, controller, source, count, spec, entry, common)
    }

    #[inline]
    pub(super) fn stamp_token_replacement(
        &mut self,
        actual: &EventFacts,
        key: copiable_identity::ValuesKey,
    ) -> Result<(), String> {
        stamp_token_replacement(self, actual, key)
    }

    #[inline]
    pub(super) fn apply_token_cessation(
        &mut self,
        object: ObjectId,
        event: &ProposedEvent,
    ) -> Result<EventFacts, String> {
        apply_token_cessation(self, object, event)
    }

    #[inline]
    pub(crate) fn validate_tokens_state(&self) -> Result<(), String> {
        validate_tokens_state(self)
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
        RuleFault::RestrictedManaBucketCapacityExceeded { .. } => {
            "restricted mana bucket capacity exceeded"
        }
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
fn token_capacity(_txn: &RulesTxn) -> u32 {
    capacities::TOKEN_CAPACITY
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
fn event_group_limit(_txn: &RulesTxn) -> usize {
    capacities::EVENT_GROUP_LIMIT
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
fn token_face_admitted(txn: &RulesTxn, id: ObjectId) -> bool {
    id.face == CardFace::Front
        || txn.state.rules.tokens.get(&id.card).is_some_and(|token| {
            matches!(token.spec, TokenTemplate::TokenCopy { .. })
                && matches!(
                    token.definition.as_ref().map(|d| d.layout),
                    Some(FaceLayout::Transforming | FaceLayout::ModalDoubleFaced)
                )
        })
}

/// CR 303.4f-g, 119.4, 614.12a, 701.20a: the token's own entry questions,
/// asked of its controller on the common prior battlefield before it exists,
/// with the move loop's questions: an Aura's host, then its entry payment or
/// reveal. `paying` is the life this event's earlier tokens already pay.
/// `false`: an Aura with no legal host isn't created.
fn ask_token_entry(
    prior: &RulesTxn,
    draft: &Object,
    identity: &TokenIdentity,
    modifiers: &mut battlefield_entry::EntryModifiers,
    paying: &mut Quantity,
) -> Result<bool, RuleError> {
    let (id, controller) = (draft.id, draft.controller);
    // CR 707.8a: the face the copy enters with up.
    let definition = entered_face(identity, id)?;
    let choice = RulesTxn::printed_entry_choice(definition);
    if definition.characteristics.has_subtype("Aura") {
        let preview = battlefield_entry::entry_preview(prior, draft, Some(identity))?;
        if let Some(hosts) = preview.entry_hosts(id, Some(controller))? {
            if hosts.is_empty() {
                return Ok(false);
            }
            let question = kir::EntryQuestion::Attach { aura: id, hosts };
            let kir::EntryAnswer::Attach { host } =
                prior.token_entry_answer(id, controller, question)?
            else {
                return Err("expected an entry host".into());
            };
            modifiers.attached_to = Some(host);
        }
    }
    let Some(choice) = choice else {
        return Ok(true);
    };
    if !prior.is_live(controller)
        || prior
            .prospective_entry(draft, Some(identity))?
            .printed_abilities_lost
    {
        return Ok(true);
    }
    let accepted = match choice {
        // Only an affordable payment is asked (CR 119.4). A later run of
        // this creation, after the life is lost, reads the given answer.
        battlefield_entry::EntryChoice::Life(amount) => {
            let mut total = paying.clone();
            total.add(&amount);
            let question = kir::EntryQuestion::Pay { entrant: id };
            let answer = match prior.recorded_token_entry_answer(id, controller, question.clone()) {
                Some(answer) => Some(answer),
                None if prior.can_pay_entry_life(controller, &total)? => {
                    Some(prior.token_entry_answer(id, controller, question)?)
                }
                None => None,
            };
            match answer {
                Some(kir::EntryAnswer::Pay { pays: true }) => {
                    *paying = total;
                    true
                }
                Some(kir::EntryAnswer::Pay { pays: false }) | None => false,
                Some(_) => return Err("expected an entry payment answer".into()),
            }
        }
        // Asked even with no matching card, so the hidden hand stays hidden
        // (CR 400.2).
        battlefield_entry::EntryChoice::Reveal(filter) => {
            let cards = prior.entry_reveal_candidates(controller, id, &filter);
            let question = kir::EntryQuestion::Reveal { entrant: id, cards };
            match prior.token_entry_answer(id, controller, question)? {
                kir::EntryAnswer::Reveal { card } => card.is_some(),
                _ => return Err("expected an entry reveal answer".into()),
            }
        }
    };
    modifiers.accepted = Some(accepted);
    Ok(true)
}

fn entered_face(identity: &TokenIdentity, id: ObjectId) -> Result<&Definition, String> {
    identity
        .generated_definition()?
        .face(id.face)
        .ok_or_else(|| "token has no entered face".into())
}

fn enter_token(
    txn: &mut RulesTxn,
    (prior, timestamp): (&RulesTxn, u64),
    card: CardId,
    controller: PlayerId,
    identity: TokenIdentity,
    (face, tapped, attacking): (CardFace, bool, Option<EntryAttack>),
    paying: &mut Quantity,
) -> Result<Option<(ObjectId, Option<AttackDefender>)>, String> {
    // CR 707.8a: a copy of a double-faced permanent with its back face up
    // enters with its back face up.
    let id = ObjectId {
        face,
        card,
        incarnation: 0,
    };
    let mut modifiers = battlefield_entry::EntryModifiers {
        tapped,
        ..Default::default()
    };
    let draft = prior.new_zone_object(
        id,
        controller,
        Zone::Battlefield,
        None,
        Some(timestamp),
        &modifiers,
    );
    if !txn.defer_replacement(ask_token_entry(
        prior,
        &draft,
        &identity,
        &mut modifiers,
        paying,
    ))? {
        return Ok(None);
    }
    let mut entrant = prior.new_zone_object(
        id,
        controller,
        Zone::Battlefield,
        None,
        Some(timestamp),
        &modifiers,
    );
    let settled = match entry_gift::take(txn, id) {
        Some(settled) => settled,
        None => {
            let entered = prior.enter_as_copy(id, &mut entrant, Some(&identity));
            let battlefield_entry::EntryCopy::Entered(copied) = txn.defer_replacement(entered)?
            else {
                // CR 303.4g: a token that would enter as a hostless Aura is
                // not created.
                return Ok(None);
            };
            let settled = entry_gift::settle(txn, (id, &entrant), Some(&identity), copied, &[]);
            let settled = txn.defer_replacement(settled)?;
            if entry_gift::may_ask(entered_face(&identity, id)?) {
                txn.settled_entries.push(settled.clone());
            }
            settled
        }
    };
    // CR 614.6, 111.1: a token only ever exists on the battlefield.
    if !settled.paid {
        return Ok(None);
    }
    let copied = settled.enter(&mut entrant);
    let replacements =
        prior.apply_entry_replacements(id, &mut entrant, &modifiers, Some(&identity), copied);
    for placed in txn.defer_replacement(replacements)? {
        txn.record_quantity(placed);
    }
    // CR 508.4: what it attacks is chosen as it enters, from the settled
    // entrant.
    let defender = match attacking {
        Some(attack) => {
            txn.defer_replacement(prior.settle_entry_attack(&entrant, Some(&identity), attack))?
        }
        None => None,
    };
    txn.insert_token_definition(card, controller, identity);
    txn.rules_mut().objects.insert(card, entrant);
    settle_entry(txn, id, Entry::Created)?;
    if let Some(defender) = defender {
        txn.enter_attacking(id, defender);
    }
    Ok(Some((id, defender)))
}
/// How a permanent became live on the battlefield, for the designations it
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

/// The designations a live permanent settles with as it enters or phases
/// in. CR 709.5d: a Room entering from its half's spell has that door
/// unlocked. CR 723.3a, 723.3c: a permanent that entered or phased in
/// prepared gets its fresh exile copy. An entrant without a prepare spell
/// never gains the mark; a permanent that already has it keeps it.
pub(super) fn settle_entry(txn: &mut RulesTxn, id: ObjectId, entry: Entry) -> Result<(), String> {
    if let Entry::Moved { cast } = entry {
        rooms::settle_doors(txn, id, cast)?;
    }
    let entered = entry != Entry::PhasedIn;
    if !txn.current(id)?.designations.prepared {
        return Ok(());
    }
    match prepare_spell(txn, id)? {
        Some(spell) => create_prepare_copy(txn, id, spell)?,
        None if entered => {
            txn.rules_mut()
                .objects
                .get_mut(&id.card)
                .ok_or("missing prepared entrant")?
                .designations
                .prepared = false;
        }
        None => {}
    }
    Ok(())
}
/// CR 723.2b, 723.3c: the inset follows copiable values, without
/// exceptions to the copying process. Its printing is immutable.
pub(super) fn prepare_spell(txn: &RulesTxn, source: ObjectId) -> Result<Option<String>, String> {
    let values = txn.copiable_values(CopiableView::Live(source))?;
    if values.current()?.layout != FaceLayout::Preparation {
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
            source,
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
            .is_ok_and(|o| o.present_on_battlefield() && o.designations.prepared)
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
fn create_evaluated_tokens(
    txn: &mut RulesTxn,
    occurrences: Vec<ProposedEvent>,
    (cause, task): (BatchCause, &kir::Task),
) -> Result<Vec<(OccurrenceId, EventFacts)>, String> {
    let BatchCause::Instruction {
        stack_id, cursor, ..
    } = cause
    else {
        return Err("token creation outside an instruction".into());
    };
    let copy = occurrences.iter().find_map(|event| match event {
        ProposedEvent::CreateTokens {
            spec: TokenCreationSpec::Copy { original, .. },
            ..
        } => Some(*original),
        _ => None,
    });
    let mut group = EventGroup::Simultaneous { occurrences };
    // CR 119.4, 614.12a: life a copy pays as it enters is lost before it is
    // created, in the same batch, as for a moved card; what it is given
    // leaves in the batch before. A trial creation asks
    // the questions; the batch applies exactly those answers.
    let trial = match copy {
        Some(original)
            if txn.token_copy_view(original).and_then(|view| {
                let entered = view
                    .definition
                    .face(view.face)
                    .ok_or("card has no selected face")?;
                Ok(RulesTxn::printed_entry_choice(entered).is_some()
                    || entry_gift::may_ask(entered))
            })? =>
        {
            let mut trial = txn.fork();
            match trial.commit_step_batch(cause.clone(), group.clone(), task) {
                Ok(batch) => {
                    let (payments, reveals) = token_entry_payments(txn, &trial, &batch)?;
                    for (player, shown) in reveals {
                        let cards: Vec<_> = shown.iter().map(|(_, card)| *card).collect();
                        for (entrant, card) in shown {
                            let hand = Zone::Hand { owner: player };
                            publish::table_events::push_reveal(
                                txn,
                                kir::Shown::All,
                                player,
                                hand,
                                &[card],
                                Some(entrant),
                            )?;
                        }
                        txn.remember_revealed_hand_cards(player, &cards)?;
                    }
                    if !payments.is_empty() {
                        let mut children: Vec<_> = payments
                            .into_iter()
                            .map(|(player, amount)| EventGroup::Occurrence {
                                proposed: ProposedEvent::LoseLife { player, amount },
                            })
                            .collect();
                        children.push(group);
                        group = EventGroup::Ordered { children };
                    }
                    txn.settled_entries = std::mem::take(&mut trial.settled_entries);
                    entry_gift::give(txn, &cause)?;
                    Some(created_tokens(&batch))
                }
                Err(error) => {
                    txn.replacement_request = trial.replacement_request.take();
                    txn.rules_mut().typed_fault = trial.state.rules.typed_fault.clone();
                    return Err(error);
                }
            }
        }
        _ => None,
    };
    let batch = txn.commit_step_batch(cause, group, task)?;
    if trial.is_some_and(|objects| objects != created_tokens(&batch)) {
        return Err("token entry answers changed between trial and creation".into());
    }
    // CR 111.1: stamp each identity with the instruction and node address
    // that created it, including members a replacement added.
    let origin = TokenOrigin {
        stack_id,
        key: txn.entry(stack_id)?.program_key()?,
        instruction: cursor,
        path: task.path().to_vec(),
    };
    let identities = Arc::make_mut(&mut txn.rules_mut().tokens);
    for creation in batch
        .occurrences
        .iter()
        .filter_map(|row| row.actual.creation.as_ref())
    {
        for object in &creation.objects {
            identities
                .get_mut(&object.card)
                .ok_or("creation without token identity")?
                .origin = Some(origin.clone());
        }
    }
    Ok(batch
        .occurrences
        .into_iter()
        .map(|row| (row.id, row.actual))
        .collect())
}
fn created_tokens(batch: &CommittedBatch) -> Vec<ObjectId> {
    batch
        .occurrences
        .iter()
        .filter_map(|row| row.actual.creation.as_ref())
        .flat_map(|creation| creation.objects.iter().copied())
        .collect()
}
/// The life each created copy's controller pays (CR 119.4) and the cards
/// each reveals with its entrant (CR 701.20a), from the answers its trial
/// creation gave.
#[allow(clippy::type_complexity)]
fn token_entry_payments(
    txn: &RulesTxn,
    trial: &RulesTxn,
    batch: &CommittedBatch,
) -> Result<
    (
        Vec<(PlayerId, Quantity)>,
        BTreeMap<PlayerId, Vec<(ObjectId, ObjectId)>>,
    ),
    String,
> {
    let mut payments = vec![];
    let mut reveals = BTreeMap::<PlayerId, Vec<(ObjectId, ObjectId)>>::new();
    for creation in batch
        .occurrences
        .iter()
        .filter_map(|row| row.actual.creation.as_ref())
    {
        let player = creation.controller;
        for &object in &creation.objects {
            let definition = trial
                .state
                .rules
                .tokens
                .get(&object.card)
                .ok_or("created copy without token identity")?
                .generated_definition()?
                .face(object.face)
                .ok_or("created copy without its entered face")?;
            match RulesTxn::printed_entry_choice(definition) {
                Some(battlefield_entry::EntryChoice::Life(amount)) => {
                    let question = kir::EntryQuestion::Pay { entrant: object };
                    if txn.recorded_token_entry_answer(object, player, question)
                        == Some(kir::EntryAnswer::Pay { pays: true })
                    {
                        payments.push((player, amount));
                    }
                }
                Some(battlefield_entry::EntryChoice::Reveal(filter)) => {
                    let cards = txn.entry_reveal_candidates(player, object, &filter);
                    let question = kir::EntryQuestion::Reveal {
                        entrant: object,
                        cards,
                    };
                    if let Some(kir::EntryAnswer::Reveal { card: Some(card) }) =
                        txn.recorded_token_entry_answer(object, player, question)
                    {
                        reveals.entry(player).or_default().push((object, card));
                    }
                }
                None => {}
            }
        }
    }
    Ok((payments, reveals))
}
fn apply_token_creation(
    txn: &mut RulesTxn,
    controller: PlayerId,
    source: ObjectId,
    count: u32,
    spec: &TokenCreationSpec,
    (tapped, attacking): (bool, Option<EntryAttack>),
    common: Option<&RulesTxn>,
) -> Result<EventFacts, String> {
    if !txn.is_live(controller) || count == 0 {
        return Err("invalid token creator or count".into());
    }
    let (original, token) = match spec {
        // CR 707.2: any present battlefield permanent, or a departed one's
        // last known facts (`token_copy_view`); which face is up, or
        // whether it is face down, is `copiable_values`' question.
        TokenCreationSpec::Copy { original, .. } => (Some(*original), None),
        TokenCreationSpec::Recipe { token } => {
            token.validate()?;
            if !token.evaluated() {
                return Err("token power and toughness not determined".into());
            }
            (None, Some(token.clone()))
        }
    };
    // CR 111.10: a predefined token is one whose whole recipe is its row's.
    let predefined = token
        .as_deref()
        .and_then(mtg_contracts::PredefinedToken::of);
    let prior = common.ok_or("creation outside a simultaneous group")?;
    let timestamp = txn.allocate_timestamp(common)?;

    // CR 707.2, 707.8a, 708.2: a copy takes its original's copiable values
    // and enters with the same face up, or face up with the face-down values
    // of a face-down original; CR 707.9: its recipe's exceptions change
    // them. Any other token is face up on its front and has only its
    // recipe's values (CR 111.3-4), so its creator is not read.
    let (base, face, original_face_down, original_copy, copied_oracle_id) = match original {
        Some(original) => {
            let mut view = txn.token_copy_view(original)?;
            if let TokenCreationSpec::Copy { exceptions, .. } = spec {
                copiable_identity::change_definition(&mut view.definition, exceptions);
            }
            (
                Some(view.definition),
                view.face,
                view.face_down,
                view.copy,
                view.copied_oracle_id,
            )
        }
        None => (None, CardFace::Front, None, None, None),
    };
    let mut objects = Vec::new();
    let mut attackers = Vec::new();
    let mut paying = Quantity::zero();
    for _ in 0..count {
        let card = txn.next_token_card()?;
        let (spec, definition) = match spec {
            TokenCreationSpec::Copy { original, .. } => (
                TokenTemplate::TokenCopy {
                    original: *original,
                    original_face_down,
                    original_copy: original_copy.clone(),
                    copied_oracle_id: copied_oracle_id.clone(),
                },
                token_copy_definition(base.as_ref().ok_or("token copy has no original")?, card),
            ),
            TokenCreationSpec::Recipe { token } => (
                TokenTemplate::Recipe(token.as_ref().clone()),
                token.definition(format!("token:{}", card.0)),
            ),
        };
        if let Some((object, defender)) = txn.enter_token(
            (prior, timestamp),
            card,
            controller,
            TokenIdentity {
                source,
                spec,
                origin: None,
                replaced_by: None,
                definition: Some(definition),
            },
            (face, tapped, attacking),
            &mut paying,
        )? {
            objects.push(object);
            attackers.push(defender);
        }
    }
    // CR 508.4: each token's defender, recorded only for tokens created
    // attacking (`None` for one that entered but never attacks).
    if attacking.is_none() {
        attackers.clear();
    }
    Ok(EventFacts {
        creation: Some(TokenCreation {
            objects,
            controller,
            original,
            token,
            predefined,
            attacking: attackers,
        }),
        ..Default::default()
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
/// CR 614.1a, 614.6: whether the face `key` names prints a creation
/// replacement whose substituted or added recipe made `created`.
fn replacement_made(
    txn: &RulesTxn,
    key: copiable_identity::ValuesKey,
    created: &TokenRecipe,
) -> Result<bool, String> {
    use mtg_contracts::kir::{EventChange, Replacement, StaticEffect, StaticRule};
    Ok(txn
        .face_definition(key)?
        .static_abilities
        .iter()
        .any(|ability| match &ability.effect {
            StaticEffect::Rule {
                rule:
                    StaticRule::Replacement {
                        replacement:
                            Replacement {
                                change: EventChange::Tokens { change },
                                ..
                            },
                    },
                ..
            } => change.recipes().iter().any(|recipe| recipe.made(created)),
            _ => false,
        }))
}
/// CR 614.6: stamp the tokens one settled creation row made with the values
/// whose replacement recipe made them.
fn stamp_token_replacement(
    txn: &mut RulesTxn,
    actual: &EventFacts,
    key: copiable_identity::ValuesKey,
) -> Result<(), String> {
    let creation = actual
        .creation
        .as_ref()
        .ok_or("replaced creation without tokens")?;
    let identities = Arc::make_mut(&mut txn.rules_mut().tokens);
    for object in &creation.objects {
        identities
            .get_mut(&object.card)
            .ok_or("creation without token identity")?
            .replaced_by = Some(key);
    }
    Ok(())
}
/// The counters one object row holds, live or saved with a cast.
pub(super) fn validate_row_counters(txn: &RulesTxn, o: &Object) -> Result<(), String> {
    // CR 122.1a, 122.2: counters remain on a permanent after a
    // layer-4 animation ends. Replay proves the original placement.
    if o.plus_one_counters.is_negative()
        || (o.plus_one_counters > Quantity::zero()
            && !matches!(o.zone, Zone::Battlefield | Zone::Exile))
    {
        return Err("snapshot counter invariant".into());
    }
    // CR 122.1, 122.2: other kinds are positive, in kind order, and
    // exist on permanents (even phased out) and exiled cards.
    if !counter_kinds_admitted(&o.counters) {
        return Err("snapshot counter kind admission".into());
    }
    if !counter_stacks_valid(&o.counters)
        || o.counters.iter().any(|stack| {
            !matches!(o.zone, Zone::Battlefield | Zone::Exile)
                || !txn.state.rules.timestamps.contains(stack.timestamp)
        })
    {
        return Err("snapshot counter invariant".into());
    }
    Ok(())
}
fn validate_tokens_state(txn: &RulesTxn) -> Result<(), String> {
    if txn.allocated_capacity_count() > txn.token_capacity() as usize
        || txn.state.rules.tokens.len() > capacities::TOKEN_HISTORY_LIMIT
    {
        return Err("snapshot token capacity invariant".into());
    }
    let board = txn.prepared.loaded_board();
    if board.is_some_and(|board| txn.state.rules.tokens.len() < board.token_count()) {
        return Err("snapshot board token invariant".into());
    }
    for (i, (id, t)) in txn.state.rules.tokens.iter().enumerate() {
        if Some(id.0)
            != u32::try_from(i)
                .ok()
                .and_then(|i| TOKEN_ID_START.checked_add(i))
            || txn.prepared.config.cards.iter().any(|c| c.id == *id)
            || txn.state.rules.commanders.history(*id).is_some()
            || t.origin.as_ref().is_some_and(|origin| {
                origin.stack_id.0 >= txn.state.rules.next_stack_id || t.is_copy()
            })
            // CR 707.12: a card copy always records the verb that made it.
            || t.origin.is_none() && t.form() == IdentityForm::CardCopy
            // CR 614.6: a creation replacement's recipe makes a token an
            // instruction was creating, never a copy; a token source is an
            // earlier one.
            || t.replaced_by.is_some_and(|key| {
                t.origin.is_none()
                    || !matches!(t.spec, TokenTemplate::Recipe(_))
                    || !txn.earlier_key(key, *id)
            })
        {
            return Err("snapshot token physical identity invariant".into());
        }
        // No instruction made a board's own token: the board gives it whole.
        if let Some(loaded) = board.and_then(|board| board.token(*id)) {
            let card = txn.state.rules.cards.get(id);
            if *t != loaded.identity
                || card.is_none_or(|card| {
                    card.owner != loaded.owner || card.oracle_id != format!("token:{}", id.0)
                })
            {
                return Err("snapshot board token invariant".into());
            }
            continue;
        }
        if let TokenTemplate::PrepareCopy { prepare_oracle_id } = &t.spec {
            // CR 723.3c: after casting, the source may be unprepared or gone.
            // Replay proves the selected printing at creation, even if the
            // source has since acquired different copiable values.
            if t.definition.is_some()
                || t.origin.is_some()
                || t.source.card >= *id
                || !txn.state.rules.cards.contains_key(&t.source.card)
                || !(txn.prepared.cards_with_text()).contains(prepare_oracle_id.as_str())
                || txn.physical_definition(*id)?.oracle_id != *prepare_oracle_id
                || txn
                    .state
                    .rules
                    .cards
                    .get(id)
                    .is_none_or(|c| c.owner.0 >= 4 || c.oracle_id != format!("token:{}", id.0))
                || txn.state.rules.objects.get(id).is_some_and(|o| {
                    // CR 704.3: a departed or phased-out source can still
                    // have a pending cessation during resolution. A present
                    // source never loses its mark with the copy in exile.
                    o.zone == Zone::Exile
                        && txn.cessation(o).is_some()
                        && (matches!(txn.state.rules.frame, Frame::Priority)
                            || txn
                                .current(t.source)
                                .is_ok_and(|p| p.present_on_battlefield()))
                })
            {
                return Err("snapshot prepare copy provenance invariant".into());
            }
            continue;
        }
        // CR 111.1: the recipe at the token's origin address, never another
        // instruction or node of the same program.
        let origin = t.origin.as_ref();
        let recipe = t.spec.creation_recipe();
        // CR 113.7a, 113.10a: an ability a static grants in quotes resolves
        // from its grantor, whose grant may end before the token does; any
        // card with text in this game whose face grants the recipe may be its
        // origin.
        let granted_creates = |creates: &dyn Fn(&SpellProgram) -> bool| -> Result<bool, String> {
            for id in txn.prepared.cards_with_text() {
                let found = txn.prepared.catalog.definition_by_oracle_id(id);
                let definition = found.ok_or("a card of the game is not in the catalog")?;
                let mut granted = [CardFace::Front, CardFace::Back]
                    .into_iter()
                    .filter_map(|face| definition.face(face))
                    .flat_map(|face| &face.static_abilities)
                    .filter_map(|ability| match &ability.effect {
                        mtg_contracts::kir::StaticEffect::Continuous { changes, .. } => {
                            Some(changes)
                        }
                        _ => None,
                    })
                    .flatten()
                    .flat_map(|change| match change {
                        mtg_contracts::kir::Change::GrantAbility {
                            ability: mtg_contracts::kir::GrantedAbility::Activated(ability),
                        } => ability.programs().collect(),
                        mtg_contracts::kir::Change::GrantAbility {
                            ability: mtg_contracts::kir::GrantedAbility::Triggered(ability),
                        } => ability.programs().collect(),
                        _ => Vec::new(),
                    });
                if granted.any(creates) {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        let expected = || -> Result<Definition, String> {
            if let (Some(key), TokenTemplate::Recipe(created)) = (t.replaced_by, &t.spec) {
                if !replacement_made(txn, key, created)? {
                    return Err("snapshot token differs from creating instruction".into());
                }
            } else if let Some(recipe) = &recipe {
                let creates = |program: &SpellProgram| {
                    origin.is_some_and(|origin| matches_origin_recipe(program, origin, recipe))
                };
                // CR 111.1: the source may be a spell, an activation, or a
                // triggered ability (including a quoted or resolving trigger).
                if !creator_program_holds(txn, origin, &mut |program| creates(program))?
                    && !txn.resolution_trigger_created_token(t.source, origin, recipe)?
                    && !granted_creates(&creates)?
                {
                    return Err("snapshot token differs from creating instruction".into());
                }
            }
            Ok(match &t.spec {
                TokenTemplate::PrepareCopy { .. } => return Err("unexpected prepared copy".into()),
                TokenTemplate::BoardCopy { .. } => return Err("unexpected board copy".into()),
                TokenTemplate::Recipe(recipe) => {
                    recipe.validate()?;
                    if !recipe.evaluated() {
                        return Err("snapshot token power and toughness not determined".into());
                    }
                    recipe.definition(format!("token:{}", id.0))
                }
                TokenTemplate::TokenCopy {
                    original,
                    original_face_down,
                    original_copy,
                    copied_oracle_id,
                } => {
                    // CR 111.1, 707.2: the original was an earlier token or
                    // a card of this game, copied by a `Copy` recipe of the
                    // source's own program. Only a card is turned face down
                    // by this engine, on its front (face-down casting or
                    // manifest, CR 701.40a, 708.2), and its copy is face up
                    // (CR 707.2, 708.2). Host replay proves the face-down
                    // origin at copy time.
                    let provenance =
                        match txn.state.rules.tokens.get(&original.card) {
                            Some(prior) => {
                                original.card.0 < id.0
                                    && original.incarnation == u32::from(prior.is_copy())
                                    && original_face_down.is_none()
                            }
                            None => {
                                txn.prepared
                                    .config
                                    .cards
                                    .iter()
                                    .any(|c| c.id == original.card)
                                    && txn.state.rules.objects.get(&original.card).is_some_and(
                                        |object| original.incarnation <= object.id.incarnation,
                                    )
                                    && (original_face_down.is_none()
                                        || original.face == CardFace::Front
                                            && txn.state.rules.objects.get(id).is_none_or(
                                                |token| token.id.face == CardFace::Front,
                                            ))
                            }
                        };
                    if !provenance
                        || txn.state.rules.tokens.contains_key(&t.source.card)
                            && t.source.card.0 >= id.0
                        || !creator_program_holds(txn, t.origin.as_ref(), &mut |program| {
                            // CR 707.2: a sibling instruction's copy does
                            // not establish the origin of this one.
                            origin_copy(program, origin).is_some()
                        })? && !granted_creates(&|program: &SpellProgram| {
                            // CR 113.10, 603.7e: or a static grant's.
                            origin_copy(program, origin).is_some()
                        })?
                    {
                        return Err("snapshot token copy provenance invariant".into());
                    }
                    // CR 707.2, 707.8a: the copied values, read from the
                    // original's identity with no face (`copied_definition`);
                    // the face up is the token's own, and a back face is up
                    // only on a copy of a two-faced card.
                    // CR 707.3, 707.9a: the original's copied values name
                    // real faces and gained abilities.
                    if original_copy.as_ref().is_some_and(|copy| !copy.valid(txn)) {
                        return Err("snapshot token copy provenance invariant".into());
                    }
                    let copied = match txn.copied_definition(
                        *original,
                        *original_face_down,
                        original_copy.as_ref(),
                    ) {
                        Ok(copied)
                            if txn
                                .state
                                .rules
                                .objects
                                .get(id)
                                .is_none_or(|object| txn.token_face_admitted(object.id)) =>
                        {
                            copied
                        }
                        _ => return Err("snapshot token copy provenance invariant".into()),
                    };
                    // CR 707.2, 707.3: the saved card is the one these same
                    // values came from.
                    if *copied_oracle_id != txn.copied_oracle_id(&copied)? {
                        return Err("snapshot token copy provenance invariant".into());
                    }
                    // CR 707.9: and changed by the exceptions of the recipe
                    // at its origin, which no snapshot field restates.
                    let mut base = copied.changed_definition();
                    let exceptions = own_copy_exceptions(txn, *id, t, &base)?;
                    copiable_identity::change_definition(&mut base, &exceptions);
                    token_copy_definition(&base, *id)
                }
                TokenTemplate::SpellCopy {
                    original,
                    stack_id,
                    original_face_down,
                    copied_oracle_id,
                } => {
                    if *original != t.source
                        || original.card >= *id
                        || stack_id.0 >= txn.state.rules.next_stack_id
                        || (*original_face_down
                            && (original.face != CardFace::Front
                                || txn.state.rules.tokens.contains_key(&original.card)
                                || txn.physical_definition(original.card)?.face_down.is_none()))
                        || txn.current(*original).is_ok_and(|object| {
                            object.zone == Zone::Stack
                                && object.face_down.is_some() != *original_face_down
                        })
                        || txn.state.rules.history.records.iter().any(|row| {
                            matches!(&row.fact, history_query::HistoryFact::Cast { cast }
                                    if cast.spell.object == Some(*original)
                                        && cast.spell.face_down.is_some() != *original_face_down)
                        })
                    {
                        return Err("snapshot spell copy provenance invariant".into());
                    }
                    let values = txn.copiable_values(CopiableView::Spell {
                        original: *original,
                        face_down: *original_face_down,
                    })?;
                    // CR 707.10, 707.3: the saved card is the one these same
                    // values came from.
                    if *copied_oracle_id != txn.copied_oracle_id(&values)? {
                        return Err("snapshot spell copy provenance invariant".into());
                    }
                    let CopiableValues {
                        definition, face, ..
                    } = values;
                    if txn.state.rules.objects.get(id).is_some_and(|object| {
                        object.zone == Zone::Stack
                            && (object.id.face != face
                                || object.face_down.is_some()
                                || !txn.state.rules.stack.iter().any(|entry| {
                                    entry.source == Some(object.id) && entry.id == *stack_id
                                }))
                    }) {
                        return Err("snapshot spell copy stack appearance invariant".into());
                    }
                    token_copy_definition(definition, *id)
                }
                TokenTemplate::CardCopy {
                    original,
                    card_oracle_id,
                } => {
                    // CR 707.12: a copy of an earlier card of this game, made
                    // by the `CopyCard` verb at the copy's origin address in
                    // its source's own program, with that card's values.
                    let copies = |program: &SpellProgram| {
                        origin.is_some_and(|origin| {
                            program
                                .instructions
                                .get(origin.instruction as usize)
                                .is_some_and(|Instruction::Kernel { node, .. }| {
                                    matches!(
                                        node.performed_once_at(&origin.path),
                                        Some(mtg_contracts::kir::Node::Do(
                                            mtg_contracts::kir::Verb::CopyCard { .. }
                                        ))
                                    )
                                })
                        })
                    };
                    if !txn
                        .prepared
                        .config
                        .cards
                        .iter()
                        .any(|c| c.id == original.card)
                        || txn
                            .state
                            .rules
                            .cards
                            .get(&original.card)
                            .is_none_or(|card| card.oracle_id != *card_oracle_id)
                        || original.card >= *id
                        || txn
                            .state
                            .rules
                            .objects
                            .get(&original.card)
                            .is_none_or(|object| original.incarnation > object.id.incarnation)
                        || !creator_program_holds(txn, t.origin.as_ref(), &mut |program| {
                            copies(program)
                        })?
                    {
                        return Err("snapshot card copy provenance invariant".into());
                    }
                    token_copy_definition(txn.physical_definition(original.card)?, *id)
                }
            })
        };
        let expected = expected()?;
        if t.generated_definition()? != &expected
            || txn
                .state
                .rules
                .cards
                .get(id)
                .is_none_or(|c| c.owner.0 >= 4 || c.oracle_id != expected.oracle_id)
        {
            return Err("snapshot token characteristic identity invariant".into());
        }
    }
    for (id, o) in &txn.state.rules.objects {
        validate_row_counters(txn, o)?;
        if txn.state.rules.tokens.contains_key(&id)
            && (o.id.card != id
                || o.controller.0 >= 4
                || o.default_controller.0 >= 4
                || !txn.is_live(o.controller)
                || !txn.is_live(txn.state.rules.cards[&id].owner)
                || !txn.state.rules.tokens[&id].valid_incarnation(o)
                || (o.zone != Zone::Battlefield
                    && (o.tapped || o.attack_ready || o.deathtouch_damage)))
        {
            return Err("snapshot token object invariant".into());
        }
    }
    if let Some(fault) = txn.typed_fault() {
        let expected = match fault {
            RuleFault::TriggerIdCapacityExceeded { next, additional }
                if *next >= txn.state.rules.next_trigger_id
                    && next.checked_add(*additional).is_none() =>
            {
                "trigger ID resource limit"
            }
            RuleFault::StackIdCapacityExceeded { next, additional }
                if *next >= txn.state.rules.next_stack_id
                    && u64::from(*next)
                        .checked_add(*additional)
                        .is_none_or(|end| end > u64::from(u32::MAX)) =>
            {
                "stack ID resource limit"
            }
            RuleFault::HistoryCapacityExceeded {
                capacity,
                requested,
            } if *capacity == capacities::HISTORY_LIMIT && requested > capacity => {
                "history capacity exceeded"
            }
            RuleFault::TokenHistoryCapacityExceeded {
                capacity,
                created,
                requested,
            } if *capacity == capacities::TOKEN_HISTORY_LIMIT
                && *created == txn.state.rules.tokens.len()
                && *requested as usize > capacity - created =>
            {
                "token history capacity exceeded"
            }
            RuleFault::EventGroupDepthCapacityExceeded {
                capacity,
                requested,
            } if *capacity == capacities::EVENT_GROUP_DEPTH && requested > capacity => {
                "event group depth capacity exceeded"
            }

            RuleFault::EffectCapacityExceeded {
                capacity,
                requested,
            } if *capacity == txn.effect_limit() && *requested > *capacity => {
                "effect capacity exceeded"
            }
            RuleFault::TokenCapacityExceeded {
                capacity,
                created,
                requested,
            } if *capacity == txn.token_capacity()
                && *created == txn.allocated_capacity_count() as u32
                && *requested > capacity - created =>
            {
                "token capacity exceeded"
            }
            RuleFault::DamageCapacityExceeded {
                capacity,
                requested,
            } if *capacity == txn.damage_limit() && *requested > *capacity => {
                "damage capacity exceeded"
            }
            RuleFault::StackCapacityExceeded {
                capacity,
                requested,
            } if *capacity == txn.stack_limit() && *requested > *capacity => {
                "stack capacity exceeded"
            }
            RuleFault::EventGroupCapacityExceeded {
                capacity,
                requested,
            } if *capacity == txn.event_group_limit() && *requested > *capacity => {
                "event group capacity exceeded"
            }
            _ => return Err("snapshot typed capacity fault invariant".into()),
        };
        if !matches!(&txn.state.rules.frame,Frame::Fault {reason} if reason==expected) {
            return Err("snapshot typed fault frame invariant".into());
        }
    }
    Ok(())
}

/// CR 122.1: every stack is an admitted kind other than +1/+1, which
/// `Object::plus_one_counters` holds.
pub(super) fn counter_kinds_admitted(stacks: &[CounterStack]) -> bool {
    stacks.iter().all(|stack| {
        stack.kind != mtg_contracts::kir::CounterKind::PlusOnePlusOne && stack.kind.admitted()
    })
}

/// CR 122.1: positive stacks of admitted non-+1/+1 kinds in strictly
/// increasing kind order, as every placement leaves them.
pub(super) fn counter_stacks_valid(stacks: &[CounterStack]) -> bool {
    counter_kinds_admitted(stacks)
        && stacks.windows(2).all(|w| w[0].kind < w[1].kind)
        && stacks.iter().all(|stack| stack.count > Quantity::zero())
}
