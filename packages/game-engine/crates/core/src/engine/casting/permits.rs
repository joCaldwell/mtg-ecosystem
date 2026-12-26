//! CR 601.3: who may play which card, by which permission, for what price.
//! One reader for a static's permit, a lasting one, an instruction's and the
//! rules' own; and what a permission says of the cast made with it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

use super::{ExilePermission, GrantRoute, PlayPermissionId, SpellAnnouncement};
use crate::engine::costs::LockedChange;
use crate::engine::{
    CardFace, CardId, CastKeyword, CastZone, Characteristics, Definition, ExileDesignation,
    FaceDown, FaceLayout, FunctioningZone, Kept, LockedTerm, Object, ObjectId, PlayerId,
    ResolvedEffect, ResolvedEffectKind, RulesTxn, StackInstance, StaticEffect, Zone, attachments,
    cast_uses, described::Binder, effects, proposals, tokens,
};
use crate::engine::{HeldStatic, StaticKey, StaticSource};
use mtg_contracts::kir::{
    CastBy, Follows, Permit, PermitHolder, PlayAction, PlayPrice, PlayerExpr, Pred, Rule, SetExpr,
    Then, UsesPer, ZoneExpr,
};
use mtg_contracts::{HandExiled, Quantity};
use mtg_view::Under;
use std::borrow::Cow;

/// One permit as it stands for the cards it names.
pub(super) struct Leave<'a> {
    pub(super) id: PlayPermissionId,
    pub(super) permit: Cow<'a, Permit>,
    /// The cards it named once (CR 400.7); none if `permit.cards` is read
    /// live (CR 611.2c, 611.3a).
    pub(super) named: Option<&'a [ObjectId]>,
    /// CR 109.5: "you", and the object whose ability says it.
    pub(super) you: PlayerId,
    source: Option<ObjectId>,
    /// CR 611.2c: who a lasting effect's words named as it began.
    players: Option<&'a [PlayerId]>,
    /// CR 608.2h: whose zone it opens, if its words named one player's.
    of: Option<PlayerId>,
    /// CR 702.143a: the permission applies only after this turn.
    after_turn: Option<u64>,
    /// CR 702.170d: only during its player's main phase while the stack is
    /// empty, whatever the card's own timing.
    main_phase: bool,
    /// CR 202.3e: the X announced for the spell cast under it.
    spell_x: Option<&'a Quantity>,
}

/// CR 601.2a: a way a player may play a card now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::engine) struct Route {
    pub id: PlayPermissionId,
    /// It counts how often it is used.
    pub limited: bool,
}

impl<'a> Leave<'a> {
    /// What an instruction, or the rules, say of exact cards.
    pub(super) fn named(
        id: PlayPermissionId,
        permit: Cow<'a, Permit>,
        named: &'a [ObjectId],
        you: PlayerId,
    ) -> Self {
        Self {
            id,
            permit,
            named: Some(named),
            you,
            source: None,
            players: None,
            of: None,
            after_turn: None,
            main_phase: false,
            spell_x: None,
        }
    }

    /// CR 716.3d, 702.143a, 702.170d: what a rule says of a card it exiled.
    fn exiled(object: &'a Object, grant: ExilePermission) -> Self {
        let you = PlayerExpr::static_controller();
        let mut permit = Permit::new(SetExpr::source(), you, grant.action);
        permit.price = (grant.designation == ExileDesignation::Plotted).then(|| PLOTTED.clone());
        Self {
            after_turn: grant.after_turn,
            main_phase: grant.designation == ExileDesignation::Plotted,
            ..Self::named(
                PlayPermissionId::Exile(grant.designation),
                Cow::Owned(permit),
                std::slice::from_ref(&object.id),
                grant.player,
            )
        }
    }

    fn resolved(effect: &'a ResolvedEffect) -> Option<Self> {
        let ResolvedEffectKind::Permit {
            permit,
            players,
            objects,
            of,
            used: _,
            over: _,
        } = &effect.kind
        else {
            return None;
        };
        Some(Self {
            source: effect.origin.source,
            players: Some(players),
            of: *of,
            named: (!permit.stays_live()).then_some(objects.as_slice()),
            ..Self::named(
                PlayPermissionId::Resolved(effect.id),
                Cow::Borrowed(permit),
                objects,
                effect.origin.controller,
            )
        })
    }

    fn of_static(id: &'a PlayPermissionId, permit: &'a Permit, you: PlayerId) -> Option<Self> {
        let PlayPermissionId::Static { source, .. } = id else {
            return None;
        };
        let named = match source {
            StaticSource::Object(source) => std::slice::from_ref(source),
            StaticSource::Emblem(_) => &[],
        };
        let own = permit.cards == SetExpr::source();
        Some(Self {
            named: own.then_some(named),
            source: source.object(),
            ..Self::named(id.clone(), Cow::Borrowed(permit), &[], you)
        })
    }

    /// CR 108.3, 601.3: whether `player` is who may play `card`.
    fn lets(&self, txn: &RulesTxn, player: PlayerId, card: CardId) -> bool {
        match (&self.permit.who, self.players) {
            (PermitHolder::Owner, _) => txn.card_owner(card) == Some(player),
            (PermitHolder::Is(_), Some(players)) => players.contains(&player),
            (PermitHolder::Is(who), None) => self.names(txn, who, player),
        }
    }

    fn names(&self, txn: &RulesTxn, who: &PlayerExpr, player: PlayerId) -> bool {
        match who.is_you() || who.names_one() {
            true => self.you == player,
            false => txn.static_player(who, self.you, player),
        }
    }

    /// CR 400.7: whether the card is one it names, where it names it.
    fn reaches(&self, txn: &RulesTxn, object: &Object) -> Result<bool, String> {
        if let Some(named) = self.named {
            return Ok(named
                .iter()
                .any(|id| id.card == object.id.card && id.incarnation == object.id.incarnation));
        }
        let filter = match &self.permit.cards {
            SetExpr::Matching { zone, filter } => {
                let there = match (zone, object.zone) {
                    (ZoneExpr::Graveyards, Zone::Graveyard { .. })
                    | (ZoneExpr::Exile, Zone::Exile) => true,
                    (ZoneExpr::Graveyard { of }, Zone::Graveyard { owner })
                    | (ZoneExpr::Library { of }, Zone::Library { owner }) => match self.of {
                        Some(player) => player == owner,
                        None => self.names(txn, of, owner),
                    },
                    _ => false,
                };
                there.then_some(filter)
            }
            // CR 607.2a: the cards this incarnation of its source exiled. The
            // link ends as the card is cast.
            SetExpr::Past { filter, .. } => (object.zone == Zone::Exile
                && (self.source).is_some_and(|source| {
                    txn.linked_to(source, object.id) || txn.current(object.id).is_err()
                }))
            .then_some(filter),
            _ => None,
        };
        let Some(filter) = filter else {
            return Ok(false);
        };
        // What else its zone's cards were asked was read as the cast began.
        Ok(filter.is_empty()
            || txn.current(object.id).is_err()
            || txn.described_at(filter, self.holder(), object, effects::ReadAt::Now, None)?)
    }

    fn holder(&self) -> effects::Holder<'_> {
        let holder = match &self.id {
            PlayPermissionId::Static { source, kept, .. } => {
                effects::Holder::permission(self.you, source.object(), Kept::all(kept))
            }
            _ => effects::Holder::resolved(self.you),
        };
        holder.with_spell_x(self.spell_x)
    }

    /// CR 611.2c, 400.7: whether `player` may play `object` as `face` under
    /// it. What it asks of the spell is read on the values that spell would
    /// have (CR 601.2f, 601.3e, 712.8c).
    pub(super) fn admits(
        &self,
        txn: &RulesTxn,
        player: PlayerId,
        object: &Object,
        face: CardFace,
        land: bool,
    ) -> Result<bool, String> {
        // CR 707.12: only the resolving instruction that made a copy of a card
        // may cast it; no other permission reads a copy.
        let copy_admitted = (txn.state.rules.tokens.get(&object.id.card)).is_none_or(|identity| {
            matches!(self.id, PlayPermissionId::Resolution(owner)
                if identity.form() == tokens::IdentityForm::CardCopy
                    && identity.origin.as_ref().is_some_and(|o| o.stack_id == owner))
        });
        let mine = txn.state.rules.turn_owner == player;
        if !self.lets(txn, player, object.id.card)
            || !self.reaches(txn, object)?
            || !copy_admitted
            // CR 406.3b: a face-down card only by a player who may look at it.
            || object
                .exiled_face_down
                .is_some_and(|face_down| !face_down.may_look(player))
            || (land && self.permit.action != PlayAction::Play)
            // CR 716.3d: never as the Adventure; a foretold card has one face.
            || (matches!(
                self.id,
                PlayPermissionId::Exile(ExileDesignation::Adventure | ExileDesignation::Foretold)
            ) && face != CardFace::Front)
            || !self.by_own_way(txn, object, face)?
            || (self.after_turn).is_some_and(|turn| txn.state.rules.turn.number <= turn)
            || (self.permit.uses.as_ref())
                .is_some_and(|uses| uses.per == UsesPer::Turn { yours: true } && !mine)
        {
            return Ok(false);
        }
        self.quality(txn, player, object, face)
    }

    /// CR 118.9a, 601.2b, 716.3a: whether `face` has the way of being cast it
    /// asks for.
    fn by_own_way(&self, txn: &RulesTxn, object: &Object, face: CardFace) -> Result<bool, String> {
        let Some(by) = self.permit.by else {
            return Ok(true);
        };
        let root = txn.card_definition(object.id.card)?;
        Ok(object.face_down.is_none()
            && match by {
                CastBy::Keyword(keyword) => (root.face(face))
                    .and_then(|definition| definition.alternative())
                    .is_some_and(|(_, option)| option.keyword == Some(keyword)),
                CastBy::Adventure => {
                    face == CardFace::Back
                        && root.layout == FaceLayout::Inset(mtg_contracts::Inset::Adventure)
                }
                CastBy::Suspend => face == CardFace::Front && suspend_price(root).is_some(),
            })
    }

    /// CR 601.2i, 205.2b: whether its limit, if any, allows this play too.
    fn open(
        &self,
        txn: &RulesTxn,
        player: PlayerId,
        object: &Object,
        face: CardFace,
    ) -> Result<bool, String> {
        let types = match &self.permit.uses {
            None => return Ok(true),
            Some(uses) if uses.each_type => {
                let (_, spell) = cast_values(txn, player, object, face)?;
                cast_uses::nonland_types(&spell)
            }
            Some(_) => vec![],
        };
        Ok(cast_uses::open(txn, player, &self.id, types))
    }

    fn quality(
        &self,
        txn: &RulesTxn,
        player: PlayerId,
        object: &Object,
        face: CardFace,
    ) -> Result<bool, String> {
        played_as(txn, &self.permit.spell, self.holder(), player, object, face)
    }
}

/// CR 601.2f, 601.3e, 712.8c: whether `object`, played by `player` as `face`,
/// is what `spell` describes.
fn played_as(
    txn: &RulesTxn,
    spell: &Pred,
    holder: effects::Holder<'_>,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<bool, String> {
    if spell.is_empty() {
        return Ok(true);
    }
    if (txn.card_definition(object.id.card)?.face(face)).is_none() {
        return Ok(false);
    }
    let (values, characteristics) = cast_values(txn, player, object, face)?;
    // CR 702.37c: face down, it has none of its printed keywords.
    let definition = txn.proposal_definition(values.id, object.face_down.is_some())?;
    let facts = effects::Facts::spell(&values, &characteristics, definition);
    txn.static_predicate(spell, holder, &facts)
}

/// CR 601.3e, 712.8c: the spell `object` would be, cast by `player` as `face`.
fn cast_values(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<(Object, Characteristics), String> {
    let object = Object {
        id: ObjectId { face, ..object.id },
        controller: player,
        ..object.clone()
    };
    // CR 702.37c: a card cast face down is asked about as the face-down one.
    let definition = txn.proposal_definition(object.id, object.face_down.is_some())?;
    let base = txn.proposal_characteristics(&object, &definition.characteristics)?;
    txn.spell_values(&object, player, definition, base.into_owned())
}

/// CR 118.9, 702.62a: what casting a card for its suspend cost pays.
pub(super) fn suspend_price(root: &Definition) -> Option<PlayPrice> {
    let action = (root.hand_exile.as_ref())
        .filter(|action| matches!(action.exiled, HandExiled::WithCounters { .. }))?;
    Some(PlayPrice::instead(action.cost.clone()))
}

/// CR 702.170d.
static PLOTTED: std::sync::LazyLock<PlayPrice> = std::sync::LazyLock::new(PlayPrice::free);

/// CR 601.3, 611.2-3: every permission `player` has to play `object` as `face`
/// now, as a land or as a spell.
pub(super) fn routes(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
    land: bool,
) -> Result<Vec<Route>, String> {
    let mut matches: Vec<Route> = Vec::new();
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
            matches.push(Route {
                id: PlayPermissionId::Prepare,
                limited: false,
            });
        }
        return Ok(matches);
    }
    // CR 401.5: a permission for a library is for its top card.
    if let Zone::Library { owner } = object.zone
        && txn.top_library_card(owner) != Some(object.id.card)
    {
        return Ok(matches);
    }
    let mut add = |leave: Leave| -> Result<(), String> {
        if (!leave.main_phase || txn.main_phase_action(player))
            && leave.admits(txn, player, object, face, land)?
            && leave.open(txn, player, object, face)?
        {
            let route = Route {
                limited: leave.permit.uses.is_some(),
                id: leave.id,
            };
            if !land && object.face_down.is_none() {
                let definition = txn.proposal_definition(ObjectId { face, ..object.id }, false)?;
                if !permission_mana_payable(txn, Some(&route.id), definition) {
                    return Ok(());
                }
            }
            if !matches.contains(&route) {
                matches.push(route);
            }
        }
        Ok(())
    };
    if let Some(grant) = object
        .exile_permission
        .filter(|grant| grant.player == player && object.zone == Zone::Exile)
    {
        add(Leave::exiled(object, grant))?;
    }
    for effect in txn.state.rules.effects.iter().filter(|row| !row.over()) {
        if let Some(leave) = Leave::resolved(effect)
            && (leave.permit.when.as_ref()).map_or(Ok(true), |when| {
                txn.evaluate_condition(&Binder::lasting(effect), when)
            })?
        {
            add(leave)?;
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
        .map(|(index, ability)| HeldStatic {
            key: StaticKey::printed(object.id, index),
            maker: object.into(),
            time: 0,
            ability,
        });
    // CR 305.2a: a graveyard land play uses a land play like any other.
    let held = match statics_open(txn, object.zone) {
        true => txn.held_statics(None)?,
        false => Vec::new(),
    };
    for held in local.chain(held) {
        let Some((Rule::Permit(permit), condition)) = held.rule() else {
            continue;
        };
        // CR 611.3a: the permission is read live at each offer; the
        // id fixes the text only once a cast is proposed with it.
        let id = PlayPermissionId::Static {
            source: held.key.source,
            of: txn.static_origin(held.key)?,
            kept: txn.kept(held.maker).rows(),
        };
        if let Some(leave) = Leave::of_static(&id, permit, held.maker.you())
            && txn.rule_holds(held.maker, condition)?
        {
            add(leave)?;
        }
    }
    Ok(matches)
}

/// Whether a permanent's rule can open `zone` to anyone.
pub(in crate::engine) fn statics_open(txn: &RulesTxn, zone: Zone) -> bool {
    let summary = txn.static_summary();
    let opened = match zone {
        Zone::Graveyard { .. } => summary.opened.graveyards,
        Zone::Library { .. } => summary.opened.libraries,
        Zone::Exile => summary.opened.exile,
        _ => return false,
    };
    summary.unresolved || opened
}

/// Whether `player` can have a permission for a card in another player's
/// graveyard.
pub(in crate::engine) fn others_graveyards_open(txn: &RulesTxn) -> bool {
    let opens = |permit: &Permit| !matches!(permit.live_zone(), Some(ZoneExpr::Graveyard { of }) if of.is_you());
    let summary = txn.static_summary();
    summary.unresolved
        || summary.opened.others_graveyards
        || (txn.state.rules.effects.iter()).any(|effect| {
            matches!(&effect.kind, ResolvedEffectKind::Permit { permit, .. } if opens(permit))
        })
}
pub(super) fn may_play_land_with_permission(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<bool, String> {
    Ok(!txn.routes(player, object, face, true)?.is_empty())
}
/// CR 116.2a, 305.1: the ways to play a land from outside the hand, each with
/// the name the play gives it; one alone needs none.
pub(in crate::engine) fn land_ways(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Vec<GrantRoute>, String> {
    if object.zone == (Zone::Hand { owner: player }) {
        return Ok(vec![]);
    }
    grant_routes(txn, player, object, face, PlayAs::Land)
}

/// The permission recorded on a land play made `id`'s way: one that counts no
/// use and gives the land nothing is not.
pub(in crate::engine) fn recorded_land_permission(
    txn: &RulesTxn,
    id: PlayPermissionId,
) -> Option<PlayPermissionId> {
    permit(txn, &id)
        .is_some_and(|permit| permit.uses.is_some() || !permit.then.is_empty())
        .then_some(id)
}

/// CR 305.1: what allows a land play from outside the hand, to name on it.
pub(in crate::engine) fn land_permission_source(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
    under: Option<Under<ObjectId>>,
) -> Result<Option<String>, String> {
    let ways = land_ways(txn, player, object, face)?;
    let taken = ways.iter().find(|way| way.under == under);
    Ok(permission_oracle_id(
        txn,
        taken.map(|way| &way.id),
        Some(object.id.card),
    ))
}
/// CR 113.7a, 611.2-3: what a static ability or a resolved effect permits.
pub(super) fn permit<'a>(txn: &'a RulesTxn, id: &PlayPermissionId) -> Option<&'a Permit> {
    match id {
        PlayPermissionId::Static { of, .. } => match &txn.static_text(of).ok()?.effect {
            StaticEffect::Rule {
                rule: Rule::Permit(permit),
                ..
            } => Some(permit),
            _ => None,
        },
        PlayPermissionId::Resolved(id) => {
            let effect = (txn.state.rules.effects.iter()).find(|effect| effect.id == *id)?;
            match &effect.kind {
                ResolvedEffectKind::Permit { permit, .. } => Some(permit),
                _ => None,
            }
        }
        PlayPermissionId::Exile(_)
        | PlayPermissionId::Prepare
        | PlayPermissionId::Resolution(_) => None,
    }
}
/// CR 118.9, 601.2f-h, 702.34a: the permission chosen at announcement
/// supplies the alternative cost and determines the spell's departure.
pub(super) fn permission_cost<'a>(
    txn: &'a RulesTxn,
    id: &PlayPermissionId,
) -> Option<&'a PlayPrice> {
    match id {
        PlayPermissionId::Exile(ExileDesignation::Plotted) => Some(&PLOTTED),
        id => permit(txn, id)?.price.as_ref(),
    }
}
/// CR 118.9a, 601.2b: the keyword of the card's own whose cost a cast under
/// this permission has to pay.
pub(in crate::engine) fn permission_keyword(
    txn: &RulesTxn,
    permission: Option<&PlayPermissionId>,
) -> Option<CastKeyword> {
    match permit(txn, permission?)?.by? {
        CastBy::Keyword(keyword) => Some(keyword),
        CastBy::Adventure | CastBy::Suspend => None,
    }
}
/// CR 609.4b, 118.14: how freely mana pays for a spell cast under this
/// permission.
pub(super) fn permission_spend(
    txn: &RulesTxn,
    permission: Option<&PlayPermissionId>,
) -> Option<mtg_contracts::kir::SpendAs> {
    permit(txn, permission?)?.spend
}
/// CR 400.7h, 611.3: what a permission does to what is played with it.
pub(in crate::engine) fn permission_then(
    txn: &RulesTxn,
    permission: Option<&PlayPermissionId>,
) -> Vec<Then> {
    permission
        .and_then(|id| permit(txn, id))
        .map_or_else(Vec::new, |permit| permit.then.clone())
}
/// CR 601.2f, 611.2a: what a lasting permission changes in the cost of a
/// spell `caster` casts under it.
pub(in crate::engine) fn permission_costs(
    txn: &RulesTxn,
    permission: Option<&PlayPermissionId>,
    caster: PlayerId,
) -> Vec<LockedChange> {
    let Some(PlayPermissionId::Resolved(id)) = permission else {
        return vec![];
    };
    let effect = txn.state.rules.effects.iter().find(|row| row.id == *id);
    effect.map_or_else(Vec::new, |effect| {
        let ResolvedEffectKind::Permit { permit, .. } = &effect.kind else {
            return vec![];
        };
        let origin = &effect.origin;
        (permit.then.iter())
            .filter_map(|then| match &then.does {
                Follows::Costs { change, opponents }
                    if !opponents || caster != origin.controller =>
                {
                    Some(change.clone())
                }
                _ => None,
            })
            .map(|change| LockedChange::installed(txn.seating(), origin, change))
            .collect()
    })
}
/// CR 305.1, 614.1c: what playing `object` as the land `face` under a
/// permission does to that land.
fn land_follows<'t>(
    txn: &'t RulesTxn,
    id: &PlayPermissionId,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Vec<&'t Then>, String> {
    let mut follows = vec![];
    for then in permit(txn, id).map_or(&[][..], |permit| &permit.then) {
        let holder = effects::Holder::resolved(player);
        if matches!(then.does, Follows::Enters { .. } | Follows::Gains { .. })
            && played_as(txn, &then.spell, holder, player, object, face)?
        {
            follows.push(then);
        }
    }
    Ok(follows)
}

/// CR 614.1c: whether a land played under it enters tapped.
pub(in crate::engine) fn enters_tapped(
    txn: &RulesTxn,
    permission: Option<&PlayPermissionId>,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<bool, String> {
    let Some(id) = permission else {
        return Ok(false);
    };
    let follows = land_follows(txn, id, player, object, face)?;
    Ok(follows.iter().any(|then| then.does.tapped()))
}
/// CR 601.2f-h: the nonmana terms of the route a cast takes from `from`: what
/// the instruction casting it states, its permission's, else those of the
/// option that opens its graveyard, at the announced `x`.
pub(super) fn route_terms(
    txn: &RulesTxn,
    definition: &Definition,
    (from, x): (Zone, Option<&Quantity>),
    permission: Option<&PlayPermissionId>,
    effect: Option<&PlayPrice>,
) -> Vec<LockedTerm> {
    let stated = effect.or_else(|| permission.and_then(|id| txn.permission_cost(id)));
    match (stated, permission) {
        // CR 107.3b, 118.9: nothing here pays for the {X} of its mana cost.
        (Some(price), _) => price.terms_for(&definition.characteristics.printed_mana_value()),
        (None, None) if matches!(from, Zone::Graveyard { .. }) => (definition
            .opening(CastZone::Graveyard))
        .map_or_else(Vec::new, |(_, option)| option.cost().terms.at_x(x).0),
        (None, _) => vec![],
    }
}
/// CR 118.6, 202.1b, 712.6d: "equal to that card's mana cost" pays nothing
/// payable for a face without a mana cost of its own.
pub(in crate::engine) fn permission_mana_payable(
    txn: &RulesTxn,
    permission: Option<&PlayPermissionId>,
    definition: &Definition,
) -> bool {
    !permission
        .and_then(|id| txn.permission_cost(id))
        .is_some_and(|cost| cost.own_mana() && definition.characteristics.payable_cost().is_none())
}
/// CR 119.4, 601.2f-h: a route's life payment needs that much life, which
/// mana abilities can still gain if the total `asks_mana`.
pub(in crate::engine) fn route_life_payable(
    txn: &RulesTxn,
    cast: &SpellAnnouncement,
    asks_mana: bool,
) -> Result<bool, String> {
    if cast.play_permission.is_none() && !matches!(cast.cast_from, Zone::Graveyard { .. }) {
        return Ok(true);
    }
    let definition = txn.proposal_definition(cast.source(), cast.face_down)?;
    let permission = cast.play_permission.as_ref();
    (txn.route_terms(
        definition,
        (cast.cast_from, None),
        permission,
        cast.price.as_ref(),
    )
    .iter())
    .find_map(|term| term.life()?.fixed())
    .map_or(Ok(true), |amount| {
        crate::engine::chosen_cost::life_in_reach(txn, cast.player, amount, asks_mana)
    })
}
/// Whether a saved effect is what the instruction `printed` made. `live`:
/// it was made just now.
pub(super) fn valid_lasting(
    txn: &RulesTxn,
    printed: &Permit,
    you: PlayerId,
    saved: (&Permit, &[PlayerId], &[ObjectId]),
    live: bool,
) -> bool {
    let (permit, players, objects) = saved;
    let holder = match &permit.who {
        PermitHolder::Owner => players.is_empty(),
        PermitHolder::Is(who) if who.is_you() => players == [you],
        PermitHolder::Is(who) => {
            (!who.names_one() || players.len() == 1)
                && players.windows(2).all(|pair| pair[0] < pair[1])
                && players.iter().all(|player| txn.seating().has(*player))
        }
    };
    if permit != printed || !holder {
        return false;
    }
    if permit.stays_live() || objects.is_empty() {
        return permit.stays_live() && objects.is_empty();
    }
    (!matches!(permit.cards, SetExpr::One { .. }) || objects.len() == 1)
        && objects.windows(2).all(|pair| pair[0] < pair[1])
        && objects.iter().all(|id| {
            // CR 400.7, 611.2c: a named card can have moved on.
            let there = match txn.state.rules.objects.get(&id.card) {
                Some(object) => {
                    (!live && id.incarnation < object.id.incarnation) || object.id == *id
                }
                // CR 731.2, 800.4a: the card merged into a permanent, or
                // left the game with its owner.
                None => !live && txn.is_rowless(*id),
            };
            there && !txn.state.rules.tokens.contains_key(&id.card)
        })
}
/// Whether a card with this definition can carry `designation` in exile.
pub(in crate::engine) fn designates(
    definition: &Definition,
    designation: ExileDesignation,
) -> bool {
    match designation {
        ExileDesignation::Adventure => {
            definition.layout == FaceLayout::Inset(mtg_contracts::Inset::Adventure)
        }
        ExileDesignation::Foretold => (definition.hand_exile.as_ref())
            .is_some_and(|action| action.designation() == Some(designation)),
        // CR 702.170c-d: any card can be plotted.
        ExileDesignation::Plotted => true,
        ExileDesignation::Warped => {
            (definition.cast_options.iter()).any(|option| option.keyword == Some(CastKeyword::Warp))
        }
    }
}
/// CR 118.9a, 702.37c, 702.168b: whether `object` may be cast face down with
/// `permission`, or with none where it needs none. Paying {3} is an alternative
/// cost, so the permission can't have one of its own.
pub(in crate::engine) fn casts_face_down(
    txn: &RulesTxn,
    object: &Object,
    permission: Option<&PlayPermissionId>,
) -> bool {
    let mana_cost = permission.is_none_or(|id| match id {
        PlayPermissionId::Static { .. }
        | PlayPermissionId::Resolved(_)
        | PlayPermissionId::Exile(ExileDesignation::Adventure | ExileDesignation::Warped) => {
            permit(txn, id).is_none_or(|permit| permit.by.is_none())
                && (txn.permission_cost(id)).is_none_or(|cost| !cost.replaces())
        }
        // The foretell cost, no cost, or what the resolving instruction says.
        PlayPermissionId::Exile(ExileDesignation::Foretold | ExileDesignation::Plotted)
        | PlayPermissionId::Prepare
        | PlayPermissionId::Resolution(_) => false,
    });
    // CR 708.5, 903.10a: commander combat damage is tracked publicly by
    // physical card, so its tally would identify a commander cast face down
    // from a hidden zone. From a public one everybody saw which card left.
    let public = match object.zone {
        Zone::Command { .. } | Zone::Graveyard { .. } => true,
        Zone::Exile => object.exiled_face_down.is_none(),
        _ => false,
    };
    mana_cost && (public || txn.state.rules.commanders.history(object.id.card).is_none())
}
/// CR 202.3e, 601.2e: the most X the permission a spell is cast under leaves
/// it, or `None` without a bound.
pub(super) fn permission_x_limit(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<Quantity>, String> {
    let asks = (entry.permission().and_then(|id| permit(txn, id)))
        .is_some_and(|permit| !permit.spell.is_empty());
    let admits = |x: u64| valid_stack_play_permission(txn, entry, Some(&Quantity::from_u64(x)));
    // No mana value a text names comes near this.
    let (mut least, mut over) = (0, 1 << 20);
    if !asks || admits(over)? {
        return Ok(None);
    }
    while over - least > 1 {
        let middle = (least + over) / 2;
        match admits(middle)? {
            true => least = middle,
            false => over = middle,
        }
    }
    Ok(Some(Quantity::from_u64(least)))
}
pub(super) fn valid_stack_play_permission(
    txn: &RulesTxn,
    entry: &StackInstance,
    spell_x: Option<&Quantity>,
) -> Result<bool, String> {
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
        || (prior.face_down.is_some() && !casts_face_down(txn, &prior, Some(&id)))
    {
        return Ok(false);
    }
    let admits = |leave: Leave<'_>| -> Result<bool, String> {
        let leave = Leave { spell_x, ..leave };
        Ok(
            leave.admits(txn, entry.controller, &prior, source.face, false)?
                && match (&leave.permit.uses, txn.stack_entry_complete(entry)) {
                    (Some(_), true) => cast_uses::used(txn, entry.controller, &id),
                    (_, _) => leave.open(txn, entry.controller, &prior, source.face)?,
                },
        )
    };
    let own;
    let leave = match &id {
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
            // CR 601.2e: once the total cost is locked, it may have ended.
            .find(|row| row.id == id && (!row.over() || entry.payment.lock.is_some()))
            .and_then(Leave::resolved),
        PlayPermissionId::Static { source, kept, .. } => {
            // CR 601.2e-g: check the choice against the same incarnation
            // while it remains. A top-card grant survives its source leaving.
            let grantor = (source.object()).and_then(|source| txn.current(source).ok());
            let there = match source {
                StaticSource::Object(_) => grantor.is_some(),
                StaticSource::Emblem(timestamp) => txn.emblem(*timestamp).is_ok(),
            };
            if grantor.is_some_and(|object| txn.kept(object).rows() != *kept) {
                return Ok(false);
            }
            // CR 109.5, 611.3a: it was the caster's own, whoever has the
            // source now.
            permit(txn, &id)
                .and_then(|permit| {
                    // CR 109.5: a permission for others is its source's.
                    let you = match &permit.who {
                        PermitHolder::Is(who) if !who.is_you() => {
                            grantor.map_or(entry.controller, |source| source.controller)
                        }
                        _ => entry.controller,
                    };
                    Leave::of_static(&id, permit, you)
                })
                .filter(|leave| {
                    let top = matches!(leave.permit.live_zone(), Some(ZoneExpr::Library { .. }));
                    there
                        || leave.permit.spell.is_empty()
                        || entry.payment.lock.is_some()
                        || txn.stack_entry_complete(entry)
                        || top
                })
        }
        // The cast itself ended the exile object's grant; the rule that
        // made it is the card's.
        &PlayPermissionId::Exile(designation) => txn
            .physical_definition(source.card)
            .ok()
            .filter(|def| designates(def, designation))
            .map(|_| {
                Leave::exiled(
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
            own = Permit::new(
                SetExpr::source(),
                PlayerExpr::static_controller(),
                PlayAction::Cast,
            );
            recorded.then(|| {
                Leave::named(
                    id.clone(),
                    Cow::Borrowed(&own),
                    std::slice::from_ref(&prior.id),
                    entry.controller,
                )
            })
        }
    };
    leave.map_or(Ok(false), admits)
}
/// The permissions `player` could cast `object` as `face` with: those for the
/// spell its card is, and those for the Aura it could be (CR 702.103d).
pub(in crate::engine) fn cast_permissions(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Vec<Route>, String> {
    let mut permissions = txn.routes(player, object, face, false)?;
    let definition = txn.card_definition(object.id.card)?.face(face);
    if let Some(aura) = definition.and_then(|card| attachments::as_bestowed(object, card)) {
        for permission in txn.routes(player, &aura, face, false)? {
            if !permissions.contains(&permission) {
                permissions.push(permission);
            }
        }
    }
    Ok(permissions)
}

/// What a card is played as.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::engine) enum PlayAs {
    Land,
    Spell,
    /// CR 702.37c: with its front face.
    FaceDown,
}

/// CR 601.2b: the ways to play `object`, one for each permission that differs
/// in what the play costs or how, what follows from it or whether uses are counted.
/// An unlimited one can be unnamed when the others agree with it; else a static
/// grant is named by its source. A resolved rules change stays unnamed; the
/// recipient itself has the granted ability (CR 113.7), even if the spell that
/// granted it has left the stack.
pub(in crate::engine) fn grant_routes(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
    play: PlayAs,
) -> Result<Vec<GrantRoute>, String> {
    let grants = match play {
        PlayAs::Land => txn.routes(player, object, face, true)?,
        PlayAs::Spell => cast_permissions(txn, player, object, face)?,
        PlayAs::FaceDown => {
            let spell = Object {
                face_down: FaceDown::cast(txn, object.id.card, true)?,
                ..object.clone()
            };
            let mut routes = txn.routes(player, &spell, face, false)?;
            routes.retain(|route| casts_face_down(txn, object, Some(&route.id)));
            routes
        }
    };
    let terms = |route: &Route| {
        let permit = permit(txn, &route.id);
        // A price is a spell's alone.
        let (cost, then) = match play {
            PlayAs::Land => (None, land_follows(txn, &route.id, player, object, face)?),
            _ => (
                txn.permission_cost(&route.id),
                permit.map_or_else(Vec::new, |permit| permit.then.iter().collect()),
            ),
        };
        Ok::<_, String>((
            route.limited,
            permit.and_then(|permit| permit.by),
            cost,
            then,
        ))
    };
    let grants: Vec<_> = (grants.iter())
        .map(|route| Ok((route, terms(route)?)))
        .collect::<Result<_, String>>()?;
    let mut unlimited = grants.iter().filter(|(route, _)| !route.limited);
    let mixed = unlimited
        .next()
        .is_some_and(|(_, first)| unlimited.any(|(_, other)| other != first));
    let has_unnamed_printed = mixed
        && grants.iter().any(|(Route { id, .. }, _)| {
            !matches!(id, PlayPermissionId::Static { .. }) && txn.permission_cost(id).is_none()
        });
    let mut ways = Vec::<(Option<ObjectId>, &Route, _)>::new();
    for (route, terms) in &grants {
        let source = match &route.id {
            PlayPermissionId::Static { source, .. } if route.limited || mixed => source.object(),
            PlayPermissionId::Resolved(_) | PlayPermissionId::Exile(_)
                if has_unnamed_printed && txn.permission_cost(&route.id).is_some() =>
            {
                Some(object.id)
            }
            _ => None,
        };
        // CR 609.4b: of two that differ in nothing else, the one with the
        // wider spending serves.
        let spend = |route: &Route| txn.permission_spend(Some(&route.id));
        let same = (ways.iter_mut()).find(|(named, _, kept)| *named == source && *kept == terms);
        match same {
            None => ways.push((source, route, terms)),
            Some((_, kept, _)) if spend(route) > spend(kept) => *kept = route,
            Some(_) => {}
        }
    }
    if let ([(_, only, _)], true) = (&ways[..], play != PlayAs::Spell) {
        return Ok(vec![GrantRoute {
            under: None,
            id: only.id.clone(),
        }]);
    }
    let named = |(at, (source, route, _)): (usize, &(_, &Route, _))| {
        let nth = ways[..at].iter().filter(|way| way.0 == *source).count();
        Ok(GrantRoute {
            under: Under::name(*source, u8::try_from(nth).map_err(|_| "permission limit")?),
            id: route.id.clone(),
        })
    };
    ways.iter().enumerate().map(named).collect()
}

/// CR 601.2b, 609.4b: the permission an ordinary cast from exile takes: one
/// that leaves the printed cost, without a use limit, then the one whose mana
/// spending is widest; the first of equals.
pub(in crate::engine) fn ordinary_exile_permission(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Option<PlayPermissionId>, String> {
    let routes = cast_permissions(txn, player, object, face)?;
    let taken = routes
        .into_iter()
        .rev()
        .max_by_key(|Route { id, limited }| {
            let spend = txn.permission_spend(Some(id));
            (txn.permission_cost(id).is_none(), !limited, spend)
        });
    Ok(taken.map(|route| route.id))
}

/// CR 601.2a, g, 708.2: the cast fixes the permission's values before
/// costs can move its source. Never follow a successor to look up the name.
pub(in crate::engine) fn permission_oracle_id(
    txn: &RulesTxn,
    permission: Option<&PlayPermissionId>,
    spell: Option<CardId>,
) -> Option<String> {
    let (source, key) = match permission? {
        PlayPermissionId::Static { source, of, .. } => match *source {
            StaticSource::Object(source) if txn.is_face_down(source) => return None,
            StaticSource::Object(source) => (source, of.key),
            StaticSource::Emblem(_) => return txn.key_oracle_id(of.key).ok().flatten(),
        },
        // CR 113.7a: a resolved grant names the face whose program made it.
        PlayPermissionId::Resolved(id) => {
            let effect = txn.state.rules.effects.iter().find(|e| e.id == *id)?;
            (effect.origin.source?, effect.origin.face_key()?)
        }
        _ => return None,
    };
    if Some(source.card) == spell {
        return None;
    }
    txn.key_oracle_id(key).ok().flatten()
}
