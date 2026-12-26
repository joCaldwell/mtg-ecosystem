//! What triggers on each committed publication, announcement, spell copy,
//! activation and coin flip.
use super::*;
use crate::engine::deeds::{Bundle, Deeds, Watched};
use crate::query::{self, ObjectFacts, Tri};

impl RulesTxn {
    #[inline]
    pub(crate) fn stack_limit(&self) -> usize {
        #[cfg(feature = "testkit")]
        if let Some(limit) = self.prepared.stack_limit {
            return limit;
        }
        capacities::STACK_LIMIT
    }

    /// CR 603.2c, 603.3a, 603.10a: one match per actual occurrence, with
    /// pre-event lookback for what leaves and post-event observers for the
    /// rest. An atomic simultaneous group shares one observer view, including
    /// sources that die together.
    pub(crate) fn collect_triggers(
        &mut self,
        before: &RulesTxn,
        occurrences: &[OccurrenceResult],
        actuals: &[Vec<Actual>],
        public_order: &[ObjectId],
    ) -> Result<(), String> {
        collect_triggers(self, before, occurrences, actuals, public_order)
    }

    /// CR 115.9b, 601.2c: the cast spell's announced targets that are
    /// permanents still on the battlefield, in announcement order.
    pub(in crate::engine) fn present_targets<'a>(
        &'a self,
        cast: &'a CastOccurrence,
    ) -> impl Iterator<Item = &'a Object> {
        (cast.targets.iter())
            .filter_map(|target| match target {
                Candidate::Object { object } => self.current(*object).ok(),
                _ => None,
            })
            .filter(|object| object.present_on_battlefield())
    }

    /// CR 601.2i, 603.2g, 603.3: only the complete successful casting path
    /// calls this, after every cost and before priority.
    pub(crate) fn collect_cast_triggers(&mut self, entry: &StackInstance) -> Result<(), String> {
        collect_cast_triggers(self, entry)
    }

    /// CR 603.2c, 707.10: one spell copy was put onto the stack. A copy isn't
    /// cast; it copies the original's choices, including the value of X.
    pub(crate) fn collect_copy_triggers(&mut self, copy: StackId) -> Result<(), String> {
        let entry = self.top()?;
        if entry.id != copy || !entry.kind.is_spell() || entry.payment.paid.is_some() {
            return Err("copy occurrence requires an unpaid spell copy".into());
        }
        let deed = Deed {
            who: Some(entry.controller),
            what: Some(self.object_before(entry.source_id()?)?.into()),
            x: entry.declaration.x.clone(),
            proof: Proof::Copy(copy),
            ..Deed::of(EventAct::Copies)
        };
        self.see(
            None,
            &TriggerOccurrenceId::Copy(CopyOccurrenceId { copy }),
            &deed.into(),
        )
    }

    /// CR 602.2, 603.2c: one non-mana activation was put onto the stack. Its
    /// source is as announced, or last known once a cost moved it
    /// (CR 602.2b, 608.2h).
    pub(crate) fn collect_activation_triggers(
        &mut self,
        activation: StackId,
        player: PlayerId,
    ) -> Result<(), String> {
        let entry = self.entry(activation)?;
        let source = (entry.source_facts.clone()).ok_or("missing activation source facts")?;
        let ability = self.entry_activated(entry)?;
        let deed = Deed {
            who: Some(player),
            other: Some(source.into()),
            proof: Proof::Activation(ActivationOccurrence {
                stack_id: activation,
                mana: false,
                loyalty: ability.cost().terms.is_loyalty(),
                keyword: ability.keyword,
            }),
            ..Deed::of(EventAct::Activates)
        };
        self.see(
            None,
            &TriggerOccurrenceId::Activation(ActivationOccurrenceId { activation }),
            &deed.into(),
        )
    }

    /// CR 602.2, 605.3b: a mana ability was activated and its costs paid.
    pub(in crate::engine) fn collect_mana_activation(
        &mut self,
        receipt: &mut ManaActivationReceipt,
        keyword: Option<mtg_contracts::KeywordAbility>,
    ) -> Result<(), String> {
        if !Watched::by(self)?.has(EventAct::Activates) {
            return Ok(());
        }
        let activation = StackId(self.state.rules.next_stack_id);
        self.rules_mut().next_stack_id =
            (activation.0.checked_add(1)).ok_or("stack ID resource limit")?;
        receipt.activation = Some(activation);
        let deed = Deed {
            who: Some(receipt.player),
            other: Some(receipt.source.clone().into()),
            proof: Proof::Activation(ActivationOccurrence {
                stack_id: activation,
                mana: true,
                loyalty: false,
                keyword,
            }),
            ..Deed::of(EventAct::Activates)
        };
        self.see(
            None,
            &TriggerOccurrenceId::Activation(ActivationOccurrenceId { activation }),
            &deed.into(),
        )
    }

    /// CR 705.2: a called flip has one result however many abilities see it.
    pub(in crate::engine) fn collect_flip_triggers(
        &mut self,
        outcome: u64,
        player: PlayerId,
        won: bool,
    ) -> Result<(), String> {
        let deed = Deed {
            who: Some(player),
            proof: Proof::Turned(if won { Turned::Won } else { Turned::Lost }),
            ..Deed::of(EventAct::FlipsCoin)
        };
        self.see(
            None,
            &TriggerOccurrenceId::Random(RandomOccurrenceId { outcome }),
            &deed.into(),
        )
    }
}

// Reorder only the slots occupied by members of this public wave. Actuals,
// member identities and unrelated occurrences keep their committed order.
fn order_wave_members<T>(rows: Vec<T>, rank: impl Fn(&T) -> Option<usize>) -> Vec<T> {
    let mut ranked = Vec::new();
    let slots = rows
        .into_iter()
        .map(|row| {
            if let Some(rank) = rank(&row) {
                ranked.push((rank, row));
                None
            } else {
                Some(row)
            }
        })
        .collect::<Vec<_>>();
    ranked.sort_by_key(|(rank, _)| *rank);
    let mut ranked = ranked.into_iter().map(|(_, row)| row);
    slots
        .into_iter()
        .map(|slot| {
            slot.unwrap_or_else(|| ranked.next().expect("ranked member for each empty slot"))
        })
        .collect()
}

fn collect_triggers(
    txn: &mut RulesTxn,
    before: &RulesTxn,
    occurrences: &[OccurrenceResult],
    actuals: &[Vec<Actual>],
    public_order: &[ObjectId],
) -> Result<(), String> {
    if occurrences.len() != actuals.len() {
        return Err("trigger collection actual invariant".into());
    }
    let rank = |object| public_order.iter().position(|&id| id == object);
    let mut order: Vec<_> = (0..occurrences.len()).collect();
    if !public_order.is_empty() {
        order = order_wave_members(order, |&i| {
            (occurrences[i].actual.moves())
                .filter_map(|movement| rank(movement.successor))
                .min()
        });
    }
    // Everything this publication did, and where each occurrence's part ends.
    let mut all: Vec<Bundle> = vec![];
    let mut ends = vec![];
    let mut deeds = Deeds::between(before, txn)?;
    for &i in &order {
        let mut bundles = deeds.of(&occurrences[i], &actuals[i])?;
        if !public_order.is_empty() {
            bundles = order_wave_members(bundles, |bundle| rank(bundle.landed()?));
        }
        all.extend(bundles);
        ends.push(all.len());
    }
    let mut initiative_hits = BTreeSet::new();
    let mut start = 0;
    for (&i, end) in order.iter().zip(ends) {
        let occurrence = &occurrences[i];
        let batch = TriggerOccurrenceId::Batch(occurrence.id.clone());
        let mut seen = BTreeSet::new();
        for bundle in &all[start..end] {
            for deed in &bundle.deeds {
                txn.collect_rule_trigger(&occurrence.id, deed, &mut initiative_hits)?;
            }
            let published = observe::Published {
                prior: before,
                occurrence,
                all: &all,
                public_order,
                seen: &mut seen,
            };
            txn.see(Some(published), &batch, bundle)?;
        }
        start = end;
    }
    Ok(())
}

fn collect_cast_triggers(txn: &mut RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let completed = txn.top()?;
    if completed.id != entry.id || !completed.kind.is_spell() || completed.payment.paid.is_none() {
        return Err("cast occurrence requires a completed paid spell".into());
    }
    let from = entry.cast_facts()?.from;
    let cast = Deed {
        who: Some(entry.controller),
        what: Some(txn.object_before(entry.source_id()?)?.into()),
        x: entry.declaration.x.clone(),
        proof: Proof::Cast(Box::new(CastOccurrence {
            stack_id: entry.id,
            cast_from: from,
            priority_paid_exile: from == Zone::Exile,
            announcement: None,
            targets: entry.targets.distinct(),
            target_facts: vec![],
            comparison_types: vec![],
        })),
        ..Deed::of(EventAct::Casts)
    };
    let mut bundle = Bundle::from(cast.clone());
    // CR 700.14: the mana spent on it.
    if Watched::by(txn)?.has(EventAct::Expends) {
        bundle.deeds.push(Deed {
            act: Some(EventAct::Expends),
            ..cast.clone()
        });
    }
    let event = TriggerOccurrenceId::Cast(CastOccurrenceId { cast: entry.id });
    txn.see(None, &event, &bundle)?;
    let mut staged = txn.fork();
    staged.in_rule_step = txn.in_rule_step;
    match collect_mana_spent_triggers(&mut staged, cast) {
        Ok(()) => {
            txn.commit_staged_state(staged);
            Ok(())
        }
        Err(reason) => {
            txn.rules_mut().typed_fault = staged.state.rules.typed_fault.clone();
            Err(reason)
        }
    }
}

/// CR 106.6, 603.7a, 603.7e: each spent unit whose mana ability created
/// a delayed trigger triggers it when its spell matches, controlled by
/// that ability's controller, the caster whose pool held the unit. Its
/// source is the producer, read now or as it last existed (CR 608.2h).
fn collect_mana_spent_triggers(txn: &mut RulesTxn, spent: Deed) -> Result<(), String> {
    let (Some(caster), Some(cast)) = (spent.who, spent.cast()) else {
        return Err("mana spent on no cast".into());
    };
    let stack_id = cast.stack_id;
    let groups = (txn.state.rules.history.cast(stack_id))
        .ok_or("missing committed cast")?
        .spend_triggers
        .clone();
    let mut start = 0;
    for group in groups {
        let (source, key, ability) = (group.source, group.key, group.ability);
        let units = start..group.end;
        start = group.end;
        let definition = (txn.face_definition(key)?.triggered.get(ability as usize))
            .cloned()
            .ok_or("missing mana-spent trigger")?;
        let Some(EventPattern::ManaSpent { spell }) = definition.condition.event() else {
            return Err("mana-spent trigger pattern invariant".into());
        };
        let mut deed = spent.clone();
        let types = type_comparison_sets(spell)
            .map(|set| set_creature_types(txn, caster, set))
            .collect::<Result<_, _>>()?;
        if let Proof::Cast(cast) = &mut deed.proof {
            cast.comparison_types = types;
        }
        if !spent_on(txn, spell, &deed, caster) {
            continue;
        }
        if let Proof::Cast(cast) = &mut deed.proof
            && spell_copy::freezes_announcement(&definition)
        {
            cast.announcement = Some(txn.freeze_spell_announcement(txn.top()?)?);
        }
        for unit in units {
            let occurrence = TriggerOccurrenceId::ManaSpent(ManaSpentOccurrenceId {
                cast: stack_id,
                unit,
            });
            let facts = txn.mana_producer_facts(source)?;
            let binding = EventBinding::of(&deed, txn, txn, &[])?;
            txn.enqueue_trigger(
                (
                    EffectiveTriggerAbility::Intrinsic { index: ability },
                    Some(key),
                ),
                caster.into(),
                Some(facts),
                None,
                None,
                (occurrence, deed.clone(), binding, 0),
            )?;
        }
    }
    Ok(())
}

/// CR 205.3m, 608.2h: read types from the objects in an audited set.
fn set_creature_types(
    txn: &RulesTxn,
    player: PlayerId,
    set: &kir::SetExpr,
) -> Result<CreatureTypeSet, String> {
    let kir::SetExpr::Matching { zone, filter } = set else {
        return Err("unsupported creature type comparison set".into());
    };
    let mut types = CreatureTypeSet::default();
    for object in txn.state.rules.objects.values() {
        let facts = txn.object_facts(object);
        if query::matches_zone_pred(&facts, player, zone, filter) != Tri::Yes {
            continue;
        }
        let characteristics = facts
            .derived()
            .ok_or_else(|| "missing comparison set characteristics".to_string())?;
        types.add(&characteristics);
    }
    Ok(types)
}
