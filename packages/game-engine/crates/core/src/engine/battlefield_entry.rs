//! CR 119.4, 614.1c and 614.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use events::EntryOverride;
use mtg_contracts::kir::{Amount, CounterKind, Scope};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingEntry {
    object: ObjectId,
    controller: PlayerId,
    cause: BatchCause,
    pub(super) resume: FrameLink,
    /// The move already enters tapped; paying the life is still allowed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    force_tapped: bool,
}

impl PendingEntry {
    /// The player whose land play this entry is (CR 305.1).
    pub(super) fn land_player(&self) -> Option<PlayerId> {
        match self.cause {
            BatchCause::LandPlay { player, .. } => Some(player),
            _ => None,
        }
    }
}

fn entry_face(object: ObjectId, cause: &BatchCause) -> ObjectId {
    match cause {
        BatchCause::LandPlay { face, .. } => ObjectId {
            face: *face,
            ..object
        },
        _ => object,
    }
}

enum EntryPayment {
    NoneRequired,
    ForceTapped,
    Declined,
    Paid { player: PlayerId, amount: Quantity },
    Revealed { player: PlayerId, card: ObjectId },
}

/// CR 614.12: the choice an entering permanent's own replacement offers
/// its incoming controller; declining it, or being unable to make it,
/// makes the permanent enter tapped.
#[derive(Clone, Debug)]
pub(in crate::engine) enum EntryChoice {
    /// CR 119.4: pay this much life.
    Life(Quantity),
    /// CR 701.20a: reveal one card matching this filter from your hand.
    Reveal(mtg_contracts::kir::Pred),
}

#[derive(Default)]
pub(super) struct EntryModifiers<'a> {
    pub(super) tapped: bool,
    /// CR 122.6: counters the effect gives the entrant.
    pub(super) counters: &'a [(CounterKind, Quantity)],
    pub(super) accepted: Option<bool>,
    pub(super) attached_to: Option<AttachmentHost>,
    pub(super) resolving_spell: Option<StackId>,
    pub(super) effects: EntryEffects,
    /// CR 508.4: the entrant enters attacking.
    pub(super) attacking: Option<EntryAttack>,
    /// CR 701.40a: the entrant is manifested, entering face down.
    pub(super) manifested: bool,
    /// CR 406.3: a card exiled face down, and who may look at it.
    pub(super) exiled_face_down: Option<FaceDownExile>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct EntryEffects {
    /// Source block of a checked CR 611.2e Move on the current task.
    pub(super) characteristic_block: Option<u32>,
    pub(super) haste: bool,
    pub(super) exile_on_leave: bool,
}

/// CR 707.9e: the last copy rule's added counters and whether it enters
/// tapped.
pub(super) type CopyAdditions = (Vec<mtg_contracts::kir::EntryCopyCounter>, bool);

pub(super) enum EntryCopy {
    Entered(Option<CopyAdditions>),
    /// CR 303.4g: it copied an Aura with nothing to enchant.
    Hostless,
}

#[derive(Clone)]
pub struct ProspectiveEntryState {
    pub(super) entrant: ObjectId,
    pub(super) previous: Option<Object>,
}

pub(super) struct ProspectiveEntry {
    pub(super) characteristics: Characteristics,
    pub(super) printed_abilities_lost: bool,
}

impl RulesTxn {
    #[inline]
    pub(super) fn new_zone_object(
        &self,
        id: ObjectId,
        controller: PlayerId,
        zone: Zone,
        face_down: Option<FaceDown>,
        timestamp: Option<u64>,
        modifiers: &EntryModifiers,
    ) -> Object {
        new_zone_object(self, id, controller, zone, face_down, timestamp, modifiers)
    }

    /// CR 614.12: evaluate just this entrant on the common prior battlefield.
    /// The fork contains the intended incarnation, face, controller, status
    /// and modifications so far. No ID, history or knowledge is committed.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn prospective_entry(
        &self,
        entrant: &Object,
        token: Option<&tokens::TokenIdentity>,
    ) -> Result<ProspectiveEntry, String> {
        prospective_entry(self, entrant, token)
    }

    /// CR 616.1c, 707.5, 303.4f: enter as a copy, then choose what a copied
    /// Aura enchants.
    #[inline]
    pub(super) fn enter_as_copy(
        &self,
        previous: ObjectId,
        entrant: &mut Object,
        token: Option<&tokens::TokenIdentity>,
    ) -> Result<EntryCopy, RuleError> {
        enter_as_copy(self, previous, entrant, token)
    }

    #[inline]
    pub(super) fn apply_entry_replacements(
        &self,
        previous: ObjectId,
        entrant: &mut Object,
        modifiers: &EntryModifiers,
        token: Option<&tokens::TokenIdentity>,
        copied: Option<CopyAdditions>,
    ) -> Result<Vec<replacement::QuantityApplication>, RuleError> {
        apply_entry_replacements(self, previous, entrant, modifiers, token, copied)
    }

    /// CR 122.6, 614.12, 614.16: an entrant's own entry counters of one kind
    /// as quantity replacements on this (pre-entry) battlefield modify them.
    /// They are produced by a replacement, so effect-only clauses match. The
    /// entrant is tested as it would exist under its incoming controller. A
    /// replacement from the entrant itself applies only if it affects only
    /// that permanent (CR 614.12); quantity statics affect a general set, so
    /// its own never see its entry. Its controller sees the entering card
    /// unless it comes from a hidden zone or is a token.
    #[inline]
    fn entry_counters(
        &self,
        previous: ObjectId,
        entrant: &Object,
        token: Option<&tokens::TokenIdentity>,
        counter: &CounterKind,
        amount: &Quantity,
        addition: Option<&Quantity>,
    ) -> Result<replacement::QuantityApplication, RuleError> {
        entry_counters(self, previous, entrant, token, counter, amount, addition)
    }

    #[inline]
    pub(in crate::engine) fn entry_choice(
        &self,
        object: ObjectId,
    ) -> Result<Option<EntryChoice>, String> {
        entry_choice(self, object)
    }

    #[inline]
    fn entry_draft(
        &self,
        object: ObjectId,
        controller: PlayerId,
        face_down: Option<FaceDown>,
        modifiers: &EntryModifiers,
    ) -> Result<Object, String> {
        entry_draft(self, object, controller, face_down, modifiers)
    }

    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn prospective_characteristics(
        &self,
        object: ObjectId,
        controller: PlayerId,
    ) -> Result<Characteristics, String> {
        prospective_characteristics(self, object, controller)
    }

    #[inline]
    pub(super) fn printed_entry_choice(definition: &Definition) -> Option<EntryChoice> {
        printed_entry_choice(definition)
    }

    #[inline]
    pub(super) fn entry_life_cost(&self, object: ObjectId) -> Result<Option<Quantity>, String> {
        entry_life_cost(self, object)
    }

    #[inline]
    pub(super) fn can_pay_entry_life(
        &self,
        controller: PlayerId,
        amount: &Quantity,
    ) -> Result<bool, String> {
        can_pay_entry_life(self, controller, amount)
    }

    /// CR 701.20a, 614.12: the cards of the incoming controller's hand that
    /// `entrant`'s reveal could show, in object order. The entrant itself
    /// is entering, so it is never one of them.
    #[inline]
    pub(in crate::engine) fn entry_reveal_candidates(
        &self,
        controller: PlayerId,
        entrant: ObjectId,
        filter: &mtg_contracts::kir::Pred,
    ) -> Vec<ObjectId> {
        entry_reveal_candidates(self, controller, entrant, filter)
    }

    /// Whether `entrant`'s entry choice is offered now. A live controller is
    /// always asked about a reveal, even with no matching card (Decline is
    /// then the only option), so whether the entry waits never discloses
    /// the hidden hand (CR 400.2, 701.20a).
    #[inline]
    pub(in crate::engine) fn entry_choice_open(
        &self,
        controller: PlayerId,
        _entrant: ObjectId,
        choice: &EntryChoice,
    ) -> Result<bool, String> {
        entry_choice_open(self, controller, _entrant, choice)
    }

    /// CR 119.4 and 614.1c: the decision paying `entrant`'s entry life
    /// cost, with the entrant, when it exists, as the slot's subject so the
    /// answer binds to it. Paying is allowed even when the entrant enters tapped anyway:
    /// "If an effect puts this land onto the battlefield tapped, you may pay
    /// 2 life, but it still enters tapped." (Lorwyn Eclipsed release notes,
    /// https://magic.wizards.com/en/news/feature/lorwyn-eclipsed-release-notes)
    #[inline]
    pub(in crate::engine) fn entry_payment_decision(
        &self,
        controller: PlayerId,
        entrant: Option<ObjectId>,
    ) -> Decision<Rules> {
        entry_payment_decision(self, controller, entrant)
    }

    /// CR 701.20a, 614.12: decline, or pick the one hand card to reveal as
    /// `entrant` enters. An existing entrant is the slot's subject; only the
    /// controller sees the offered hand cards, possibly none.
    #[inline]
    pub(in crate::engine) fn entry_reveal_decision(
        &self,
        controller: PlayerId,
        entrant: Option<ObjectId>,
        cards: &[ObjectId],
    ) -> Decision<Rules> {
        entry_reveal_decision(self, controller, entrant, cards)
    }

    /// The open entry decision for `entrant`, when its controller can make it.
    #[inline]
    pub(in crate::engine) fn entry_choice_decision(
        &self,
        controller: PlayerId,
        entrant: ObjectId,
        choice: &EntryChoice,
    ) -> Result<Option<Decision<Rules>>, String> {
        entry_choice_decision(self, controller, entrant, choice)
    }

    /// The reveal an answered entry reveal decision chose: `None` when
    /// declined, otherwise one of the offered hand cards.
    #[inline]
    pub(in crate::engine) fn entry_reveal_answer(
        input: &PendingInput,
        cards: &[ObjectId],
    ) -> Result<Option<ObjectId>, String> {
        entry_reveal_answer(input, cards)
    }

    /// Own a battlefield move until the entry decision and the move are complete.
    /// The calling rule resumes only after the entire entry batch commits.
    /// A forced tapped entry still offers an open entry choice and enters
    /// tapped either way (CR 614.1c, 614.12).
    #[inline]
    pub(in crate::engine) fn begin_battlefield_entry(
        &mut self,
        object: ObjectId,
        cause: BatchCause,
        resume: Frame,
        force_tapped: bool,
    ) -> Result<(), String> {
        begin_battlefield_entry(self, object, cause, resume, force_tapped)
    }

    /// The entering card its controller decides about while the entry
    /// waits, even from a hidden zone; nobody else sees it.
    #[inline]
    pub(in crate::engine) fn battlefield_entry_visible(
        &self,
        viewer: PlayerId,
        object: ObjectId,
    ) -> bool {
        battlefield_entry_visible(self, viewer, object)
    }

    #[inline]
    pub(super) fn battlefield_entry_payment_source(
        &self,
        viewer: PlayerId,
        entry: &PendingEntry,
    ) -> Option<DecisionSource> {
        battlefield_entry_payment_source(self, viewer, entry)
    }

    #[inline]
    pub(super) fn battlefield_entry_request(
        &self,
        entry: &PendingEntry,
    ) -> Result<Option<Decision<Rules>>, String> {
        battlefield_entry_request(self, entry)
    }

    #[inline]
    pub(super) fn battlefield_entry_step(&mut self, entry: PendingEntry) -> Result<(), String> {
        battlefield_entry_step(self, entry)
    }

    #[inline]
    fn finish_battlefield_entry(
        &mut self,
        object: ObjectId,
        cause: BatchCause,
        resume: Frame,
        payment: EntryPayment,
        force_tapped: bool,
    ) -> Result<(), String> {
        finish_battlefield_entry(self, object, cause, resume, payment, force_tapped)
    }

    #[inline]
    pub(super) fn validate_battlefield_entry(&self) -> Result<(), String> {
        validate_battlefield_entry(self)
    }
}

fn new_zone_object(
    txn: &RulesTxn,
    id: ObjectId,
    controller: PlayerId,
    zone: Zone,
    face_down: Option<FaceDown>,
    timestamp: Option<u64>,
    modifiers: &EntryModifiers,
) -> Object {
    Object {
        entry_selection: None,
        completion_costs: None,
        id,
        controller,
        default_controller: controller,
        zone,
        face_down,
        copy: None,
        copy_ends: None,
        tapped: modifiers.tapped,
        attached_to: modifiers.attached_to,
        attachment_timestamp: timestamp.filter(|_| modifiers.attached_to.is_some()),
        battlefield_entry_turn: timestamp.map(|_| txn.state.rules.turn.number),
        battlefield_entry_timestamp: timestamp,
        control_upkeeps: timestamp.map(|_| txn.state.rules.players[controller.0 as usize].upkeeps),
        keyword_timestamp: timestamp,
        keyword_rank: txn.apnap_rank(controller),
        exiled_face_down: None,
        phased_out: None,
        plus_one_counters: Quantity::zero(),
        loyalty_counters: Quantity::zero(),
        loyalty_used_turn: None,
        counters: vec![],
        designations: Default::default(),
        transforms: 0,
        exile_permission: None,
        marked_damage: Quantity::zero(),
        attack_ready: false,
        deathtouch_damage: false,
        exile_on_leave: modifiers.effects.exile_on_leave,
        entry_haste: modifiers.effects.haste,
    }
}
fn prospective_entry(
    txn: &RulesTxn,
    entrant: &Object,
    token: Option<&tokens::TokenIdentity>,
) -> Result<ProspectiveEntry, String> {
    let preview = entry_preview(txn, entrant, token)?;
    Ok(ProspectiveEntry {
        characteristics: preview.derived_characteristics_with_sources(entrant.id, None)?,
        printed_abilities_lost: preview.printed_abilities_lost(entrant.id)?,
    })
}

pub(super) fn entry_preview(
    txn: &RulesTxn,
    entrant: &Object,
    token: Option<&tokens::TokenIdentity>,
) -> Result<RulesTxn, String> {
    let mut preview = txn.fork();
    let previous = txn.state.rules.objects.get(&entrant.id.card).cloned();
    if let Some(spell) = previous.as_ref().filter(|o| o.zone == Zone::Stack) {
        preview.carry_spell_changes(spell.id, entrant.id)?;
    }
    preview.prospective_entry = Some(ProspectiveEntryState {
        entrant: entrant.id,
        previous,
    });
    if let Some(token) = token {
        preview.insert_token_definition(entrant.id.card, entrant.controller, token.clone());
    }
    preview
        .rules_mut()
        .objects
        .insert(entrant.id.card, entrant.clone());
    preview.reject_simultaneous_timestamp_order()?;
    Ok(preview)
}

pub(super) fn entry_definition<'a>(
    txn: &'a RulesTxn,
    entrant: &Object,
    token: Option<&'a tokens::TokenIdentity>,
) -> Result<&'a Definition, String> {
    Ok(
        if entrant.face_down.is_some()
            || matches!(entrant.copy, Some(CopiedValues::FaceDown { .. }))
        {
            face_down::face_down_definition()
        } else if let Some(CopiedValues::Card { key, .. }) = entrant.copy {
            // CR 707.5: the values it enters as a copy of.
            txn.face_definition(key)?
        } else if let Some(token) = token {
            &token.definition
        } else {
            txn.proposal_definition(entrant.id, false)?
        },
    )
}

/// CR 707.5, 614.1c: the "enters as a copy" rule on `own`, the values a
/// permanent has before it becomes a copy.
pub(in crate::engine) fn own_entry_copy(own: &Definition) -> Option<&StaticEffect> {
    own.static_abilities
        .iter()
        .map(|ability| &ability.effect)
        .find(|effect| matches!(effect, StaticEffect::EnterAsCopy { .. }))
}

fn enter_as_copy(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &mut Object,
    token: Option<&tokens::TokenIdentity>,
) -> Result<EntryCopy, RuleError> {
    let mut definition = entry_definition(txn, entrant, token)?;
    // CR 616.1c, 707.5: entering as a copy is applied before any other
    // entry replacement, and the copied values bring their own (CR 707.6).
    // CR 614.12: a copied "enters as a copy" rule then applies in turn; a
    // face whose rule already applied doesn't apply again (CR 614.5).
    // CR 611.2a, 613.7: a layer lasts as long as the rule that made it
    // says, never as its copied values say (CR 707.2); when the timed
    // layers end in cleanup, the latest untimed one is in effect.
    let mut rule = own_entry_copy(definition);
    let mut untimed = None;
    let mut applied_keys = std::collections::BTreeSet::new();
    let mut copying = None;
    let mut last = None;
    while let Some(StaticEffect::EnterAsCopy {
        choices,
        optional,
        exceptions,
        counters: extra,
        tapped,
        duration,
    }) = rule
        && !txn
            .prospective_entry(entrant, token)?
            .printed_abilities_lost
    {
        let candidates = txn.entry_candidates(entrant, choices)?;
        let Some(original) = (!candidates.is_empty())
            .then(|| txn.entry_copy(previous, entrant.controller, candidates, *optional, copying))
            .transpose()?
            .flatten()
        else {
            break;
        };
        // CR 707.9a-b: the exceptions are part of the copied values.
        let mut values = CopiedValues::of(txn, original)?;
        values.change(exceptions);
        let key = match &values {
            CopiedValues::Card { key, .. } => Some(*key),
            CopiedValues::FaceDown { .. } => None,
        };
        entrant.copy_ends = match duration {
            None => {
                untimed = Some(values.clone());
                None
            }
            Some(mtg_contracts::Duration::UntilEndOfTurn) => Some(CopyEnd {
                then: untimed.clone(),
            }),
        };
        entrant.copy = Some(values);
        copying = Some(original);
        definition = entry_definition(txn, entrant, token)?;
        // CR 707.9e: a later copy effect undoes an earlier one's
        // additional effects.
        last = Some((extra, *tapped));
        rule = match key {
            Some(key) if applied_keys.insert(key) => own_entry_copy(definition),
            _ => None,
        };
    }
    let Some((extra, tapped)) = last else {
        return Ok(EntryCopy::Entered(None));
    };
    // CR 303.4f: a copied Aura's controller chooses what it enchants as it
    // enters, from hosts read with the copy applied; with none it doesn't
    // enter (CR 303.4g).
    if entrant.attached_to.is_none()
        && let Some(hosts) =
            entry_preview(txn, entrant, token)?.entry_hosts(entrant.id, Some(entrant.controller))?
    {
        if hosts.is_empty() {
            return Ok(EntryCopy::Hostless);
        }
        let question = kir::EntryQuestion::Attach {
            aura: entrant.id,
            hosts,
        };
        let kir::EntryAnswer::Attach { host } =
            txn.token_entry_answer(entrant.id, entrant.controller, question)?
        else {
            return Err("expected an entry host".into());
        };
        entrant.attached_to = Some(host);
        entrant.attachment_timestamp = entrant.battlefield_entry_timestamp;
    }
    Ok(EntryCopy::Entered(Some((extra.clone(), tapped))))
}
fn apply_entry_replacements(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &mut Object,
    modifiers: &EntryModifiers,
    token: Option<&tokens::TokenIdentity>,
    copied: Option<CopyAdditions>,
) -> Result<Vec<replacement::QuantityApplication>, RuleError> {
    let definition = entry_definition(txn, entrant, token)?;
    let mut counters = BTreeMap::<CounterKind, Quantity>::new();
    if let Some((extra, tapped)) = copied {
        // CR 707.9f: "if it's a creature" reads the copy as the other
        // exceptions leave it. CR 707.9e: these counters aren't copiable;
        // they join the entrant's own (CR 122.6).
        let copied = txn
            .copied_definition(entrant.id, false, entrant.copy.as_ref())?
            .characteristics()?;
        for row in extra {
            if copied.has_type(row.if_type) {
                let amount = row
                    .entry
                    .amount
                    .as_fixed()
                    .ok_or("entry-copy counters are a fixed count")?;
                counters
                    .entry(row.entry.counter.clone())
                    .or_default()
                    .add(amount);
            }
        }
        entrant.tapped |= tapped;
    }
    let rules = replacement::entry_rules(txn, entrant, token, definition)?;
    entrant.tapped |= rules.tapped;
    // CR 306.5b: intrinsic loyalty is independent of printed abilities.
    if let Some(loyalty) = &definition.characteristics.loyalty {
        counters
            .entry(CounterKind::Loyalty)
            .or_default()
            .add(loyalty);
    }
    // CR 122.6, 614.1c: the effect's counters join the entrant's own in
    // one placement per kind, whether or not the entrant has entry statics.
    for (kind, count) in modifiers.counters {
        counters.entry(kind.clone()).or_default().add(count);
    }
    // CR 400.7d, 707.10: only the cast spell that became this permanent
    // supplies its choices and riders. A spell copy has neither.
    if let Some(spell) = resolving_cast(txn, previous, modifiers)? {
        if txn.stack_entry_complete(spell) && !history_query::paid_identities(txn, spell).is_empty()
        {
            entrant.completion_costs = Some(Box::new(
                history_query::CompletedSpell::from_entry(txn, spell)?.costs,
            ));
        }
        // CR 106.6a, 614.12: each rider of the mana spent to cast it is
        // read now with the entrant as Source, once per unit.
        for row in &spell.mana_entry_counters {
            let mut count = match &row.amount {
                Amount::History { query } => txn.read_history(
                    query,
                    history_query::HistoryContext {
                        source: Some(entrant.id),
                        ..history_query::HistoryContext::for_controller(entrant.controller)
                    },
                )?,
                amount => amount
                    .as_fixed()
                    .cloned()
                    .ok_or("unsupported entry-counter rider amount")?,
            };
            count.multiply(&row.units);
            if count > Quantity::zero() {
                counters.entry(row.kind.clone()).or_default().add(&count);
            }
        }
    }
    own_entry_statics(
        txn,
        previous,
        entrant,
        definition,
        modifiers,
        token,
        &mut counters,
    )?;
    if counters.is_empty() && rules.additions.is_empty() {
        return Ok(vec![]);
    }
    let timestamp = entrant.keyword_timestamp.ok_or("missing entry timestamp")?;
    place_entry_counters(
        txn,
        previous,
        entrant,
        token,
        counters,
        &rules.additions,
        timestamp,
    )
}

/// CR 122.1, 400.7: a move gives its successor one placement per kind.
pub(super) fn place_entry_counters(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &mut Object,
    token: Option<&tokens::TokenIdentity>,
    mut counters: BTreeMap<CounterKind, Quantity>,
    additions: &BTreeMap<CounterKind, Quantity>,
    timestamp: u64,
) -> Result<Vec<replacement::QuantityApplication>, RuleError> {
    for (kind, amount) in additions {
        counters.entry(kind.clone()).or_default().add(amount);
    }
    let mut applied = Vec::with_capacity(counters.len());
    for (kind, count) in counters {
        let placed = txn.entry_counters(
            previous,
            entrant,
            token,
            &kind,
            &count,
            additions.get(&kind),
        )?;
        entrant.add_counters(&kind, &placed.amount, timestamp);
        applied.push(placed);
    }
    Ok(applied)
}
/// The entrant's own entry statics: its entry choice and the counters it
/// enters with (CR 614.1c, 614.12, 715.3a).
fn own_entry_statics(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &mut Object,
    definition: &Definition,
    modifiers: &EntryModifiers,
    token: Option<&tokens::TokenIdentity>,
    counters: &mut BTreeMap<CounterKind, Quantity>,
) -> Result<(), RuleError> {
    if !definition.characteristics.has_subtype("Saga")
        && !definition.static_abilities.iter().any(|ability| {
            matches!(
                ability.effect,
                StaticEffect::PayLifeOrEnterTapped { .. }
                    | StaticEffect::RevealOrEnterTapped { .. }
                    | StaticEffect::EntersWithCounters {
                        affects: Scope::Source,
                        ..
                    }
                    | StaticEffect::EntersWithAnnouncedXCounters { .. }
                    | StaticEffect::ChooseOnEntry { .. }
            )
        })
    {
        return Ok(());
    }
    let prospective = txn.prospective_entry(entrant, token)?;
    if prospective.printed_abilities_lost {
        return Ok(());
    }
    if !modifiers.tapped
        && let Some(choice) = RulesTxn::printed_entry_choice(definition)
    {
        // CR 614.12a: an independently forced tapped entry doesn't cancel
        // the entrant's already offered payment.
        entrant.tapped |= match modifiers.accepted {
            Some(accepted) => !accepted,
            None if !txn.entry_choice_open(entrant.controller, previous, &choice)? => true,
            None => {
                return Err("payable entry requires a battlefield entry continuation".into());
            }
        };
    }
    // CR 614.12: the choice belongs to this incoming incarnation. Any
    // unanswered request suspends the entire entry transaction.
    if let Some(choice) = definition.static_abilities.iter().find_map(|ability| {
        if let StaticEffect::ChooseOnEntry { choice } = &ability.effect {
            Some(choice.clone())
        } else {
            None
        }
    }) {
        let shown = txn.current(previous).ok().filter(|object| {
                object.face_down.is_none()
                    && (!matches!(object.zone, Zone::Library { .. } | Zone::Hand { .. })
                        || matches!(object.zone, Zone::Hand { owner } if owner == entrant.controller))
            }).map(|object| object.id);
        entrant.entry_selection =
            Some(txn.entry_value(previous, entrant.controller, shown, choice)?);
    }
    // CR 122.6, 614.1c, 715.3a: these counters are part of the entry,
    // one contained placement per kind.
    for ability in &definition.static_abilities {
        let (kind, count) = match &ability.effect {
            StaticEffect::EntersWithCounters {
                affects: Scope::Source,
                kind,
                amount,
                condition,
            } => {
                // CR 400.7d, 614.12: only this entrant's spell can supply a
                // cast. Spell copies carry choices without a cast.
                let cast = resolving_cast(txn, previous, modifiers)?.map(|spell| spell.id);
                let history = |query| {
                    txn.read_history(
                        query,
                        history_query::HistoryContext {
                            cast,
                            entrant: Some(entrant),
                            ..history_query::HistoryContext::for_controller(entrant.controller)
                        },
                    )
                };
                if let Some(condition) = condition {
                    let (query, positive) = condition
                        .entry_cast_test()
                        .ok_or("invalid entry counter condition")?;
                    if (history(query)? > Quantity::zero()) != positive {
                        continue;
                    }
                }
                // CR 105.1, 903.8: a cast history is read like the condition;
                // an entry without a cast spent no mana. CR 614.12: other
                // dynamic amounts read the common prior, relative to the
                // incoming controller checked by entry_rules.
                let count = match amount {
                    Amount::History { query } => history(query)?,
                    Amount::Times { factor, of } if let Amount::History { query } = &**of => {
                        let mut count = history(query)?;
                        count.multiply(factor);
                        count
                    }
                    _ => txn
                        .cost_amount(entrant, amount)?
                        .ok_or("unsupported entry counter amount")?,
                };
                (kind, count)
            }
            StaticEffect::EntersWithAnnouncedXCounters { kind } => {
                // CR 107.3m: only the spell whose resolution causes this
                // entry supplies X. All other entries use zero.
                let count = modifiers
                    .resolving_spell
                    .map(|id| txn.entry(id))
                    .transpose()?
                    .and_then(|spell| spell.x.clone())
                    .unwrap_or_default();
                (kind, count)
            }
            _ => continue,
        };
        if count > Quantity::zero() {
            counters.entry(kind.clone()).or_default().add(&count);
        }
    }
    if prospective.characteristics.has_subtype("Saga") {
        counters
            .entry(CounterKind::Lore)
            .or_default()
            .add(&1.into());
    }
    Ok(())
}
/// CR 400.7d, 608.3: the spell whose resolution makes `previous` enter.
/// Only it supplies its cast's facts; any other entry has none.
fn resolving_cast<'a>(
    txn: &'a RulesTxn,
    previous: ObjectId,
    modifiers: &EntryModifiers,
) -> Result<Option<&'a StackInstance>, String> {
    Ok(modifiers
        .resolving_spell
        .map(|id| txn.entry(id))
        .transpose()?
        .filter(|spell| spell.kind.is_spell() && spell.source == Some(previous)))
}
fn entry_counters(
    txn: &RulesTxn,
    previous: ObjectId,
    entrant: &Object,
    token: Option<&tokens::TokenIdentity>,
    counter: &CounterKind,
    amount: &Quantity,
    addition: Option<&Quantity>,
) -> Result<replacement::QuantityApplication, RuleError> {
    // `creature` answers the printed recipient noun (replacement::applies).
    let creature = entrant.zone == Zone::Battlefield
        && txn.has_quantity_rules()?
        && txn
            .prospective_entry(entrant, token)?
            .characteristics
            .has_type(CardKind::Creature);
    let shown = txn.current(previous).ok().filter(|o| {
        o.face_down.is_none()
            && !matches!(o.zone, Zone::Hand { .. } | Zone::Library { .. })
            && !txn.state.rules.tokens.contains_key(&o.id.card)
    });
    replacement::replace_quantity(
        txn,
        replacement::QuantityMember::Counters {
            holder: entrant.id,
            controller: (entrant.zone == Zone::Battlefield).then_some(entrant.controller),
            creature,
            counter,
            shown: shown.map(|o| o.id),
            damage_source: None,
        },
        amount,
        true,
        addition,
    )
}
fn entry_choice(txn: &RulesTxn, object: ObjectId) -> Result<Option<EntryChoice>, String> {
    let current = txn
        .state
        .rules
        .objects
        .get(&object.card)
        .filter(|current| current.id.incarnation == object.incarnation)
        .ok_or("missing prospective entry object")?;
    let face_down = current.face_down.filter(|_| current.zone == Zone::Stack);
    let definition = if face_down.is_some() {
        face_down::face_down_definition()
    } else {
        txn.proposal_definition(object, false)?
    };
    let Some(choice) = RulesTxn::printed_entry_choice(definition) else {
        return Ok(None);
    };
    let entrant = txn.entry_draft(
        object,
        current.controller,
        face_down,
        &EntryModifiers::default(),
    )?;
    Ok((!txn
        .prospective_entry(&entrant, None)?
        .printed_abilities_lost)
        .then_some(choice))
}
fn entry_draft(
    txn: &RulesTxn,
    object: ObjectId,
    controller: PlayerId,
    face_down: Option<FaceDown>,
    modifiers: &EntryModifiers,
) -> Result<Object, String> {
    let id = ObjectId {
        incarnation: object
            .incarnation
            .checked_add(1)
            .ok_or("incarnation resource limit")?,
        ..object
    };
    Ok(txn.new_zone_object(
        id,
        controller,
        Zone::Battlefield,
        face_down,
        Some(txn.state.rules.timestamps.next()),
        modifiers,
    ))
}
#[cfg(feature = "testkit")]
fn prospective_characteristics(
    txn: &RulesTxn,
    object: ObjectId,
    controller: PlayerId,
) -> Result<Characteristics, String> {
    let current = txn.current(object)?;
    let entrant = txn.entry_draft(
        object,
        controller,
        current.face_down.filter(|_| current.zone == Zone::Stack),
        &EntryModifiers::default(),
    )?;
    Ok(txn.prospective_entry(&entrant, None)?.characteristics)
}
fn printed_entry_choice(definition: &Definition) -> Option<EntryChoice> {
    definition
        .static_abilities
        .iter()
        .find_map(|ability| match &ability.effect {
            StaticEffect::PayLifeOrEnterTapped { amount } => {
                Some(EntryChoice::Life(amount.clone()))
            }
            StaticEffect::RevealOrEnterTapped { filter } => {
                Some(EntryChoice::Reveal(filter.clone()))
            }
            _ => None,
        })
}
fn entry_life_cost(txn: &RulesTxn, object: ObjectId) -> Result<Option<Quantity>, String> {
    Ok(match txn.entry_choice(object)? {
        Some(EntryChoice::Life(amount)) => Some(amount),
        _ => None,
    })
}
fn can_pay_entry_life(
    txn: &RulesTxn,
    controller: PlayerId,
    amount: &Quantity,
) -> Result<bool, String> {
    Ok(txn.is_live(controller) && txn.can_pay_life(controller, amount)?)
}
fn entry_reveal_candidates(
    txn: &RulesTxn,
    controller: PlayerId,
    entrant: ObjectId,
    filter: &mtg_contracts::kir::Pred,
) -> Vec<ObjectId> {
    if !txn.is_live(controller) {
        return vec![];
    }
    let mut cards: Vec<_> = txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == (Zone::Hand { owner: controller })
                && o.id.card != entrant.card
                && crate::query::matches_pred(&txn.object_facts(o), controller, filter).is_yes()
        })
        .map(|o| o.id)
        .collect();
    cards.sort();
    cards
}
fn entry_choice_open(
    txn: &RulesTxn,
    controller: PlayerId,
    _entrant: ObjectId,
    choice: &EntryChoice,
) -> Result<bool, String> {
    Ok(match choice {
        EntryChoice::Life(amount) => txn.can_pay_entry_life(controller, amount)?,
        EntryChoice::Reveal(_) => txn.is_live(controller),
    })
}
fn entry_payment_decision(
    txn: &RulesTxn,
    controller: PlayerId,
    entrant: Option<ObjectId>,
) -> Decision<Rules> {
    let mut candidates = vec![
        Candidate::Flag { flag: Flag::Accept },
        Candidate::Flag {
            flag: Flag::Decline,
        },
    ];
    candidates.extend(entrant.map(|object| Candidate::Object { object }));
    txn.decision(
        controller,
        Reason::OptionalEffect,
        candidates,
        Shape::Pick {
            slots: vec![Slot {
                role: SlotRole::Choice,
                subject: entrant.map(|_| 2),
                allowed: vec![0, 1],
                min: 1,
                max: 1,
                repeat: false,
            }],
            rules: vec![],
        },
    )
}
fn entry_reveal_decision(
    txn: &RulesTxn,
    controller: PlayerId,
    entrant: Option<ObjectId>,
    cards: &[ObjectId],
) -> Decision<Rules> {
    let mut candidates = vec![Candidate::Flag {
        flag: Flag::Decline,
    }];
    candidates.extend(entrant.map(|object| Candidate::Object { object }));
    let first = candidates.len() as u32;
    candidates.extend(
        cards
            .iter()
            .map(|object| Candidate::Object { object: *object }),
    );
    let mut allowed = vec![0];
    allowed.extend(first..candidates.len() as u32);
    txn.decision(
        controller,
        Reason::OptionalEffect,
        candidates,
        Shape::Pick {
            slots: vec![Slot {
                role: SlotRole::Choice,
                subject: entrant.map(|_| 1),
                allowed,
                min: 1,
                max: 1,
                repeat: false,
            }],
            rules: vec![],
        },
    )
}
fn entry_choice_decision(
    txn: &RulesTxn,
    controller: PlayerId,
    entrant: ObjectId,
    choice: &EntryChoice,
) -> Result<Option<Decision<Rules>>, String> {
    Ok(match choice {
        EntryChoice::Life(amount) => txn
            .can_pay_entry_life(controller, amount)?
            .then(|| txn.entry_payment_decision(controller, Some(entrant))),
        EntryChoice::Reveal(filter) => {
            let cards = txn.entry_reveal_candidates(controller, entrant, filter);
            txn.is_live(controller)
                .then(|| txn.entry_reveal_decision(controller, Some(entrant), &cards))
        }
    })
}
fn entry_reveal_answer(
    input: &PendingInput,
    cards: &[ObjectId],
) -> Result<Option<ObjectId>, String> {
    match input.one()? {
        Candidate::Flag {
            flag: Flag::Decline,
        } => Ok(None),
        Candidate::Object { object } if cards.contains(object) => Ok(Some(*object)),
        _ => Err("invalid entry reveal answer".into()),
    }
}
fn begin_battlefield_entry(
    txn: &mut RulesTxn,
    object: ObjectId,
    cause: BatchCause,
    resume: Frame,
    force_tapped: bool,
) -> Result<(), String> {
    // CR 305.1, 110.2a: a played land enters under the player who played
    // it, who may not own it (a card played from exile).
    let controller = match cause {
        BatchCause::LandPlay { player, .. } => player,
        _ => txn.current(object)?.controller,
    };
    let open = match txn.entry_choice(entry_face(object, &cause))? {
        Some(choice) => txn.entry_choice_open(controller, object, &choice)?,
        None => false,
    };
    if open {
        let resume = txn.save_frame(resume);
        txn.rules_mut().frame = Frame::BattlefieldEntry {
            entry: Box::new(PendingEntry {
                object,
                controller,
                cause,
                resume,
                force_tapped,
            }),
        };
        return Ok(());
    }
    let payment = if force_tapped {
        EntryPayment::ForceTapped
    } else {
        EntryPayment::NoneRequired
    };
    txn.finish_battlefield_entry(object, cause, resume, payment, force_tapped)
}
/// Read the same prospective face and external tap rules as the entry event.
pub(super) fn entry_offer(
    txn: &RulesTxn,
    viewer: PlayerId,
    object: ObjectId,
) -> Option<(EntryChoice, bool)> {
    let (face, forced) = match &txn.state.rules.frame {
        Frame::BattlefieldEntry { entry } if entry.object == object => {
            (entry_face(object, &entry.cause), entry.force_tapped)
        }
        _ => (object, false),
    };
    let choice = txn.entry_choice(face).ok()??;
    let draft = txn
        .entry_draft(face, viewer, None, &EntryModifiers::default())
        .ok()?;
    let definition = txn.proposal_definition(face, false).ok()?;
    Some((
        choice,
        forced
            || replacement::entry_rules(txn, &draft, None, definition)
                .ok()?
                .tapped,
    ))
}
fn battlefield_entry_visible(txn: &RulesTxn, viewer: PlayerId, object: ObjectId) -> bool {
    matches!(&txn.state.rules.frame, Frame::BattlefieldEntry { entry }
            if entry.controller == viewer && entry.object == object)
}
fn battlefield_entry_payment_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    entry: &PendingEntry,
) -> Option<DecisionSource> {
    if viewer != entry.controller {
        return None;
    }
    // Bind the explanation to the card's current handle and use the
    // prospective face only for its printed name and entry cost.
    let face = entry_face(entry.object, &entry.cause);
    let definition = txn.proposal_definition(face, txn.is_face_down(face)).ok()?;
    let consequence = if entry.force_tapped {
        "It enters tapped either way."
    } else {
        "It enters tapped if you decline."
    };
    let question = match txn.entry_choice(face).ok()?? {
        EntryChoice::Life(amount) => {
            format!("Pay {amount} life as {} enters?", definition.name)
        }
        EntryChoice::Reveal(_) => format!(
            "Reveal a qualifying card from your hand as {} enters?",
            definition.name
        ),
    };
    Some(DecisionSource {
        kind: DecisionSourceKind::Effect,
        oracle_id: definition.oracle_id.clone(),
        object: Some(txn.handle_for(viewer, entry.object).ok()?),
        ability: None,
        text: format!("{question} {consequence}"),
    })
}
fn battlefield_entry_request(
    txn: &RulesTxn,
    entry: &PendingEntry,
) -> Result<Option<Decision<Rules>>, String> {
    if txn.current(entry.object).is_err() || !txn.is_live(entry.controller) {
        return Ok(None);
    }
    let choice = txn
        .entry_choice(entry_face(entry.object, &entry.cause))?
        .ok_or("missing entry choice")?;
    txn.entry_choice_decision(entry.controller, entry.object, &choice)
}
fn battlefield_entry_step(txn: &mut RulesTxn, entry: PendingEntry) -> Result<(), String> {
    let resume = txn.saved_frame(entry.resume)?.clone();
    let input = txn.rules_mut().pending.take();
    if txn.current(entry.object).is_err() || !txn.is_live(entry.controller) {
        txn.rules_mut().frame = resume;
        return Ok(());
    }
    let choice = txn
        .entry_choice(entry_face(entry.object, &entry.cause))?
        .ok_or("missing entry choice")?;
    let payment = if txn.entry_choice_open(entry.controller, entry.object, &choice)? {
        let input = input.ok_or("missing entry decision")?;
        if input.player != entry.controller {
            return Err("wrong entering controller".into());
        }
        match choice {
            EntryChoice::Life(amount) => {
                if input.flag(Flag::Accept)? {
                    EntryPayment::Paid {
                        player: entry.controller,
                        amount,
                    }
                } else {
                    EntryPayment::Declined
                }
            }
            EntryChoice::Reveal(filter) => {
                let cards = txn.entry_reveal_candidates(entry.controller, entry.object, &filter);
                match RulesTxn::entry_reveal_answer(&input, &cards)? {
                    Some(card) => EntryPayment::Revealed {
                        player: entry.controller,
                        card,
                    },
                    None => EntryPayment::Declined,
                }
            }
        }
    } else {
        EntryPayment::Declined
    };
    txn.finish_battlefield_entry(
        entry.object,
        entry.cause,
        resume,
        payment,
        entry.force_tapped,
    )
}
fn finish_battlefield_entry(
    txn: &mut RulesTxn,
    object: ObjectId,
    cause: BatchCause,
    resume: Frame,
    payment: EntryPayment,
    force_tapped: bool,
) -> Result<(), String> {
    let mut children = vec![];
    if let EntryPayment::Paid { player, amount } = &payment {
        children.push(EventGroup::Occurrence {
            proposed: ProposedEvent::LoseLife {
                player: *player,
                amount: amount.clone(),
            },
        });
    }
    // CR 701.20a: the revealed card stays in its owner's hand, publicly
    // known there by identity.
    if let EntryPayment::Revealed { player, card } = &payment {
        let hand = Zone::Hand { owner: *player };
        publish::table_events::push_reveal(
            txn,
            kir::Shown::All,
            *player,
            hand,
            &[*card],
            Some(object),
        )?;
        txn.remember_revealed_hand_cards(*player, &[*card])?;
    }
    children.push(EventGroup::Occurrence {
        proposed: ProposedEvent::Move {
            object,
            destination: Zone::Battlefield,
        },
    });
    let land_play = matches!(cause, BatchCause::LandPlay { .. });
    // CR 608.2g: a land played as an instruction resolves continues that
    // resolution; no state-based action or priority comes between.
    let priority_land_play = land_play && matches!(resume, Frame::Priority);
    if let BatchCause::LandPlay { player, .. } = &cause {
        children.push(EventGroup::Occurrence {
            proposed: ProposedEvent::LandPlayed { player: *player },
        });
    }
    txn.rules_mut().frame = resume;
    match payment {
        EntryPayment::NoneRequired if !land_play => {
            txn.commit_batch(cause, children.pop().ok_or("missing entry move")?)?;
        }
        EntryPayment::NoneRequired => {
            txn.commit_batch(cause, EventGroup::Ordered { children })?;
        }
        EntryPayment::ForceTapped
        | EntryPayment::Declined
        | EntryPayment::Paid { .. }
        | EntryPayment::Revealed { .. } => {
            let entry = EntryOverride {
                tapped: force_tapped,
                accepted: (!force_tapped).then_some(matches!(
                    payment,
                    EntryPayment::Paid { .. } | EntryPayment::Revealed { .. }
                )),
                ..EntryOverride::default()
            };
            txn.commit_entry_batch(cause, EventGroup::Ordered { children }, &[(object, entry)])?;
        }
    }
    if priority_land_play {
        txn.rules_mut().passes.clear();
        txn.stabilize()?;
    }
    Ok(())
}
fn validate_battlefield_entry(txn: &RulesTxn) -> Result<(), String> {
    let Frame::BattlefieldEntry { entry } = &txn.state.rules.frame else {
        return Ok(());
    };
    let resume = txn.saved_frame(entry.resume)?;
    match entry.cause {
        BatchCause::LandPlay {
            player,
            source,
            decision_id,
            face,
        } => {
            let live = txn.is_live(player);
            // The only intervening decision can be the optional entry choice.
            // Departure clears that pending input but retains the journal.
            let accepted = txn
                .state
                .audit
                .journal
                .iter()
                .rev()
                .skip(usize::from(txn.state.rules.pending.is_some()))
                .take(if live { 1 } else { 2 })
                .any(|input| input.player == player && input.decision_id == decision_id);
            if player != entry.controller
                || entry.force_tapped
                || source != entry.object
                || !matches!(resume, Frame::Priority | Frame::Kernel { .. })
                || !accepted
            {
                return Err("invalid suspended land play origin".into());
            }
            if live {
                txn.validate_land_play_in_frame(player, source.card, face, resume)
                    .map_err(|error| format!("invalid suspended land play: {error}"))?;
            }
        }
        // A future resolving caller must validate its own saved continuation.
        BatchCause::Fixture if cfg!(test) => {}
        _ => return Err("invalid suspended battlefield entry cause".into()),
    }
    if let Ok(object) = txn.current(entry.object) {
        if object.zone == Zone::Battlefield
            || entry.land_player().unwrap_or(object.controller) != entry.controller
            || txn
                .entry_choice(entry_face(entry.object, &entry.cause))?
                .is_none()
        {
            return Err("invalid suspended battlefield entry".into());
        }
    } else if txn.is_live(entry.controller) {
        return Err("missing suspended battlefield entrant".into());
    }
    Ok(())
}

#[cfg(all(test, feature = "testkit"))]
mod tests {
    use super::*;
    use crate::testkit::{Board, Driver, FixtureCatalog};

    #[test]
    fn forced_tapped_entry_still_offers_the_payment_and_enters_tapped() {
        let mut cat = FixtureCatalog::Witness.get().clone();
        let land = cat
            .definitions
            .iter_mut()
            .find(|d| d.name == "Forest")
            .unwrap();
        land.source_labels = None;
        land.static_abilities.push(StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: StaticEffect::PayLifeOrEnterTapped { amount: 2.into() },
        });
        land.capabilities = land.requirements();
        for pay in [true, false] {
            let b = Board::new(cat.clone(), "entry-replacement-move")
                .step(TurnStep::PrecombatMain)
                .card("Forest", 0, 0, Zone::Library { owner: PlayerId(0) })
                .libraries("Forest", 4);
            let mut g = Game::new(b.prepare());
            let obj = Driver::object(&g, 0);
            let before = g.state_digest().unwrap();
            assert_eq!(
                g.move_object(obj, Zone::Battlefield).unwrap_err(),
                "payable entry requires a battlefield entry continuation"
            );
            assert_eq!(g.state_digest().unwrap(), before);
            let mut life = g.state.rules.players[0].life.clone();
            g.begin_battlefield_entry(obj, BatchCause::Fixture, Frame::Priority, true)
                .unwrap();
            g.refresh_visibility().unwrap();
            let d = Driver::request(&mut g, u64::MAX);
            assert_eq!(d.reason, Reason::OptionalEffect);
            let Shape::Pick { slots, .. } = &d.shape else {
                panic!()
            };
            assert_eq!(
                slots[0].subject.map(|i| d.candidates[i as usize].clone()),
                Some(Candidate::Object { object: obj })
            );
            let QueryResult::Complete(QueryValue::Observation(mine)) =
                g.observe(PlayerId(0), Budget::unlimited())
            else {
                panic!()
            };
            let Candidate::Object { object: handle } =
                &mine.decision.as_ref().unwrap().candidates[2]
            else {
                panic!()
            };
            assert!(
                mine.view
                    .objects
                    .iter()
                    .any(|o| &o.handle == handle && matches!(o.zone, Zone::Library { .. }))
            );
            let QueryResult::Complete(QueryValue::Observation(theirs)) =
                g.observe(PlayerId(1), Budget::unlimited())
            else {
                panic!()
            };
            assert!(
                theirs
                    .view
                    .objects
                    .iter()
                    .all(|o| !matches!(o.zone, Zone::Library { .. }))
            );
            g.validate_state().unwrap();
            let flag = if pay { Flag::Accept } else { Flag::Decline };
            g.respond(
                d.player,
                d.id,
                d.pick_one(&Candidate::Flag { flag }).unwrap(),
            )
            .unwrap();
            let _ = Driver::request(&mut g, u64::MAX);
            if pay {
                life.subtract(&2.into());
            }
            let succ = g.current(Driver::object(&g, 0)).unwrap();
            assert!(
                succ.zone == Zone::Battlefield
                    && succ.tapped
                    && g.state.rules.players[0].life == life
            );
            g.validate_state().unwrap();
        }
    }
}
