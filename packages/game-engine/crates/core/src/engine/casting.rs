use super::*;
use mtg_contracts::kir::{
    PermissionCost, PermissionMana, PlayAction, PlayZone, Pred, Scope, SetExpr, StaticRule,
    TurnUseLimit,
};

/// CR 716.3d, 702.143a: a rule's permission to play an exiled card, stored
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

impl PlayPermissionId {
    /// CR 108.3, 611.2a, 716.3d: a resolved effect and an exiled card's own
    /// permission name exact cards and their player, whoever owns the cards.
    pub(super) fn names_exiled_cards(&self) -> bool {
        matches!(self, Self::Resolved(_) | Self::Exile(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayPermissionUse {
    pub(super) permission: PlayPermissionId,
    pub(super) count: u32,
}

impl PlayPermissionUse {
    /// The permanent whose static ability gives the permission.
    pub(super) fn static_source(&self) -> Option<ObjectId> {
        match self.permission {
            PlayPermissionId::Static { source, .. } => Some(source),
            _ => None,
        }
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
}

#[derive(Clone, Copy)]
pub(super) enum GrantChoice {
    Printed,
    Unlimited,
    Limited(ObjectId),
}

pub(super) struct CastOfferRoute<'a> {
    pub route: costs::CastRoute,
    pub quote: Result<ManaCost, String>,
    pub terms: &'a [CostTerm],
    pub permission: Option<PlayPermissionId>,
}

pub(super) struct SpellAnnouncement {
    player: PlayerId,
    original_object: ObjectId,
    cast_from: Zone,
    face: CardFace,
    /// CR 702.37c: cast face down using its morph ability.
    face_down: bool,
    pub(super) play_permission: Option<PlayPermissionId>,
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

    #[inline]
    pub(super) fn priority_spell_announcement(
        &self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
        face_down: bool,
    ) -> Result<SpellAnnouncement, RuleError> {
        priority_spell_announcement(self, player, card, face, face_down)
    }

    #[inline]
    fn priority_spell_with_grant(
        &self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
        face_down: bool,
        grant: GrantChoice,
    ) -> Result<SpellAnnouncement, RuleError> {
        priority_spell_with_grant(self, player, card, face, face_down, grant)
    }

    /// CR 702.37a-d, 708.4: a card with morph may be cast face down from any
    /// permitted zone. Evaluate permission, timing and prohibitions on
    /// the face-down 2/2 creature spell.
    #[inline]
    fn face_down_announcement(
        &self,
        player: PlayerId,
        object: &Object,
    ) -> Result<SpellAnnouncement, RuleError> {
        face_down_announcement(self, player, object)
    }

    // Priority and resolution permissions differ on timing and origin. Once
    // those are established, target and mandatory sacrifice availability are
    // properties of the same proposed spell.
    #[inline]
    pub(super) fn spell_proposal_obstacle(
        &self,
        program: &SpellProgram,
        player: PlayerId,
        source: &Characteristics,
        spell: ObjectId,
    ) -> Result<Option<&'static str>, String> {
        spell_proposal_obstacle(self, program, player, source, spell)
    }

    /// Quote an ordinary front-face cast for its priority holder using the
    /// same cost construction that will lock at CR 601.2f, including the
    /// mana cost on the announced graveyard route (CR 702.34a, 702.81a,
    /// 702.133a, 702.138a). Optional and hybrid costs are left to their
    /// respective announcement choices.
    #[inline]
    pub fn quote_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        x: Option<&Quantity>,
    ) -> Result<ManaCost, String> {
        quote_cast_cost(self, viewer, card, x)
    }

    /// CR 709.3a: quote a permitted half at its own locked spell cost.
    #[inline]
    pub fn quote_face_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
        x: Option<&Quantity>,
    ) -> Result<ManaCost, String> {
        quote_face_cast_cost(self, viewer, card, face, x)
    }

    #[inline]
    fn validate_ordinary_cast_quote(
        &self,
        source: ObjectId,
        definition: &Definition,
        viewer: PlayerId,
    ) -> Result<(), String> {
        validate_ordinary_cast_quote(self, source, definition, viewer)
    }

    /// CR 601.2b/f, 702.33c: quote a cast with its declared optional
    /// additional costs, including repeated selections. Hybrid choices and
    /// printed alternative costs use their respective quote methods.
    #[inline]
    pub fn quote_optional_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
        x: Option<&Quantity>,
        selected: &[String],
    ) -> Result<ManaCost, String> {
        quote_optional_cast_cost(self, viewer, card, face, x, selected)
    }

    /// CR 107.4e-f, 601.2f: the same quote with one announced alternative
    /// per hybrid symbol, which the lock adds before increases and
    /// reductions apply.
    #[inline]
    pub fn quote_hybrid_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        x: Option<&Quantity>,
        hybrid: &[HybridPayment],
    ) -> Result<ManaCost, String> {
        quote_hybrid_cast_cost(self, viewer, card, x, hybrid)
    }

    /// CR 709.3a: quote the complete announcement for a specified half.
    #[inline]
    pub fn quote_hybrid_face_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
        x: Option<&Quantity>,
        hybrid: &[HybridPayment],
    ) -> Result<ManaCost, String> {
        quote_hybrid_face_cast_cost(self, viewer, card, face, x, hybrid)
    }

    /// CR 118.9, 601.2f: quote the printed alternative cost of the
    /// front-face proposal, with the commander tax, increases and
    /// reductions that would lock with it. Graveyard routes (flashback,
    /// retrace, escape) are the proposal's own cost: see `quote_cast_cost`.
    #[inline]
    pub fn quote_alternative_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
    ) -> Result<Option<(String, ManaCost)>, String> {
        quote_alternative_cast_cost(self, viewer, card)
    }

    /// CR 709.3a: quote the alternative cost of the permitted face.
    #[inline]
    pub fn quote_face_alternative_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
    ) -> Result<Option<(String, ManaCost)>, String> {
        quote_face_alternative_cast_cost(self, viewer, card, face)
    }

    /// CR 702.37c, 708.4, 601.2f: quote a face-down cast of `card`: {3} as
    /// the alternative cost of the face-down creature spell, with the
    /// commander tax, increases and reductions that would lock with it.
    #[inline]
    pub fn quote_face_down_cast_cost(
        &self,
        viewer: PlayerId,
        card: &ObjectHandle,
    ) -> Result<ManaCost, String> {
        quote_face_down_cast_cost(self, viewer, card)
    }

    #[inline]
    pub(super) fn can_propose_priority_spell(
        &self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
        face_down: bool,
    ) -> Result<bool, RuleError> {
        can_propose_priority_spell(self, player, card, face, face_down)
    }

    #[inline]
    pub(crate) fn announce_face_down_spell(
        &mut self,
        player: PlayerId,
        card: CardId,
    ) -> Result<(), String> {
        announce_face_down_spell(self, player, card)
    }

    #[inline]
    pub(crate) fn announce_priority_spell(
        &mut self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
    ) -> Result<(), String> {
        announce_priority_spell(self, player, card, face)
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
    fn begin_spell_announcement(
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
    fn play_permissions(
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
    pub(super) fn graveyard_route_terms<'d>(
        &'d self,
        definition: &'d Definition,
        permission: Option<&PlayPermissionId>,
    ) -> &'d [CostTerm] {
        graveyard_route_terms(self, definition, permission)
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
    fn permission_uses(&self, player: PlayerId, permission: &PlayPermissionId) -> u32 {
        permission_uses(self, player, permission)
    }

    #[inline]
    pub(super) fn play_permission_limit(
        &self,
        permission: &PlayPermissionId,
    ) -> Option<TurnUseLimit> {
        play_permission_limit(self, permission)
    }

    #[inline]
    pub(super) fn consume_play_permission(&mut self, entry: &StackInstance) -> Result<(), String> {
        consume_play_permission(self, entry)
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

    #[inline]
    pub(super) fn granted_cast_choices(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
    ) -> Result<Vec<Option<ObjectId>>, String> {
        granted_cast_choices(self, player, object, face)
    }

    #[inline]
    pub(super) fn announce_granted_spell(
        &mut self,
        player: PlayerId,
        card: CardId,
        face: CardFace,
        source: Option<ObjectId>,
    ) -> Result<(), String> {
        announce_granted_spell(self, player, card, face, source)
    }

    /// Quote exactly the graveyard authority named by a priority action.
    #[inline]
    pub fn quote_granted_cast_cost(
        &self,
        player: PlayerId,
        card: &ObjectHandle,
        face: CardFace,
        source: Option<&ObjectHandle>,
    ) -> Result<ManaCost, String> {
        quote_granted_cast_cost(self, player, card, face, source)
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
fn priority_spell_announcement(
    txn: &RulesTxn,
    player: PlayerId,
    card: CardId,
    face: CardFace,
    face_down: bool,
) -> Result<SpellAnnouncement, RuleError> {
    let proposal =
        txn.priority_spell_with_grant(player, card, face, face_down, GrantChoice::Printed);
    match proposal {
        Err(RuleError::Illegal(_)) if !face_down => txn
            .priority_spell_with_grant(player, card, face, false, GrantChoice::Unlimited)
            .or(proposal),
        _ => proposal,
    }
}
/// CR 601.3, 702.62c: permission to start casting precedes the
/// proposal's targets, mode choices and payment (CR 601.2b-h).
pub(super) fn begin_cast_values<'a>(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
    definition: &'a Definition,
) -> Result<std::borrow::Cow<'a, Characteristics>, RuleError> {
    let program = definition.spell.as_ref().ok_or("missing cast program")?;
    let values = proposal_values(
        txn,
        object,
        face,
        false,
        player,
        &definition.characteristics,
    )?;
    if txn.cast_prohibited(player, &values)? {
        return Err(RuleError::illegal(
            "a rule says this player can't cast this spell",
        ));
    }
    // CR 601.2/702.8a: only the permission authority supplies timing/zone
    // access. Global prohibitions still apply to every eventual authority.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    if program.timing == SpellTiming::MainPhase
        && !txn.main_phase_action(player)
        && !txn.has_flash_permission(object, face, false, player)?
    {
        return Err(RuleError::illegal(
            "main-phase spell casting requires active-player main-phase priority and empty stack",
        ));
    }
    Ok(values)
}

/// CR 702.127a, 709.3a: the chosen half's prohibition applies under
/// every permission, including a cast during resolution (CR 608.2g).
/// CR 702.102a: a split card is cast fused only from its owner's hand.
pub(super) fn allows_cast_origin(face: CardFace, definition: &Definition, from: Zone) -> bool {
    let fused_origin = match face {
        CardFace::Front | CardFace::Back => true,
        CardFace::Fused => matches!(from, Zone::Hand { .. }),
    };
    fused_origin && (!definition.aftermath || matches!(from, Zone::Graveyard { .. }))
}

fn priority_spell_with_grant(
    txn: &RulesTxn,
    player: PlayerId,
    card: CardId,
    face: CardFace,
    face_down: bool,
    grant: GrantChoice,
) -> Result<SpellAnnouncement, RuleError> {
    if !matches!(txn.state.rules.frame, Frame::Priority) || txn.state.rules.priority != player {
        return Err(RuleError::illegal(
            "spell proposal requires its ordinary priority owner",
        ));
    }
    txn.validate_cast_permission(player)
        .map_err(RuleError::illegal)?;
    let object = txn.state.rules.objects.get(&card).ok_or("invalid cast")?;
    if face_down {
        return txn.face_down_announcement(player, object);
    }
    let root = txn.card_definition(card)?;
    let offered = match face {
        CardFace::Front => true,
        CardFace::Back => root.faces().any(|candidate| candidate == face),
        CardFace::Fused => root.fused.is_some(),
    };
    if !offered {
        return Err(RuleError::illegal("card cannot be cast as that face"));
    }
    let play_permission = match grant {
        // CR 601.2b, 609.4b: the ordinary cast pays the printed cost where a
        // permission allows it (`granted_cast_choices` offers the others),
        // under the one whose mana spending is widest; the first of equals.
        GrantChoice::Printed if object.zone == Zone::Exile => txn
            .play_permissions(player, object, face, false)?
            .into_iter()
            .rev()
            .filter_map(|(id, limit)| limit.is_none().then_some(id))
            .max_by_key(|id| {
                (
                    txn.permission_cost(id).is_none(),
                    txn.permission_spend(Some(id)),
                )
            }),
        GrantChoice::Printed => None,
        GrantChoice::Unlimited | GrantChoice::Limited(_) => {
            let wanted = match grant {
                GrantChoice::Limited(source) => Some(source),
                _ => None,
            };
            Some(
                grant_routes(txn, player, object, face)?
                    .into_iter()
                    .find_map(|(source, id)| (source == wanted).then_some(id))
                    .ok_or_else(|| RuleError::illegal("missing or used play permission"))?,
            )
        }
    };
    let ordinary_graveyard =
        matches!(object.zone, Zone::Graveyard { .. }) && play_permission.is_some();
    let transformed_cast = face == CardFace::Back && root.transformed_cast_cost().is_some();
    let definition = root.face(face).ok_or("missing cast face")?;
    // CR 702.34a, 702.81a, 702.133a, 702.138a: a printed graveyard
    // route permits the owner to cast the card from their graveyard.
    // CR 716.3d, 611.2a-b: an exiled card may be cast with an
    // Adventure's (not as an Adventure) or a resolved effect's permission.
    let printed_graveyard_route =
        object.zone == (Zone::Graveyard { owner: player }) && !ordinary_graveyard;
    if !allows_cast_origin(face, definition, object.zone)
        || (transformed_cast && !printed_graveyard_route)
        || !(object.zone == (Zone::Hand { owner: player })
            || (object.zone == (Zone::Command { owner: player })
                && txn.state.rules.commanders.history(card).is_some())
            || (object.zone == (Zone::Graveyard { owner: player })
                && (ordinary_graveyard
                    || definition.can_cast_from_graveyard()
                    || transformed_cast))
            || (matches!(object.zone, Zone::Exile | Zone::Library { .. })
                && play_permission.is_some()))
        // CR 108.3, 601.3: every other cast here is of the player's own.
        || (txn.state.rules.cards[&card].owner != player
            && play_permission != Some(PlayPermissionId::Prepare)
            && !(object.zone == Zone::Exile
                && (play_permission.as_ref())
                    .is_some_and(PlayPermissionId::names_exiled_cards)))
        || definition.spell.is_none()
        || !permission_mana_payable(txn, play_permission.as_ref(), definition)
    {
        return Err(RuleError::illegal("invalid or unsupported cast"));
    }
    let program = definition.spell.as_ref().ok_or("missing cast program")?;
    let values = begin_cast_values(txn, player, object, face, definition)?;
    if let Some(reason) = txn.spell_proposal_obstacle(program, player, &values, object.id)? {
        match &definition.alternative_spell {
            Some(alternate)
                if txn
                    .alternative_cost_offer(
                        definition,
                        object.zone,
                        player,
                        play_permission.as_ref(),
                    )?
                    .is_some()
                    && txn
                        .spell_proposal_obstacle(alternate, player, &values, object.id)?
                        .is_none() => {}
            _ => return Err(RuleError::illegal(reason)),
        }
    }
    // CR 702.81a, 601.2b: a retrace cast needs a land card to discard.
    if definition.retrace
        && printed_graveyard_route
        && !txn.state.rules.objects.values().any(|o| {
            o.zone == (Zone::Hand { owner: player })
                && !txn.state.rules.tokens.contains_key(&o.id.card)
                && txn
                    .characteristics(o.id)
                    .is_ok_and(|c| c.has_type(CardKind::Land))
        })
    {
        return Err(RuleError::illegal(
            "retrace requires a land card to discard",
        ));
    }
    if object.zone == (Zone::Graveyard { owner: player }) {
        for cost in txn
            .graveyard_route_terms(definition, play_permission.as_ref())
            .iter()
            .filter_map(CostTerm::chosen_object)
        {
            match cost.action {
                ChosenCostAction::Discard
                    if !txn.state.rules.objects.values().any(|o| {
                        o.zone == (Zone::Hand { owner: player })
                            && !txn.state.rules.tokens.contains_key(&o.id.card)
                    }) =>
                {
                    return Err(RuleError::illegal(
                        "graveyard cast requires a card to discard",
                    ));
                }
                ChosenCostAction::Sacrifice
                    if txn.sacrifice_candidates(player, &cost.filter).len()
                        < cost.least_count() =>
                {
                    return Err(RuleError::illegal(
                        "graveyard cast requires permanents to sacrifice",
                    ));
                }
                _ => {}
            }
        }
    }
    // CR 702.138a, 601.2b: an escape cast needs enough other cards to exile.
    if let Some(escape) = &definition.escape
        && printed_graveyard_route
        && txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == (Zone::Graveyard { owner: player })
                    && o.id.card != card
                    && !txn.state.rules.tokens.contains_key(&o.id.card)
            })
            .count()
            < escape.exile_other as usize
    {
        return Err(RuleError::illegal(
            "escape requires other graveyard cards to exile",
        ));
    }
    if let Some(modal) = &definition.modal_spell
        && !txn.modal_has_selection(modal, player, &definition.characteristics, None, &[], None)?
    {
        return Err(RuleError::illegal(
            "no legal mode selection for this proposal",
        ));
    }
    Ok(SpellAnnouncement {
        player,
        original_object: object.id,
        cast_from: object.zone,
        face,
        face_down: false,
        play_permission,
    })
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

fn face_down_announcement(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
) -> Result<SpellAnnouncement, RuleError> {
    let card = object.id.card;
    let printed = txn.card_definition(card)?;
    if printed.face_down.is_none()
        || txn.state.rules.tokens.contains_key(&card)
        || txn.state.rules.cards[&card].owner != player
        || !(object.zone == (Zone::Hand { owner: player })
            || object.zone == (Zone::Library { owner: player })
            || (object.zone == (Zone::Command { owner: player })
                && txn.state.rules.commanders.history(card).is_some()))
    {
        return Err(RuleError::illegal("invalid or unsupported face-down cast"));
    }
    // CR 708.5, 903.10a: commander combat damage is tracked publicly by
    // physical card, so a commander cast face down from a hidden zone would be
    // identified by its tally. From the command zone it is already
    // public which card left.
    if object.zone != (Zone::Command { owner: player })
        && txn.state.rules.commanders.history(card).is_some()
    {
        return Err(RuleError::illegal(
            "unsupported face-down cast of a commander from a hidden zone",
        ));
    }
    let play_permission = if matches!(object.zone, Zone::Library { .. }) {
        let proposal = Object {
            face_down: FaceDown::cast(txn, card, true)?,
            ..object.clone()
        };
        Some(
            txn.play_permissions(player, &proposal, CardFace::Front, false)?
                .into_iter()
                .find_map(|(id, limit)| limit.is_none().then_some(id))
                .ok_or_else(|| RuleError::illegal("missing face-down play permission"))?,
        )
    } else {
        None
    };
    let face_down = txn.proposal_definition(object.id, true)?;
    let program = face_down
        .spell
        .as_ref()
        .ok_or("missing face-down program")?;
    // CR 708.4: a face-down spell has only its face-down characteristics.
    let values = proposal_values(
        txn,
        object,
        CardFace::Front,
        true,
        player,
        &face_down.characteristics,
    )?;
    if txn.cast_prohibited(player, &values)? {
        return Err(RuleError::illegal(
            "a rule says this player can't cast this spell",
        ));
    }
    if program.timing == SpellTiming::MainPhase
        && !txn.main_phase_action(player)
        && !txn.has_flash_permission(object, CardFace::Front, true, player)?
    {
        return Err(RuleError::illegal(
            "main-phase spell casting requires active-player main-phase priority and empty stack",
        ));
    }
    if let Some(reason) = txn.spell_proposal_obstacle(program, player, &values, object.id)? {
        return Err(RuleError::illegal(reason));
    }
    Ok(SpellAnnouncement {
        player,
        original_object: object.id,
        cast_from: object.zone,
        face: CardFace::Front,
        face_down: true,
        play_permission,
    })
}
fn spell_proposal_obstacle(
    txn: &RulesTxn,
    program: &SpellProgram,
    player: PlayerId,
    source: &Characteristics,
    spell: ObjectId,
) -> Result<Option<&'static str>, String> {
    if program
        .printed_cost_object()
        .is_some_and(|cost| !txn.spell_cost_payable(player, cost))
    {
        return Ok(Some("no payable additional cost"));
    }
    // A spell names no battlefield source, so no target excludes one; only
    // a merge reads its own spell (CR 702.140a).
    let spell = (program.resolution == SpellResolution::Merge).then_some(spell);
    if !txn.has_target_domain(program, player, source, spell, None)? {
        return Ok(Some("no legal target for this proposal"));
    }
    Ok(None)
}
fn quote_cast_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    card: &ObjectHandle,
    x: Option<&Quantity>,
) -> Result<ManaCost, String> {
    txn.quote_face_cast_cost(viewer, card, CardFace::Front, x)
}
fn quote_face_cast_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    card: &ObjectHandle,
    face: CardFace,
    x: Option<&Quantity>,
) -> Result<ManaCost, String> {
    let card = txn.resolve_handle(viewer, card)?.card;
    cast_offer_route(txn, viewer, card, face, GrantChoice::Printed, x)?.quote
}

/// CR 601.2b, f: derive the terms and the quote from the same proposal.
/// The route remains known even when a price needs further choices.
pub(super) fn cast_offer_route<'a>(
    txn: &'a RulesTxn,
    viewer: PlayerId,
    card: CardId,
    face: CardFace,
    grant: GrantChoice,
    x: Option<&Quantity>,
) -> Result<CastOfferRoute<'a>, String> {
    let proposal = match grant {
        GrantChoice::Printed => txn.priority_spell_announcement(viewer, card, face, false)?,
        _ => txn.priority_spell_with_grant(viewer, card, face, false, grant)?,
    };
    let source = ObjectId {
        face: proposal.face,
        ..proposal.original_object
    };
    let definition = txn.proposal_definition(source, proposal.face_down)?;
    let (route, _) = costs::cast_route(
        txn,
        source,
        proposal.cast_from,
        definition,
        &costs::SpellCostChoices {
            cost: PlayCost::Printed,
            permission: proposal.play_permission.clone(),
            ..Default::default()
        },
        x,
        None,
    )?;
    let price = || -> Result<ManaCost, String> {
        txn.validate_ordinary_cast_quote(source, definition, viewer)?;
        graveyard_life_payable(txn, viewer, &proposal, definition)?;
        txn.casting_cost(
            source,
            viewer,
            proposal.cast_from,
            x,
            &PlayCost::Printed,
            proposal.play_permission.clone(),
        )
    };
    Ok(CastOfferRoute {
        route,
        quote: price(),
        terms: if matches!(proposal.cast_from, Zone::Graveyard { .. }) {
            txn.graveyard_route_terms(definition, proposal.play_permission.as_ref())
        } else {
            &[]
        },
        permission: proposal.play_permission,
    })
}
fn validate_ordinary_cast_quote(
    txn: &RulesTxn,
    source: ObjectId,
    definition: &Definition,
    viewer: PlayerId,
) -> Result<(), String> {
    if definition.alternative_spell.is_some()
        && let Some(base) = &definition.spell
        && let Some(reason) =
            txn.spell_proposal_obstacle(base, viewer, &definition.characteristics, source)?
    {
        return Err(reason.into());
    }
    Ok(())
}
fn quote_optional_cast_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    card: &ObjectHandle,
    face: CardFace,
    x: Option<&Quantity>,
    selected: &[String],
) -> Result<ManaCost, String> {
    let object = txn.resolve_handle(viewer, card)?;
    let proposal = txn.priority_spell_announcement(viewer, object.card, face, false)?;
    let source = ObjectId {
        face: proposal.face,
        ..proposal.original_object
    };
    let definition = txn.proposal_definition(source, proposal.face_down)?;
    txn.validate_ordinary_cast_quote(source, definition, viewer)?;
    let program = definition
        .spell
        .as_ref()
        .ok_or("missing spell cost program")?;
    if !definition.characteristics.hybrid_mana.is_empty()
        || x.is_some() != definition.cost_announces_x()
        || x.is_some_and(Quantity::is_negative)
    {
        return Err("optional cost quote requires a complete nonhybrid announcement".into());
    }
    optional_costs::validate_cost_selections(&program.optional_additional_costs, selected)?;
    let lock = txn.cost_lock_inputs(source, viewer, proposal.cast_from, 0, &[], x)?;
    txn.construct_spell_cost(
        source,
        proposal.cast_from,
        x,
        costs::SpellCostChoices {
            optional: selected,
            permission: proposal.play_permission,
            ..Default::default()
        },
        None,
        &lock,
    )
}
fn quote_hybrid_cast_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    card: &ObjectHandle,
    x: Option<&Quantity>,
    hybrid: &[HybridPayment],
) -> Result<ManaCost, String> {
    txn.quote_hybrid_face_cast_cost(viewer, card, CardFace::Front, x, hybrid)
}
fn quote_hybrid_face_cast_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    card: &ObjectHandle,
    face: CardFace,
    x: Option<&Quantity>,
    hybrid: &[HybridPayment],
) -> Result<ManaCost, String> {
    let object = txn.resolve_handle(viewer, card)?;
    let proposal = txn.priority_spell_announcement(viewer, object.card, face, false)?;
    let source = ObjectId {
        face: proposal.face,
        ..proposal.original_object
    };
    // CR 601.2b: the quote prices one complete announcement, one
    // alternative per printed symbol.
    let symbols = &txn
        .proposal_definition(source, proposal.face_down)?
        .characteristics
        .hybrid_mana;
    if symbols.is_empty() != hybrid.is_empty() {
        return Err("hybrid quote requires one choice per printed symbol".into());
    }
    let lock = txn.cost_lock_inputs(source, viewer, proposal.cast_from, 0, &[], x)?;
    txn.construct_spell_cost(
        source,
        proposal.cast_from,
        x,
        costs::SpellCostChoices {
            permission: proposal.play_permission,
            ..Default::default()
        },
        (!hybrid.is_empty()).then_some(hybrid),
        &lock,
    )
}
fn quote_alternative_cast_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    card: &ObjectHandle,
) -> Result<Option<(String, ManaCost)>, String> {
    txn.quote_face_alternative_cast_cost(viewer, card, CardFace::Front)
}
fn quote_face_alternative_cast_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    card: &ObjectHandle,
    face: CardFace,
) -> Result<Option<(String, ManaCost)>, String> {
    let object = txn.resolve_handle(viewer, card)?;
    let proposal = txn.priority_spell_announcement(viewer, object.card, face, false)?;
    let source = ObjectId {
        face: proposal.face,
        ..proposal.original_object
    };
    let definition = txn.proposal_definition(source, proposal.face_down)?;
    let Some(alternative) = txn.alternative_cost_offer(
        definition,
        proposal.cast_from,
        viewer,
        proposal.play_permission.as_ref(),
    )?
    else {
        return Ok(None);
    };
    if !optional_costs::payable_in_full(txn, viewer, source, alternative, true)? {
        return Ok(None);
    }
    let lock = txn.cost_lock_inputs(source, viewer, proposal.cast_from, 0, &[], None)?;
    let cost = txn.construct_spell_cost(
        source,
        proposal.cast_from,
        None,
        costs::SpellCostChoices {
            optional: std::slice::from_ref(&alternative.identity),
            permission: proposal.play_permission,
            ..Default::default()
        },
        None,
        &lock,
    )?;
    Ok(Some((alternative.identity.clone(), cost)))
}
fn quote_face_down_cast_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    card: &ObjectHandle,
) -> Result<ManaCost, String> {
    let object = txn.resolve_handle(viewer, card)?;
    let proposal = txn.priority_spell_announcement(viewer, object.card, CardFace::Front, true)?;
    // Price the face-down characteristics the spell will have, on a fork.
    let mut fork = txn.fork();
    fork.rules_mut()
        .objects
        .get_mut(&object.card)
        .ok_or("missing face-down quote card")?
        .face_down = FaceDown::cast(txn, object.card, true)?;
    fork.casting_cost(
        proposal.original_object,
        viewer,
        proposal.cast_from,
        None,
        &PlayCost::Printed,
        proposal.play_permission,
    )
}
fn can_propose_priority_spell(
    txn: &RulesTxn,
    player: PlayerId,
    card: CardId,
    face: CardFace,
    face_down: bool,
) -> Result<bool, RuleError> {
    match txn.priority_spell_announcement(player, card, face, face_down) {
        Ok(_) => Ok(true),
        Err(RuleError::Illegal(_)) => Ok(false),
        Err(error) => Err(error),
    }
}
fn announce_face_down_spell(
    txn: &mut RulesTxn,
    player: PlayerId,
    card: CardId,
) -> Result<(), String> {
    let announcement = txn.priority_spell_announcement(player, card, CardFace::Front, true)?;
    txn.begin_spell_announcement(announcement, None)
}
fn announce_priority_spell(
    txn: &mut RulesTxn,
    player: PlayerId,
    card: CardId,
    face: CardFace,
) -> Result<(), String> {
    let announcement = txn.priority_spell_announcement(player, card, face, false)?;
    txn.begin_spell_announcement(announcement, None)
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
    let Some(program) = definition.spell.as_ref() else {
        return Ok(None);
    };
    // CR 101.2, 608.2g, 702.85a: a cast an instruction permits is still
    // one a rule can prohibit; the card stays where it is.
    let values = proposal_values(
        txn,
        current,
        face,
        false,
        player,
        &definition.characteristics,
    )?;
    if txn.cast_prohibited(player, &values)?
        || txn
            .spell_proposal_obstacle(program, player, &values, current.id)?
            .is_some()
    {
        return Ok(None);
    }
    if let Some(modal) = &definition.modal_spell
        && !txn.modal_has_selection(modal, player, &definition.characteristics, None, &[], None)?
    {
        return Ok(None);
    }
    Ok(Some(SpellAnnouncement {
        player,
        original_object: current.id,
        cast_from: current.zone,
        face,
        face_down: false,
        play_permission: Some(permission.id),
    }))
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
    } = announcement;
    let card = original_object.card;
    txn.check_stack_capacity(1)?;
    // CR 702.37c, 708.4: a face-down spell's cost is priced from its
    // face-down characteristics once it is on the stack.
    let printed_cost = if face_down {
        None
    } else {
        Some(txn.casting_cost(
            ObjectId {
                face,
                ..original_object
            },
            player,
            cast_from,
            None,
            &play_cost,
            play_permission.clone(),
        )?)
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
    let total_cost = match printed_cost {
        Some(cost) => cost,
        None => txn.casting_cost(
            source,
            player,
            cast_from,
            None,
            &play_cost,
            play_permission.clone(),
        )?,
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
        effect_source_handles,
        source_facts: Some(source_facts),
        entity_targets: vec![],
        announced_entity_targets: vec![],
        stack_targets: vec![],
        announced_stack_targets: vec![],
        kind: StackKind::Spell,
        source_key: None,
        source_transforms: 0,
        player_targets: vec![],
        target_players: vec![],
        id,
        source: Some(source),
        controller: player,
        copy_of: None,
        targets: vec![],
        announced_targets: vec![vec![]; 4],
        paid: None,
        mana_uncounterable: false,
        mana_entry_counters: Vec::new(),
        play_cost,
        cast_children: vec![],
        departure: StackDeparture::Unchanged,
        total_cost,
        cast_from,
        play_permission,
    };
    entry.departure = txn.printed_departure(&entry);
    if entry.departure == StackDeparture::Unchanged
        && resolution.as_ref().is_some_and(|r| r.graveyard_exile)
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
        sacrifices: vec![],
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
                mtg_contracts::ModalCountCondition::SelectedOptionalCost { .. }
            )
        });
    let modes_pending = definition.modal_spell.is_some() && stack.mode_mask.is_none();
    if modes_pending && !optional_first {
        return Ok(Frame::ChooseModes { cast });
    }
    definition.spell.as_ref().ok_or("missing spell")?;
    if !txn.optional_cost_declarations(stack)?.is_empty()
        && stack.selected_additional_costs.is_none()
    {
        // A private restriction on an optional term must not disclose
        // hand eligibility through the presence of a question.
        let public = txn.publicly_offered_optional_costs(stack)?;
        let selected = match public.as_slice() {
            [] => vec![],
            [cost]
                if txn.required_alternative_cost(stack)? == Some(cost.identity.as_str())
                    && txn.offered_optional_costs(stack)? == public =>
            {
                let selected = vec![cost.identity.clone()];
                txn.validate_additional_cost_selection(stack.controller, &selected)?;
                selected
            }
            _ => return Ok(Frame::AdditionalCosts { cast }),
        };
        txn.rules_mut()
            .stack
            .last_mut()
            .ok_or("missing spell")?
            .selected_additional_costs = Some(selected);
        return txn.spell_announcement_frame(cast);
    }
    if modes_pending {
        return Ok(Frame::ChooseModes { cast });
    }
    // CR 601.2b: X is announced before the hybrid symbols' payments.
    if definition.cost_announces_x() && stack.x.is_none() {
        if !replaces_mana_cost(txn, stack) || !definition.announces_x() {
            return Ok(Frame::AnnounceX { cast });
        }
        // CR 107.3b: paying neither the mana cost nor an alternative
        // cost that includes X, the only legal choice for X is 0.
        txn.rules_mut()
            .stack
            .last_mut()
            .ok_or("missing announced spell")?
            .x = Some(Quantity::zero());
        return txn.spell_announcement_frame(cast);
    }
    if !txn.entry_hybrid_symbols(stack)?.is_empty() && stack.hybrid_colors.is_empty() {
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
        || (matches!(permission.id, PlayPermissionId::Exile(_)) && face != CardFace::Front)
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
        if txn.play_permission_matches(&permission, player, object, face, land)?
            && permission
                .use_limit
                .is_none_or(|limit| txn.permission_uses(player, &permission.id) < limit.maximum)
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
    // CR 305.2a: a graveyard land play uses a land play like any other.
    if library_top || matches!(object.zone, Zone::Graveyard { .. }) {
        let local = (!library_top)
            .then(|| txn.static_abilities_in(object, FunctioningZone::Graveyard))
            .transpose()?
            .into_iter()
            .flatten()
            .map(|effect| (object, None, effect));
        let summary = txn.static_summary();
        let battlefield = if summary.unresolved || summary.play_permissions {
            txn.battlefield_statics_keyed(None)?
        } else {
            Vec::new()
        }
        .into_iter()
        .map(|(source, key, effect)| (source, Some(key.index), effect));
        for (source, index, effect) in local.chain(battlefield) {
            // CR 611.3a: the permission is read live at each offer; the
            // id fixes the key only once a cast is proposed with it.
            if source.controller == player
                && let StaticEffect::Rule { rule, condition } = effect
                && matches!(rule, StaticRule::PlayPermission { .. })
                && let Some(permission) = RulesTxn::static_play_permission(
                    &PlayPermissionId::Static {
                        source: source.id,
                        key: match index {
                            Some(index) => txn.static_origin(source.id, index)?.0,
                            None => txn.values_key(source.id)?,
                        },
                        selection: source.entry_selection.clone(),
                    },
                    rule,
                )
                && txn.rule_holds(source, condition.as_ref())?
            {
                add(permission)?;
            }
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
fn permission_uses(txn: &RulesTxn, player: PlayerId, permission: &PlayPermissionId) -> u32 {
    txn.state.rules.play_permission_uses[player.0 as usize]
        .iter()
        .find(|used| used.permission == *permission)
        .map_or(0, |used| used.count)
}
// CR 611.3a: the key identifies a source, which may grant several
// unlimited permissions from the library top (lands and filtered spells).
fn static_permissions<'a>(
    txn: &'a RulesTxn,
    id: &'a PlayPermissionId,
) -> impl Iterator<Item = PlayPermission<'a>> {
    let definition = match id {
        PlayPermissionId::Static { key, .. } => txn.face_definition(*key).ok(),
        _ => None,
    };
    definition
        .into_iter()
        .flat_map(|d| &d.static_abilities)
        .filter_map(move |ability| match &ability.effect {
            StaticEffect::Rule { rule, .. } => RulesTxn::static_play_permission(id, rule),
            _ => None,
        })
}
/// CR 118.9, 601.2f-h, 702.34a: the permission chosen at announcement
/// supplies the alternative cost and determines the spell's departure.
fn permission_cost<'a>(
    txn: &'a RulesTxn,
    permission: &PlayPermissionId,
) -> Option<&'a PermissionCost> {
    match permission {
        PlayPermissionId::Static { key, .. } => {
            txn.face_definition(*key).ok()?.play_permission_cost()
        }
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
        _ => None,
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
/// CR 601.2f-h: the nonmana terms of a graveyard cast: the printed route's,
/// or those of the permission it is cast under.
fn graveyard_route_terms<'d>(
    txn: &'d RulesTxn,
    definition: &'d Definition,
    permission: Option<&PlayPermissionId>,
) -> &'d [CostTerm] {
    match permission {
        None => &definition.graveyard_costs,
        Some(id) => txn.permission_cost(id).map_or(&[], |cost| &cost.terms),
    }
}
/// CR 118.6, 202.1b, 712.6d: "equal to that card's mana cost" pays nothing
/// payable for a face without a mana cost of its own.
fn permission_mana_payable(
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
/// CR 119.4, 601.2f-h: a graveyard cast's life payment needs that much life.
fn graveyard_life_payable(
    txn: &RulesTxn,
    player: PlayerId,
    proposal: &SpellAnnouncement,
    definition: &Definition,
) -> Result<(), String> {
    if matches!(proposal.cast_from, Zone::Graveyard { .. })
        && let Some(amount) = txn
            .graveyard_route_terms(definition, proposal.play_permission.as_ref())
            .iter()
            .find_map(CostTerm::life)
        && !txn.can_pay_life(player, amount)?
    {
        return Err("insufficient life for graveyard cast".into());
    }
    Ok(())
}
fn play_permission_limit(txn: &RulesTxn, permission: &PlayPermissionId) -> Option<TurnUseLimit> {
    static_permissions(txn, permission).find_map(|grant| grant.use_limit)
}
fn consume_play_permission(txn: &mut RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let Some(permission) = entry.play_permission.clone() else {
        return Ok(());
    };
    let Some(limit) = txn.play_permission_limit(&permission) else {
        return Ok(());
    };
    let used = txn.permission_uses(entry.controller, &permission);
    if used >= limit.maximum {
        return Err("cast permission use limit reached".into());
    }
    let uses = &mut txn.rules_mut().play_permission_uses[entry.controller.0 as usize];
    match uses.binary_search_by(|used| used.permission.cmp(&permission)) {
        Ok(index) => uses[index].count = used + 1,
        Err(index) => uses.insert(
            index,
            PlayPermissionUse {
                permission,
                count: 1,
            },
        ),
    }
    Ok(())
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
fn valid_stack_play_permission(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    let (Some(source), Some(id)) = (entry.source, entry.play_permission.clone()) else {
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
        zone: entry.cast_from,
        ..current.clone()
    };
    if !entry.kind.is_spell()
        || txn.is_spell_copy(entry)
        || (prior.face_down.is_some()
            && (!matches!(entry.cast_from, Zone::Library { .. })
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
        )? && permission.use_limit.is_none_or(|limit| {
            let uses = txn.permission_uses(entry.controller, &id);
            if txn.stack_entry_complete(entry) {
                uses > 0 && uses <= limit.maximum
            } else {
                uses < limit.maximum
            }
        }))
    };
    let permission = match &id {
        PlayPermissionId::Prepare => {
            return Ok(entry.cast_from == Zone::Exile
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
            for permission in static_permissions(txn, &id) {
                if grantor.is_none()
                    && matches!(permission.scope, PlayScope::Rule(_))
                    && !txn.stack_entry_complete(entry)
                    && !matches!(permission.origin, PlayOrigin::Zone(PlayZone::OwnLibraryTop))
                {
                    continue;
                }
                if admits(permission)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        // The cast itself ended the exile object's grant; the rule that
        // made it is the card's.
        &PlayPermissionId::Exile(designation) => txn
            .physical_definition(source.card)
            .ok()
            .filter(|def| match designation {
                ExileDesignation::Adventure => def.layout == FaceLayout::Adventurer,
                _ => def
                    .hand_exile
                    .as_ref()
                    .is_some_and(|action| action.designation() == Some(designation)),
            })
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
            })
        }
    };
    permission.map_or(Ok(false), admits)
}
// CR 601.2b: an unlimited route can be unnamed when the costs agree.
// When they differ, name static grants by their source. A resolved rules
// change stays unnamed; the recipient itself has the granted ability
// (CR 113.7), even if the spell that granted it has left the stack.
fn grant_routes(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Vec<(Option<ObjectId>, PlayPermissionId)>, String> {
    let grants = txn.play_permissions(player, object, face, false)?;
    let mut costs = grants
        .iter()
        .filter(|(_, limit)| limit.is_none())
        .map(|(id, _)| txn.permission_cost(id));
    let mixed = costs
        .next()
        .is_some_and(|first| costs.any(|cost| cost != first));
    let has_unnamed_printed = mixed
        && grants.iter().any(|(id, _)| {
            !matches!(id, PlayPermissionId::Static { .. }) && txn.permission_cost(id).is_none()
        });
    let mut routes: Vec<(Option<ObjectId>, PlayPermissionId)> = Vec::new();
    for (id, limit) in grants {
        let source = match &id {
            PlayPermissionId::Static { source, .. } if limit.is_some() || mixed => Some(*source),
            PlayPermissionId::Resolved(_)
                if has_unnamed_printed && txn.permission_cost(&id).is_some() =>
            {
                Some(object.id)
            }
            _ => None,
        };
        // CR 609.4b: of two at one cost, the wider spending serves.
        match routes.iter_mut().find(|(key, _)| *key == source) {
            None => routes.push((source, id)),
            Some((_, kept))
                if txn.permission_spend(Some(&id)) > txn.permission_spend(Some(kept)) =>
            {
                *kept = id;
            }
            Some(_) => {}
        }
    }
    Ok(routes)
}

fn granted_cast_choices(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Vec<Option<ObjectId>>, String> {
    let mut choices = Vec::new();
    let mut routes = grant_routes(txn, player, object, face)?;
    // The ordinary cast from exile already takes a permission to pay the
    // printed cost, or else the only one there is.
    if object.zone == Zone::Exile {
        let costed = |(_, id): &(_, PlayPermissionId)| txn.permission_cost(id).is_some();
        if routes.iter().all(costed) {
            return Ok(choices);
        }
        routes.retain(costed);
    }
    for (source, _) in routes {
        // Without a printed cast, the ordinary cast action already offers
        // the unnamed grant.
        if source.is_none()
            && txn
                .priority_spell_with_grant(
                    player,
                    object.id.card,
                    face,
                    false,
                    GrantChoice::Printed,
                )
                .is_err()
        {
            continue;
        }
        let grant = source.map_or(GrantChoice::Unlimited, GrantChoice::Limited);
        if txn
            .priority_spell_with_grant(player, object.id.card, face, false, grant)
            .is_ok()
        {
            choices.push(source);
        }
    }
    Ok(choices)
}
fn announce_granted_spell(
    txn: &mut RulesTxn,
    player: PlayerId,
    card: CardId,
    face: CardFace,
    source: Option<ObjectId>,
) -> Result<(), String> {
    // CR 702.102a: a fused split spell only by the ordinary cast from hand.
    if face == CardFace::Fused {
        return Err("a granted cast cannot be fused".into());
    }
    let choice = source.map_or(GrantChoice::Unlimited, GrantChoice::Limited);
    let proposal = txn.priority_spell_with_grant(player, card, face, false, choice)?;
    txn.begin_spell_announcement(proposal, None)
}
fn quote_granted_cast_cost(
    txn: &RulesTxn,
    player: PlayerId,
    card: &ObjectHandle,
    face: CardFace,
    source: Option<&ObjectHandle>,
) -> Result<ManaCost, String> {
    let card = txn.resolve_handle(player, card)?.card;
    let source = source
        .map(|id| txn.resolve_handle(player, id))
        .transpose()?;
    let choice = source.map_or(GrantChoice::Unlimited, GrantChoice::Limited);
    cast_offer_route(txn, player, card, face, choice, None)?.quote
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
/// CR 118.9, 107.3b: whether this cast pays another cost in place of the
/// printed mana cost, by its resolving effect or by its permission. Then no
/// X or hybrid symbol of the mana cost is announced or paid.
pub(super) fn replaces_mana_cost(txn: &RulesTxn, entry: &StackInstance) -> bool {
    !entry.play_cost.is_printed()
        || (entry.play_permission.as_ref())
            .and_then(|id| txn.permission_cost(id))
            .is_some_and(|cost| matches!(cost.alternative, Some(PermissionMana::Cost(_))))
}
/// CR 702.34a: a grant can supply flashback even on a spell with no
/// printed flashback. A different permission supersedes the printed route.
pub(super) fn uses_flashback(cost: Option<&PermissionCost>, printed: Option<&Definition>) -> bool {
    cost.map_or_else(
        || printed.is_some_and(|d| d.flashback.is_some()),
        |c| c.exile_on_leave,
    )
}

fn graveyard_spell(txn: &RulesTxn, entry: &StackInstance) -> bool {
    matches!(entry.cast_from, Zone::Graveyard { .. })
        && entry.kind.is_spell()
        && !txn.is_spell_copy(entry)
}

pub(super) fn cast_with_flashback(txn: &RulesTxn, entry: &StackInstance) -> bool {
    if !graveyard_spell(txn, entry) {
        return false;
    }
    if entry.uses_printed_graveyard_route() {
        uses_flashback(None, txn.stack_definition(entry).ok())
    } else {
        uses_flashback(
            entry
                .play_permission
                .as_ref()
                .and_then(|id| txn.permission_cost(id)),
            None,
        )
    }
}

fn printed_departure(txn: &RulesTxn, entry: &StackInstance) -> StackDeparture {
    if !graveyard_spell(txn, entry) {
        return StackDeparture::Unchanged;
    }
    if cast_with_flashback(txn, entry)
        || txn.stack_definition(entry).is_ok_and(|d| {
            d.aftermath || (entry.uses_printed_graveyard_route() && d.has_graveyard_discard())
        })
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
            cast.origin.is_spell().then_some(stack.cast_from),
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
    if cast.origin.is_spell() {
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
            o.zone = stack.cast_from;
            o.face_down = None;
            o.controller = owner;
            o.default_controller = owner;
            o.tapped = false;
        }
        // CR 734.1: the card returns to its place in the pile it left.
        if let Some(slot) = cast.pile_slot {
            let rules = txn.rules_mut();
            if stack.cast_from == (Zone::Graveyard { owner }) {
                let pile = &mut rules.graveyards[usize::from(owner.0)];
                if slot > pile.len() {
                    return Err("invalid cast reversal graveyard slot".into());
                }
                pile.insert(slot, cast.original_object);
            } else {
                let pile = rules.libraries.entry(owner).or_default();
                if stack.cast_from != (Zone::Library { owner }) || slot > pile.len() {
                    return Err("invalid cast reversal library slot".into());
                }
                pile.insert(slot, cast.original_object.card);
            }
        }
        // The card returns publicly to the hand it was announced from.
        if cast.revealed_hand_consumed {
            if !matches!(stack.cast_from, Zone::Hand { owner: p } if p == owner) {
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
