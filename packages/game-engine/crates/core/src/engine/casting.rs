//! Spell casting entry points and shared types (CR 601.2).
//!
//! - `announcement`: proposal checks, spell and resolution announcements, frame staging, departures, and next-spell rules.
//! - `permissions`: play permissions, grant routes, permission costs/riders/spending, and scope/stack validation.
//! - `handoff`: locking the spell cost into the mana window, intrinsic mana activation, and CR 734 cast reversal.

mod announcement;
mod handoff;
mod permissions;

use super::*;
use mtg_contracts::kir::{
    PermissionCost, PermissionRider, PlayAction, PlayZone, Pred, SetExpr, StaticRule, TurnUseLimit,
};

pub(super) use announcement::{
    OUT_OF_TIME, allows_cast_origin, begin_cast_values, cast_offer_route, cast_with_flashback,
    exiles_instead, in_time, opened_graveyard, opens_graveyard, proposal_values,
    respend_next_spell_rules,
};
pub(super) use permissions::{
    cast_permissions, casts_face_down, designates, grant_routes, land_permission,
    permission_mana_payable, permission_oracle_id, route_life_payable,
};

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
        announcement::proposal_definition(self, object, face_down)
    }

    #[inline]
    pub(super) fn announcement_mana_frame(&mut self, cast: Casting) -> Result<Frame, String> {
        handoff::announcement_mana_frame(self, cast)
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
        announcement::resolution_spell_announcement(self, player, arg1, owner, scope, spell)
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
        announcement::announce_resolution_spell(self, player, arg1, spell, resolution)
    }

    // CR 601.2a-i: one proposal constructor owns the move, fresh stack identity
    // and unfinished payment marker. No cast occurrence is emitted here.
    #[inline]
    pub(super) fn begin_spell_announcement(
        &mut self,
        announcement: SpellAnnouncement,
        resolution: Option<ResolutionCast>,
    ) -> Result<(), String> {
        announcement::begin_spell_announcement(self, announcement, resolution)
    }

    // All supported spells share modes/X/target routing. This selects a stage,
    // never grants a casting permission or changes a target filter's meaning.
    #[inline]
    pub(super) fn spell_announcement_frame(&mut self, cast: Casting) -> Result<Frame, String> {
        announcement::spell_announcement_frame(self, cast)
    }

    #[inline]
    fn play_origin(zone: PlayZone, player: PlayerId) -> Zone {
        permissions::play_origin(zone, player)
    }

    /// CR 611.2c, 400.7: exact scopes name the original incarnation;
    /// filters read the characteristics of the proposed face (CR 712.8c).
    #[inline]
    fn play_permission_matches(
        &self,
        permission: &permissions::PlayPermission,
        player: PlayerId,
        object: &Object,
        face: CardFace,
        land: bool,
    ) -> Result<bool, String> {
        permissions::play_permission_matches(self, permission, player, object, face, land)
    }

    #[inline]
    fn resolved_permission(effect: &ResolvedEffect) -> Option<permissions::PlayPermission<'_>> {
        permissions::resolved_permission(effect)
    }

    #[inline]
    fn static_play_permission<'a>(
        id: &'a PlayPermissionId,
        rule: &'a StaticRule,
    ) -> Option<permissions::PlayPermission<'a>> {
        permissions::static_play_permission(id, rule)
    }

    #[inline]
    fn exile_permission(
        object: &Object,
        grant: ExilePermission,
    ) -> permissions::PlayPermission<'_> {
        permissions::exile_permission(object, grant)
    }

    #[inline]
    pub(super) fn play_permissions(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
        land: bool,
    ) -> Result<Vec<(PlayPermissionId, Option<TurnUseLimit>)>, String> {
        permissions::play_permissions(self, player, object, face, land)
    }

    #[inline]
    pub(super) fn permission_cost(&self, permission: &PlayPermissionId) -> Option<&PermissionCost> {
        permissions::permission_cost(self, permission)
    }

    #[inline]
    pub(super) fn permission_spend(
        &self,
        permission: Option<&PlayPermissionId>,
    ) -> Option<mtg_contracts::kir::SpendAs> {
        permissions::permission_spend(self, permission)
    }

    #[inline]
    pub(super) fn permission_riders(&self, permission: &PlayPermissionId) -> &[PermissionRider] {
        permissions::permission_riders(self, permission)
    }

    #[inline]
    pub(super) fn route_terms<'d>(
        &'d self,
        definition: &'d Definition,
        from: Zone,
        permission: Option<&PlayPermissionId>,
    ) -> std::borrow::Cow<'d, [CostTerm]> {
        permissions::route_terms(self, definition, from, permission)
    }

    #[inline]
    pub(super) fn may_play_land_with_permission(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
    ) -> Result<bool, String> {
        permissions::may_play_land_with_permission(self, player, object, face)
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
        permissions::valid_play_scope(self, what, player, kind, printed_cost, printed_spend, live)
    }

    /// CR 400.7, 601.2a: validate the authority that named the card's
    /// pre-announcement object. Replay authenticates conditions at the cast.
    #[inline]
    pub(super) fn valid_stack_play_permission(
        &self,
        entry: &StackInstance,
    ) -> Result<bool, String> {
        permissions::valid_stack_play_permission(self, entry)
    }

    /// CR 716.3b: the spell is on the stack as an Adventure.
    /// A copy is never a card and is not exiled (CR 707.10, 716.3c-d).
    #[inline]
    pub(super) fn cast_as_adventure(&self, entry: &StackInstance) -> Result<bool, String> {
        announcement::cast_as_adventure(self, entry)
    }

    /// CR 702.34a, 702.133a, 702.127a: flashback and jump-start require
    /// their own route. Aftermath applies to every graveyard cast.
    #[inline]
    pub(super) fn printed_departure(&self, entry: &StackInstance) -> StackDeparture {
        announcement::printed_departure(self, entry)
    }

    /// CR 800.4a, 702.61a: casting prohibitions apply to every permission.
    #[inline]
    pub(crate) fn validate_cast_permission(&self, player: PlayerId) -> Result<(), String> {
        announcement::validate_cast_permission(self, player)
    }

    #[inline]
    pub(crate) fn validate_mana_activation(
        &self,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<(), String> {
        handoff::validate_mana_activation(self, player, object)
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
        handoff::activate_selected_intrinsic_mana(self, input, object, color, resume)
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
        handoff::reverse_cast(self, cast, reason, undo_mana)
    }
}
