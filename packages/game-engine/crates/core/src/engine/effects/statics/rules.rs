//! Static and resolved game-rule queries: untap step, activation bans, player restrictions/keywords, hand size, land plays, and skips.
use mtg_contracts::kir::{
    ActivationBan, ActivationProhibition, Allowance, HandSizeChange, PlayerAction,
    PlayerRestriction, Pred, StaticEffect, StaticRule, TurnPart, UntapStepRule,
};
use mtg_contracts::{CardKind, Characteristics, KeywordAbility, Quantity};

use crate::engine::{
    CardId, EffectKey, ObjectId, PlayerId, ResolvedEffectKind, RulesTxn, UntapLimit, history_query,
};

use super::live_battlefield_rules;

impl RulesTxn {
    /// CR 502.3: the permanents the active player untaps in this untap
    /// step, read once from current control and characteristics.
    #[inline]
    pub(in crate::engine) fn untap_step_set(&self) -> Result<Option<UntapStepSet>, String> {
        untap_step_set(self)
    }

    #[inline]
    pub(in crate::engine) fn static_land_allowance(
        &self,
        player: PlayerId,
        total: &mut Quantity,
    ) -> Result<bool, String> {
        static_land_allowance(self, player, total)
    }

    #[inline]
    pub(in crate::engine) fn static_hand_size(
        &self,
        player: PlayerId,
    ) -> Result<Option<Quantity>, String> {
        static_hand_size(self, player)
    }

    /// CR 614.10: the first permanent, in table order, that makes `player`
    /// skip this if it would begin for them now.
    #[inline]
    pub(in crate::engine) fn static_skip(
        &self,
        player: PlayerId,
        what: TurnPart,
    ) -> Result<Option<ObjectId>, String> {
        static_skip(self, player, what)
    }

    /// CR 602.5, 101.2: the widest activation ban on `object` now, for the
    /// one player who can activate its abilities: the object rule's ban and
    /// the ban its controller's player rules put on it. Published per object
    /// (`VisibleObject::activation_ban`), so it holds only while no ability
    /// of a battlefield permanent can be activated by another player (CR
    /// 602.2): the compiler rejects an activation `permission` ("any player
    /// may activate"), and every activation check requires the controller.
    /// Admitting that permission first publishes this ban per activator.
    /// An object off the battlefield, such as a card in hand or a graveyard,
    /// has none. `sources` limits the statics read as in the other
    /// `*_with_sources` queries.
    #[inline]
    pub(in crate::engine) fn activation_ban_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Option<ActivationBan>, String> {
        activation_ban(self, object, sources)
    }

    /// Whether some object rule may ban activating abilities now.
    #[inline]
    pub(in crate::engine) fn may_ban_objects(&self) -> bool {
        let summary = self.static_summary();
        summary.unresolved
            || summary.activation_prohibitions
            || (self.state.rules.effects.iter())
                .any(|e| matches!(e.kind, ResolvedEffectKind::ActivationProhibition { .. }))
    }

    /// The object rules of [`Self::activation_ban_with_sources`], each with
    /// the effect that makes it.
    #[inline]
    pub(in crate::engine) fn object_activation_bans(
        &self,
        object: ObjectId,
    ) -> Result<Vec<(EffectKey, ActivationBan)>, String> {
        object_activation_bans(self, object, None)
    }

    /// CR 602.5, 101.2: whether `player` can't begin to activate an
    /// ability of `object` now: the object rule's ban on `object` or a ban
    /// `player`'s player rules put on it. "Can't" beats any permission to
    /// activate. Every place an activation can begin reads this.
    #[inline]
    pub(in crate::engine) fn activation_forbidden(
        &self,
        player: PlayerId,
        object: ObjectId,
        mana_ability: bool,
    ) -> Result<bool, String> {
        activation_forbidden(self, player, object, mana_ability)
    }

    /// CR 101.2: the actions `player` can't take now, each once, in
    /// `PlayerAction` order. "Can't" beats any permission or instruction
    /// to take the action. `sources` limits the statics read as in the
    /// other `*_with_sources` queries.
    #[inline]
    pub(crate) fn player_restrictions_with_sources(
        &self,
        player: PlayerId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<PlayerAction>, String> {
        player_restrictions(self, player, sources)
    }

    /// CR 702.11c, 702.18a: the keywords statics give `player` now.
    #[inline]
    pub(in crate::engine) fn player_keywords(
        &self,
        player: PlayerId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<KeywordAbility>, String> {
        player_keywords(self, player, sources)
    }

    /// CR 101.2: whether `player` can't take `action` now. Every place the
    /// action would happen reads this.
    #[inline]
    pub(in crate::engine) fn player_restricted(
        &self,
        player: PlayerId,
        action: PlayerAction,
    ) -> Result<bool, String> {
        player_restricted(self, player, action)
    }

    /// CR 101.2, 205.4e, 601.3, 601.3e, 708.4: whether a rule says `player`
    /// can't cast a spell with `spell`, the characteristics of the proposal's
    /// chosen face or its face-down characteristics. Read where a cast
    /// begins, where a resolution casts, and when a departure rechecks a
    /// proposal (CR 800.4a); never after payment (CR 601.2e).
    ///
    /// (D) A choice that changes a read value is read for each answer as the
    /// cast begins, and the cast then keeps to the legal ones (bestow, CR
    /// 702.103b: `proposals::start`). Prototype (CR 719.3b) needs the same.
    #[inline]
    pub(in crate::engine) fn cast_prohibited(
        &self,
        player: PlayerId,
        names: &[&str],
        spell: &Characteristics,
    ) -> Result<bool, String> {
        cast_prohibited(self, player, names, spell)
    }

    /// The rules of [`Self::player_restrictions_with_sources`], each with the
    /// effect that makes it.
    #[inline]
    pub(in crate::engine) fn player_bans(
        &self,
        player: PlayerId,
    ) -> Result<Vec<(EffectKey, PlayerAction)>, String> {
        player_bans(self, player, None)
    }

    #[inline]
    pub(in crate::engine) fn forbids_cast(
        &self,
        player: PlayerId,
        action: &PlayerAction,
        names: &[&str],
        spell: &Characteristics,
    ) -> Result<bool, String> {
        forbids_cast(self, player, action, names, spell)
    }

    /// CR 101.2, 602.5: whether `action` forbids activating abilities of
    /// `object` that aren't mana abilities.
    #[inline]
    pub(in crate::engine) fn forbids_activation(
        &self,
        action: &PlayerAction,
        object: ObjectId,
    ) -> Result<bool, String> {
        match action {
            PlayerAction::Activate { sources, .. } => {
                bans_activation_of(self, object, sources.as_ref(), None)
            }
            _ => Ok(false),
        }
    }

    #[inline]
    pub(in crate::engine) fn lacks_legend(
        &self,
        player: PlayerId,
        spell: &Characteristics,
    ) -> Result<bool, String> {
        lacks_legend(self, player, spell)
    }
}

/// What the active player's untap step untaps (CR 502.3).
pub(in crate::engine) struct UntapStepSet {
    pub player: PlayerId,
    pub untaps: Vec<ObjectId>,
    /// Those of `untaps` the player may choose not to untap.
    pub optional: Vec<ObjectId>,
    /// Each limit over `untaps` with its source.
    pub limits: Vec<(ObjectId, UntapLimit)>,
}

fn untap_step_set(txn: &RulesTxn) -> Result<Option<UntapStepSet>, String> {
    let Some(active) = txn.state.rules.active else {
        return Ok(None);
    };
    let tapped = || {
        txn.state
            .rules
            .objects
            .values()
            .filter(|o| o.present_on_battlefield() && o.tapped)
    };
    if tapped().next().is_none() {
        return Ok(Some(UntapStepSet {
            player: active,
            untaps: vec![],
            optional: vec![],
            limits: vec![],
        }));
    }
    let rules = txn.live_static_rules(txn.battlefield_statics(None)?, |r| {
        matches!(r, StaticRule::UntapStep { .. })
    })?;
    // CR 502.3, 611.2a: a resolved skip names the incarnation it bound.
    let skipped = |object: ObjectId| {
        txn.state.rules.effects.iter().any(|effect| {
            matches!(effect.kind, ResolvedEffectKind::UntapSkip { target, of, .. }
                if target == object && of.is_none_or(|player| player == active))
        })
    };
    let mut set = Vec::new();
    // CR 502.3: a Skip names the controller's own untap step, and every
    // permanent here is the active player's.
    'base: for object in tapped().filter(|o| o.controller == active) {
        // CR 701.43a: "your next untap step" is the exerting player's.
        if skipped(object.id) || object.designations.exerted.contains(&active) {
            continue;
        }
        for (source, rule) in &rules {
            if let StaticRule::UntapStep {
                step: UntapStepRule::Skip { affects },
            } = rule
                && txn.declaration_scope(affects, source, object.id)?
            {
                continue 'base;
            }
        }
        set.push(object.id);
    }
    // CR 502.3: "your untap step" is the active player's, and `set` holds
    // only what they control.
    let optional = set
        .iter()
        .copied()
        .filter(|object| {
            rules.iter().any(|(source, rule)| {
                let StaticRule::UntapStep { step } = rule else {
                    return false;
                };
                source.id == *object && *step == UntapStepRule::Optional
            })
        })
        .collect();
    // CR 502.3, 101.2: a limit counts the active player's own permanents
    // left after Skip; a Join addition below is outside every limit.
    let mut limits = vec![];
    for (source, rule) in &rules {
        if let StaticRule::UntapStep {
            step:
                UntapStepRule::Limit {
                    players,
                    filter,
                    maximum,
                },
        } = rule
            && txn.static_player(players, txn.seats(source), active)
        {
            let mut members = vec![];
            for object in &set {
                if txn.declaration_matches(filter, source, *object)? {
                    members.push(*object);
                }
            }
            let maximum = maximum.clone();
            limits.push((source.id, UntapLimit { members, maximum }));
        }
    }
    // CR 502.3: a Join untaps its permanents in the active player's step
    // too, whoever controls them; that step is not their controller's, so
    // no Skip applies.
    let joins = rules
        .iter()
        .filter_map(|(source, rule)| match rule {
            StaticRule::UntapStep {
                step: UntapStepRule::Join { affects, players },
            } if txn.static_player(players, txn.seats(source), active) => Some((source, affects)),
            _ => None,
        })
        .collect::<Vec<_>>();
    for object in tapped().filter(|o| o.controller != active) {
        for (source, affects) in &joins {
            if txn.declaration_scope(affects, source, object.id)? {
                set.push(object.id);
                break;
            }
        }
    }
    Ok(Some(UntapStepSet {
        player: active,
        untaps: set,
        optional,
        limits,
    }))
}

fn activation_forbidden(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    mana_ability: bool,
) -> Result<bool, String> {
    let ban = object_activation_ban(txn, object, None)?
        .max(player_activation_ban(txn, player, object, None)?);
    Ok(ban.is_some_and(|ban| ban.covers(mana_ability)))
}

fn activation_ban(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Option<ActivationBan>, String> {
    let Ok(target) = txn.current(object) else {
        return Ok(None);
    };
    if !target.present_on_battlefield() {
        return Ok(None);
    }
    let controller = target.controller;
    Ok(object_activation_ban(txn, object, sources)?
        .max(player_activation_ban(txn, controller, object, sources)?))
}

/// CR 602.5, 109.2: the widest ban `player`'s player rules put on
/// activating `object`'s abilities. A rule with no source description, or
/// one by name, covers every zone; any other description covers a
/// battlefield permanent whose current characteristics it matches.
fn player_activation_ban(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Option<ActivationBan>, String> {
    let mut widest = None;
    for action in player_restrictions(txn, player, sources)? {
        let PlayerAction::Activate {
            abilities,
            sources: described,
        } = action
        else {
            continue;
        };
        if bans_activation_of(txn, object, described.as_ref(), sources)? {
            widest = widest.max(Some(abilities));
        }
    }
    Ok(widest)
}

/// CR 109.2, 602.5: whether a player's ban on abilities of `described` reaches
/// those of `object`: a described source is a permanent, and a named one is
/// wherever it is.
fn bans_activation_of(
    txn: &RulesTxn,
    object: ObjectId,
    described: Option<&Pred>,
    sources: Option<&[CardId]>,
) -> Result<bool, String> {
    let Some(filter) = described else {
        return Ok(true);
    };
    let source = txn.current(object)?;
    let facts = txn.color_layer_with_sources(object, sources)?;
    Ok((source.present_on_battlefield() || filter.reads_name())
        && filter
            .matches_card(&txn.object_names(source)?, &facts)
            .ok_or("unread activation prohibition filter")?)
}

/// CR 602.5, 101.2: the widest ban the object rule puts on `object`.
fn object_activation_ban(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Option<ActivationBan>, String> {
    let bans = object_activation_bans(txn, object, sources)?;
    Ok(bans.into_iter().map(|(_, ban)| ban).max())
}

/// Each object rule that bans activating `object`'s abilities, with the
/// effect that makes it.
fn object_activation_bans(
    txn: &RulesTxn,
    object: ObjectId,
    sources: Option<&[CardId]>,
) -> Result<Vec<(EffectKey, ActivationBan)>, String> {
    let Ok(target) = txn.current(object) else {
        return Ok(vec![]);
    };
    if !target.present_on_battlefield() {
        return Ok(vec![]);
    }
    // CR 611.2c, 701.35a, 400.7: a resolved ban stays on the incarnation it
    // was installed on, whoever controls it. It is not a static ability, so
    // `sources` (which limits the statics read) does not filter it.
    let mut bans: Vec<_> = (txn.state.rules.effects.iter())
        .filter_map(|effect| match effect.kind {
            ResolvedEffectKind::ActivationProhibition { target, abilities } if target == object => {
                Some((EffectKey::Resolved { id: effect.id }, abilities))
            }
            _ => None,
        })
        .collect();
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let wanted = |r: &StaticRule| matches!(r, StaticRule::ActivationProhibition(_));
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.activation_prohibitions
        || !(txn.indexed_battlefield_statics(sources))
            .any(|(_, _, effect)| matches!(effect, StaticEffect::Rule { rule, .. } if wanted(rule)))
    {
        return Ok(bans);
    }
    // CR 602.5: read as an activation begins, on the object's values then.
    let mut facts = None;
    for (source, key, effect) in txn.battlefield_statics_keyed(sources)? {
        let Some(StaticRule::ActivationProhibition(ActivationProhibition { affects, abilities })) =
            txn.unpack_static_rule(source, effect, wanted)?
        else {
            continue;
        };
        if facts.is_none() {
            facts = Some(txn.facts_now(target, sources)?);
        }
        if let Some(facts) = &facts
            && txn.action_scope_matches(affects, source, facts, None)?
        {
            let effect = EffectKey::StaticAbility {
                source: source.id,
                ability: key.index,
            };
            bans.push((effect, *abilities));
        }
    }
    Ok(bans)
}

fn player_restrictions(
    txn: &RulesTxn,
    player: PlayerId,
    sources: Option<&[CardId]>,
) -> Result<Vec<PlayerAction>, String> {
    let mut actions: Vec<_> = (player_bans(txn, player, sources)?.into_iter())
        .map(|(_, action)| action)
        .collect();
    actions.sort_unstable();
    actions.dedup();
    Ok(actions)
}

/// Each rule by which `player` can't take an action now, with the effect that
/// makes it.
fn player_bans(
    txn: &RulesTxn,
    player: PlayerId,
    sources: Option<&[CardId]>,
) -> Result<Vec<(EffectKey, PlayerAction)>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let wanted = |r: &StaticRule| matches!(r, StaticRule::PlayerRestriction(_));
    let summary = txn.static_summary();
    let mut bans = vec![];
    if (summary.unresolved || summary.player_restrictions)
        && (txn.indexed_battlefield_statics(sources))
            .any(|(_, _, effect)| matches!(effect, StaticEffect::Rule { rule, .. } if wanted(rule)))
    {
        for (source, key, effect) in txn.battlefield_statics_keyed(sources)? {
            if let Some(StaticRule::PlayerRestriction(PlayerRestriction {
                player: who,
                action,
            })) = txn.unpack_static_rule(source, effect, wanted)?
                && txn.static_player(who, txn.seats(source), player)
            {
                let effect = EffectKey::StaticAbility {
                    source: source.id,
                    ability: key.index,
                };
                let kept = txn.kept(source);
                bans.push((effect, action.with_kept(&|link| kept.value(link).cloned())));
            }
        }
    }
    // CR 608.2h: an installed rule names the players read as it resolved.
    bans.extend(
        (txn.state.rules.effects.iter()).filter_map(|effect| match &effect.kind {
            ResolvedEffectKind::PlayerRestriction { players, action }
                if players.contains(&player) =>
            {
                Some((EffectKey::Resolved { id: effect.id }, action.clone()))
            }
            _ => None,
        }),
    );
    Ok(bans)
}

fn player_keywords(
    txn: &RulesTxn,
    player: PlayerId,
    sources: Option<&[CardId]>,
) -> Result<Vec<KeywordAbility>, String> {
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    let mut abilities = Vec::new();
    for effect in txn.state.rules.effects.iter() {
        if let ResolvedEffectKind::PlayerKeywords { players, keywords } = &effect.kind
            && players.contains(&player)
        {
            abilities.extend_from_slice(keywords);
        }
    }
    if summary.unresolved || summary.player_keywords {
        let objects = live_battlefield_rules(txn, sources, |r| {
            matches!(r, StaticRule::PlayerKeywords { .. })
        })?
        .into_iter()
        .map(|(source, rule)| (source.controller, rule));
        // CR 114.4: an emblem's rule applies with no condition
        // (`kir::emblem_static_supported`); its owner is "you".
        let emblems = txn
            .emblem_statics()?
            .into_iter()
            .filter_map(|(emblem, _, effect)| match effect {
                StaticEffect::Rule { rule, .. } => Some((emblem.owner, rule)),
                _ => None,
            });
        for (you, rule) in objects.chain(emblems) {
            if let StaticRule::PlayerKeywords {
                player: who,
                keywords,
            } = rule
                && txn.static_player(who, you, player)
            {
                abilities.extend_from_slice(keywords);
            }
        }
    }
    abilities.sort_unstable();
    abilities.dedup();
    Ok(abilities)
}

fn player_restricted(
    txn: &RulesTxn,
    player: PlayerId,
    action: PlayerAction,
) -> Result<bool, String> {
    Ok(player_restrictions(txn, player, None)?.contains(&action))
}

fn cast_prohibited(
    txn: &RulesTxn,
    player: PlayerId,
    names: &[&str],
    spell: &Characteristics,
) -> Result<bool, String> {
    if lacks_legend(txn, player, spell)? {
        return Ok(true);
    }
    for action in player_restrictions(txn, player, None)? {
        if forbids_cast(txn, player, &action, names, spell)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the rule `action` forbids `player` to cast `spell` now.
fn forbids_cast(
    txn: &RulesTxn,
    player: PlayerId,
    action: &PlayerAction,
    names: &[&str],
    spell: &Characteristics,
) -> Result<bool, String> {
    let PlayerAction::Cast { spells, after } = action else {
        return Ok(false);
    };
    Ok(spells
        .matches_card(names, spell)
        .ok_or("unread cast prohibition filter")?
        && (*after == 0
            || casts_this_turn(txn, player, spells.clone())? >= i64::from(*after).into()))
}

/// CR 205.4e: whether `spell` is a legendary instant or sorcery `player`
/// lacks the legend for.
fn lacks_legend(txn: &RulesTxn, player: PlayerId, spell: &Characteristics) -> Result<bool, String> {
    Ok(spell.legendary
        && (spell.has_type(CardKind::Instant) || spell.has_type(CardKind::Sorcery))
        && !controls_legend_to_cast(txn, player)?)
}

/// CR 601.2i: how many spells `spells` matches `player` has cast this turn. A
/// spell still being cast isn't one of them.
fn casts_this_turn(txn: &RulesTxn, player: PlayerId, spells: Pred) -> Result<Quantity, String> {
    use history_query::HistoryContext;
    use mtg_contracts::kir::{HistoryCast, HistoryPlayer, HistoryQuery, HistoryWindow};
    let filter = HistoryCast {
        spell: spells,
        ..HistoryCast::default()
    };
    let query = HistoryQuery::casts(HistoryWindow::Turn, HistoryPlayer::Controller, filter);
    txn.read_history(&query, HistoryContext::for_controller(player))
}

/// CR 205.4e: a legendary instant or sorcery needs a legendary creature or
/// planeswalker under the caster's control, read after layer 4.
fn controls_legend_to_cast(txn: &RulesTxn, player: PlayerId) -> Result<bool, String> {
    for o in txn.state.rules.objects.values() {
        if !o.present_on_battlefield() || o.controller != player {
            continue;
        }
        let c = txn.structural_characteristics(o.id)?;
        if c.legendary && (c.has_type(CardKind::Creature) || c.has_type(CardKind::Planeswalker)) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn static_land_allowance(
    txn: &RulesTxn,
    player: PlayerId,
    total: &mut Quantity,
) -> Result<bool, String> {
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.additional_land_plays {
        return Ok(false);
    }
    for (source, effect) in txn.battlefield_statics(None)? {
        if let Some(StaticRule::AdditionalLandPlays {
            player: who,
            allowance,
        }) = txn.unpack_static_rule(source, effect, |r| {
            matches!(r, StaticRule::AdditionalLandPlays { .. })
        })? && txn.static_player(who, txn.seats(source), player)
        {
            match allowance {
                Allowance::Unlimited => return Ok(true),
                Allowance::Additional { count } => total.add(count),
            }
        }
    }
    Ok(false)
}

fn static_skip(
    txn: &RulesTxn,
    player: PlayerId,
    what: TurnPart,
) -> Result<Option<ObjectId>, String> {
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.skips {
        return Ok(None);
    }
    let rules = txn.live_static_rules(txn.battlefield_statics(None)?, |r| {
        matches!(r, StaticRule::Skip { .. })
    })?;
    let mut found = rules.into_iter().filter(|(source, rule)| {
        matches!(rule, StaticRule::Skip { player: who, what: skipped }
            if *skipped == what && txn.static_player(who, txn.seats(source), player))
    });
    Ok(found.next().map(|(source, _)| source.id))
}

fn static_hand_size(txn: &RulesTxn, player: PlayerId) -> Result<Option<Quantity>, String> {
    let mut changes: Vec<_> = txn
        .live_static_rules(txn.battlefield_statics(None)?, |r| {
            matches!(r, StaticRule::MaximumHandSize { .. })
        })?
        .into_iter()
        .filter_map(|(source, rule)| {
            let StaticRule::MaximumHandSize {
                player: who,
                change,
            } = rule
            else {
                return None;
            };
            txn.static_player(who, txn.seats(source), player)
                .then_some((
                    (source.keyword_timestamp.unwrap_or(0), source.keyword_rank),
                    change,
                ))
        })
        .collect();
    for effect in txn.state.rules.effects.iter() {
        if let ResolvedEffectKind::MaximumHandSize { players, change } = &effect.kind
            && players.contains(&player)
        {
            changes.push(((effect.timestamp, 0), change));
        }
    }
    // CR 613.7m: one controller's ties stay in object-table order, as in the
    // layers.
    changes.sort_by_key(|(timestamp, _)| *timestamp);
    let mut size = Some(Quantity::from(7));
    for (_, change) in changes {
        match change {
            HandSizeChange::Unlimited => size = None,
            HandSizeChange::Set { size: new } => size = Some(new.clone()),
            HandSizeChange::Adjust { delta } => {
                if let Some(size) = &mut size {
                    size.add(delta);
                }
            }
        }
    }
    Ok(size.map(|size| size.max(Quantity::zero())))
}
