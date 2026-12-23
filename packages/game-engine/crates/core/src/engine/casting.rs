use super::*;
use mtg_contracts::kir::{
    PermissionCost, PermissionMana, PermissionRider, PlayAction, PlayZone, Pred, Scope, SetExpr,
    StaticRule, TurnUseLimit,
};
use proposals::Prices;

/// CR 716.3d, 702.143a, 702.170d, 702.185a: a rule's permission to play an exiled card, stored
/// on that exact exile object, so leaving exile ends it (CR 400.7). What it
/// allows is `action`; with `after_turn`, only on a later turn. The cost of
/// a cast under it is the definition's for `designation`, or else the mana
/// cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExilePermission {
    pub player: PlayerId,
    pub designation: ExileDesignation,
    pub action: PlayAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_turn: Option<u64>,
}

/// Identity of the permission used for a cast (CR 601.2a).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PlayPermissionId {
    Resolved(EffectId),
    /// CAP-73 1b: the source and the values key its permission was read
    /// under when the cast was proposed (CR 601.2a, 611.3a). The key is a
    /// record of the cast, fixed at proposal and never refreshed.
    Static {
        source: ObjectId,
        key: copiable_identity::ValuesKey,
        /// The ability's place on that face: it may have several.
        ability: u32,
        // CR 601.2e-g: paying for the spell may sacrifice the grantor.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection: Option<EntrySelection>,
    },
    /// CR 716.3d, 702.143a: the rule that exiled this card so; see
    /// [`ExilePermission`].
    Exile(ExileDesignation),
    /// CR 723.3c: cast the prepared permanent's copy from exile.
    Prepare,
    /// CR 608.2g: the resolving instruction of this stack entry.
    Resolution(StackId),
}

impl ExilePermission {
    /// Whether an exiled card carries `designation`.
    pub(super) fn has(grant: Option<Self>, designation: ExileDesignation) -> bool {
        grant.is_some_and(|grant| grant.designation == designation)
    }
}

impl PlayPermissionId {
    /// CR 108.3, 611.2a, 716.3d: a resolved effect and an exiled card's own
    /// permission name exact cards and their player, whoever owns the cards.
    pub(super) fn names_exiled_cards(&self) -> bool {
        matches!(self, Self::Resolved(_) | Self::Exile(_))
    }
}

enum PlayScope<'a> {
    Exact(&'a [ObjectId]),
    Filter(&'a Pred),
    /// Exact cards, each cast only as a spell the filter admits: the chosen
    /// face's characteristics decide (CR 601.3e, 709.3a, 716.3a), as in
    /// cascade's and discover's "if the resulting spell's mana value"
    /// (CR 702.85a, 701.57a).
    ExactSpell(&'a [ObjectId], &'a Pred),
    /// A static rule's scope, read on the spell as it would be cast like
    /// every spell rule's (CR 601.2f, 601.3e).
    Rule(&'a Pred),
}

/// Where a permission's cards are (CR 400.1). A resolving instruction names
/// its exact cards wherever it found them (CR 608.2g): the caster's own
/// hidden or graveyard cards, or exiled cards of any owner (CR 108.3).
#[derive(Clone, Copy)]
enum PlayOrigin {
    Zone(PlayZone),
    Instruction,
}

struct PlayPermission<'a> {
    id: PlayPermissionId,
    origin: PlayOrigin,
    action: PlayAction,
    scope: PlayScope<'a>,
    use_limit: Option<TurnUseLimit>,
    /// CR 702.143a: the permission applies only after this turn.
    after_turn: Option<u64>,
    /// CR 702.170d: only during its player's main phase while the stack is
    /// empty, whatever the card's own timing.
    main_phase: bool,
}

/// The words of a cast offer.
pub(super) struct CastOfferRoute<'a> {
    /// The word for the option, or the grant, that opens the zone.
    pub keyword: Option<CastKeyword>,
    /// CR 702.127a.
    pub aftermath: bool,
    pub terms: std::borrow::Cow<'a, [CostTerm]>,
}

/// A permission that opens a card's zone, with the object a player names when
/// more than one does.
pub(super) struct GrantRoute {
    pub source: Option<ObjectId>,
    pub id: PlayPermissionId,
}

#[derive(Clone)]
pub(super) struct SpellAnnouncement {
    pub player: PlayerId,
    pub original_object: ObjectId,
    pub cast_from: Zone,
    pub face: CardFace,
    /// CR 702.37c: cast face down using its morph ability.
    pub face_down: bool,
    pub play_permission: Option<PlayPermissionId>,
    /// CR 601.3b: only [`proposals::timed_option`] allows it now.
    pub late: bool,
    /// [`cast::CastFacts::as_printed`].
    pub as_printed: bool,
}

impl SpellAnnouncement {
    /// The card with the face it is cast as.
    pub(super) fn source(&self) -> ObjectId {
        ObjectId {
            face: self.face,
            ..self.original_object
        }
    }
}

/// How an announcement made during a resolution ended (CR 608.2g).
pub(super) enum ResolutionCastEnd {
    Cast(StackId),
    /// CR 734.1: the card is back where it was and can be chosen again.
    Reversed(ObjectId),
    /// CR 800.4a: the spell left the game with its owner.
    Departed,
}

/// CR 608.2g: a spell an effect casts while `owner` resolves. It returns to
/// the suspended resolution at `resume`; no player receives priority.
pub(super) struct ResolutionCast {
    pub owner: StackId,
    pub resume: FrameLink,
    pub cost: PlayCost,
    pub graveyard_exile: bool,
}

impl RulesTxn {
    /// CR 601.2a-b, 708.4: the copiable values of the spell or permanent a
    /// proposal would put on the stack or battlefield: its chosen face, or
    /// the face-down characteristics. A proposal names its card and face;
    /// it never answers from an incarnation that has left.
    #[inline]
    pub(super) fn proposal_definition(
        &self,
        object: ObjectId,
        face_down: bool,
    ) -> Result<&Definition, String> {
        proposal_definition(self, object, face_down)
    }

    #[inline]
    pub(super) fn announcement_mana_frame(&mut self, cast: Casting) -> Result<Frame, String> {
        announcement_mana_frame(self, cast)
    }

    /// CR 608.2g, 601.2a: whether the instruction resolving as `owner` may
    /// have `player` cast this exact card now, one of the cards it named
    /// (`scope`). The instruction is the permission, so timing does not
    /// apply (CR 608.2g); prohibitions, a castable spell face, legal targets
    /// and a legal mode selection still do (CR 601.2c, 700.2). A filtered
    /// instruction tests the face being cast (CR 601.3e).
    #[inline]
    pub(super) fn resolution_spell_announcement(
        &self,
        player: PlayerId,
        arg1: (ObjectId, CardFace),
        owner: StackId,
        scope: &[ObjectId],
        spell: Option<&Pred>,
    ) -> Result<Option<SpellAnnouncement>, String> {
        resolution_spell_announcement(self, player, arg1, owner, scope, spell)
    }

    /// CR 608.2g: begin casting `object` during the resolution of `owner`.
    #[inline]
    pub(super) fn announce_resolution_spell(
        &mut self,
        player: PlayerId,
        arg1: (ObjectId, CardFace),
        spell: Option<&Pred>,
        resolution: ResolutionCast,
    ) -> Result<(), String> {
        announce_resolution_spell(self, player, arg1, spell, resolution)
    }

    // CR 601.2a-i: one proposal constructor owns the move, fresh stack identity
    // and unfinished payment marker. No cast occurrence is emitted here.
    #[inline]
    pub(super) fn begin_spell_announcement(
        &mut self,
        announcement: SpellAnnouncement,
        resolution: Option<ResolutionCast>,
    ) -> Result<(), String> {
        begin_spell_announcement(self, announcement, resolution)
    }

    // All supported spells share modes/X/target routing. This selects a stage,
    // never grants a casting permission or changes a target filter's meaning.
    #[inline]
    pub(super) fn spell_announcement_frame(&mut self, cast: Casting) -> Result<Frame, String> {
        spell_announcement_frame(self, cast)
    }

    #[inline]
    fn play_origin(zone: PlayZone, player: PlayerId) -> Zone {
        play_origin(zone, player)
    }

    /// CR 611.2c, 400.7: exact scopes name the original incarnation;
    /// filters read the characteristics of the proposed face (CR 712.8c).
    #[inline]
    fn play_permission_matches(
        &self,
        permission: &PlayPermission,
        player: PlayerId,
        object: &Object,
        face: CardFace,
        land: bool,
    ) -> Result<bool, String> {
        play_permission_matches(self, permission, player, object, face, land)
    }

    #[inline]
    fn resolved_permission(effect: &ResolvedEffect) -> Option<PlayPermission<'_>> {
        resolved_permission(effect)
    }

    #[inline]
    fn static_play_permission<'a>(
        id: &'a PlayPermissionId,
        rule: &'a StaticRule,
    ) -> Option<PlayPermission<'a>> {
        static_play_permission(id, rule)
    }

    #[inline]
    fn exile_permission(object: &Object, grant: ExilePermission) -> PlayPermission<'_> {
        exile_permission(object, grant)
    }

    #[inline]
    pub(super) fn play_permissions(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
        land: bool,
    ) -> Result<Vec<(PlayPermissionId, Option<TurnUseLimit>)>, String> {
        play_permissions(self, player, object, face, land)
    }

    #[inline]
    pub(super) fn permission_cost(&self, permission: &PlayPermissionId) -> Option<&PermissionCost> {
        permission_cost(self, permission)
    }

    #[inline]
    pub(super) fn permission_spend(
        &self,
        permission: Option<&PlayPermissionId>,
    ) -> Option<mtg_contracts::kir::SpendAs> {
        permission_spend(self, permission)
    }

    #[inline]
    pub(super) fn permission_riders(&self, permission: &PlayPermissionId) -> &[PermissionRider] {
        permission_riders(self, permission)
    }

    #[inline]
    pub(super) fn route_terms<'d>(
        &'d self,
        definition: &'d Definition,
        from: Zone,
        permission: Option<&PlayPermissionId>,
    ) -> std::borrow::Cow<'d, [CostTerm]> {
        route_terms(self, definition, from, permission)
    }

    #[inline]
    pub(super) fn may_play_land_with_permission(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
    ) -> Result<bool, String> {
        may_play_land_with_permission(self, player, object, face)
    }

    #[inline]
    pub(super) fn valid_play_scope(
        &self,
        what: &SetExpr,
        player: PlayerId,
        kind: &ResolvedEffectKind,
        printed_cost: Option<&PermissionCost>,
        printed_spend: Option<mtg_contracts::kir::SpendAs>,
        live: bool,
    ) -> bool {
        valid_play_scope(self, what, player, kind, printed_cost, printed_spend, live)
    }

    /// CR 400.7, 601.2a: validate the authority that named the card's
    /// pre-announcement object. Replay authenticates conditions at the cast.
    #[inline]
    pub(super) fn valid_stack_play_permission(
        &self,
        entry: &StackInstance,
    ) -> Result<bool, String> {
        valid_stack_play_permission(self, entry)
    }

    /// CR 716.3b: the spell is on the stack as an Adventure.
    /// A copy is never a card and is not exiled (CR 707.10, 716.3c-d).
    #[inline]
    pub(super) fn cast_as_adventure(&self, entry: &StackInstance) -> Result<bool, String> {
        cast_as_adventure(self, entry)
    }

    /// CR 702.34a, 702.133a, 702.127a: flashback and jump-start require
    /// their own route. Aftermath applies to every graveyard cast.
    #[inline]
    pub(super) fn printed_departure(&self, entry: &StackInstance) -> StackDeparture {
        printed_departure(self, entry)
    }

    /// CR 800.4a, 702.61a: casting prohibitions apply to every permission.
    #[inline]
    pub(crate) fn validate_cast_permission(&self, player: PlayerId) -> Result<(), String> {
        validate_cast_permission(self, player)
    }

    #[inline]
    pub(crate) fn validate_mana_activation(
        &self,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<(), String> {
        validate_mana_activation(self, player, object)
    }

    // CR 601.2g / 605.3a-b: intrinsic mana abilities resolve immediately,
    // including in the casting mana window. No player receives priority here.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn activate_selected_intrinsic_mana(
        &mut self,
        input: &AcceptedInput,
        object: ObjectId,
        color: Color,
        resume: Frame,
    ) -> Result<(), String> {
        activate_selected_intrinsic_mana(self, input, object, color, resume)
    }

    // CR 734.1-2: undo only this attempted cast. Legal mana abilities may be
    // kept; this bounded profile offers keep-all or undo-all. External player
    // departures and mana floated before the attempt cannot be reversed.
    #[inline]
    pub(super) fn reverse_cast(
        &mut self,
        cast: Casting,
        reason: &str,
        undo_mana: bool,
    ) -> Result<(), String> {
        reverse_cast(self, cast, reason, undo_mana)
    }
}

fn announcement_mana_frame(txn: &mut RulesTxn, cast: Casting) -> Result<Frame, String> {
    txn.lock_spell_cost()?;
    Ok(Frame::Mana { cast })
}
/// CR 601.3, 702.62c: permission to start casting precedes the
/// proposal's targets, mode choices and payment (CR 601.2b-h). When a player
/// may cast it themselves is for [`in_time`].
pub(super) fn begin_cast_values<'a>(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    (face, face_down): (CardFace, bool),
    definition: &'a Definition,
) -> Result<std::borrow::Cow<'a, Characteristics>, RuleError> {
    definition.spell.as_ref().ok_or("missing cast program")?;
    let printed = &definition.characteristics;
    let values = proposal_values(txn, object, face, face_down, player, printed)?;
    if txn.cast_prohibited(player, &values)? {
        return Err(RuleError::illegal(
            "a rule says this player can't cast this spell",
        ));
    }
    if !play_window::allows_cast(txn, player, &values, definition)? {
        return Err(RuleError::illegal("this spell can't be cast now"));
    }
    Ok(values)
}

/// Whether a proposal is legal; an error of any other kind passes through.
pub(super) fn lawful<T>(proposal: Result<T, RuleError>) -> Result<bool, RuleError> {
    match proposal {
        Ok(_) => Ok(true),
        Err(RuleError::Illegal(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

pub(super) const OUT_OF_TIME: &str =
    "main-phase spell casting requires active-player main-phase priority and empty stack";

/// CR 117.1a, 601.3b, 702.8a: whether the rules let `player` begin to cast
/// this spell now, apart from what an option of its own allows.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn in_time(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    (face, face_down): (CardFace, bool),
    definition: &Definition,
) -> Result<bool, String> {
    let program = definition.spell.as_ref().ok_or("missing cast program")?;
    Ok(program.timing != SpellTiming::MainPhase
        || txn.main_phase_action(player)
        || txn.has_flash_permission(object, face, face_down, player)?)
}

/// CR 702.187b: whether the card's own option to cast it from the graveyard
/// is open to `player` now.
pub(super) fn opens_graveyard(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    definition: &Definition,
) -> Result<bool, String> {
    let when = definition
        .opening(CastZone::Graveyard)
        .and_then(|(_, option)| option.when.as_ref());
    let context = condition::CondCtx::Activation {
        player,
        source: Some(object),
        spell: None,
    };
    Ok(definition.can_cast_from_graveyard()
        && when.map_or(Ok(true), |when| txn.evaluate_condition(&context, when))?)
}

/// CR 702.127a, 709.3a: the chosen half's prohibition applies under
/// every permission, including a cast during resolution (CR 608.2g).
/// CR 702.102a: a split card is cast fused only from its owner's hand.
pub(super) fn allows_cast_origin(face: CardFace, definition: &Definition, from: Zone) -> bool {
    let fused_origin = match face {
        CardFace::Front | CardFace::Back => true,
        CardFace::Fused => matches!(from, Zone::Hand { .. }),
    };
    fused_origin && (!definition.only_from_graveyard || matches!(from, Zone::Graveyard { .. }))
}

/// CR 601.2f, 601.3e: `object` cast by `player` as `face`, read with the
/// values it would have on the stack, which a cast prohibition and the
/// proposal checks see.
pub(super) fn proposal_values<'a>(
    txn: &RulesTxn,
    object: &Object,
    face: CardFace,
    face_down: bool,
    player: PlayerId,
    printed: &'a Characteristics,
) -> Result<std::borrow::Cow<'a, Characteristics>, String> {
    let spell = Object {
        entry_selection: None,
        completion_costs: None,
        id: ObjectId { face, ..object.id },
        controller: player,
        face_down: FaceDown::cast(txn, object.id.card, face_down)?,
        ..object.clone()
    };
    txn.proposal_characteristics(&spell, printed)
}

/// CR 601.2b: what a cast offer calls the route it takes.
pub(super) fn cast_offer_route<'a>(
    txn: &'a RulesTxn,
    cast: &SpellAnnouncement,
) -> Result<CastOfferRoute<'a>, String> {
    let (source, from) = (cast.source(), cast.cast_from);
    let definition = txn.proposal_definition(source, cast.face_down)?;
    let permission = cast.play_permission.as_ref();
    let in_graveyard = matches!(from, Zone::Graveyard { .. });
    let permission_cost = permission.and_then(|id| txn.permission_cost(id));
    let granted = permission_cost.is_some() || in_graveyard && permission.is_some();
    let aftermath = !granted && in_graveyard && definition.only_from_graveyard;
    let keyword = if granted {
        // CR 702.34a: a permission that exiles the spell is flashback.
        permission_cost
            .is_some_and(|cost| cost.exile_on_leave)
            .then_some(CastKeyword::Flashback)
    } else if aftermath {
        None
    } else {
        let opened = costs::opening_option(txn, source.card, definition, from, permission)?;
        costs::opened_or_transformed(txn, source, from, opened)?
            .and_then(|(_, (_, option))| option.keyword)
    };
    Ok(CastOfferRoute {
        keyword,
        aftermath,
        terms: txn.route_terms(definition, from, permission),
    })
}
fn resolution_spell_announcement(
    txn: &RulesTxn,
    player: PlayerId,
    (object, face): (ObjectId, CardFace),
    owner: StackId,
    scope: &[ObjectId],
    spell: Option<&Pred>,
) -> Result<Option<SpellAnnouncement>, String> {
    let Ok(current) = txn.current(object) else {
        return Ok(None);
    };
    let permission = PlayPermission {
        id: PlayPermissionId::Resolution(owner),
        origin: PlayOrigin::Instruction,
        action: PlayAction::Cast,
        scope: spell.map_or(PlayScope::Exact(scope), |spell| {
            PlayScope::ExactSpell(scope, spell)
        }),
        use_limit: None,
        after_turn: None,
        main_phase: false,
    };
    let root = txn.card_definition(object.card)?;
    // CR 709.3, 712.8b, 716.3: the caster chooses a split half, a modal
    // face or the Adventure. A transforming card is cast front face up
    // unless a rule casts it transformed (CR 712.8, 712.8a).
    // CR 702.102a: a fused split card too, only from the caster's hand.
    let castable = match face {
        CardFace::Front => true,
        CardFace::Back => {
            matches!(
                root.layout,
                FaceLayout::ModalDoubleFaced | FaceLayout::Adventurer | FaceLayout::Split
            ) && root.back_face.is_some()
        }
        CardFace::Fused => root.fused.is_some() && current.zone == (Zone::Hand { owner: player }),
    };
    if !castable
        || txn.validate_cast_permission(player).is_err()
        || current.face_down.is_some()
        || !txn.play_permission_matches(&permission, player, current, face, false)?
    {
        return Ok(None);
    }
    let definition = root.face(face).ok_or("missing cast face")?;
    if !allows_cast_origin(face, definition, current.zone) {
        return Ok(None);
    }
    if definition.spell.is_none() {
        return Ok(None);
    }
    // CR 702.103d: the same permission read for the Aura it could be instead.
    let as_printed = match attachments::as_bestowed(current, definition) {
        Some(aura) => {
            let admitted = txn.play_permission_matches(&permission, player, &aura, face, false)?;
            !admitted
                || !lawful(begin_cast_values(
                    txn,
                    player,
                    &aura,
                    (face, false),
                    definition,
                ))?
        }
        None => false,
    };
    let cast = SpellAnnouncement {
        player,
        original_object: current.id,
        cast_from: current.zone,
        face,
        face_down: false,
        play_permission: Some(permission.id),
        late: false,
        as_printed,
    };
    // CR 101.2, 608.2g, 702.85a: a cast an instruction permits is still
    // one a rule can prohibit; the card stays where it is.
    let legal = begin_cast_values(txn, player, current, (face, false), definition)
        .and_then(|values| proposals::legal_prices(txn, &cast, definition, &values, Prices::Own));
    match legal {
        Ok(_) => Ok(Some(cast)),
        Err(RuleError::Illegal(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}
fn announce_resolution_spell(
    txn: &mut RulesTxn,
    player: PlayerId,
    (object, face): (ObjectId, CardFace),
    spell: Option<&Pred>,
    resolution: ResolutionCast,
) -> Result<(), String> {
    let announcement = txn
        .resolution_spell_announcement(
            player,
            (object, face),
            resolution.owner,
            std::slice::from_ref(&object),
            spell,
        )?
        .ok_or("resolution cast is not offered")?;
    txn.begin_spell_announcement(announcement, Some(resolution))
}
fn begin_spell_announcement(
    txn: &mut RulesTxn,
    announcement: SpellAnnouncement,
    resolution: Option<ResolutionCast>,
) -> Result<(), String> {
    let play_cost = resolution
        .as_ref()
        .map_or(PlayCost::Printed, |r| r.cost.clone());
    let SpellAnnouncement {
        player,
        original_object,
        cast_from,
        face,
        face_down,
        play_permission,
        late,
        as_printed,
    } = announcement;
    let card = original_object.card;
    txn.check_stack_capacity(1)?;
    // CR 702.37c, 708.4: a face-down spell's cost is priced from its
    // face-down characteristics once it is on the stack.
    let price = |txn: &RulesTxn, source| {
        let permission = play_permission.as_ref();
        let announced = Default::default();
        costs::price_cast(
            txn, source, player, cast_from, permission, &play_cost, &announced,
        )
    };
    let printed_cost = if face_down {
        None
    } else {
        let source = ObjectId {
            face,
            ..original_object
        };
        Some(price(txn, source)?)
    };
    let id = StackId(txn.state.rules.next_stack_id);
    txn.rules_mut().next_stack_id = txn
        .state
        .rules
        .next_stack_id
        .checked_add(1)
        .ok_or("stack ID resource limit")?;
    txn.record_event(Event::SpellProposed { card, stack_id: id })?;
    let known_before = txn.known_hand_count(original_object.card);
    let look_tops = txn.look_tops(None)?;
    let pile_slot = match cast_from {
        Zone::Graveyard { owner } => Some(
            txn.graveyard(owner)
                .iter()
                .position(|id| *id == original_object)
                .ok_or("missing graveyard cast source")?,
        ),
        Zone::Library { owner } => Some(
            txn.state.rules.libraries[&owner]
                .iter()
                .position(|card| *card == original_object.card)
                .ok_or("missing library cast source")?,
        ),
        _ => None,
    };
    let before = cast_from::CastFrom::capture(txn, original_object)?;
    let source = txn
        .move_object_for(
            original_object,
            Zone::Stack,
            BatchCause::Casting {
                stack_id: id,
                player,
                source: original_object,
                face,
                face_down,
            },
        )?
        .successor;
    let (base, total) = match printed_cost {
        Some(cost) => cost,
        None => price(txn, source)?,
    };
    // CR 400.2, 708.4: a face-down departure could have been any hand
    // card, so it consumed one copy of every known identity; a reversal
    // restores none of them rather than naming this card.
    let revealed_hand_consumed =
        !face_down && txn.known_hand_count(original_object.card) < known_before;
    let effect_source_handles = txn.capture_trigger_source_handles(source)?;
    let source_facts = txn.object_before(source)?;
    spend_next_spell_rules(txn, id, player, cast_from, &source_facts);
    let mut entry = StackInstance {
        payment: cast::Payment::owed(total),
        cast: Some(cast::CastFacts {
            late,
            as_printed,
            ..cast::CastFacts::new(cast_from, play_permission, base)
        }),
        effect_source_handles,
        source_facts: Some(source_facts),
        ..StackInstance::ability(id, player, Some(source), StackKind::Spell)
    };
    entry.departure = txn.printed_departure(&entry);
    if entry.departure == StackDeparture::Unchanged
        && (resolution.as_ref().is_some_and(|r| r.graveyard_exile) || exiles_instead(txn, &entry))
    {
        entry.departure = StackDeparture::ExileInsteadOfGraveyard;
    }
    txn.rules_mut().stack.push(entry);
    if let Some(events) = &mut txn.table_events {
        events.push(publish::table_events::Beat::Push(id));
    }
    // CR 608.2g: the new spell is topmost, above the resolving owner.
    if let Some(resolution) = &resolution {
        let rules = txn.rules_mut();
        rules
            .stack
            .iter_mut()
            .chain(rules.cold.detached.values_mut())
            .find(|entry| entry.id == resolution.owner)
            .ok_or("missing resolving cast owner")?
            .cast_children
            .push(id);
    }
    // CR 601.2a-b: the spell is on the stack; its printed alternative
    // condition is read now, once.
    txn.record_alternative_condition()?;
    let cast = Casting {
        look_tops,
        picks: vec![],
        origin: AnnouncementOrigin::Spell,
        spending: None,
        delve: None,
        tap_payment: None,
        spending_restricted: vec![],
        stack_id: id,
        original_object,
        pile_slot,
        before,
        prior_passes: txn.state.rules.passes.to_vec(),
        mana_activations: vec![],
        undo_mana: false,
        revealed_hand_consumed,
        resume: resolution.map(|r| r.resume),
    };
    txn.rules_mut().frame = txn.spell_announcement_frame(cast)?;
    txn.rules_mut().passes.clear();
    Ok(())
}
fn spell_announcement_frame(txn: &mut RulesTxn, cast: Casting) -> Result<Frame, String> {
    let stack = txn.top()?;
    if stack.id != cast.stack_id || !stack.kind.is_spell() || !cast.origin.is_spell() {
        return Err("spell announcement binding invariant".into());
    }
    let definition = txn.stack_definition(stack)?;
    let optional_first = definition
        .modal_spell
        .as_ref()
        .and_then(|modal| modal.conditional_count.as_ref())
        .is_some_and(|range| {
            matches!(
                range.condition,
                mtg_contracts::ModalCountCondition::ChosenOption { .. }
            )
        });
    let modes_pending = definition.modal_spell.is_some() && stack.declaration.modes.is_none();
    if modes_pending && !optional_first {
        return Ok(Frame::ChooseModes { cast });
    }
    definition.spell.as_ref().ok_or("missing spell")?;
    if !txn.optional_cost_declarations(stack)?.is_empty() && stack.declaration.options.is_none() {
        // A private restriction on an optional term must not disclose
        // hand eligibility through the presence of a question.
        let public = txn.publicly_offered_optional_costs(stack)?;
        let selected = match public.as_slice() {
            [] => vec![],
            [(key, option)]
                if (option.branch()
                    || (txn.required_option(stack)?).is_some_and(|required| key.is(required)))
                    && txn.offered_optional_costs(stack)? == public =>
            {
                let selected = vec![ChosenOption::once(key.clone())];
                txn.validate_additional_cost_selection(stack.controller, &selected)?;
                selected
            }
            _ => return Ok(Frame::AdditionalCosts { cast }),
        };
        optional_costs::declare_options(txn, selected)?;
        return txn.spell_announcement_frame(cast);
    }
    // CR 601.2b, 601.2f: how many objects are picked can change the price.
    if optional_costs::open_pick(txn, stack)?.is_some() {
        return Ok(Frame::AdditionalCosts { cast });
    }
    if modes_pending {
        return Ok(Frame::ChooseModes { cast });
    }
    // CR 601.2b: X is announced before the hybrid symbols' payments.
    if definition.cost_announces_x() && stack.declaration.x.is_none() {
        let x = costs::entry_symbols(txn, stack)?.x;
        if x > 0 || definition.required_costs_announce_x() {
            return Ok(Frame::AnnounceX { cast });
        }
        // CR 107.3b: paying neither a mana cost nor an alternative
        // cost that includes X, the only legal choice for X is 0.
        txn.rules_mut()
            .stack
            .last_mut()
            .ok_or("missing announced spell")?
            .declaration
            .x = Some(Quantity::zero());
        return txn.spell_announcement_frame(cast);
    }
    if !txn.entry_hybrid_symbols(stack)?.is_empty() && stack.declaration.hybrid.is_empty() {
        return Ok(Frame::HybridCost { cast });
    }
    let program = txn.program_for(stack)?;
    if program.targets.is_empty() {
        txn.announcement_mana_frame(cast)
    } else {
        stack_costs::target_frame(txn, cast)
    }
}
fn play_origin(zone: PlayZone, player: PlayerId) -> Zone {
    match zone {
        PlayZone::Exile => Zone::Exile,
        PlayZone::OwnGraveyard => Zone::Graveyard { owner: player },
        PlayZone::OwnLibraryTop => Zone::Library { owner: player },
    }
}
fn play_permission_matches(
    txn: &RulesTxn,
    permission: &PlayPermission,
    player: PlayerId,
    object: &Object,
    face: CardFace,
    land: bool,
) -> Result<bool, String> {
    let Some(owner) = txn.state.rules.cards.get(&object.id.card).map(|c| c.owner) else {
        return Ok(false);
    };
    let origin = match permission.origin {
        // CR 108.3: every other permission is for its player's own cards.
        PlayOrigin::Zone(zone) => {
            object.zone == RulesTxn::play_origin(zone, player)
                && (owner == player
                    || (zone == PlayZone::Exile
                        && permission.id.names_exiled_cards()
                        && matches!(permission.scope, PlayScope::Exact(_))))
        }
        // CR 608.2g: the resolving instruction named these exact cards,
        // wherever it found them, in any player's zone.
        PlayOrigin::Instruction => matches!(
            object.zone,
            Zone::Hand { .. } | Zone::Graveyard { .. } | Zone::Library { .. } | Zone::Exile
        ),
    };
    // CR 707.12: only the resolving instruction that made a copy of a card
    // may cast it; no other permission reads a copy.
    let copy_admitted = txn
        .state
        .rules
        .tokens
        .get(&object.id.card)
        .is_none_or(|identity| {
            matches!(permission.id, PlayPermissionId::Resolution(owner)
                if identity.form() == tokens::IdentityForm::CardCopy
                    && identity.origin.as_ref().is_some_and(|o| o.stack_id == owner))
        });
    if !origin
        || !copy_admitted
        // CR 406.3b: a face-down card only by a player who may look at it.
        || object
            .exiled_face_down
            .is_some_and(|face_down| !face_down.may_look(player))
        || (land && permission.action != PlayAction::Play)
        // CR 716.3d: never as the Adventure; a foretold card has one face.
        || (matches!(
            permission.id,
            PlayPermissionId::Exile(ExileDesignation::Adventure | ExileDesignation::Foretold)
        ) && face != CardFace::Front)
        || permission
            .after_turn
            .is_some_and(|turn| txn.state.rules.turn.number <= turn)
        || permission
            .use_limit
            .is_some_and(|limit| limit.only_your_turn && txn.state.rules.turn_owner != player)
    {
        return Ok(false);
    }
    let exact = |objects: &[ObjectId]| {
        objects
            .iter()
            .any(|id| id.card == object.id.card && id.incarnation == object.id.incarnation)
    };
    let admits = |filter| {
        txn.card_definition(object.id.card)
            .ok()
            .and_then(|root| root.face(face))
            .is_some_and(|def| {
                crate::query::matches_pred(&txn.proposed_face_facts(object, def), player, filter)
                    .is_yes()
            })
    };
    let rule_admits = |filter: &Pred| {
        let PlayPermissionId::Static {
            source, selection, ..
        } = &permission.id
        else {
            return Ok(false);
        };
        let object = Object {
            id: ObjectId { face, ..object.id },
            controller: player,
            ..object.clone()
        };
        let definition = txn.proposal_definition(object.id, object.face_down.is_some())?;
        let base = txn.proposal_characteristics(&object, &definition.characteristics)?;
        let (spell, characteristics) =
            txn.spell_values(&object, player, definition, base.into_owned())?;
        txn.declaration_predicate(
            filter,
            effects::Holder::permission(player, *source, selection.clone()),
            &spell,
            &characteristics,
            &[],
        )
    };
    Ok(match permission.scope {
        PlayScope::Exact(objects) => exact(objects),
        PlayScope::Filter(filter) => admits(filter),
        PlayScope::ExactSpell(objects, filter) => exact(objects) && admits(filter),
        PlayScope::Rule(filter) => rule_admits(filter)?,
    })
}
fn resolved_permission(effect: &ResolvedEffect) -> Option<PlayPermission<'_>> {
    let ResolvedEffectKind::PlayPermission {
        zone,
        objects,
        filter,
        action,
        cost,
        spend: _,
    } = &effect.kind
    else {
        return None;
    };
    Some(PlayPermission {
        id: PlayPermissionId::Resolved(effect.id),
        origin: PlayOrigin::Zone(*zone),
        action: *action,
        scope: if cost.is_some() && *zone == PlayZone::OwnGraveyard {
            // CR 702.34a, 712.6: a captured card can have another face.
            // Only an instant or sorcery can be the resulting spell.
            static SPELL: std::sync::LazyLock<Pred> = std::sync::LazyLock::new(|| {
                Pred(vec![mtg_contracts::kir::Atom::AnyType {
                    kinds: vec![CardKind::Instant, CardKind::Sorcery],
                }])
            });
            PlayScope::ExactSpell(objects, &SPELL)
        } else {
            filter
                .as_ref()
                .map_or(PlayScope::Exact(objects), PlayScope::Filter)
        },
        use_limit: None,
        after_turn: None,
        main_phase: false,
    })
}
fn static_play_permission<'a>(
    id: &'a PlayPermissionId,
    rule: &'a StaticRule,
) -> Option<PlayPermission<'a>> {
    let PlayPermissionId::Static { source, .. } = id else {
        return None;
    };
    let StaticRule::PlayPermission {
        zone,
        affects,
        action,
        use_limit,
        ..
    } = rule
    else {
        return None;
    };
    let scope = match affects {
        Scope::Source => PlayScope::Exact(std::slice::from_ref(source)),
        Scope::Matching { .. } if affects.attachment().is_some() => return None,
        Scope::Matching { filter, .. } => PlayScope::Rule(filter),
    };
    Some(PlayPermission {
        id: id.clone(),
        origin: PlayOrigin::Zone(*zone),
        action: *action,
        scope,
        use_limit: *use_limit,
        after_turn: None,
        main_phase: false,
    })
}
fn exile_permission(object: &Object, grant: ExilePermission) -> PlayPermission<'_> {
    PlayPermission {
        id: PlayPermissionId::Exile(grant.designation),
        origin: PlayOrigin::Zone(PlayZone::Exile),
        action: grant.action,
        scope: PlayScope::Exact(std::slice::from_ref(&object.id)),
        use_limit: None,
        after_turn: grant.after_turn,
        main_phase: grant.designation == ExileDesignation::Plotted,
    }
}
fn play_permissions(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
    land: bool,
) -> Result<Vec<(PlayPermissionId, Option<TurnUseLimit>)>, String> {
    let mut matches = Vec::new();
    // CR 723.3c: only the permanent's current controller may cast this
    // copy, even if somebody else created it. No other grant applies.
    if let Some(source) = txn
        .state
        .rules
        .tokens
        .get(&object.id.card)
        .and_then(tokens::TokenIdentity::prepare_source)
    {
        if !land
            && face == CardFace::Front
            && object.zone == Zone::Exile
            && txn.cessation(object).is_none()
            && txn.current(source)?.controller == player
        {
            matches.push((PlayPermissionId::Prepare, None));
        }
        return Ok(matches);
    }
    let library_top = object.zone == (Zone::Library { owner: player })
        && txn.top_library_card(player) == Some(object.id.card);
    // An exiled card can be anybody's (`play_permission_matches`).
    if !library_top
        && object.zone != (Zone::Graveyard { owner: player })
        && object.zone != Zone::Exile
    {
        return Ok(matches);
    }
    let mut add = |permission: PlayPermission| -> Result<(), String> {
        if (!permission.main_phase || txn.main_phase_action(player))
            && txn.play_permission_matches(&permission, player, object, face, land)?
            && cast_uses::StaticPlace::of_permission(&permission.id)
                .is_none_or(|ability| ability.open(txn, player))
        {
            let choice = (permission.id, permission.use_limit);
            if !matches.contains(&choice) {
                matches.push(choice);
            }
        }
        Ok(())
    };
    if let Some(grant) = object
        .exile_permission
        .filter(|grant| grant.player == player)
    {
        add(RulesTxn::exile_permission(object, grant))?;
    }
    for effect in &txn.state.rules.effects {
        if effect.origin.controller == player
            && let Some(permission) = RulesTxn::resolved_permission(effect)
        {
            add(permission)?;
        }
    }
    // CR 113.6m: a card's own permission functions where the card is. A card
    // exiled face down shows none (CR 406.3).
    let zone = match object.zone {
        Zone::Graveyard { .. } => Some(FunctioningZone::Graveyard),
        Zone::Exile if object.exiled_face_down.is_none() => Some(FunctioningZone::Exile),
        _ => None,
    };
    let local = match zone {
        Some(_) => &txn.copiable_definition(object.id)?.static_abilities[..],
        None => &[],
    };
    let local = (0..)
        .zip(local)
        .filter(|(_, ability)| Some(ability.functioning_zone) == zone)
        .map(|(index, ability)| (object, None, index, &ability.effect));
    // CR 305.2a: a graveyard land play uses a land play like any other. No
    // permanent's rule opens exile.
    let summary = txn.static_summary();
    let battlefield =
        if object.zone != Zone::Exile && (summary.unresolved || summary.play_permissions) {
            txn.battlefield_statics_keyed(None)?
        } else {
            Vec::new()
        }
        .into_iter()
        .map(|(source, key, effect)| (source, Some(key.index), key.index, effect));
    for (source, live, index, effect) in local.chain(battlefield) {
        let StaticEffect::Rule { rule, condition } = effect else {
            continue;
        };
        if source.controller != player || !matches!(rule, StaticRule::PlayPermission { .. }) {
            continue;
        }
        // CR 611.3a: the permission is read live at each offer; the
        // id fixes the key only once a cast is proposed with it.
        let (key, ability) = match live {
            Some(index) => txn.static_origin(source.id, index)?,
            None => (txn.values_key(source.id)?, index),
        };
        let id = PlayPermissionId::Static {
            source: source.id,
            key,
            ability,
            selection: source.entry_selection.clone(),
        };
        if let Some(permission) = RulesTxn::static_play_permission(&id, rule)
            && txn.rule_holds(source, condition.as_ref())?
        {
            add(permission)?;
        }
    }
    Ok(matches)
}
fn may_play_land_with_permission(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<bool, String> {
    Ok(!txn.play_permissions(player, object, face, true)?.is_empty())
}
/// CR 116.2a, 305.1: the permission a land play from outside the hand uses,
/// when that costs a use or gives the land something. One that does neither
/// is taken before it.
pub(super) fn land_permission(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Option<cast_uses::StaticPlace>, String> {
    if object.zone == (Zone::Hand { owner: player }) {
        return Ok(None);
    }
    let gives = |id: &PlayPermissionId| {
        (txn.permission_riders(id).iter()).any(|rider| rider.program().is_some())
    };
    let taken = (txn
        .play_permissions(player, object, face, true)?
        .into_iter())
    .min_by_key(|(id, limit)| (limit.is_some(), gives(id)));
    Ok(taken
        .filter(|(id, limit)| limit.is_some() || gives(id))
        .and_then(|(id, _)| cast_uses::StaticPlace::of_permission(&id)))
}
/// CR 113.7a, 611.3a: the rule a static permission was read from.
fn static_permission_rule<'a>(txn: &'a RulesTxn, id: &PlayPermissionId) -> Option<&'a StaticRule> {
    let PlayPermissionId::Static { key, ability, .. } = id else {
        return None;
    };
    let face = txn.face_definition(*key).ok()?;
    match &face.static_abilities.get(*ability as usize)?.effect {
        StaticEffect::Rule { rule, .. } => Some(rule),
        _ => None,
    }
}
/// CR 118.9, 601.2f-h, 702.34a: the permission chosen at announcement
/// supplies the alternative cost and determines the spell's departure.
fn permission_cost<'a>(
    txn: &'a RulesTxn,
    permission: &PlayPermissionId,
) -> Option<&'a PermissionCost> {
    match permission {
        PlayPermissionId::Static { .. } => match static_permission_rule(txn, permission)? {
            StaticRule::PlayPermission { cost, .. } => cost.as_ref(),
            _ => None,
        },
        PlayPermissionId::Resolved(id) => {
            let effect = txn
                .state
                .rules
                .effects
                .iter()
                .find(|effect| effect.id == *id)?;
            let ResolvedEffectKind::PlayPermission { cost, .. } = &effect.kind else {
                return None;
            };
            cost.as_ref()
        }
        // CR 702.170d.
        PlayPermissionId::Exile(ExileDesignation::Plotted) => {
            static FREE: std::sync::LazyLock<PermissionCost> =
                std::sync::LazyLock::new(PermissionCost::free);
            Some(&FREE)
        }
        _ => None,
    }
}
/// CR 611.3: what a permission does to the spell or land played under it.
fn permission_riders<'a>(
    txn: &'a RulesTxn,
    permission: &PlayPermissionId,
) -> &'a [PermissionRider] {
    match static_permission_rule(txn, permission) {
        Some(StaticRule::PlayPermission { riders, .. }) => riders,
        _ => &[],
    }
}
/// CR 609.4b, 118.14: how freely mana pays for a spell cast under this
/// permission.
fn permission_spend(
    txn: &RulesTxn,
    permission: Option<&PlayPermissionId>,
) -> Option<mtg_contracts::kir::SpendAs> {
    let Some(PlayPermissionId::Resolved(id)) = permission else {
        return None;
    };
    let effects = &txn.state.rules.effects;
    match effects.iter().find(|effect| effect.id == *id)?.kind {
        ResolvedEffectKind::PlayPermission { spend, .. } => spend,
        _ => None,
    }
}
/// CR 601.2f-h: the nonmana terms of the route a cast takes from `from`: its
/// permission's, else those of the option that opens its graveyard.
fn route_terms<'d>(
    txn: &'d RulesTxn,
    definition: &'d Definition,
    from: Zone,
    permission: Option<&PlayPermissionId>,
) -> std::borrow::Cow<'d, [CostTerm]> {
    match permission {
        Some(id) => txn
            .permission_cost(id)
            .map_or(&[][..], |cost| &cost.terms)
            .into(),
        None if matches!(from, Zone::Graveyard { .. }) => (definition.opening(CastZone::Graveyard))
            .map_or_else(Vec::new, |(_, option)| option.fixed_terms())
            .into(),
        None => std::borrow::Cow::Borrowed(&[]),
    }
}
/// CR 118.6, 202.1b, 712.6d: "equal to that card's mana cost" pays nothing
/// payable for a face without a mana cost of its own.
pub(super) fn permission_mana_payable(
    txn: &RulesTxn,
    permission: Option<&PlayPermissionId>,
    definition: &Definition,
) -> bool {
    !permission
        .and_then(|id| txn.permission_cost(id))
        .is_some_and(|cost| {
            cost.alternative == Some(PermissionMana::OwnManaCost)
                && definition.characteristics.front_face_mana_value.is_some()
        })
}
/// CR 119.4, 601.2f-h: a route's life payment needs that much life.
pub(super) fn route_life_payable(txn: &RulesTxn, cast: &SpellAnnouncement) -> Result<bool, String> {
    if cast.play_permission.is_none() && !matches!(cast.cast_from, Zone::Graveyard { .. }) {
        return Ok(true);
    }
    let definition = txn.proposal_definition(cast.source(), cast.face_down)?;
    let permission = cast.play_permission.as_ref();
    (txn.route_terms(definition, cast.cast_from, permission)
        .iter())
    .find_map(CostTerm::life)
    .map_or(Ok(true), |amount| txn.can_pay_life(cast.player, amount))
}
fn valid_play_scope(
    txn: &RulesTxn,
    what: &SetExpr,
    player: PlayerId,
    kind: &ResolvedEffectKind,
    printed_cost: Option<&PermissionCost>,
    printed_spend: Option<mtg_contracts::kir::SpendAs>,
    live: bool,
) -> bool {
    let ResolvedEffectKind::PlayPermission {
        zone,
        objects,
        filter,
        cost,
        spend,
        ..
    } = kind
    else {
        return false;
    };
    if cost.as_ref() != printed_cost || *spend != printed_spend {
        return false;
    }
    let zone = *zone;
    let exact = match what {
        SetExpr::LiveResult { .. } => zone == PlayZone::Exile && !objects.is_empty(),
        SetExpr::One { .. } => zone == PlayZone::OwnGraveyard && objects.len() == 1,
        SetExpr::Matching {
            filter: printed, ..
        } => {
            if cost.is_none() {
                return zone == PlayZone::OwnGraveyard
                    && filter.as_ref() == Some(printed)
                    && objects.is_empty();
            }
            // CR 400.7, 611.2c, 709.4: a captured card can have moved on.
            // Check its printed graveyard characteristics, not its current face.
            zone == PlayZone::OwnGraveyard
                && !objects.is_empty()
                && objects.iter().all(|id| {
                    id.face == CardFace::Front
                        && txn.card_definition(id.card).is_ok_and(|card| {
                            crate::query::matches_pred(
                                &crate::query::CharacteristicsFacts(&card.card_characteristics()),
                                player,
                                printed,
                            )
                            .is_yes()
                        })
                })
        }
        _ => false,
    };
    exact
        && filter.is_none()
        && objects.windows(2).all(|pair| pair[0] < pair[1])
        && objects.iter().all(|id| {
            let owner = txn.state.rules.cards.get(&id.card).map(|card| card.owner);
            let exile = zone == PlayZone::Exile;
            let valid_incarnation = if !live && cost.is_none() && !exile {
                true
            } else {
                match txn.state.rules.objects.get(&id.card) {
                    Some(object) => {
                        (!live && id.incarnation < object.id.incarnation)
                            || (object.id == *id
                                && object.zone == RulesTxn::play_origin(zone, player))
                    }
                    // CR 731.2, 800.4a: the card merged into a permanent, or
                    // left the game with its owner.
                    None => exile && !live && txn.is_rowless(*id),
                }
            };
            valid_incarnation
                && !txn.state.rules.tokens.contains_key(&id.card)
                && owner.is_some_and(|owner| exile || owner == player)
        })
}
/// Whether a card with this definition can carry `designation` in exile.
pub(super) fn designates(definition: &Definition, designation: ExileDesignation) -> bool {
    match designation {
        ExileDesignation::Adventure => definition.layout == FaceLayout::Adventurer,
        ExileDesignation::Foretold => (definition.hand_exile.as_ref())
            .is_some_and(|action| action.designation() == Some(designation)),
        // CR 702.170c-d: any card can be plotted.
        ExileDesignation::Plotted => true,
        ExileDesignation::Warped => {
            (definition.cast_options.iter()).any(|option| option.keyword == Some(CastKeyword::Warp))
        }
    }
}
fn valid_stack_play_permission(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    let (Some(source), Some(from), Some(id)) =
        (entry.source, entry.cast_zone(), entry.permission().cloned())
    else {
        return Ok(false);
    };
    let (Ok(current), Some(incarnation)) = (txn.current(source), source.incarnation.checked_sub(1))
    else {
        return Ok(false);
    };
    let prior = Object {
        id: ObjectId {
            incarnation,
            ..source
        },
        zone: from,
        bestowed: proposals::read_as_aura(txn, entry, current)?,
        ..current.clone()
    };
    if !entry.kind.is_spell()
        || txn.is_spell_copy(entry)
        || (prior.face_down.is_some()
            && (!matches!(from, Zone::Library { .. })
                || !matches!(id, PlayPermissionId::Static { .. })
                || txn.state.rules.commanders.history(source.card).is_some()))
    {
        return Ok(false);
    }
    let admits = |permission: PlayPermission<'_>| -> Result<bool, String> {
        Ok(txn.play_permission_matches(
            &permission,
            entry.controller,
            &prior,
            source.face,
            false,
        )? && (permission.use_limit)
            .and_then(|_| cast_uses::StaticPlace::of_permission(&id))
            .is_none_or(|ability| {
                if txn.stack_entry_complete(entry) {
                    ability.used_by(txn, entry.controller)
                } else {
                    ability.open(txn, entry.controller)
                }
            }))
    };
    let permission = match &id {
        PlayPermissionId::Prepare => {
            return Ok(from == Zone::Exile
                && source.face == CardFace::Front
                && incarnation == 0
                && txn
                    .state
                    .rules
                    .tokens
                    .get(&source.card)
                    .and_then(tokens::TokenIdentity::prepare_source)
                    .is_some());
        }
        &PlayPermissionId::Resolved(id) => txn
            .state
            .rules
            .effects
            .iter()
            .find(|effect| effect.id == id && effect.origin.controller == entry.controller)
            .and_then(RulesTxn::resolved_permission),
        PlayPermissionId::Static {
            source, selection, ..
        } => {
            // CR 601.2e-g: check the choice against the same incarnation
            // while it remains. A top-card grant survives its source leaving.
            let grantor = txn.current(*source).ok();
            if grantor.is_some_and(|object| object.entry_selection != *selection) {
                return Ok(false);
            }
            static_permission_rule(txn, &id)
                .and_then(|rule| RulesTxn::static_play_permission(&id, rule))
                .filter(|permission| {
                    grantor.is_some()
                        || !matches!(permission.scope, PlayScope::Rule(_))
                        || entry.payment.lock.is_some()
                        || txn.stack_entry_complete(entry)
                        || matches!(permission.origin, PlayOrigin::Zone(PlayZone::OwnLibraryTop))
                })
        }
        // The cast itself ended the exile object's grant; the rule that
        // made it is the card's.
        &PlayPermissionId::Exile(designation) => txn
            .physical_definition(source.card)
            .ok()
            .filter(|def| designates(def, designation))
            .map(|_| {
                RulesTxn::exile_permission(
                    &prior,
                    ExilePermission {
                        player: entry.controller,
                        designation,
                        action: PlayAction::Cast,
                        after_turn: None,
                    },
                )
            }),
        // CR 608.2g: an earlier stack entry cast this while resolving.
        // While that entry remains it records the cast its offer named
        // exactly; once it has resolved, only the finished cast remains.
        &PlayPermissionId::Resolution(owner) => {
            let rules = &txn.state.rules;
            let recorded = match rules
                .stack
                .iter()
                .chain(rules.detached.values())
                .find(|o| o.id == owner)
            {
                Some(o) => o.cast_children.contains(&entry.id),
                None => owner.0 < entry.id.0 && txn.stack_entry_complete(entry),
            };
            recorded.then(|| PlayPermission {
                id: id.clone(),
                origin: PlayOrigin::Instruction,
                action: PlayAction::Cast,
                scope: PlayScope::Exact(std::slice::from_ref(&prior.id)),
                use_limit: None,
                after_turn: None,
                main_phase: false,
            })
        }
    };
    permission.map_or(Ok(false), admits)
}
/// The permissions `player` could cast `object` as `face` with: those for the
/// spell its card is, and those for the Aura it could be (CR 702.103d).
pub(super) fn cast_permissions(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Vec<(PlayPermissionId, Option<TurnUseLimit>)>, String> {
    let mut permissions = txn.play_permissions(player, object, face, false)?;
    let definition = txn.card_definition(object.id.card)?.face(face);
    if let Some(aura) = definition.and_then(|card| attachments::as_bestowed(object, card)) {
        for permission in txn.play_permissions(player, &aura, face, false)? {
            if !permissions.contains(&permission) {
                permissions.push(permission);
            }
        }
    }
    Ok(permissions)
}

// CR 601.2b: an unlimited route can be unnamed when the costs agree.
// When they differ, name static grants by their source. A resolved rules
// change stays unnamed; the recipient itself has the granted ability
// (CR 113.7), even if the spell that granted it has left the stack.
pub(super) fn grant_routes(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Vec<GrantRoute>, String> {
    let grants = cast_permissions(txn, player, object, face)?;
    let mut costs = grants
        .iter()
        .filter(|(_, limit)| limit.is_none())
        .map(|(id, _)| (txn.permission_cost(id), txn.permission_riders(id)));
    let mixed = costs
        .next()
        .is_some_and(|first| costs.any(|cost| cost != first));
    let has_unnamed_printed = mixed
        && grants.iter().any(|(id, _)| {
            !matches!(id, PlayPermissionId::Static { .. }) && txn.permission_cost(id).is_none()
        });
    let mut routes: Vec<(GrantRoute, bool)> = Vec::new();
    for (id, limit) in grants {
        let source = match &id {
            PlayPermissionId::Static { source, .. } if limit.is_some() || mixed => Some(*source),
            PlayPermissionId::Resolved(_) | PlayPermissionId::Exile(_)
                if has_unnamed_printed && txn.permission_cost(&id).is_some() =>
            {
                Some(object.id)
            }
            _ => None,
        };
        // CR 609.4b: of two under one name, the freer one serves: without a
        // limit, without a price, with the wider spending.
        let free = |id: &PlayPermissionId, limited: bool| {
            let priced = txn.permission_cost(id).is_some();
            (!limited, !priced, txn.permission_spend(Some(id)))
        };
        match routes.iter_mut().find(|(route, _)| route.source == source) {
            None => routes.push((GrantRoute { source, id }, limit.is_some())),
            Some((kept, limited)) if free(&id, limit.is_some()) > free(&kept.id, *limited) => {
                (kept.id, *limited) = (id, limit.is_some());
            }
            Some(_) => {}
        }
    }
    Ok(routes.into_iter().map(|(route, _)| route).collect())
}

/// CR 601.2a, g, 708.2: the cast fixes the permission's values before
/// costs can move its source. Never follow a successor to look up the name.
pub(super) fn permission_oracle_id(
    txn: &RulesTxn,
    permission: Option<&PlayPermissionId>,
    spell: Option<CardId>,
) -> Option<String> {
    let (source, key) = match permission? {
        PlayPermissionId::Static { source, key, .. } if !txn.is_face_down(*source) => {
            (*source, *key)
        }
        // CR 113.7a: a resolved grant names the face whose program made it.
        PlayPermissionId::Resolved(id) => {
            let effect = txn.state.rules.effects.iter().find(|e| e.id == *id)?;
            (effect.origin.source, effect.origin.face_key())
        }
        _ => return None,
    };
    if Some(source.card) == spell {
        return None;
    }
    txn.key_oracle_id(key).ok().flatten()
}
fn cast_as_adventure(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    Ok(entry.kind.is_spell()
        && !txn.is_spell_copy(entry)
        && entry.source_id()?.face == CardFace::Back
        && txn.physical_definition(entry.source_id()?.card)?.layout == FaceLayout::Adventurer)
}
fn graveyard_spell(entry: &StackInstance) -> bool {
    matches!(entry.cast_zone(), Some(Zone::Graveyard { .. }))
}

/// CR 702.34a: a grant can supply flashback even on a spell with no
/// printed flashback. A different permission supersedes the printed route.
pub(super) fn cast_with_flashback(txn: &RulesTxn, entry: &StackInstance) -> bool {
    graveyard_spell(entry)
        && match opened_graveyard(txn, entry) {
            Some(option) => option.keyword == Some(CastKeyword::Flashback),
            None => exiling_permission(txn, entry),
        }
}

/// CR 601.3b: the spell's own option it was cast from its graveyard with.
pub(super) fn opened_graveyard<'d>(
    txn: &'d RulesTxn,
    entry: &StackInstance,
) -> Option<&'d CastOption> {
    let definition = (graveyard_spell(entry) && entry.permission().is_none())
        .then(|| txn.stack_definition(entry).ok())??;
    Some(definition.opening(CastZone::Graveyard)?.1)
}

/// CR 702.34a: the permission it was cast under exiles it as it leaves.
fn exiling_permission(txn: &RulesTxn, entry: &StackInstance) -> bool {
    (entry.permission())
        .and_then(|id| txn.permission_cost(id))
        .is_some_and(|cost| cost.exile_on_leave)
}

/// CR 614.1a: its permission exiles it instead of putting it into a graveyard.
pub(super) fn exiles_instead(txn: &RulesTxn, entry: &StackInstance) -> bool {
    (entry.permission())
        .is_some_and(|id| (txn.permission_riders(id)).contains(&PermissionRider::ExileInstead))
}

fn printed_departure(txn: &RulesTxn, entry: &StackInstance) -> StackDeparture {
    if !graveyard_spell(entry) {
        return StackDeparture::Unchanged;
    }
    if exiling_permission(txn, entry)
        || (txn.stack_definition(entry)).is_ok_and(|definition| definition.only_from_graveyard)
        || opened_graveyard(txn, entry)
            .is_some_and(|option| option.then == Some(CastDeparture::Exile))
    {
        StackDeparture::ExileOnLeaveStack
    } else {
        StackDeparture::Unchanged
    }
}
fn validate_cast_permission(txn: &RulesTxn, player: PlayerId) -> Result<(), String> {
    if !txn.is_live(player) {
        return Err("departed player cannot cast spells".into());
    }
    if txn.stack_restricts_actions()? {
        return Err("a spell on the stack prohibits casting".into());
    }
    Ok(())
}
fn validate_mana_activation(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
) -> Result<(), String> {
    if txn.is_permanent_mana(object)? {
        return txn.validate_permanent_mana_activation(player, object);
    }
    if txn.reserved_mana_source(object)? {
        return Err("mana source is already announcing".into());
    }
    txn.intrinsic_choice_colors(player, object)?;
    Ok(())
}
fn activate_selected_intrinsic_mana(
    txn: &mut RulesTxn,
    input: &AcceptedInput,
    object: ObjectId,
    color: Color,
    resume: Frame,
) -> Result<(), String> {
    txn.validate_intrinsic_choice(input.player, object, color)?;
    let ability = ManaAbilityIdentity::Intrinsic { color };
    let source = txn.object_before(object)?;
    let row = txn
        .credit_mana_production(
            input.player,
            object,
            None,
            false,
            BatchCause::ManaActivation {
                decision_id: input.decision_id,
                player: input.player,
                source: object,
            },
            vec![(color, Quantity::from(1))],
            Some((ability, None)),
        )?
        .ok_or("intrinsic mana did not produce")?;
    let own_tap = row
        .actual
        .mana
        .as_ref()
        .and_then(|m| m.production.as_ref())
        .and_then(|p| p.activation.as_ref())
        .and_then(|a| a.tap.clone())
        .ok_or("intrinsic mana cost did not tap")?;
    let mut receipt = ManaActivationReceipt {
        player: input.player,
        source,
        ability_use: None,
        previously_used: false,
        condition: None,
        credits: vec![],
        pending_triggers: vec![],
        child_uses: BTreeSet::new(),
        own_tap: Some(own_tap.clone()),
        own_tap_facts: row
            .actual
            .mana
            .as_ref()
            .and_then(|mana| mana.production.as_ref())
            .and_then(|production| production.producer_at_tap.clone()),
        spent: BTreeMap::new(),
        spent_kept: BTreeMap::new(),
        spent_restricted: vec![],
        sacrificed: false,
        sacrifice_handles: None,
        chosen_sacrifice: None,
        written_taps: vec![],
        counter_removal: None,
        energy_payment: None,
        ability,
        cost_events: vec![own_tap],
        replaced: false,
        kept: false,
        ledger: LedgerDelta::default(),
    };
    receipt.retain_production(&row, None)?;
    let children = txn.take_mana_children(&row.id, &mut receipt)?;
    let resume = txn.save_frame(resume);
    txn.continue_mana_children(
        ManaChildren::new(receipt, Vec::new(), resume, children),
        None,
    )
}

/// CR 601.2a, 611.2f: a spell put on the stack spends every unspent `next`
/// rule its caster has whose zone and filter it matches; rules with other
/// filters wait for their own spells. A copy is never put on the stack
/// this way (CR 707.10), so it spends none.
fn spend_next_spell_rules(
    txn: &mut RulesTxn,
    id: StackId,
    player: PlayerId,
    cast_from: Zone,
    facts: &ObjectBefore,
) {
    let spent: Vec<EffectId> = txn
        .state
        .rules
        .effects
        .iter()
        .filter(|e| match &e.kind {
            ResolvedEffectKind::SpellRule {
                caster,
                spells,
                from,
                next: true,
                spent_by: None,
                ..
            } => {
                *caster == player
                    && from.is_none_or(|zone| {
                        history_query::zone_matches(zone, Some(cast_from), player)
                    })
                    && triggers::cast_facts_hold(
                        txn,
                        spells,
                        id,
                        facts,
                        player.into(),
                        true,
                        &|_| None,
                    )
            }
            _ => false,
        })
        .map(|e| e.id)
        .collect();
    set_spell_rules_spent_by(txn, &spent, Some(id));
}

fn set_spell_rules_spent_by(txn: &mut RulesTxn, rules: &[EffectId], value: Option<StackId>) {
    for effect in txn
        .rules_mut()
        .effects
        .iter_mut()
        .filter(|e| rules.contains(&e.id))
    {
        if let ResolvedEffectKind::SpellRule { spent_by, .. } = &mut effect.kind {
            *spent_by = value;
        }
    }
}

fn reverse_cast(
    txn: &mut RulesTxn,
    cast: Casting,
    reason: &str,
    undo_mana: bool,
) -> Result<(), String> {
    let stack = txn.top()?.clone();
    if stack.id != cast.stack_id || !txn.is_live(stack.controller) {
        return Err("casting reversal source/player invariant".into());
    }
    // CR 734.1: each reversible activation is undone; a kept one (life
    // paid, riders, or mana it consumed) stays.
    let kept = if undo_mana {
        txn.undo_cast_mana(stack.controller, cast.stack_id, &cast.mana_activations)?
    } else {
        cast.mana_activations.clone()
    };
    if let Some(events) = &mut txn.table_events {
        use publish::table_events::{Beat, Exit};
        events.push(Beat::Depart(
            stack.id,
            Exit::Withdrawn,
            stack.cast_zone(),
            None,
        ));
    }
    txn.rules_mut().stack.pop();
    // CR 734.1: the reversed spell spent no rule.
    let spent: Vec<EffectId> = txn
        .state
        .rules
        .effects
        .iter()
        .filter(|e| {
            matches!(e.kind, ResolvedEffectKind::SpellRule { spent_by: Some(by), .. } if by == cast.stack_id)
        })
        .map(|e| e.id)
        .collect();
    set_spell_rules_spent_by(txn, &spent, None);
    if let Some(from) = stack.cast_zone() {
        let owner = txn.state.rules.cards[&cast.original_object.card].owner;
        // CR 734.1: the card returns as it was. A hand, library or command
        // zone row holds only its identity: face up and unrevealed.
        if let Some(before) = cast.before {
            before.restore(txn);
        } else {
            let o = txn
                .rules_mut()
                .objects
                .get_mut(&cast.original_object.card)
                .ok_or("missing reversal object")?;
            o.id = cast.original_object;
            o.zone = from;
            o.face_down = None;
            o.controller = owner;
            o.default_controller = owner;
            o.tapped = false;
        }
        // CR 734.1: the card returns to its place in the pile it left.
        if let Some(slot) = cast.pile_slot {
            let rules = txn.rules_mut();
            if from == (Zone::Graveyard { owner }) {
                let pile = &mut rules.graveyards[usize::from(owner.0)];
                if slot > pile.len() {
                    return Err("invalid cast reversal graveyard slot".into());
                }
                pile.insert(slot, cast.original_object);
            } else {
                let pile = rules.libraries.entry(owner).or_default();
                if from != (Zone::Library { owner }) || slot > pile.len() {
                    return Err("invalid cast reversal library slot".into());
                }
                pile.insert(slot, cast.original_object.card);
            }
        }
        // The card returns publicly to the hand it was announced from.
        if cast.revealed_hand_consumed {
            if !matches!(from, Zone::Hand { owner: p } if p == owner) {
                return Err("known hand reversal outside its owner's hand".into());
            }
            txn.restore_known_hand_copy(cast.original_object.card);
        }
    }
    txn.rules_mut().pending = None;
    // CR 608.2g, 734.1: an illegal cast during resolution rewinds; the
    // resolution continues as if it had not been cast.
    if let Some(resume) = cast.resume {
        let rules = txn.rules_mut();
        let owner = rules
            .stack
            .iter_mut()
            .chain(rules.cold.detached.values_mut())
            .find(|entry| entry.cast_children.last() == Some(&cast.stack_id))
            .ok_or("missing resolving cast owner")?;
        owner.cast_children.pop();
        txn.record_event(Event::CastReversed {
            stack_id: cast.stack_id,
            reason: reason.into(),
        })?;
        return txn
            .resume_resolution_cast(resume, ResolutionCastEnd::Reversed(cast.original_object));
    }
    txn.rules_mut().priority = stack.controller;
    // CR 117.4: keeping a legal mana activation interrupts the old pass
    // round. Undoing all activations restores the pre-attempt live passes.
    let live = txn.live_players();
    txn.rules_mut().passes = if kept.is_empty() {
        cast.prior_passes
            .into_iter()
            .filter(|p| live.contains(p))
            .collect()
    } else {
        SmallPlayers::new()
    };
    txn.rules_mut().frame = Frame::Priority;
    txn.record_event(Event::CastReversed {
        stack_id: cast.stack_id,
        reason: reason.into(),
    })?;
    Ok(())
}
fn proposal_definition(
    txn: &RulesTxn,
    object: ObjectId,
    face_down: bool,
) -> Result<&Definition, String> {
    txn.copiable_values(CopiableView::Spell {
        original: object,
        face_down,
    })?
    .current()
}
