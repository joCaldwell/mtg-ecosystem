use super::*;
use history_query::{HistoryFact, HistoryId};
use mtg_contracts::kir::{Amount, Asker, Cond as KirCond, CostN, SpellRuleGift};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnouncementOrigin {
    #[default]
    Spell,
    Activated,
}
impl AnnouncementOrigin {
    pub(super) fn is_spell(&self) -> bool {
        matches!(self, Self::Spell)
    }
}

/// CR 602.5b-c, 400.7: a limit follows the ability slot of this
/// incarnation through control changes. A zone change creates a new object;
/// a transformed permanent's other face has its own abilities (CR 712.15).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivationUse {
    pub source: ObjectId,
    /// CR 113.7a: the values the ability was activated from.
    pub key: copiable_identity::ValuesKey,
    pub ability: UsedAbility,
    /// CR 602.5c: earlier grants through which the ability was borrowed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lenders: Vec<ability_layers::GrantKey>,
    /// CR 602.5b: the zero-based use of a limited ability.
    #[serde(default, skip_serializing_if = "is_zero_use")]
    pub nth: u32,
}

/// Which ability of its face an activation used.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "list", rename_all = "snake_case", deny_unknown_fields)]
pub enum UsedAbility {
    Activated { index: u32 },
    Mana { index: u32 },
    Given { grant: ability_layers::GrantKey },
}

impl ActivationUse {
    /// CR 602.5c: lending path fixed at announcement, including the first grant.
    pub(super) fn chain(&self) -> Vec<ability_layers::GrantKey> {
        match self.ability {
            UsedAbility::Given {
                grant: grant @ ability_layers::GrantKey::Borrowed { .. },
            } => std::iter::once(grant)
                .chain(self.lenders.iter().copied())
                .collect(),
            _ => vec![],
        }
    }

    /// The recorded instance, even if the cost changed what is lent.
    fn announced(
        source: ObjectId,
        key: copiable_identity::ValuesKey,
        kind: &StackKind,
    ) -> Option<Self> {
        let mut first = Self::first(source, (key, kind.used_activation()?))?;
        first
            .lenders
            .extend_from_slice(kind.lenders().get(1..).unwrap_or_default());
        Some(first)
    }

    /// The first use of the stack ability `origin` names on its face
    /// (`activated_origin`) by `source`; none for a copy exception's.
    pub(super) fn first(
        source: ObjectId,
        (key, ability): (copiable_identity::ValuesKey, ability_layers::ActivatedKey),
    ) -> Option<Self> {
        let ability = match ability {
            ActivatedAbilityIdentity::Printed { index } => UsedAbility::Activated { index },
            ActivatedAbilityIdentity::Granted { grant } => UsedAbility::Given { grant },
            _ => return None,
        };
        Some(Self {
            source,
            key,
            ability,
            lenders: vec![],
            nth: 0,
        })
    }
}

fn is_zero_use(n: &u32) -> bool {
    *n == 0
}

impl RulesTxn {
    #[inline]
    pub(super) fn counter_removal_decision(
        &self,
        cast: &Casting,
    ) -> Result<Decision<Rules>, String> {
        counter_removal_decision(self, cast)
    }

    #[inline]
    pub(super) fn bind_counter_removal(&mut self, cast: Casting) -> Result<(), String> {
        bind_counter_removal(self, cast)
    }

    /// CR 602.1b, 602.5, 605.3a: the one eligibility measurement shared by
    /// "is this activation offered" and "may this activation begin" for
    /// stack and mana abilities. The activation keeps what the condition
    /// read as evidence; the condition is never read again. An unaudited
    /// condition never holds.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn activation_condition_check(
        &self,
        player: PlayerId,
        source: ObjectId,
        condition: &KirCond,
    ) -> Result<ConditionEvidence, String> {
        activation_condition_check(self, player, source, condition)
    }

    /// Snapshot validation: an activation of an ability with a condition
    /// carries passing evidence the condition could have read; any other
    /// ability carries none.
    #[inline]
    pub(super) fn validate_activation_condition_check(
        &self,
        player: PlayerId,
        source: ObjectId,
        condition: Option<&KirCond>,
        check: Option<&ConditionEvidence>,
    ) -> Result<(), String> {
        validate_activation_condition_check(self, player, source, condition, check)
    }

    /// The condition of stack ability `ability`, read from the values
    /// `defining` keys: its source's for a printed ability, its grantor's
    /// for a granted one (CR 113.7a: as it was activated).
    #[inline]
    pub(super) fn activated_condition(
        &self,
        defining: copiable_identity::ValuesKey,
        ability: ability_layers::ActivatedKey,
    ) -> Result<Option<KirCond>, String> {
        activated_condition(self, defining, ability)
    }

    #[inline]
    pub(super) fn activation_restriction_allows(
        &self,
        player: PlayerId,
        source: ObjectId,
        ability: ability_layers::ActivatedKey,
        restriction: &ActivationRestriction,
    ) -> bool {
        activation_restriction_allows(self, player, source, ability, restriction)
    }

    /// CR 602.5c: the first use of this grant, tied to its text and lender.
    pub(super) fn first_granted_use(
        &self,
        source: ObjectId,
        grant: ability_layers::GrantKey,
    ) -> Result<ActivationUse, String> {
        let (key, mut grant) = ability_layers::grant_origin(self, grant)?;
        let lenders = ability_layers::lending_chain(self, &mut grant)?;
        Ok(ActivationUse {
            source,
            key,
            ability: UsedAbility::Given { grant },
            lenders,
            nth: 0,
        })
    }

    /// CR 602.5b: how often the ability of the use `first` was activated
    /// while its limit counts.
    pub(super) fn activation_use_count(&self, first: ActivationUse) -> u32 {
        use_rows(self, first).count() as u32
    }

    /// The row the ability's next activation writes. A reversed use leaves
    /// its number free, which the next one takes.
    pub(super) fn next_activation_use(&self, first: ActivationUse) -> ActivationUse {
        let taken =
            (use_rows(self, first.clone()).zip(0..)).take_while(|(row, nth)| row.nth == *nth);
        let nth = taken.count() as u32;
        ActivationUse { nth, ..first }
    }

    #[inline]
    pub(super) fn validate_activation_uses(&self) -> Result<(), String> {
        validate_activation_uses(self)
    }

    /// The limit of the ability `used` counts (CR 602.5b).
    #[inline]
    pub(super) fn activation_limit(&self, used: &ActivationUse) -> Option<Limit> {
        activation_limit(self, used)
    }

    /// CR 601.2i, 602.2b, 602.5b: only a successfully completed activation
    /// uses the limit. A reversed announcement never used that ability.
    #[inline]
    pub(super) fn record_ability_activated(
        &mut self,
        stack_id: StackId,
        source: ObjectId,
        player: PlayerId,
        ability: ability_layers::ActivatedKey,
    ) -> Result<(), String> {
        record_ability_activated(self, stack_id, source, player, ability)
    }

    /// CR 602.2a, 113.6j: a graveyard card's activated ability is
    /// activated by that card's owner, from that owner's own graveyard.
    #[inline]
    pub(super) fn graveyard_activation_source_payable(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> bool {
        graveyard_activation_source_payable(self, player, source)
    }

    /// The off-battlefield source still sits where its cost moves it from.
    #[inline]
    pub(super) fn zone_source_payable(
        &self,
        zone: FunctioningZone,
        player: PlayerId,
        source: ObjectId,
    ) -> bool {
        zone_source_payable(self, zone, player, source)
    }

    // CR602.2/702.29a: a hand card's owner activates it. A stale battlefield
    // controller never supplies (or removes) permission outside battlefield.
    #[inline]
    pub(super) fn hand_activation_source_payable(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> bool {
        hand_activation_source_payable(self, player, source)
    }

    // CR 606.3–4: track the permanent incarnation, across its abilities
    // and control changes. This payment never opens a mana window.
    #[inline]
    pub(super) fn loyalty_after_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        change: &Quantity,
    ) -> Result<Quantity, String> {
        loyalty_after_cost(self, player, object, change)
    }

    /// CR 606.4: put `change` loyalty counters on the source or remove
    /// exactly `-change`. Zero changes no balance.
    #[inline]
    pub(super) fn pay_loyalty_counters(
        &mut self,
        object: ObjectId,
        change: &Quantity,
        placer: Option<PlayerId>,
    ) -> Result<(), String> {
        pay_loyalty_counters(self, object, change, placer)
    }

    /// CR 606.3: the activation-use half of a loyalty cost, paid even when
    /// the cost changes no counter.
    #[inline]
    pub(super) fn stamp_loyalty_use(&mut self, object: ObjectId) -> Result<(), String> {
        stamp_loyalty_use(self, object)
    }

    #[inline]
    pub(crate) fn announce_ability(
        &mut self,
        player: PlayerId,
        _decision_id: u64,
        object: ObjectId,
        ability: ability_layers::ActivatedKey,
    ) -> Result<(), String> {
        announce_ability(self, player, _decision_id, object, ability)
    }

    /// CR 107.3a, 107.4e-f, 601.2f, 602.2b: the next announcement stage of
    /// an activation whose cost has hybrid symbols or X, then its targets or
    /// mana window. The total cost always includes what is announced; with
    /// no mana left to pay (2 life for every Phyrexian symbol, X of 0) there
    /// is no mana window and the remaining costs are paid at once (CR
    /// 601.2g-h).
    #[inline]
    fn activated_announcement(&mut self, cast: Casting) -> Result<(), String> {
        activated_announcement(self, cast)
    }

    /// The spell or activation announcement stage after a hybrid or X
    /// choice.
    #[inline]
    pub(super) fn continue_announcement(&mut self, cast: Casting) -> Result<(), String> {
        continue_announcement(self, cast)
    }

    #[inline]
    pub(super) fn validate_activated_entry(
        &self,
        entry: &StackInstance,
        ability: ability_layers::ActivatedKey,
        source_handles: &[publish::StoredObjectHandle],
    ) -> Result<(), String> {
        validate_activated_entry(self, entry, ability, source_handles)
    }

    #[inline]
    pub(super) fn validate_stack_bindings(&self, entry: &StackInstance) -> Result<(), String> {
        validate_stack_bindings(self, entry)
    }

    // CR 101.2/101.3, 113.6 and 608.2b: protection applies when countering
    // the source spell. Its stack target legality is evaluated separately.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn spell_cannot_be_countered(&self, entry: &StackInstance) -> Result<bool, String> {
        spell_cannot_be_countered(self, entry)
    }
}

fn activation_condition_check(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    condition: &KirCond,
) -> Result<ConditionEvidence, String> {
    Asker::PERMANENT
        .check(condition)
        .map_err(|e| e.to_string())?;
    let ctx = Binder::sourced(player, Some(source));
    let evidence = txn.condition_evidence(&ctx, condition)?;
    if !evidence.passed {
        return Err("activation condition is not met".into());
    }
    Ok(evidence)
}
fn validate_activation_condition_check(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    condition: Option<&KirCond>,
    check: Option<&ConditionEvidence>,
) -> Result<(), String> {
    let invalid = || "snapshot activation condition evidence invariant".to_string();
    let (condition, check) = match (condition, check) {
        (None, None) => return Ok(()),
        (Some(condition), Some(check)) => (condition, check),
        _ => return Err(invalid()),
    };
    Asker::PERMANENT.check(condition).map_err(|_| invalid())?;
    let ctx = Binder::sourced(player, Some(source));
    if !check.passed
        || txn
            .validate_condition_evidence(&ctx, condition, check)
            .is_err()
    {
        return Err(invalid());
    }
    Ok(())
}
fn activated_condition(
    txn: &RulesTxn,
    defining: copiable_identity::ValuesKey,
    ability: ability_layers::ActivatedKey,
) -> Result<Option<KirCond>, String> {
    let defined = match ability {
        ActivatedAbilityIdentity::Printed { index } => txn
            .face_definition(defining)?
            .activated
            .get(index as usize)
            .ok_or("missing activated ability")?,
        ActivatedAbilityIdentity::Granted { grant } => {
            ability_layers::granted_activated(txn.face_definition(defining)?, grant)?
        }
        ActivatedAbilityIdentity::Exception { at } => {
            copiable_identity::exception_activation(txn, defining, at)?
        }
        ActivatedAbilityIdentity::Gained { .. } => {
            return Err("a gained ability's condition is read as printed".into());
        }
    };
    Ok(defined
        .restriction
        .as_ref()
        .and_then(|r| r.condition.clone()))
}
fn activation_restriction_allows(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    ability: ability_layers::ActivatedKey,
    restriction: &ActivationRestriction,
) -> bool {
    (restriction.window.as_ref()).is_none_or(|window| play_window::open(txn, player, window))
        && restriction
            .condition
            .as_ref()
            .is_none_or(|c| txn.activation_condition_check(player, source, c).is_ok())
        && restriction.limit.is_none_or(|limit| {
            let first = match ability {
                ActivatedAbilityIdentity::Granted { grant } => {
                    txn.first_granted_use(source, grant).ok()
                }
                _ => txn
                    .activated_origin(source, ability)
                    .ok()
                    .and_then(|origin| ActivationUse::first(source, origin)),
            };
            first.is_some_and(|first| txn.activation_use_count(first) < limit.uses())
        })
}
/// The rows of the same ability as `first`, in order.
fn use_rows(txn: &RulesTxn, first: ActivationUse) -> impl Iterator<Item = &ActivationUse> {
    let last = ActivationUse {
        nth: u32::MAX,
        ..first.clone()
    };
    txn.state.rules.activation_uses.range(first..=last)
}
fn validate_activation_uses(txn: &RulesTxn) -> Result<(), String> {
    for used in &txn.state.rules.activation_uses {
        if txn.current(used.source)?.zone != Zone::Battlefield || !within_limit(txn, used) {
            return Err("snapshot activation use invariant".into());
        }
    }
    Ok(())
}
/// Whether a saved use names a limited ability and one of its counted uses.
pub(super) fn within_limit(txn: &RulesTxn, used: &ActivationUse) -> bool {
    (txn.activation_limit(used)).is_some_and(|limit| used.nth < limit.uses())
}
fn activation_limit(txn: &RulesTxn, used: &ActivationUse) -> Option<Limit> {
    let face = txn.face_definition(used.key).ok()?;
    match used.ability {
        UsedAbility::Activated { index } => face.activated.get(index as usize)?.limit(),
        UsedAbility::Mana { index } => face.mana_abilities.get(index as usize)?.limit,
        // CR 113.7a: read from the grant, so what gave it can be gone.
        UsedAbility::Given { grant } => match crate::query::granted_ability(face, &grant).ok()? {
            ability_layers::GrantedRef::Activated(ability) => ability.limit(),
            ability_layers::GrantedRef::Mana(ability) => ability.limit,
            _ => None,
        },
    }
}
/// CR 602.5b, 702.177a: what "once each turn" counted is over; "only once"
/// lasts as long as the object.
pub(super) fn end_turn_uses(txn: &mut RulesTxn) {
    let ended = |txn: &RulesTxn, used: &_| txn.activation_limit(used) != Some(Limit::Once {});
    if (txn.state.rules.activation_uses.iter()).any(|used| ended(txn, used)) {
        let mut uses = std::mem::take(&mut txn.rules_mut().activation_uses);
        uses.retain(|used| !ended(txn, used));
        txn.rules_mut().activation_uses = uses;
    }
}

/// The uses of an ability a sampled world's row lists as used.
pub(super) fn install_use(
    txn: &mut RulesTxn,
    source: ObjectId,
    ability: mtg_view::LimitedAbilityId,
    grant: Option<ability_layers::GrantKey>,
) -> Result<(), String> {
    use mtg_view::LimitedAbilityId;
    let named = match ability {
        LimitedAbilityId::Granted { .. } => {
            let first = txn.first_granted_use(source, grant.ok_or("unlisted grant")?)?;
            txn.rules_mut().activation_uses.insert(first);
            return Ok(());
        }
        LimitedAbilityId::Mana { index } => {
            let first = txn.first_mana_use(source, mana_permanents::ManaSlot::Printed(index))?;
            let uses = txn.activation_limit(&first).map_or(1, Limit::uses);
            let rows = (0..uses).map(|nth| ActivationUse {
                nth,
                ..first.clone()
            });
            txn.rules_mut().activation_uses.extend(rows);
            return Ok(());
        }
        // The world has the modes this keeps with its other choices.
        LimitedAbilityId::Mode { .. } => return Ok(()),
        LimitedAbilityId::Activated { index } => ActivatedAbilityIdentity::Printed { index },
        LimitedAbilityId::Gained { index } => ActivatedAbilityIdentity::Gained { index },
    };
    let first = ActivationUse::first(source, txn.activated_origin(source, named)?);
    let first = first.ok_or("an exception's ability has no limit")?;
    txn.rules_mut().activation_uses.insert(first);
    Ok(())
}

fn record_ability_activated(
    txn: &mut RulesTxn,
    stack_id: StackId,
    source: ObjectId,
    player: PlayerId,
    ability: ability_layers::ActivatedKey,
) -> Result<(), String> {
    // The activated values, fixed as the ability was put on the stack.
    let entry = txn.entry(stack_id)?;
    let key = entry.program_key()?;
    let from = entry
        .source_facts
        .as_ref()
        .ok_or("missing activated source facts")?
        .zone;
    let payment = chosen_cost::contribution::record(txn, entry, ability)?;
    let first = ActivationUse::announced(source, key, &entry.kind);
    modal::keep_activated_modes(txn)?;
    if let Some(first) = first
        && let Some(limit) = txn.activation_limit(&first)
        && txn.current(source).is_ok()
    {
        let next = txn.next_activation_use(first);
        if next.nth >= limit.uses() {
            return Err("activation limit already used".into());
        }
        txn.rules_mut().activation_uses.insert(next);
    }
    txn.count_ability_use(stack_id, mtg_contracts::kir::UseMade::Activated)?;
    // CR 602.2b: count completed activations, even if a cost moved the
    // card out of the graveyard. The announcement pins the original zone.
    let record = txn.history_record(
        HistoryId::Activation(stack_id),
        player,
        HistoryFact::Activated { from, payment },
    );
    txn.rules_mut().history.push(record);
    txn.record_event(Event::AbilityActivated {
        stack_id,
        source,
        player,
        ability,
    })?;
    txn.collect_activation_triggers(stack_id, player)?;
    triggers::targeting::finish_targeting(txn, stack_id)
}
fn graveyard_activation_source_payable(txn: &RulesTxn, player: PlayerId, source: ObjectId) -> bool {
    txn.is_live(player)
        && txn
            .current(source)
            .is_ok_and(|o| o.zone == (Zone::Graveyard { owner: player }))
        && txn
            .state
            .rules
            .cards
            .get(&source.card)
            .is_some_and(|c| c.owner == player)
}
fn zone_source_payable(
    txn: &RulesTxn,
    zone: FunctioningZone,
    player: PlayerId,
    source: ObjectId,
) -> bool {
    match zone {
        FunctioningZone::Hand => txn.hand_activation_source_payable(player, source),
        FunctioningZone::Graveyard => txn.graveyard_activation_source_payable(player, source),
        FunctioningZone::Battlefield
        | FunctioningZone::Stack
        | FunctioningZone::Exile
        | FunctioningZone::Any
        | FunctioningZone::Command => false,
    }
}
fn hand_activation_source_payable(txn: &RulesTxn, player: PlayerId, source: ObjectId) -> bool {
    txn.is_live(player)
        && txn
            .current(source)
            .is_ok_and(|o| o.zone == (Zone::Hand { owner: player }))
        && txn
            .state
            .rules
            .cards
            .get(&source.card)
            .is_some_and(|c| c.owner == player)
}
/// CR 601.2c, 602.2b: a number of targets announced as zero has nothing to
/// ask: the empty choice is made here, and the frame is the one after it.
pub(super) fn target_frame(txn: &mut RulesTxn, cast: Casting) -> Result<Frame, String> {
    // CR 601.2b-c, 602.2b, 734.1: a proposal can have targets before X
    // is known but none at the announced value. Reverse the attempt before
    // asking for an impossible choice or paying any costs.
    let entry = txn.top()?;
    if entry.declaration.x.is_some()
        && !txn.has_required_targets(txn.program()?, &targets::Targeting::entry(txn, entry))?
    {
        let undo = cast.undo_mana;
        txn.reverse_cast(cast, "no legal targets for announced X", undo)?;
        return Ok(txn.state.rules.frame.clone());
    }
    let frame = Frame::Targets { cast: cast.clone() };
    if !txn.announces_no_targets()? {
        return Ok(frame);
    }
    targets::store_no_targets(txn, cast.stack_id)?;
    txn.rules_mut().frame = frame;
    txn.after_targets(cast)?;
    Ok(txn.state.rules.frame.clone())
}
fn loyalty_after_cost(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    change: &Quantity,
) -> Result<Quantity, String> {
    let source = txn.current(object)?;
    let mut remaining = source.loyalty_counters.clone();
    remaining.add(change);
    if !source.present_on_battlefield()
        || source.controller != player
        || source.loyalty_used_turn == Some(txn.state.rules.turn.number)
        || remaining.is_negative()
    {
        return Err("unpayable loyalty activation cost".into());
    }
    Ok(remaining)
}
fn pay_loyalty_counters(
    txn: &mut RulesTxn,
    object: ObjectId,
    change: &Quantity,
    placer: Option<PlayerId>,
) -> Result<(), String> {
    let zero = Quantity::zero();
    if *change == zero {
        return Ok(());
    }
    let counter = mtg_contracts::kir::CounterKind::Loyalty;
    if *change > zero {
        txn.place_counters(
            object,
            &[CounterAmount {
                counter,
                amount: change.clone(),
            }],
            false,
            placer,
            None,
        )
    } else {
        let mut removed = zero;
        removed.subtract(change);
        txn.rules_mut()
            .objects
            .get_mut(&object.card)
            .ok_or("missing loyalty source")?
            .pay_counters(&counter, &removed)
            .map(|_| ())
    }
}

fn stamp_loyalty_use(txn: &mut RulesTxn, object: ObjectId) -> Result<(), String> {
    let turn = txn.state.rules.turn.number;
    txn.rules_mut()
        .objects
        .get_mut(&object.card)
        .ok_or("missing loyalty source")?
        .loyalty_used_turn = Some(turn);
    Ok(())
}
/// CR 113.7a: a borrowed program is read from its printed ability or
/// underlying grant even after its lender has left.
fn borrowed_program(
    grant: ability_layers::GrantKey,
) -> Result<ability_layers::ActivatedKey, String> {
    Ok(match ability_layers::quoted_origin(grant)? {
        ability_layers::GrantKey::Borrowed {
            position: mtg_view::BorrowedPosition::Exception { at },
            ..
        } => ActivatedAbilityIdentity::Exception { at },
        ability_layers::GrantKey::Borrowed {
            position: mtg_view::BorrowedPosition::Activated { index },
            ..
        } => ActivatedAbilityIdentity::Printed { index },
        grant @ (ability_layers::GrantKey::Static { .. }
        | ability_layers::GrantKey::Effect { .. }) => ActivatedAbilityIdentity::Granted { grant },
        _ => return Err("borrowed activation has no program".into()),
    })
}

fn announce_ability(
    txn: &mut RulesTxn,
    player: PlayerId,
    _decision_id: u64,
    object: ObjectId,
    ability: ability_layers::ActivatedKey,
) -> Result<(), String> {
    // CR602.2a/701.20a: reveal only after the ordinary priority authority
    // and exact source/ability permission have succeeded. This precedes
    // every opponent handle allocation; action queries allocate nothing.
    if !matches!(txn.state.rules.frame, Frame::Priority) || txn.state.rules.priority != player {
        return Err("ability proposal requires its ordinary priority owner".into());
    }
    txn.validate_activation(player, object, ability)?;
    // CR 602.5: the condition is read once, as the activation begins,
    // from the values that define the ability (CR 113.7a, 707.9a).
    let (defining, origin) = txn.activated_origin(object, ability)?;
    let (stacked, borrowed) = match origin {
        ActivatedAbilityIdentity::Granted {
            grant: grant @ ability_layers::GrantKey::Borrowed { .. },
        } => {
            let mut grant = grant;
            let mut chain = ability_layers::lending_chain(txn, &mut grant)?;
            chain.insert(0, grant);
            (borrowed_program(grant)?, chain)
        }
        _ => (origin, vec![]),
    };
    let condition = txn
        .activated_condition(defining, stacked)?
        .map(|c| txn.activation_condition_check(player, object, &c))
        .transpose()?;
    let cost = txn.object_activated(object, ability)?.cost().clone();
    let source_handles = txn.capture_trigger_source_handles(object)?;
    // CR 113.7a: a granted ability keeps its grantor's face and facts; a
    // borrowed one is printed on the card `defining` names (CR 607.2a).
    let grantor = match stacked.granted() {
        Some(grant) => Some(Box::new(actions::GrantorRecord {
            key: defining,
            grantor: ability_layers::capture_grant(txn, *grant)?,
        })),
        None => None,
    };
    let id = StackId(txn.state.rules.next_stack_id);
    txn.rules_mut().next_stack_id = txn
        .state
        .rules
        .next_stack_id
        .checked_add(1)
        .ok_or("stack ID resource limit")?;
    // CR 601.2f, 602.2b: the total locks once targets are chosen.
    let total_cost = cost.base_mana();
    let activated = txn.object_activated(object, ability)?;
    // CR 107.3a, 107.4e-f, 602.2b: hybrid symbols, then X, are announced
    // before targets and the mana window.
    let announces = activated.cost().announces_x()
        || !activated.cost().hybrid().is_empty()
        || activated.cost().terms.picked_removal().is_some();
    // CR 602.2b, 700.2a: modes are chosen first, then their targets.
    let targeted = !activated.program.targets.is_empty() || activated.modal.is_some();
    let source_facts = txn.object_before(object)?;
    // CR 602.2a, 113.7a: the activated values, fixed as it is put on the
    // stack (CR 701.27g): a face-down holder has none (CR 708.2a), and a
    // granted ability runs its grantor's (CR 113.10a); a gained or borrowed
    // ability's are the face it is printed on (CR 607.2a, 707.9a), and a
    // merged holder's those of its own component (CR 702.140e).
    let source_key = match stacked {
        ActivatedAbilityIdentity::Granted { .. } => txn.fact_key(&source_facts)?,
        _ => Some(defining),
    };
    // CR 607.5: a lender can acquire new linked abilities on the same
    // incarnation. Capture the copy that supplied this pair now.
    let link_origin = match borrowed.first() {
        Some(ability_layers::GrantKey::Borrowed { member, .. }) => {
            linked_returns::LinkOrigin::Borrowed {
                face: defining,
                effect: txn
                    .state
                    .rules
                    .copy_effects()
                    .get(member)
                    .map(|(id, _)| *id),
            }
        }
        _ => source_facts.link_origin,
    };
    let kind = StackKind::Activated {
        ability: stacked,
        borrowed,
        grantor,
        source_handles,
        condition,
    };
    let entry = StackInstance {
        payment: cast::Payment::owed(total_cost),
        source_facts: Some(source_facts),
        source_key,
        source_transforms: txn.current(object)?.transforms,
        link_origin,
        ..StackInstance::ability(id, player, Some(object), kind)
    };
    txn.rules_mut().stack.push(entry);
    if let Some(events) = &mut txn.table_events {
        events.push(publish::table_events::Beat::Push(id));
    }
    let cast = Casting {
        look_tops: txn.look_tops(None)?,
        picks: vec![],
        origin: AnnouncementOrigin::Activated,
        spending: None,
        tap_payment: None,
        stack_id: id,
        original_object: object,
        pile_slot: None,
        before: None,
        prior_passes: txn.state.rules.passes.to_vec(),
        mana_activations: vec![],
        undo_mana: false,
        revealed_hand_consumed: false,
        resume: None,
    };
    txn.rules_mut().passes.clear();
    if announces || targeted {
        txn.activated_announcement(cast)?;
    } else {
        txn.continue_activation_after_targets(cast)?;
    }
    Ok(())
}
fn activated_announcement(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let entry = txn.top()?;
    if entry.kind.activated().is_none()
        || entry.id != cast.stack_id
        || cast.origin != AnnouncementOrigin::Activated
    {
        return Err("activation announcement binding invariant".into());
    }
    let activated = txn.entry_activated(entry)?.clone();
    if !entry.declaration.hybrid.is_empty() {
        validate_hybrid_choice(activated.cost().hybrid(), &entry.declaration.hybrid)?;
    }
    if entry
        .declaration
        .x
        .as_ref()
        .is_some_and(Quantity::is_negative)
    {
        return Err("negative announced X".into());
    }
    let total = costs::locked_activation_total(
        activated
            .cost()
            .announced_mana(&entry.declaration.hybrid, entry.declaration.x.as_ref()),
        entry.payment.lock.as_ref(),
    )?;
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing announced activation")?
        .payment
        .total = total;
    // "Remove all" leaves nothing to ask, nor does the X announced.
    let entry = txn.top()?;
    let count = match activated.cost().terms.picked_removal() {
        Some((kind, CostN::All)) => Some(txn.counter_removal_balance(entry.source_id()?, kind)?),
        Some((_, CostN::X)) => entry.declaration.x.clone(),
        _ => None,
    };
    if let Some(count) = count {
        let entry = txn.rules_mut().stack.last_mut();
        entry
            .ok_or("missing announced activation")?
            .declaration
            .counter_removal = Some(CounterRemoval { count, paid: None });
    }
    let entry = txn.top()?;
    txn.rules_mut().frame = if activated.modal.is_some() && entry.declaration.modes.is_none() {
        Frame::ChooseModes { cast }
    } else if activated.cost().announces_x() && entry.declaration.x.is_none() {
        // CR 601.2b, 602.2b: X before the hybrid symbols' payments.
        Frame::AnnounceX { cast }
    } else if !activated.cost().hybrid().is_empty() && entry.declaration.hybrid.is_empty() {
        Frame::HybridCost { cast }
    } else if activated.cost().terms.picked_removal().is_some()
        && entry.declaration.counter_removal.is_none()
    {
        Frame::AnnounceCounterRemoval { cast }
    } else if !txn.program_for(entry)?.targets.is_empty() {
        stack_costs::target_frame(txn, cast)?
    } else {
        return txn.continue_activation_after_targets(cast);
    };
    Ok(())
}
/// CR 601.2b, 602.2b: announce any payable count before choosing targets.
fn counter_removal_decision(txn: &RulesTxn, cast: &Casting) -> Result<Decision<Rules>, String> {
    let entry = txn.top()?;
    if cast.stack_id != entry.id
        || cast.origin != AnnouncementOrigin::Activated
        || cast.original_object != entry.source_id()?
        || entry.payment.paid.is_some()
        || entry.declaration.counter_removal.is_some()
    {
        return Err("counter removal announcement invariant".into());
    }
    let cost = txn
        .entry_activated(entry)?
        .cost()
        .terms
        .picked_removal()
        .ok_or("missing chosen counter removal cost")?;
    payment::counter_removal_offer(txn, entry.controller, entry.source_id()?, cost)
}

fn bind_counter_removal(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing counter removal input")?;
    txn.validate_pending(&input)?;
    let Answer::Number { value } = &input.answer else {
        return Err("counter removal answer is not a number".into());
    };
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing counter removal invocation")?
        .declaration
        .counter_removal = Some(CounterRemoval {
        count: value.clone(),
        paid: None,
    });
    txn.continue_announcement(cast)
}

fn continue_announcement(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    if cast.origin == AnnouncementOrigin::Activated {
        txn.activated_announcement(cast)
    } else {
        txn.rules_mut().frame = txn.spell_announcement_frame(cast)?;
        Ok(())
    }
}
fn validate_activated_entry(
    txn: &RulesTxn,
    entry: &StackInstance,
    ability: ability_layers::ActivatedKey,
    source_handles: &[publish::StoredObjectHandle],
) -> Result<(), String> {
    // CR 113.7a: exactly a granted ability records its grantor.
    let record = match &entry.kind {
        StackKind::Activated { grantor, .. } => grantor.as_deref().map(|r| &r.grantor),
        _ => None,
    };
    if !ability_layers::valid_grant_record(txn, ability.granted().copied(), record) {
        return Err("snapshot granted activation grantor invariant".into());
    }
    if let Some(&grant) = entry.kind.lenders().first()
        && (!entry
            .kind
            .lenders()
            .iter()
            .all(|g| matches!(g, ability_layers::GrantKey::Borrowed { parent: None, .. }))
            || borrowed_program(grant)? != ability)
    {
        return Err("snapshot borrowed activation invariant".into());
    }
    let activated = txn.entry_activated(entry)?;
    // CR 707.10: a copy was not activated; it pays nothing and uses nothing,
    // and its activating player is the original's.
    let copy = entry.copy_of.is_some();
    let activator = entry.copy_of.unwrap_or(entry.controller);
    // CR 606.3: payment consumes the turn's activation for this incarnation.
    if entry.payment.paid.is_some()
        && !copy
        && activated.cost().terms.is_loyalty()
        && txn.current(entry.source_id()?).is_ok_and(|source| {
            source.zone == Zone::Battlefield
                && source.loyalty_used_turn != Some(txn.state.rules.turn.number)
        })
    {
        return Err("snapshot paid loyalty activation lacks its turn marker".into());
    }
    let expected = if copy {
        zero_mana_cost()
    } else {
        costs::locked_activation_total(
            activated
                .cost()
                .announced_mana(&entry.declaration.hybrid, entry.declaration.x.as_ref()),
            entry.payment.lock.as_ref(),
        )?
    };
    // CR 602.5b: a paid activation recorded its use; an unpaid one may
    // still begin, and an ability with one use has no other.
    if let Some(limit) = activated.limit().filter(|_| !copy).map(Limit::uses)
        && txn.current(entry.source_id()?).is_ok()
    {
        let source = entry.source_id()?;
        let key = entry.program_key()?;
        let uses = ActivationUse::announced(source, key, &entry.kind)
            .map_or(0, |first| txn.activation_use_count(first));
        // Every paid activation of this ability still on the stack
        // recorded one use; resolved ones may account for the rest.
        let paid_waiting = txn
            .state
            .rules
            .stack
            .iter()
            .filter(|e| {
                e.payment.paid.is_some()
                    && e.copy_of.is_none()
                    && e.source == entry.source
                    && e.source_key == entry.source_key
                    && e.kind.activated() == Some(ability)
                    && e.kind.lenders() == entry.kind.lenders()
            })
            .count();
        let paid_waiting = u32::try_from(paid_waiting).unwrap_or(u32::MAX);
        let consistent = match (limit, entry.payment.paid.is_some()) {
            (1, paid) => uses == u32::from(paid),
            (_, true) => uses >= paid_waiting,
            (_, false) => uses < limit,
        };
        if !consistent {
            return Err("snapshot activation payment/use invariant".into());
        }
    }
    let stage = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    let announcing = match stage {
        Frame::HybridCost { cast } | Frame::AnnounceX { cast }
            if cast.stack_id == entry.id
                && !activated.cost().announces_x()
                && activated.cost().hybrid().is_empty() =>
        {
            return Err("snapshot activation announcement invariant".into());
        }
        Frame::ChooseModes { cast }
        | Frame::HybridCost { cast }
        | Frame::AnnounceX { cast }
        | Frame::AnnounceCounterRemoval { cast }
        | Frame::Targets { cast }
        | Frame::Divide { cast }
        | Frame::Mana { cast }
        | Frame::ChosenObjectCost { cast, .. }
        | Frame::SpendMana { cast }
        | Frame::Payment { cast, .. } => {
            cast.stack_id == entry.id && cast.origin == AnnouncementOrigin::Activated
        }
        _ => matches!(
            txn.state.rules.frame,
            Frame::Fault { .. } | Frame::Finished { .. }
        ),
    };
    if !txn.handles_fit(source_handles, 1)
        || entry.payment.total != expected
        || entry.source_facts.as_ref().map(|fact| fact.zone)
            != Some(match activated.functioning_zone {
                FunctioningZone::Hand => Zone::Hand { owner: activator },
                FunctioningZone::Graveyard => Zone::Graveyard { owner: activator },
                FunctioningZone::Battlefield => Zone::Battlefield,
                FunctioningZone::Stack
                | FunctioningZone::Exile
                | FunctioningZone::Any
                | FunctioningZone::Command => {
                    return Err("invalid activation functioning zone".into());
                }
            })
        || match &entry.payment.paid {
            Some(paid) => *paid != expected,
            None => !announcing,
        }
    {
        return Err("snapshot activated invocation invariant".into());
    }
    if activated.functioning_zone == FunctioningZone::Battlefield
        && activated.cost().terms.source_act(Act::Exile)
    {
        validate_source_exile(txn, entry, activator, &activated.cost().terms)?;
    }
    if matches!(
        activated.functioning_zone,
        FunctioningZone::Hand | FunctioningZone::Graveyard
    ) {
        let fact = entry
            .source_facts
            .as_ref()
            .ok_or("missing hand activation source facts")?;
        // CR 602.2b, 601.2h: the source card is the cost, so an unpaid
        // entry keeps it in place and a paid entry has moved it away; a
        // revealed one (CR 701.20b, 702.49a) stays in hand.
        let reveals = activated.cost().terms.source_act(Act::Reveal);
        let shape = if activated.cost().terms.source_act(Act::Exile) {
            activated.functioning_zone == FunctioningZone::Graveyard
        } else if reveals || activated.cost().terms.source_act(Act::Discard) {
            activated.functioning_zone == FunctioningZone::Hand
        } else {
            // CR 113.6m, 702.84a: a graveyard or hand move of its own card
            // pays mana; the card stays until resolution.
            activated.moves_own_zone_card()
        };
        if !shape
            || fact.object != entry.source_id()?
            || fact.owner != activator
            || (entry.payment.paid.is_none()
                && !txn.zone_source_payable(
                    activated.functioning_zone,
                    entry.controller,
                    entry.source_id()?,
                ))
            || (entry.payment.paid.is_some()
                && !activated.moves_own_zone_card()
                && !reveals
                && txn.current(entry.source_id()?).is_ok())
        {
            return Err("snapshot hand activation cost/source invariant".into());
        }
    }
    Ok(())
}

/// CR 602.2b, 601.2h–i, 707.10: a copy keeps the source and original
/// payer. Of these terms only the departure writes history, immediately
/// before the completed activation. Its successor may since have moved.
/// The entry's values may be another card's (CR 607.2a, 707.9a), so they
/// prove nothing about the source.
fn validate_source_exile(
    txn: &RulesTxn,
    entry: &StackInstance,
    activator: PlayerId,
    terms: &Terms<Amount>,
) -> Result<(), String> {
    let source = entry.source_id()?;
    let fact = entry
        .source_facts
        .as_ref()
        .ok_or("missing permanent activation source facts")?;
    let rules = &txn.state.rules;
    txn.validate_fact_identity(fact)?;
    if fact.object != source
        || fact.zone != Zone::Battlefield
        || fact.controller != activator
        || fact.phased_out.is_some()
        || rules
            .cards
            .get(&source.card)
            .is_none_or(|card| card.owner != fact.owner)
    {
        return Err("snapshot battlefield exile source invariant".into());
    }
    if entry.payment.paid.is_none() {
        return txn.stack_source_terms_check(entry, activator, source)?;
    }

    let before = history_query::HistoryAppearance::from(fact);
    let paid = rules.history.records.windows(2).rev().any(|rows| {
        let (movement, activation) = (&rows[0], &rows[1]);
        let HistoryId::Activation(id) = activation.id else {
            return false;
        };
        let original = if entry.copy_of.is_some() {
            id < entry.id
        } else {
            id == entry.id
        };
        let HistoryFact::Moved {
            from: Some(Zone::Battlefield),
            to: Some(Zone::Exile),
            appearance,
            exiling_instruction: None,
            ..
        } = &movement.fact
        else {
            return false;
        };
        original
            && activation.player == activator
            && activation.turn == rules.turn.number
            && matches!(
                activation.fact,
                HistoryFact::Activated {
                    from: Zone::Battlefield,
                    payment: None,
                }
            )
            && movement.turn == activation.turn
            && movement.player == activator
            && **appearance == before
    });
    let departed = match rules.objects.get(&source.card) {
        Some(live) => {
            live.id.incarnation > source.incarnation
                && (source.incarnation.checked_add(1) != Some(live.id.incarnation)
                    || live.zone == Zone::Exile)
        }
        None => txn.is_rowless(source),
    };
    if !paid || !departed || (terms.taps_source() && !fact.tapped) {
        return Err("snapshot battlefield exile payment invariant".into());
    }
    Ok(())
}

fn validate_counter_removal_binding(
    txn: &RulesTxn,
    entry: &StackInstance,
    before_x: bool,
    unfinished: bool,
) -> Result<(), String> {
    let cost = if entry.kind.activated().is_some() {
        txn.entry_activated(entry)?.cost().terms.picked_removal()
    } else {
        None
    };
    let stage = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    let announcing =
        matches!(stage, Frame::AnnounceCounterRemoval { cast } if cast.stack_id == entry.id);
    if announcing && cost.is_none() {
        return Err("counter removal frame requires a chosen removal cost".into());
    }
    match (cost, &entry.declaration.counter_removal) {
        (None, None) => Ok(()),
        (Some(_), None) if before_x || announcing || unfinished => Ok(()),
        (Some((kind, n)), Some(removal))
            if !before_x
                && !announcing
                && removal.count >= n.least()
                && (*n != CostN::X || entry.declaration.x.as_ref() == Some(&removal.count)) =>
        {
            match (&entry.payment.paid, &removal.paid) {
                (None, None) => Ok(()),
                (Some(_), None) if removal.count == Quantity::zero() => Ok(()),
                (Some(_), Some(fact))
                    if removal.count > Quantity::zero()
                        && fact.object == entry.source_id()?
                        && fact.controller == entry.copy_of.unwrap_or(entry.controller)
                        && fact.zone == Zone::Battlefield
                        && fact.counter_balance(Some(kind)) >= removal.count =>
                {
                    txn.validate_fact_identity(fact)
                }
                _ => Err("snapshot counter removal payment evidence invariant".into()),
            }
        }
        _ => Err("snapshot counter removal announcement binding invariant".into()),
    }
}

fn validate_stack_bindings(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    spell_copy::validate_live_target_update(txn, entry)?;
    // CR 601.2a, 707.10: a cast spell, and nothing else, has its facts.
    if entry.cast.is_some() != (entry.kind.is_spell() && !txn.is_spell_copy(entry)) {
        return Err("cast facts belong to a cast spell".into());
    }
    if let Some(cast) = &entry.cast {
        if (cast.mana_uncounterable || !cast.mana_entry_counters.is_empty())
            && entry.payment.paid.is_none()
        {
            return Err("spending rider requires a paid spell".into());
        }
        // CR 106.6a, 614.12: an unevaluated rider amount of an admitted
        // shape, for at least one unit.
        if (cast.mana_entry_counters.iter())
            .any(|row| row.units <= Quantity::zero() || !ManaUnitRule::counters_given(&row.amount))
        {
            return Err("snapshot entry-counter rider invariant".into());
        }
    }
    txn.validate_paid_chosen_cost(entry)?;
    payment_receipt::validate(txn, entry)?;
    // CR 601.2a, 702.34a, 903.8: a spell is cast by its owner from that
    // owner's own hand, from the command zone as that owner's commander,
    // or from that owner's own graveyard with a supported permission. No other
    // origin exists for a cast spell (a copy is never cast).
    let resolution_cast = matches!(
        entry.permission(),
        Some(casting::PlayPermissionId::Resolution(_))
    );
    if let Some(cast) = &entry.cast {
        let owner = txn
            .state
            .rules
            .cards
            .get(&entry.source_id()?.card)
            .ok_or("missing spell physical card")?
            .owner;
        let transformed_back = entry.source_id()?.face == CardFace::Back
            && txn
                .physical_definition(entry.source_id()?.card)?
                .transformed_cast()
                .is_some();
        // CR 608.2g: an effect cast it while resolving, under that
        // effect's permission, from the zone the effect named.
        let d = txn.stack_definition(entry)?;
        let consistent = if cast.permission.is_some() {
            !transformed_back && txn.valid_stack_play_permission(entry)?
        } else {
            entry.controller == owner
                && (!transformed_back || matches!(cast.from, Zone::Graveyard { .. }))
                && match cast.from {
                    Zone::Hand { owner: from } => from == owner,
                    Zone::Command { owner: from } => {
                        from == owner
                            && txn
                                .state
                                .rules
                                .commanders
                                .history(entry.source_id()?.card)
                                .is_some()
                    }
                    Zone::Graveyard { owner: from } => {
                        from == owner && (d.can_cast_from_graveyard() || transformed_back)
                    }
                    Zone::Exile | Zone::Library { .. } | Zone::Battlefield | Zone::Stack => false,
                }
        };
        if !consistent || !casting::allows_cast_origin(entry.source_id()?.face, d, cast.from) {
            return Err("snapshot spell casting origin invariant".into());
        }
        // CR 608.2g: only a resolving instruction casts without paying the
        // mana cost, and only it names cards in a hand.
        if !resolution_cast
            && (matches!(cast.base, cast::BasePrice::Effect(_))
                || cast.permission.is_some()
                    && !matches!(
                        cast.from,
                        Zone::Exile | Zone::Graveyard { .. } | Zone::Library { .. }
                    ))
        {
            return Err("unexpected casting permission".into());
        }
    }
    // CR 614.1a, 702.127a: a resolution rider cannot weaken a
    // replacement that already applies to every stack departure.
    let departure_consistent = match entry.departure {
        StackDeparture::ExileInsteadOfGraveyard => {
            entry.kind.is_spell()
                && casting::exiles_instead(txn, entry)?
                && txn.printed_departure(entry) == StackDeparture::Unchanged
        }
        printed => printed == txn.printed_departure(entry),
    };
    if !departure_consistent {
        return Err("snapshot stack departure invariant".into());
    }
    txn.validate_modes(entry)?;
    txn.validate_cost_lock(entry)?;
    txn.validate_damage_bindings(entry)?;
    txn.validate_target_triggers(entry)?;
    txn.validate_alternative_condition(entry)?;
    txn.validate_additional_cost_entry(entry)?;

    // CR 107.3a, 602.2b: a spell or activated ability announces its X.
    let x_spell = match entry.kind {
        StackKind::Spell => txn.stack_definition(entry)?.cost_announces_x(),
        StackKind::Activated { .. } => txn.entry_activated(entry)?.cost().announces_x(),
        _ => false,
    };
    let announcing_x =
        matches!(&txn.state.rules.frame, Frame::AnnounceX { cast } if cast.stack_id == entry.id);
    // CR 601.2b: modes and optional additional costs are announced before
    // X, so X stays unbound through those stages.
    let before_x = announcing_x
        || matches!(&txn.state.rules.frame,
                Frame::ChooseModes { cast } | Frame::AdditionalCosts { cast } if cast.stack_id == entry.id);
    let x_bound = x_spell && !before_x;
    // A game can end (CR 104.2a) while a spell is still being announced;
    // its unpaid entry then keeps whatever it had announced.
    let unfinished = entry.payment.paid.is_none()
        && matches!(
            txn.state.rules.frame,
            Frame::Fault { .. } | Frame::Finished { .. }
        );
    if entry
        .declaration
        .x
        .as_ref()
        .is_some_and(|q| q.is_negative())
        || (entry.declaration.x.is_some() != x_bound && !(unfinished && x_spell))
        || (announcing_x && !x_spell)
        || entry
            .death_controller
            .is_some_and(|p| !txn.seating().has(p))
        || entry.death_controller.is_some()
            != matches!(&entry.kind,StackKind::Triggered {ability: ability @ EffectiveTriggerAbility::Intrinsic { .. },..} if triggers::binds_death_controller(&*txn.effective_trigger(entry.source_key, *ability)?))
    {
        return Err("snapshot X/death LKI binding invariant".into());
    }
    // Counter removal is announced after the hybrid symbols too.
    let before_counters = before_x
        || matches!(&txn.state.rules.frame, Frame::HybridCost { cast } if cast.stack_id == entry.id);
    validate_counter_removal_binding(txn, entry, before_counters, unfinished)?;
    Ok(())
}
fn spell_cannot_be_countered(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    if !entry.kind.is_spell() {
        return Ok(false);
    }
    // CR 611.2f: a "next spell" rule spent by this spell.
    Ok(entry
        .cast
        .as_ref()
        .is_some_and(|cast| cast.mana_uncounterable)
        || txn.state.rules.effects.iter().any(|e| {
            e.spent_by() == Some(entry.id)
                && (e.spell_rule())
                    .is_some_and(|(rule, _)| rule.gives == SpellRuleGift::CantBeCountered)
        })
        || txn.has_uncounterable_static(entry.source_id()?, entry.controller)?)
}

/// CR 107.4e-f: one allowed alternative per printed symbol, in order.
pub(crate) fn validate_hybrid_choice(
    symbols: &[ColorHybridSymbol],
    colors: &[HybridPayment],
) -> Result<(), String> {
    if symbols.is_empty()
        || symbols.len() != colors.len()
        || !symbols
            .iter()
            .zip(colors)
            .all(|(s, c)| s.colors.contains(c))
    {
        return Err("hybrid announcement requires one allowed color per printed symbol".into());
    }
    Ok(())
}
