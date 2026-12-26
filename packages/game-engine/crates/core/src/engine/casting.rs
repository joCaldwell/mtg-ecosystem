//! Spell casting entry points and shared types (CR 601.2).
//!
//! - `announcement`: proposal checks, spell and resolution announcements, frame staging, departures, and next-spell rules.
//! - `permits`: play permissions, grant routes, permission costs/riders/spending, and scope/stack validation.
//! - `handoff`: locking the spell cost into the mana window, intrinsic mana activation, and CR 734 cast reversal.

mod announcement;
mod handoff;
mod permits;

use super::*;
use mtg_contracts::kir::{Permit, PlayAction, PlayPrice, Then};

pub(super) use announcement::{
    OUT_OF_TIME, allows_cast_origin, begin_cast_values, cast_offer_route, cast_with_flashback,
    exiles_instead, follows, in_time, opened_graveyard, opens_graveyard, proposal_definition,
    proposal_values, proposed_names, respend_next_spell_rules,
};
pub(super) use permits::{
    PlayAs, Route, cast_permissions, casts_face_down, designates, enters_tapped, grant_routes,
    land_permission_source, land_ways, ordinary_exile_permission, others_graveyards_open,
    permission_costs, permission_keyword, permission_mana_payable, permission_oracle_id,
    permission_then, recorded_land_permission, route_life_payable, statics_open,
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
pub enum PlayPermissionId {
    Resolved(EffectId),
    /// CAP-73 1b: the source and the values key its permission was read
    /// under when the cast was proposed (CR 601.2a, 611.3a). The key is a
    /// record of the cast, fixed at proposal and never refreshed.
    Static {
        source: ObjectId,
        key: copiable_identity::ValuesKey,
        /// The ability's place on that face: it may have several.
        ability: u32,
        /// CR 607.2d: the grantor's answers its rule may read. CR 601.2e-g:
        /// paying for the spell may sacrifice the grantor.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kept: Vec<KeptChoice>,
    },
    /// CR 716.3d, 702.143a: the rule that exiled this card so; see
    /// [`ExilePermission`].
    Exile(ExileDesignation),
    /// CR 723.3c: cast the prepared permanent's copy from exile.
    Prepare,
    /// CR 608.2g: the resolving instruction of this stack entry.
    Resolution(StackId),
}

/// The words of a cast offer.
pub(super) struct CastOfferRoute<'a> {
    /// The word for the option, or the grant, that opens the zone.
    pub keyword: Option<CastKeyword>,
    /// CR 702.127a.
    pub aftermath: bool,
    pub terms: std::borrow::Cow<'a, [LockedTerm]>,
}

/// A permission that opens a card's zone, with what a player names it by when
/// more than one does.
pub(super) struct GrantRoute {
    pub under: Option<mtg_view::Under<ObjectId>>,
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
    /// CR 608.2g: what an instruction casting it asks instead of its cost.
    pub price: Option<PlayPrice>,
    /// CR 400.7h: what the permission says follows.
    pub then: Vec<Then>,
    /// CR 601.3b: only [`proposals::timed_option`] allows it now; a gift or
    /// the spell's own rule that gives flash makes no cast late.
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
    /// (`named`). The instruction is the permission, so timing does not
    /// apply (CR 608.2g); prohibitions, a castable spell face, legal targets
    /// and a legal mode selection still do (CR 601.2c, 700.2). A filtered
    /// instruction tests the face being cast (CR 601.3e).
    #[inline]
    pub(super) fn resolution_spell_announcement(
        &self,
        player: PlayerId,
        arg1: (ObjectId, CardFace),
        owner: StackId,
        named: &[ObjectId],
        permit: &Permit,
    ) -> Result<Option<SpellAnnouncement>, String> {
        announcement::resolution_spell_announcement(self, player, arg1, owner, named, permit)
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
    pub(super) fn routes(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
        land: bool,
    ) -> Result<Vec<Route>, String> {
        permits::routes(self, player, object, face, land)
    }

    #[inline]
    pub(super) fn permission_cost(&self, permission: &PlayPermissionId) -> Option<&PlayPrice> {
        permits::permission_cost(self, permission)
    }

    #[inline]
    pub(super) fn permission_spend(
        &self,
        permission: Option<&PlayPermissionId>,
    ) -> Option<mtg_contracts::kir::SpendAs> {
        permits::permission_spend(self, permission)
    }

    #[inline]
    pub(super) fn route_terms(
        &self,
        definition: &Definition,
        from: Zone,
        permission: Option<&PlayPermissionId>,
        effect: Option<&PlayPrice>,
    ) -> Vec<LockedTerm> {
        permits::route_terms(self, definition, from, permission, effect)
    }

    #[inline]
    pub(super) fn may_play_land_with_permission(
        &self,
        player: PlayerId,
        object: &Object,
        face: CardFace,
    ) -> Result<bool, String> {
        permits::may_play_land_with_permission(self, player, object, face)
    }

    #[inline]
    pub(super) fn valid_lasting_permit(
        &self,
        printed: &Permit,
        you: PlayerId,
        saved: (&Permit, &[PlayerId], &[ObjectId]),
        live: bool,
    ) -> bool {
        permits::valid_lasting(self, printed, you, saved, live)
    }

    /// CR 400.7, 601.2a: validate the authority that named the card's
    /// pre-announcement object. Replay authenticates conditions at the cast.
    #[inline]
    pub(super) fn valid_stack_play_permission(
        &self,
        entry: &StackInstance,
    ) -> Result<bool, String> {
        permits::valid_stack_play_permission(self, entry, entry.declaration.x.as_ref())
    }

    #[inline]
    pub(super) fn permission_x_limit(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<Quantity>, String> {
        permits::permission_x_limit(self, entry)
    }

    /// CR 716.3c–d, 721.3c–d: copies keep the chosen characteristics.
    /// Only a physical Adventure card can be exiled to play later.
    pub(super) fn inset_finish(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<mtg_contracts::Finish>, String> {
        if !entry.kind.is_spell() || entry.source_id()?.face != CardFace::Back {
            return Ok(None);
        }
        let root = self.physical_definition(entry.source_id()?.card)?;
        Ok(root.layout.finish().filter(|finish| {
            *finish == mtg_contracts::Finish::ShuffleOwner || !self.is_spell_copy(entry)
        }))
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
