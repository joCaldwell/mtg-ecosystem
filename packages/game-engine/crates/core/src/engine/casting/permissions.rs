//! Play permissions, grant routes, permission costs/riders/spending, and scope/stack-permission validation.

use super::{ExilePermission, GrantRoute, PlayPermissionId, SpellAnnouncement};
use crate::engine::{
    CardFace, CardId, CardKind, CastKeyword, CastZone, CostTerm, Definition, ExileDesignation,
    FaceLayout, FunctioningZone, Object, ObjectId, PlayerId, ResolvedEffect, ResolvedEffectKind,
    RulesTxn, StackInstance, StaticEffect, Zone, attachments, cast_uses, effects, proposals,
    tokens,
};
use mtg_contracts::kir::{
    PermissionCost, PermissionMana, PermissionRider, PlayAction, PlayHolder, PlayZone, Pred, Scope,
    SetExpr, StaticRule, TurnUseLimit,
};

pub(super) enum PlayScope<'a> {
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
pub(super) enum PlayOrigin {
    Zone(PlayZone),
    Instruction,
}

pub(super) struct PlayPermission<'a> {
    pub(super) id: PlayPermissionId,
    pub(super) origin: PlayOrigin,
    pub(super) action: PlayAction,
    pub(super) scope: PlayScope<'a>,
    pub(super) use_limit: Option<TurnUseLimit>,
    /// CR 702.143a: the permission applies only after this turn.
    pub(super) after_turn: Option<u64>,
    /// CR 702.170d: only during its player's main phase while the stack is
    /// empty, whatever the card's own timing.
    pub(super) main_phase: bool,
}

pub(super) fn play_origin(zone: PlayZone, player: PlayerId) -> Zone {
    match zone {
        PlayZone::Exile => Zone::Exile,
        PlayZone::OwnGraveyard => Zone::Graveyard { owner: player },
        PlayZone::OwnLibraryTop => Zone::Library { owner: player },
    }
}
pub(super) fn play_permission_matches(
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
        // CR 702.37c: a card cast face down is asked about as the face-down one.
        let spell = match object.face_down {
            Some(_) => txn.proposal_definition(object.id, true).ok(),
            None => (txn.card_definition(object.id.card).ok()).and_then(|root| root.face(face)),
        };
        spell.is_some_and(|def| {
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
        txn.static_predicate(
            filter,
            effects::Holder::permission(player, *source, selection.clone()),
            &effects::Facts::draft(
                &spell,
                &characteristics,
                mtg_contracts::kir::Layer::PowerToughnessModify,
            ),
        )
    };
    Ok(match permission.scope {
        PlayScope::Exact(objects) => exact(objects),
        PlayScope::Filter(filter) => admits(filter),
        PlayScope::ExactSpell(objects, filter) => exact(objects) && admits(filter),
        PlayScope::Rule(filter) => rule_admits(filter)?,
    })
}
pub(super) fn resolved_permission(effect: &ResolvedEffect) -> Option<PlayPermission<'_>> {
    let ResolvedEffectKind::PlayPermission {
        zone,
        objects,
        filter,
        action,
        cost,
        ..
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
/// CR 611.2a, 701.65a: whether `player` is who the effect lets play `card`.
fn may_play(txn: &RulesTxn, effect: &ResolvedEffect, player: PlayerId, card: CardId) -> bool {
    match effect.kind {
        ResolvedEffectKind::PlayPermission {
            holder: PlayHolder::Owner,
            ..
        } => (txn.state.rules.cards.get(&card)).is_some_and(|card| card.owner == player),
        _ => effect.origin.controller == player,
    }
}
pub(super) fn static_play_permission<'a>(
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
pub(super) fn exile_permission(object: &Object, grant: ExilePermission) -> PlayPermission<'_> {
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
pub(super) fn play_permissions(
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
        if may_play(txn, effect, player, object.id.card)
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
pub(super) fn may_play_land_with_permission(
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
pub(in crate::engine) fn land_permission(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Option<cast_uses::StaticPlace>, String> {
    if object.zone == (Zone::Hand { owner: player }) {
        return Ok(None);
    }
    Ok(taken_land_permission(txn, player, object, face)?
        .filter(|(id, limited)| *limited || gives(txn, id))
        .and_then(|(id, _)| cast_uses::StaticPlace::of_permission(&id)))
}

fn gives(txn: &RulesTxn, id: &PlayPermissionId) -> bool {
    (txn.permission_riders(id).iter()).any(|rider| rider.program().is_some())
}

/// The permission the play is made under, and whether it is one with a limit.
fn taken_land_permission(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Option<(PlayPermissionId, bool)>, String> {
    Ok((txn
        .play_permissions(player, object, face, true)?
        .into_iter())
    .map(|(id, limit)| (id, limit.is_some()))
    .min_by_key(|(id, limited)| (*limited, gives(txn, id))))
}

/// CR 305.1: what allows a land play from outside the hand, to name on it.
pub(in crate::engine) fn land_permission_source(
    txn: &RulesTxn,
    player: PlayerId,
    object: &Object,
    face: CardFace,
) -> Result<Option<String>, String> {
    if object.zone == (Zone::Hand { owner: player }) {
        return Ok(None);
    }
    let taken = taken_land_permission(txn, player, object, face)?;
    Ok(permission_oracle_id(
        txn,
        taken.as_ref().map(|(id, _)| id),
        Some(object.id.card),
    ))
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
pub(super) fn permission_cost<'a>(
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
pub(super) fn permission_riders<'a>(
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
pub(super) fn permission_spend(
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
pub(super) fn route_terms<'d>(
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
pub(in crate::engine) fn permission_mana_payable(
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
    (txn.route_terms(definition, cast.cast_from, permission)
        .iter())
    .find_map(CostTerm::life)
    .map_or(Ok(true), |amount| {
        crate::engine::chosen_cost::life_in_reach(txn, cast.player, amount, asks_mana)
    })
}
pub(super) fn valid_play_scope(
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
        SetExpr::Past { .. } => zone == PlayZone::Exile && !objects.is_empty(),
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
                    None => !live && txn.is_rowless(*id),
                }
            };
            valid_incarnation
                && !txn.state.rules.tokens.contains_key(&id.card)
                && owner.is_some_and(|owner| exile || owner == player)
        })
}
/// Whether a card with this definition can carry `designation` in exile.
pub(in crate::engine) fn designates(
    definition: &Definition,
    designation: ExileDesignation,
) -> bool {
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
            (txn.permission_cost(id)).is_none_or(|cost| cost.alternative.is_none())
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
pub(super) fn valid_stack_play_permission(
    txn: &RulesTxn,
    entry: &StackInstance,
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
            .find(|effect| effect.id == id && may_play(txn, effect, entry.controller, source.card))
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
pub(in crate::engine) fn cast_permissions(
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
pub(in crate::engine) fn grant_routes(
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
pub(in crate::engine) fn permission_oracle_id(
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
