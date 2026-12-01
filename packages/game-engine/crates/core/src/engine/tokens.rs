//! Token recipe and copiable-value creation, token identity, and cessation.
//! CR 111.1–4, 111.7–8, 122.6, 603.6a, 614.1 and 707.2.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::{CreatureToken, PredefinedToken, kir::TokenSpec};

// Generic live-object cap. Physical token identities are never reused,
// including after a token ceases; history is retained independently.
pub const TOKEN_CAPACITY: u32 = capacities::TOKEN_CAPACITY;
const TOKEN_ID_START: u32 = 1 << 31;
pub(super) fn quantity_is_zero(n: &Quantity) -> bool {
    *n == Quantity::zero()
}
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
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenIdentity {
    pub source: ObjectId,
    pub spec: TokenTemplate,
    // Generated runtime characteristics, not an admitted source card. Keeping
    // this immutable after cessation preserves keyword/damage lookback facts,
    // including every grouped witness member's base power. Token identities
    // are retained under TOKEN_HISTORY_LIMIT, not reclaimed from a witness's
    // single subject(), so a multi-source trigger needs no new LKI archive.
    pub definition: Definition,
}
// Preserve the ordinary token template on the wire. A spell copy derives
// its complete definition from a previous physical spell, including when
// the target is itself a copy (CR 707.9b/10).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum TokenTemplate {
    Created(CreatureToken),
    Predefined {
        kind: PredefinedToken,
    },
    TokenCopy {
        original: ObjectId,
    },
    SpellCopy {
        original: ObjectId,
        stack_id: StackId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        original_face_down: bool,
    },
}

impl TokenIdentity {
    pub(super) fn is_copy(&self) -> bool {
        matches!(self.spec, TokenTemplate::SpellCopy { .. })
    }
    pub(super) fn is_token(&self, object: &Object) -> bool {
        !self.is_copy() || object.zone == Zone::Battlefield || object.id.incarnation == 2
    }
    fn valid_incarnation(&self, object: &Object) -> bool {
        match (self.is_copy(), object.zone) {
            (false, Zone::Battlefield) | (true, Zone::Stack) => object.id.incarnation == 0,
            (false, Zone::Stack) => false,
            (true, Zone::Battlefield) | (false, _) => object.id.incarnation == 1,
            (true, _) => matches!(object.id.incarnation, 1 | 2),
        }
    }
}

/// CR 111.1: find the one audited recipe of a creation instruction.
pub(super) fn creating_token_recipe(
    instruction: &Instruction,
) -> Option<&mtg_contracts::kir::TokenSpec> {
    use mtg_contracts::kir::{Node, Verb};
    let Instruction::Kernel { node, .. } = instruction;
    let body = match node {
        Node::Optional { node, .. } => node.as_ref(),
        Node::If {
            then,
            otherwise: None,
            ..
        } => then.as_ref(),
        node => node,
    };
    match body {
        Node::Do(Verb::CreateTokens { token, .. }) => Some(token),
        _ => None,
    }
}

// CR 707.2: the immutable definition excludes counters, marked damage,
// temporary characteristics, controller and status.
pub(super) fn token_copy_definition(original: &Definition, id: CardId) -> Definition {
    let mut definition = original.clone();
    definition.oracle_id = format!("token:{}", id.0);
    definition
}

impl RulesTxn {
    /// CR 707.10g, 708.2: double-faced permanent spells keep both printed
    /// faces and the face that was up. A face-down spell supplies only its
    /// anonymous characteristics, which the copy itself has face up.
    pub(super) fn spell_copy_definition(
        &self,
        original: ObjectId,
        original_face_down: bool,
    ) -> Result<(&Definition, CardFace), String> {
        if original_face_down {
            return Ok((face_down::face_down_definition(), CardFace::Front));
        }
        let root = self.definition(original.card)?;
        let selected = self.face_definition(original.card, original.face)?;
        let keeps_faces = matches!(
            root.layout,
            FaceLayout::Transforming | FaceLayout::ModalDoubleFaced
        ) && selected
            .spell
            .as_ref()
            .is_some_and(|spell| spell.resolution == SpellResolution::Permanent);
        Ok(if keeps_faces {
            (root, original.face)
        } else {
            (selected, CardFace::Front)
        })
    }
}

fn token_definition(source: &Definition, id: CardId, token: &CreatureToken) -> Definition {
    let mut d = source.clone();
    d.back_face = None;
    d.layout = FaceLayout::Single;
    d.oracle_id = format!("token:{}", id.0);
    d.name = format!("{} Token", token.subtypes.join(" "));
    d.characteristics = token.characteristics();
    d.intrinsic_zone = None;
    d.spell = None;
    d.alternative_spell = None;
    d.modal_spell = None;
    d.activated.clear();
    d.mana_abilities.clear();
    d.triggered.clear();
    d.static_abilities.clear();
    d.keywords = token.keywords.clone();
    d.capabilities.clear();
    // Provenance names the creating instruction's source. This definition is
    // never exported as source IR, admitted to a catalog, or made castable.
    d
}
impl RulesTxn {
    pub(in crate::engine) fn is_controlled_creature_token(
        &self,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<bool, String> {
        Ok(self.is_battlefield_creature(object)?
            && self.current(object).is_ok_and(|o| {
                o.controller == player
                    && self
                        .state
                        .rules
                        .tokens
                        .get(&object.card)
                        .is_some_and(|t| t.is_token(o))
            }))
    }

    pub fn typed_fault(&self) -> Option<&RuleFault> {
        self.state.rules.typed_fault.as_ref()
    }

    pub(super) fn capacity_error(&mut self, fault: RuleFault) -> String {
        let reason = match fault {
            RuleFault::TriggerIdCapacityExceeded { .. } => "trigger ID resource limit",
            RuleFault::StackIdCapacityExceeded { .. } => "stack ID resource limit",
            RuleFault::HistoryCapacityExceeded { .. } => "history capacity exceeded",
            RuleFault::TokenHistoryCapacityExceeded { .. } => "token history capacity exceeded",
            RuleFault::EventGroupDepthCapacityExceeded { .. } => {
                "event group depth capacity exceeded"
            }
            RuleFault::EffectCapacityExceeded { .. } => "effect capacity exceeded",
            RuleFault::TokenCapacityExceeded { .. } => "token capacity exceeded",
            RuleFault::DamageCapacityExceeded { .. } => "damage capacity exceeded",
            RuleFault::StackCapacityExceeded { .. } => "stack capacity exceeded",
            RuleFault::RestrictedManaBucketCapacityExceeded { .. } => {
                "restricted mana bucket capacity exceeded"
            }
            RuleFault::EventGroupCapacityExceeded { .. } => "event group capacity exceeded",
        };
        self.rules_mut().typed_fault = Some(fault);
        reason.into()
    }
    fn occupied_stack_slots(&self) -> usize {
        self.state
            .rules
            .stack
            .len()
            .saturating_add(self.state.rules.pending_triggers.len())
    }

    pub(super) fn remaining_stack_slots(&self) -> usize {
        self.stack_limit()
            .saturating_sub(self.occupied_stack_slots())
    }

    pub(crate) fn check_stack_capacity(&mut self, additional: usize) -> Result<(), String> {
        let requested = self.occupied_stack_slots().saturating_add(additional);
        if requested > self.stack_limit() {
            return Err(self.capacity_error(RuleFault::StackCapacityExceeded {
                capacity: self.stack_limit(),
                requested,
            }));
        }
        Ok(())
    }
    pub(crate) fn token_capacity(&self) -> u32 {
        capacities::TOKEN_CAPACITY
    }
    pub(crate) fn allocated_capacity_count(&self) -> usize {
        {
            self.state
                .rules
                .objects
                .keys()
                .filter(|id| self.state.rules.tokens.contains_key(id))
                .count()
        }
    }
    pub(crate) fn event_group_limit(&self) -> usize {
        capacities::EVENT_GROUP_LIMIT
    }
    pub(super) fn check_token_capacity(&mut self, requested: u32) -> Result<(), String> {
        let created =
            u32::try_from(self.allocated_capacity_count()).map_err(|_| "token count overflow")?;
        let capacity = self.token_capacity();
        if requested > capacity.saturating_sub(created) {
            return Err(self.capacity_error(RuleFault::TokenCapacityExceeded {
                capacity,
                created,
                requested,
            }));
        }
        if requested as usize
            > capacities::TOKEN_HISTORY_LIMIT.saturating_sub(self.state.rules.tokens.len())
        {
            return Err(
                self.capacity_error(RuleFault::TokenHistoryCapacityExceeded {
                    capacity: capacities::TOKEN_HISTORY_LIMIT,
                    created: self.state.rules.tokens.len(),
                    requested,
                }),
            );
        }
        Ok(())
    }
    pub(super) fn next_token_card(&self) -> Result<CardId, String> {
        let offset =
            u32::try_from(self.state.rules.tokens.len()).map_err(|_| "token identity overflow")?;
        let card = CardId(
            TOKEN_ID_START
                .checked_add(offset)
                .ok_or("token identity overflow")?,
        );
        if self.state.rules.cards.contains_key(&card) {
            return Err("token/card identity collision".into());
        }
        Ok(card)
    }
    pub(super) fn insert_token_definition(
        &mut self,
        card: CardId,
        controller: PlayerId,
        identity: TokenIdentity,
    ) {
        Arc::make_mut(&mut self.rules_mut().cards).insert(
            card,
            Card {
                owner: controller,
                oracle_id: identity.definition.oracle_id.clone(),
            },
        );
        Arc::make_mut(&mut self.rules_mut().tokens).insert(card, identity);
    }

    fn enter_token(
        &mut self,
        (prior, timestamp): (&Self, u64),
        card: CardId,
        controller: PlayerId,
        identity: TokenIdentity,
        tapped: bool,
    ) -> Result<ObjectId, String> {
        let id = ObjectId {
            face: CardFace::Front,
            card,
            incarnation: 0,
        };
        let modifiers = battlefield_entry::EntryModifiers {
            tapped,
            ..Default::default()
        };
        let mut entrant = prior.new_zone_object(
            id,
            controller,
            Zone::Battlefield,
            false,
            Some(timestamp),
            &modifiers,
        );
        let replacements =
            prior.apply_entry_replacements(id, &mut entrant, &modifiers, Some(&identity));
        for placed in self.defer_replacement(replacements)? {
            self.record_quantity(placed);
        }
        self.insert_token_definition(card, controller, identity);
        self.rules_mut().objects.insert(card, entrant);
        Ok(id)
    }
    // CR 111.7, 704.5d/e: a permanent spell copy is still a spell on the
    // stack. Off it, only its resolved battlefield incarnation survives.
    pub(super) fn cessation(&self, object: &Object) -> Option<ProposedEvent> {
        let identity = self.state.rules.tokens.get(&object.id.card)?;
        if matches!(object.zone, Zone::Stack | Zone::Battlefield) {
            return None;
        }
        Some(if identity.is_token(object) {
            ProposedEvent::CeaseToken { object: object.id }
        } else {
            ProposedEvent::CeaseSpellCopy { object: object.id }
        })
    }
    /// CR 111.1–2, 608.2h: an evaluated recipe has one count and one creator.
    /// Zero tokens or an absent creator leaves no creation occurrence.
    pub(super) fn create_evaluated_tokens(
        &mut self,
        controller: PlayerId,
        count: &Quantity,
        token: &TokenSpec,
        tapped: bool,
        cause: BatchCause,
    ) -> Result<Option<EventFacts>, String> {
        if *count <= Quantity::zero() || !self.is_live(controller) {
            return Ok(None);
        }
        let count = count.to_u32().unwrap_or(u32::MAX);
        self.check_token_capacity(count)?;
        let BatchCause::Instruction { source, .. } = cause else {
            return Err("token creation outside an instruction".into());
        };
        self.commit(
            ProposedEvent::CreateTokens {
                controller,
                source,
                count,
                spec: TokenCreationSpec::Recipe {
                    token: Box::new(token.clone()),
                },
                tapped,
            },
            cause,
        )
        .map(Some)
    }

    /// CR 111.1–3, 614.1, 614.16: replace the creation as a whole before
    /// allocating any identities. All entrants read the same prior and share
    /// one timestamp. The creating player owns and controls them.
    pub(super) fn apply_token_creation(
        &mut self,
        controller: PlayerId,
        source: ObjectId,
        count: u32,
        spec: &TokenCreationSpec,
        tapped: bool,
        common: Option<&Self>,
    ) -> Result<EventFacts, String> {
        if !self.is_live(controller) || count == 0 {
            return Err("invalid token creator or count".into());
        }
        let (original, token, predefined) = match spec {
            TokenCreationSpec::Copy { original } => {
                if !self.is_controlled_creature_token(controller, *original)? {
                    return Err("invalid token copy source".into());
                }
                (Some(*original), None, None)
            }
            TokenCreationSpec::Recipe { token } => match token.as_ref() {
                TokenSpec::Creature { spec } => {
                    spec.validate()?;
                    (None, Some(Box::new(spec.clone())), None)
                }
                TokenSpec::Predefined { kind } => (None, None, Some(*kind)),
            },
        };
        let timestamp = self.allocate_timestamp(common)?;
        let local;
        let prior = match common {
            Some(prior) => prior,
            None => {
                local = self.fork();
                &local
            }
        };
        let placed = prior.replace_quantity(
            replacement::QuantityMember::Tokens { controller },
            &Quantity::from(i64::from(count)),
            true,
        );
        let placed = self.defer_replacement(placed)?;
        let total = placed.amount.to_u32().unwrap_or(u32::MAX);
        self.check_token_capacity(total)?;
        self.record_quantity(placed);

        let base = self
            .copiable_definition(original.unwrap_or(source))?
            .clone();
        let mut objects = Vec::new();
        for _ in 0..total {
            let card = self.next_token_card()?;
            let (spec, definition) = match spec {
                TokenCreationSpec::Copy { original } => (
                    TokenTemplate::TokenCopy {
                        original: *original,
                    },
                    token_copy_definition(&base, card),
                ),
                TokenCreationSpec::Recipe { token } => match token.as_ref() {
                    TokenSpec::Creature { spec } => (
                        TokenTemplate::Created(spec.clone()),
                        token_definition(&base, card, spec),
                    ),
                    TokenSpec::Predefined { kind } => (
                        TokenTemplate::Predefined { kind: *kind },
                        predefined_token_templates::definition(&base, card, *kind),
                    ),
                },
            };
            objects.push(self.enter_token(
                (prior, timestamp),
                card,
                controller,
                TokenIdentity {
                    source,
                    spec,
                    definition,
                },
                tapped,
            )?);
        }
        Ok(EventFacts {
            creation: Some(TokenCreation {
                objects,
                controller,
                original,
                token,
                predefined,
                attacking: vec![],
            }),
            ..Default::default()
        })
    }

    pub(super) fn apply_token_cessation(
        &mut self,
        object: ObjectId,
        event: &ProposedEvent,
    ) -> Result<EventFacts, String> {
        if self.cessation(self.current(object)?).as_ref() != Some(event) {
            return Err("invalid token cessation".into());
        }
        self.retain_source_lki(object)?;
        self.rules_mut().objects.remove(&object.card);
        for library in self.rules_mut().libraries.values_mut() {
            library.retain(|c| *c != object.card);
        }
        Ok(EventFacts {
            object: Some(object),
            ..Default::default()
        })
    }
    pub(crate) fn validate_tokens_state(&self) -> Result<(), String> {
        if self.allocated_capacity_count() > self.token_capacity() as usize
            || self.state.rules.tokens.len() > capacities::TOKEN_HISTORY_LIMIT
        {
            return Err("snapshot token capacity invariant".into());
        }
        for (i, (id, t)) in self.state.rules.tokens.iter().enumerate() {
            if Some(id.0)
                != u32::try_from(i)
                    .ok()
                    .and_then(|i| TOKEN_ID_START.checked_add(i))
                || self.prepared.config.cards.iter().any(|c| c.id == *id)
                || self.state.rules.commanders.history(*id).is_some()
            {
                return Err("snapshot token physical identity invariant".into());
            }
            fn creates(p: &SpellProgram, spec: &CreatureToken) -> bool {
                p.instructions.iter().any(|instruction| {
                    matches!(creating_token_recipe(instruction),
                        Some(mtg_contracts::kir::TokenSpec::Creature { spec: token }) if token == spec)
                })
            }
            let expected_for = |source: &Definition| -> Result<Definition, String> {
                Ok(match &t.spec {
                    TokenTemplate::Created(spec) => {
                        spec.validate()?;
                        // CR 111.1: any of the source's spell, activated or
                        // triggered programs may be the creating recipe.
                        if !source.spell_programs().any(|p| creates(p, spec))
                            && !source
                                .triggered
                                .iter()
                                .flat_map(|a| a.programs())
                                .any(|p| creates(p, spec))
                            && !source
                                .activated
                                .iter()
                                .flat_map(|a| a.programs())
                                .any(|p| creates(p, spec))
                            && !self.resolution_trigger_created_token(t.source, &t.spec)?
                        {
                            return Err("snapshot token differs from creating instruction".into());
                        }
                        token_definition(source, *id, spec)
                    }
                    TokenTemplate::Predefined { kind } => {
                        if !predefined_token_templates::can_create(source, *kind)
                            && !self.resolution_trigger_created_token(t.source, &t.spec)?
                        {
                            return Err(
                                "snapshot predefined token differs from creating instruction"
                                    .into(),
                            );
                        }
                        predefined_token_templates::definition(source, *id, *kind)
                    }
                    TokenTemplate::TokenCopy { original } => {
                        let prior = self
                            .state
                            .rules
                            .tokens
                            .get(&original.card)
                            .ok_or("snapshot copied token has no original")?;
                        if original.card.0 >= id.0
                            || original.face != CardFace::Front
                            || original.incarnation != u32::from(prior.is_copy())
                            || !self.historical_creature_possible(&prior.definition.characteristics)
                            || self.state.rules.tokens.contains_key(&t.source.card)
                                && t.source.card.0 >= id.0
                            || !source
                                .spell_programs()
                                .chain(
                                    source
                                        .triggered
                                        .iter()
                                        .flat_map(|ability| ability.programs()),
                                )
                                .chain(
                                    source
                                        .activated
                                        .iter()
                                        .flat_map(|ability| ability.programs()),
                                )
                                .any(|program| {
                                    program.instructions.iter().any(|i| {
                                        matches!(
                                            i,
                                            Instruction::Kernel {
                                                node: mtg_contracts::kir::Node::ChooseSubjects {
                                                    action: mtg_contracts::kir::SubjectChoiceAction::CopyToken,
                                                    ..
                                                },
                                                ..
                                            }
                                        )
                                    })
                                })
                        {
                            return Err("snapshot token copy provenance invariant".into());
                        }
                        token_copy_definition(&prior.definition, *id)
                    }
                    TokenTemplate::SpellCopy {
                        original,
                        stack_id,
                        original_face_down,
                    } => {
                        if *original != t.source
                            || original.card >= *id
                            || stack_id.0 >= self.state.rules.next_stack_id
                            || (*original_face_down
                                && (original.face != CardFace::Front
                                    || self.state.rules.tokens.contains_key(&original.card)
                                    || self.definition(original.card)?.face_down.is_none()))
                            || self.current(*original).is_ok_and(|object| {
                                object.zone == Zone::Stack
                                    && object.face_down != *original_face_down
                            })
                            || self.state.rules.history.records.iter().any(|row| {
                                matches!(&row.fact, history_query::HistoryFact::Cast { cast }
                                    if cast.spell.object == Some(*original)
                                        && cast.spell.face_down != *original_face_down)
                            })
                        {
                            return Err("snapshot spell copy provenance invariant".into());
                        }
                        let (definition, face) =
                            self.spell_copy_definition(*original, *original_face_down)?;
                        if self.state.rules.objects.get(id).is_some_and(|object| {
                            object.zone == Zone::Stack
                                && (object.id.face != face
                                    || object.face_down
                                    || !self.state.rules.stack.iter().any(|entry| {
                                        entry.source == Some(object.id) && entry.id == *stack_id
                                    }))
                        }) {
                            return Err("snapshot spell copy stack appearance invariant".into());
                        }
                        token_copy_definition(definition, *id)
                    }
                })
            };
            // CR 712.18: a transforming creator may have turned over since it
            // created the token; either face's program may be its recipe.
            let creator = self.definition(t.source.card)?;
            let faces: Vec<&Definition> = if creator.transforms() {
                [CardFace::Front, CardFace::Back]
                    .into_iter()
                    .filter_map(|face| creator.face(face))
                    .collect()
            } else {
                vec![self.copiable_definition(t.source)?]
            };
            let mut expected = Err(String::from("snapshot token has no creating face"));
            for source in faces {
                expected = expected_for(source);
                if expected.as_ref().is_ok_and(|e| *e == t.definition) {
                    break;
                }
            }
            let expected = expected?;
            if t.definition != expected
                || self
                    .state
                    .rules
                    .cards
                    .get(id)
                    .is_none_or(|c| c.owner.0 >= 4 || c.oracle_id != t.definition.oracle_id)
            {
                return Err("snapshot token characteristic identity invariant".into());
            }
        }
        for (id, o) in &self.state.rules.objects {
            // CR 122.1a, 122.2: counters remain on a permanent after a
            // layer-4 animation ends. Replay proves the original placement.
            if o.plus_one_counters.is_negative()
                || (o.plus_one_counters > Quantity::zero()
                    && (o.zone != Zone::Battlefield || !self.object_creature_possible(o.id)?))
            {
                return Err("snapshot counter invariant".into());
            }
            // CR 122.1, 122.2: other kinds are positive, in kind order, and
            // exist only on the battlefield; P/T counters need a creature.
            if !counter_kinds_admitted(&o.counters) {
                return Err("snapshot counter kind admission".into());
            }
            if !counter_stacks_valid(&o.counters)
                || o.counters.iter().any(|stack| {
                    o.zone != Zone::Battlefield
                        || !self.state.rules.timestamps.contains(stack.timestamp)
                })
                || (o
                    .counters
                    .iter()
                    .any(|stack| stack.kind == mtg_contracts::kir::CounterKind::MinusOneMinusOne)
                    && !self.historical_creature_possible(
                        &self.copiable_definition(o.id)?.characteristics,
                    ))
            {
                return Err("snapshot counter invariant".into());
            }
            if self.state.rules.tokens.contains_key(&id)
                && (o.id.card != id
                    || o.controller.0 >= 4
                    || o.default_controller.0 >= 4
                    || !self.is_live(o.controller)
                    || !self.is_live(self.state.rules.cards[&id].owner)
                    || !self.state.rules.tokens[&id].valid_incarnation(o)
                    || (o.zone != Zone::Battlefield
                        && (o.tapped || o.attack_ready || o.deathtouch_damage)))
            {
                return Err("snapshot token object invariant".into());
            }
        }
        if let Some(fault) = self.typed_fault() {
            let expected = match fault {
                RuleFault::TriggerIdCapacityExceeded { next, additional }
                    if *next >= self.state.rules.next_trigger_id
                        && next.checked_add(*additional).is_none() =>
                {
                    "trigger ID resource limit"
                }
                RuleFault::StackIdCapacityExceeded { next, additional }
                    if *next >= self.state.rules.next_stack_id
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
                    && *created == self.state.rules.tokens.len()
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
                } if *capacity == self.effect_limit() && *requested > *capacity => {
                    "effect capacity exceeded"
                }
                RuleFault::TokenCapacityExceeded {
                    capacity,
                    created,
                    requested,
                } if *capacity == self.token_capacity()
                    && *created == self.allocated_capacity_count() as u32
                    && *requested > capacity - created =>
                {
                    "token capacity exceeded"
                }
                RuleFault::DamageCapacityExceeded {
                    capacity,
                    requested,
                } if *capacity == self.damage_limit() && *requested > *capacity => {
                    "damage capacity exceeded"
                }
                RuleFault::StackCapacityExceeded {
                    capacity,
                    requested,
                } if *capacity == self.stack_limit() && *requested > *capacity => {
                    "stack capacity exceeded"
                }
                RuleFault::EventGroupCapacityExceeded {
                    capacity,
                    requested,
                } if *capacity == self.event_group_limit() && *requested > *capacity => {
                    "event group capacity exceeded"
                }
                _ => return Err("snapshot typed capacity fault invariant".into()),
            };
            if !matches!(&self.state.rules.frame,Frame::Fault {reason} if reason==expected) {
                return Err("snapshot typed fault frame invariant".into());
            }
        }
        Ok(())
    }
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
