//! Static and resolved game-rule queries: untap step, activation bans, player restrictions/keywords, hand size, land plays, and skips.
use mtg_contracts::kir::{
    ActivationBan, Allowance, Deed, GameRule, HandSizeChange, PlayedFrom, PlayerExpr, Pred, Rule,
    Subject, TargeterKind, TurnPart, UntapStepRule, Whom,
};
use mtg_contracts::{CardKind, Characteristics, KeywordAbility, Quantity};

use crate::engine::effects::{AskedObject, Facts, RuleBy, RuleNow};
use crate::engine::{
    CardId, EffectKey, Mark, Object, ObjectId, PlayerId, RulesTxn, UntapLimit, Zone,
    battlefield_entry, history_query,
};
use mtg_contracts::marks::MarkName;

impl RulesTxn {
    /// CR 502.3: the permanents the active player untaps in this untap
    /// step, read once from current control and characteristics.
    #[inline]
    pub(in crate::engine) fn untap_step_set(&self) -> Result<Option<UntapStepSet>, String> {
        untap_step_set(self)
    }

    /// CR 305.2: how many more lands than one `player` may play this turn;
    /// `None` for any number.
    #[inline]
    pub(in crate::engine) fn additional_land_plays(
        &self,
        player: PlayerId,
    ) -> Result<Option<Quantity>, String> {
        additional_land_plays(self, player)
    }

    #[inline]
    pub(in crate::engine) fn static_hand_size(
        &self,
        player: PlayerId,
    ) -> Result<Option<Quantity>, String> {
        static_hand_size(self, player)
    }

    /// CR 614.10: the first permanent, in table order, or emblem (none) that
    /// makes `player` skip this if it would begin for them now.
    #[inline]
    pub(in crate::engine) fn static_skip(
        &self,
        player: PlayerId,
        what: TurnPart,
    ) -> Result<Option<Option<ObjectId>>, String> {
        static_skip(self, player, what)
    }

    /// CR 602.5: each rule about the permanents themselves that bans
    /// activating abilities of `object`, with the effect that makes it.
    /// `sources` limits the statics read as in the other `*_with_sources`
    /// queries.
    #[inline]
    pub(in crate::engine) fn object_activation_bans(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<(EffectKey, ActivationBan)>, String> {
        object_activation_bans(self, object, sources)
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

    /// CR 101.2: the rules that say things can't do what `wanted` takes.
    pub(in crate::engine) fn things_cant<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
        wanted: fn(&Deed) -> bool,
    ) -> Result<Vec<RuleNow<'a>>, String> {
        self.rules_now(
            sources,
            |s| s.things_cant,
            |rule| matches!(rule, Rule::Cant { who: Whom::Things { .. }, deed } if wanted(deed)),
        )
    }

    /// CR 101.2: whether a rule says the permanent `object` can't do what
    /// `wanted` takes.
    pub(in crate::engine) fn thing_cant(
        &self,
        object: ObjectId,
        wanted: fn(&Deed) -> bool,
    ) -> Result<bool, String> {
        let Some(object) = (self.current(object).ok()).filter(|o| o.present_on_battlefield())
        else {
            return Ok(false);
        };
        let asked = &mut AskedObject::now(object, None);
        for now in self.things_cant(None, wanted)? {
            if now.reaches(self, asked)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// CR 101.2: the actions `player` can't take now, each once, in
    /// `Deed` order. "Can't" beats any permission or instruction
    /// to take the action. `sources` limits the statics read as in the
    /// other `*_with_sources` queries.
    #[inline]
    pub(crate) fn player_restrictions_with_sources(
        &self,
        player: PlayerId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<Deed>, String> {
        player_restrictions(self, player, sources)
    }

    /// CR 702.16b-e: use the same live grant for targets, Auras and damage.
    /// During prevention only the named effect is being applied.
    pub(in crate::engine) fn player_protected_from(
        &self,
        player: PlayerId,
        source: &Characteristics,
        controller: PlayerId,
        effect: Option<EffectKey>,
    ) -> Result<bool, String> {
        use mtg_contracts::kir::ProtectionFrom;
        let wanted = |r: &Rule| {
            matches!(
                r,
                Rule::PlayerKeywords {
                    protection: Some(_),
                    ..
                }
            )
        };
        for now in self.rules_now(None, |s| s.player_keywords, wanted)? {
            if effect.is_some_and(|k| now.effect() != k) || !now.is_about(self, player) {
                continue;
            }
            let Rule::PlayerKeywords {
                protection: Some(from),
                ..
            } = now.rule
            else {
                continue;
            };
            if match from {
                ProtectionFrom::Everything => true,
                ProtectionFrom::Player(who) => now.names(self, who, controller),
                ProtectionFrom::Qualities(q) => q.iter().any(|q| {
                    if let RuleBy::Static(held) = now.by
                        && q.reads_kept_answer()
                    {
                        q.with_kept(&|id| self.kept(held.maker).value(id).cloned())
                            .matches_characteristics(source)
                            == Some(true)
                    } else {
                        q.matches_characteristics(source) == Some(true)
                    }
                }),
                _ => false,
            } {
                return Ok(true);
            }
        }
        Ok(false)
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
        action: Deed,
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
        (player, from): (PlayerId, Zone),
        names: &[&str],
        spell: &Characteristics,
    ) -> Result<bool, String> {
        cast_prohibited(self, (player, from), names, spell)
    }

    /// CR 115.4, 601.2c, 608.2b: whether a rule keeps what `by` describes
    /// from having the permanent `object` as a target.
    pub(in crate::engine) fn targeting_forbidden(
        &self,
        object: ObjectId,
        by: &TargetedBy<'_>,
    ) -> Result<bool, String> {
        targeting_forbidden(self, object, by)
    }

    /// CR 121.2b, 121.3, 614.17: how many cards `player` may still draw this
    /// turn; `None` for any number.
    pub(in crate::engine) fn draws_left(
        &self,
        player: PlayerId,
    ) -> Result<Option<Quantity>, String> {
        draws_left(self, player)
    }

    /// CR 614.17c-d: whether a rule keeps `entrant`, as it would enter from
    /// `from`, off the battlefield.
    pub(in crate::engine) fn entry_forbidden(
        &self,
        from: Zone,
        entrant: &Object,
    ) -> Result<bool, String> {
        entry_forbidden(self, from, entrant)
    }

    /// CR 704.5j: those of `objects` the "legend rule" doesn't apply to.
    pub(in crate::engine) fn legend_rule_off(
        &self,
        objects: impl Iterator<Item = ObjectId>,
    ) -> Result<Vec<ObjectId>, String> {
        let rules = self.rules_now(
            None,
            |s| s.legend_rule_off,
            |rule| {
                matches!(
                    rule,
                    Rule::Off {
                        what: GameRule::LegendRule { .. }
                    }
                )
            },
        )?;
        let mut off = vec![];
        for object in objects.filter(|_| !rules.is_empty()) {
            let asked = &mut AskedObject::now(self.current(object)?, None);
            for now in &rules {
                if now.reaches(self, asked)? {
                    off.push(object);
                    break;
                }
            }
        }
        Ok(off)
    }

    /// The rules of [`Self::player_restrictions_with_sources`], each with the
    /// effect that makes it.
    #[inline]
    pub(in crate::engine) fn player_bans(
        &self,
        player: PlayerId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<(EffectKey, Deed)>, String> {
        player_bans(self, player, sources)
    }

    #[inline]
    pub(in crate::engine) fn forbids_cast(
        &self,
        (player, from): (PlayerId, Zone),
        action: &Deed,
        names: &[&str],
        spell: &Characteristics,
    ) -> Result<bool, String> {
        forbids_cast(self, (player, from), action, names, spell)
    }

    /// CR 101.2, 305.1: whether a rule forbids `player` to play a land that
    /// is in `from`.
    #[inline]
    pub(in crate::engine) fn land_play_prohibited(
        &self,
        player: PlayerId,
        from: Zone,
    ) -> Result<bool, String> {
        land_play_prohibited(self, player, from)
    }

    /// CR 101.2, 602.5: whether `action` forbids activating abilities of
    /// `object`, and which.
    #[inline]
    pub(in crate::engine) fn forbids_activation(
        &self,
        action: &Deed,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Option<ActivationBan>, String> {
        let Deed::Activate {
            abilities,
            sources: described,
        } = action
        else {
            return Ok(None);
        };
        Ok(bans_activation_of(self, object, described.as_ref(), sources)?.then_some(*abilities))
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
    /// Each limit over `untaps` with its source, unless an emblem's.
    pub limits: Vec<(Option<ObjectId>, UntapLimit)>,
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
    let rules = txn.static_rules(None, |r| matches!(r, Rule::UntapStep { .. }))?;
    let rules: Vec<_> = rules
        .into_iter()
        .map(|held| (held.maker, held.rule))
        .collect();
    // CR 101.2, 502.3: an explicit step owner applies even to a
    // permanent joining that step. Otherwise it means its controller.
    let stays = txn.things_cant(None, |deed| matches!(deed, Deed::UntapInStep { .. }))?;
    let allowed = |object: &Object| -> Result<bool, String> {
        let asked = &mut AskedObject::now(object, None);
        for now in &stays {
            let in_step = match now.rule {
                Rule::Cant {
                    deed: Deed::UntapInStep { of: Some(_), .. },
                    ..
                } => now.is_about(txn, active),
                _ => object.controller == active,
            };
            if in_step && now.reaches(txn, asked)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let mut set = Vec::new();
    for object in tapped().filter(|o| o.controller == active) {
        // CR 701.43a: "your next untap step" is the exerting player's.
        if !object.marks.contains(&Mark::by(MarkName::Exerted, active)) && allowed(object)? {
            set.push(object.id);
        }
    }
    // CR 502.3: "your untap step" is the active player's, and `set` holds
    // only what they control.
    let optional = set
        .iter()
        .copied()
        .filter(|object| {
            rules.iter().any(|(source, rule)| {
                let Rule::UntapStep { step } = rule else {
                    return false;
                };
                source.is(*object) && *step == UntapStepRule::Optional
            })
        })
        .collect();
    // CR 502.3, 101.2: a limit counts the active player's own permanents
    // left; a Join addition below is outside every limit.
    let mut limits = vec![];
    for (source, rule) in &rules {
        if let Rule::UntapStep {
            step:
                UntapStepRule::Limit {
                    players,
                    filter,
                    maximum,
                },
        } = rule
            && txn.static_player(players, txn.seats(*source), active)
        {
            let mut members = vec![];
            for object in &set {
                if txn.declaration_matches(filter, *source, *object)? {
                    members.push(*object);
                }
            }
            let maximum = maximum.clone();
            limits.push((source.id(), UntapLimit { members, maximum }));
        }
    }
    let joins = rules
        .iter()
        .filter_map(|(source, rule)| match rule {
            Rule::UntapStep {
                step: UntapStepRule::Join { affects, players },
            } if txn.static_player(players, txn.seats(*source), active) => Some((*source, affects)),
            _ => None,
        })
        .collect::<Vec<_>>();
    for object in tapped().filter(|o| o.controller != active) {
        for (source, affects) in &joins {
            if txn.declaration_scope(affects, *source, object.id)? {
                if allowed(object)? {
                    set.push(object.id);
                }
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

/// CR 109.5, 113.7-8: a spell or ability that has, or would have, a target.
pub(in crate::engine) struct TargetedBy<'a> {
    pub spell: bool,
    pub controller: PlayerId,
    /// The spell's characteristics, or the ability's source's.
    pub source: &'a Characteristics,
    /// Who controls the ability's source, if it is still a permanent.
    pub source_controller: Option<PlayerId>,
}

fn targeting_forbidden(
    txn: &RulesTxn,
    object: ObjectId,
    by: &TargetedBy<'_>,
) -> Result<bool, String> {
    let rules = txn.things_cant(None, |deed| matches!(deed, Deed::BeTargeted { .. }))?;
    if rules.is_empty() {
        return Ok(false);
    }
    let asked = &mut AskedObject::now(txn.current(object)?, None);
    for now in rules {
        let Rule::Cant {
            deed: Deed::BeTargeted { by: kinds },
            ..
        } = now.rule
        else {
            continue;
        };
        let is = |who: &Option<PlayerExpr>, player| {
            (who.as_ref()).is_none_or(|who| now.names(txn, who, player))
        };
        let meant = kinds.iter().any(|kind| {
            (kind.kind == TargeterKind::Spell) == by.spell
                && is(&kind.of, by.controller)
                && is(
                    &kind.source_of,
                    by.source_controller.unwrap_or(by.controller),
                )
                && kind.is.matches_characteristics(by.source) == Some(true)
        });
        if meant && now.reaches(txn, asked)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn draws_left(txn: &RulesTxn, player: PlayerId) -> Result<Option<Quantity>, String> {
    use history_query::HistoryContext;
    use mtg_contracts::kir::{HistoryEvent, HistoryPlayer, HistoryQuery, HistoryWindow};
    let bans = player_restrictions(txn, player, None)?;
    let least = (bans.iter())
        .filter_map(|deed| match deed {
            Deed::Draw { after } => Some(*after),
            _ => None,
        })
        .min();
    let Some(most) = least else {
        return Ok(None);
    };
    let query = HistoryQuery::count(
        HistoryWindow::Turn,
        HistoryEvent::Draw {},
        HistoryPlayer::Controller,
    );
    let mut left = Quantity::from(i64::from(most));
    left.subtract(&txn.read_history(&query, HistoryContext::for_controller(player))?);
    Ok(Some(left.max(Quantity::zero())))
}

fn entry_forbidden(txn: &RulesTxn, from: Zone, entrant: &Object) -> Result<bool, String> {
    let mut preview = None;
    for now in txn.things_cant(None, |deed| matches!(deed, Deed::Enter { .. }))? {
        let (
            Rule::Cant {
                deed: Deed::Enter { from: zones },
                ..
            },
            Some(Subject::Live { scope, .. }),
            RuleBy::Static(held),
        ) = (now.rule, now.rule.subject(), now.by)
        else {
            continue;
        };
        let there = |zone: &_| history_query::zone_matches(*zone, Some(from), entrant.controller);
        if !zones.iter().any(there) {
            continue;
        }
        let (view, characteristics) = match &mut preview {
            Some(preview) => preview,
            None => {
                let view = battlefield_entry::entry_preview(txn, entrant, None)?;
                let characteristics = view.color_layer(entrant.id)?.into_owned();
                preview.insert((view, characteristics))
            }
        };
        let entering = Facts::draft(entrant, characteristics, mtg_contracts::kir::Layer::Color);
        if view.static_matches(scope, held.maker, &entering)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn activation_forbidden(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    mana_ability: bool,
) -> Result<bool, String> {
    let on_object = object_activation_bans(txn, object, None)?;
    if on_object.iter().any(|(_, ban)| ban.covers(mana_ability)) {
        return Ok(true);
    }
    for action in player_restrictions(txn, player, None)? {
        let ban = txn.forbids_activation(&action, object, None)?;
        if ban.is_some_and(|ban| ban.covers(mana_ability)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// CR 109.2, 602.5: whether a player's ban on abilities of `described` reaches
/// those of `object`: none described covers every zone, a named source is
/// wherever it is, and any other is a permanent it matches now.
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
    // CR 602.5: read as an activation begins, on the object's values then.
    // CR 611.2c, 701.35a, 400.7: a resolved ban stays on the incarnation it
    // was made for, whoever controls it.
    let asked = &mut AskedObject::now(target, sources);
    let mut bans = vec![];
    for now in txn.things_cant(sources, |deed| matches!(deed, Deed::Activate { .. }))? {
        if let Rule::Cant {
            deed: Deed::Activate { abilities, .. },
            ..
        } = now.rule
            && now.reaches(txn, asked)?
        {
            bans.push((now.effect(), *abilities));
        }
    }
    Ok(bans)
}

fn player_restrictions(
    txn: &RulesTxn,
    player: PlayerId,
    sources: Option<&[CardId]>,
) -> Result<Vec<Deed>, String> {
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
) -> Result<Vec<(EffectKey, Deed)>, String> {
    let wanted = |r: &Rule| {
        matches!(
            r,
            Rule::Cant {
                who: Whom::Players { .. },
                ..
            }
        )
    };
    let mut bans = vec![];
    for now in txn.rules_now(sources, |s| s.players_cant, wanted)? {
        if let Rule::Cant { deed, .. } = now.rule
            && now.is_about(txn, player)
        {
            let deed = match now.by {
                RuleBy::Static(held) => {
                    let kept = txn.kept(held.maker);
                    deed.with_kept(&|link| kept.value(link).cloned())
                }
                RuleBy::Effect(..) => deed.clone(),
            };
            bans.push((now.effect(), deed));
        }
    }
    Ok(bans)
}

fn player_keywords(
    txn: &RulesTxn,
    player: PlayerId,
    sources: Option<&[CardId]>,
) -> Result<Vec<KeywordAbility>, String> {
    let wanted = |r: &Rule| matches!(r, Rule::PlayerKeywords { .. });
    let mut abilities = vec![];
    for now in txn.rules_now(sources, |s| s.player_keywords, wanted)? {
        if let Rule::PlayerKeywords {
            keywords,
            protection,
            ..
        } = now.rule
            && now.is_about(txn, player)
        {
            abilities.extend_from_slice(keywords);
            if let Some(from) = protection {
                abilities.extend(from.clone().grant().possible_keywords());
            }
        }
    }
    abilities.sort_unstable();
    abilities.dedup();
    Ok(abilities)
}

fn player_restricted(txn: &RulesTxn, player: PlayerId, action: Deed) -> Result<bool, String> {
    Ok(player_restrictions(txn, player, None)?.contains(&action))
}

fn cast_prohibited(
    txn: &RulesTxn,
    (player, from): (PlayerId, Zone),
    names: &[&str],
    spell: &Characteristics,
) -> Result<bool, String> {
    if lacks_legend(txn, player, spell)? {
        return Ok(true);
    }
    for action in player_restrictions(txn, player, None)? {
        if forbids_cast(txn, (player, from), &action, names, spell)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn land_play_prohibited(txn: &RulesTxn, player: PlayerId, from: Zone) -> Result<bool, String> {
    Ok(player_restrictions(txn, player, None)?
        .iter()
        .any(|action| {
            matches!(action, Deed::PlayLand { from: zones }
            if plays_from(zones.as_ref(), from, player))
        }))
}

/// Whether `player` playing a card in `at` plays it from `zones`.
fn plays_from(zones: Option<&PlayedFrom>, at: Zone, player: PlayerId) -> bool {
    zones.is_none_or(|from| {
        let there = |zone: &_| history_query::zone_matches(*zone, Some(at), player);
        from.zones.iter().any(there) != from.elsewhere
    })
}

/// Whether the rule `action` forbids `player` to cast `spell` now.
fn forbids_cast(
    txn: &RulesTxn,
    (player, at): (PlayerId, Zone),
    action: &Deed,
    names: &[&str],
    spell: &Characteristics,
) -> Result<bool, String> {
    let Deed::Cast {
        spells,
        from,
        after,
    } = action
    else {
        return Ok(false);
    };
    Ok(plays_from(from.as_ref(), at, player)
        && spells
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

fn additional_land_plays(txn: &RulesTxn, player: PlayerId) -> Result<Option<Quantity>, String> {
    let wanted = |r: &Rule| matches!(r, Rule::AdditionalLandPlays { .. });
    let mut total = Quantity::zero();
    for now in txn.rules_now(None, |s| s.additional_land_plays, wanted)? {
        if let Rule::AdditionalLandPlays { allowance, .. } = now.rule
            && now.is_about(txn, player)
        {
            match allowance {
                Allowance::Unlimited => return Ok(None),
                Allowance::Additional { count } => total.add(count),
            }
        }
    }
    Ok(Some(total))
}

fn static_skip(
    txn: &RulesTxn,
    player: PlayerId,
    what: TurnPart,
) -> Result<Option<Option<ObjectId>>, String> {
    let summary = txn.static_summary();
    if !summary.unresolved && !summary.skips {
        return Ok(None);
    }
    let rules = txn.static_rules(None, |r| matches!(r, Rule::Skip { .. }))?;
    let found = rules.into_iter().find(|held| {
        matches!(held.rule, Rule::Skip { player: who, what: skipped }
            if *skipped == what && txn.static_player(who, txn.seats(held.maker), player))
    });
    Ok(found.map(|held| held.maker.id()))
}

fn static_hand_size(txn: &RulesTxn, player: PlayerId) -> Result<Option<Quantity>, String> {
    let rules = txn.rules_now(
        None,
        |s| s.hand_sizes,
        |r| matches!(r, Rule::MaximumHandSize { .. }),
    )?;
    let mut changes: Vec<_> = (rules.iter())
        .filter(|now| now.is_about(txn, player))
        .filter_map(|now| match now.rule {
            Rule::MaximumHandSize { change, .. } => Some((now.time(), change)),
            _ => None,
        })
        .collect();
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
