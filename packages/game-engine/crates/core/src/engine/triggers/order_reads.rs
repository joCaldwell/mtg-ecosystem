//! CR 603.3b, 608.2c: facts read by a pending ability, as known to its
//! controller when choosing its position and, once it is put on the stack,
//! to every seat. These aliases grant no permission.
use super::*;
use kir::EventPlayerRole;
use publish::{AmountRead, HandleId, ObjectRead, StackBound, StoredObjectHandle};

/// The event operands a trigger's programs read. The stack entry keeps
/// these as its bound; the order choice adds only the granted bearer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct TriggerReads {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    objects: BTreeMap<EventObjectRole, Vec<ObjectRead>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    players: BTreeMap<EventPlayerRole, PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    controller_object: Option<ObjectRead>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    amount: Option<AmountRead>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stack: Option<StackRead>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OrderReads {
    #[serde(default, skip_serializing_if = "TriggerReads::is_empty")]
    event: TriggerReads,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bearer: Option<ObjectRead>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StackRead {
    id: StackId,
    handles: [Option<HandleId<b's'>>; 4],
}

impl TriggerReads {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn object_reads_mut(&mut self) -> impl Iterator<Item = &mut ObjectRead> {
        self.objects
            .values_mut()
            .flatten()
            .chain(self.controller_object.iter_mut())
            .chain(
                self.amount
                    .iter_mut()
                    .flat_map(|amount| &mut amount.objects),
            )
    }

    /// Strips every alias after checking its seat and surviving link, so
    /// only operands compare.
    pub(in crate::engine) fn check_witness(&mut self, txn: &RulesTxn) -> bool {
        if !self.object_reads_mut().all(|read| read.check_witness(txn)) {
            return false;
        }
        if let Some(stack) = &mut self.stack {
            for (viewer, handle) in stack.handles.iter_mut().enumerate() {
                let Some(handle) = handle.take() else {
                    continue;
                };
                if !handle.issued_to(viewer as u8)
                    || txn.state.rules.stack.iter().any(|entry| {
                        entry.id != stack.id
                            && txn.stack_handle_id(PlayerId(viewer as u8), entry.id) == Ok(&handle)
                    })
                {
                    return false;
                }
            }
        }
        true
    }

    fn fill(&mut self, txn: &RulesTxn, viewer: PlayerId) {
        for object in self.object_reads_mut() {
            object.fill(txn, viewer);
        }
        if let Some(stack) = &mut self.stack {
            let alias = &mut stack.handles[usize::from(viewer.0)];
            if alias.is_none() {
                *alias = txn.stack_handle_id(viewer, stack.id).ok().cloned();
            }
        }
    }

    /// The one projection of a trigger's reads, for its order choice and
    /// its stack entry alike.
    pub(in crate::engine) fn project<
        H: for<'a> From<&'a HandleId<b's'>>,
        O: for<'a> From<&'a StoredObjectHandle>,
    >(
        &self,
        txn: &RulesTxn,
        viewer: PlayerId,
        witness: &TriggerEventWitness,
        binding: &EventBinding,
    ) -> Vec<TriggerEventRead<H, O>> {
        let mut reads = Vec::new();
        for (&role, members) in &self.objects {
            let mut read: Vec<_> = members
                .iter()
                .filter_map(|read| {
                    let (object, gone) = read.project(txn, viewer)?;
                    // `gone` is this view's test. A permanent still in play
                    // may be face down, so only a real departure names it.
                    let was = (txn.current(read.object).is_err())
                        .then(|| binding.last_facts(role, read.object))
                        .flatten()
                        .and_then(|facts| decision_context::departed_object(txn, facts));
                    Some((object, gone, was))
                })
                .collect();
            read.sort_unstable();
            reads.extend(read.into_iter().map(|(object, gone, was)| {
                let (role_key, ..) = mtg_view::event_object_role_display(role);
                let (_, label, saw) = mtg_view::event_object_role_display(told(role, witness));
                TriggerEventRead::Object {
                    role: role_key,
                    label,
                    saw,
                    object: O::from(object),
                    gone,
                    was,
                }
            }));
        }
        for (&role, &player) in &self.players {
            if role != EventPlayerRole::ControllerOfEventObject
                || self
                    .controller_object
                    .as_ref()
                    .is_some_and(|object| object.known(viewer))
            {
                let (role_key, label) = mtg_view::event_player_role_display(role);
                reads.push(TriggerEventRead::Player {
                    role: role_key,
                    label,
                    player,
                });
            }
        }
        if let Some(amount) = self.amount.as_ref().and_then(|read| read.project(viewer)) {
            reads.push(TriggerEventRead::Amount { amount });
        }
        if let Some(stack) = &self.stack
            && let Some(handle) = &stack.handles[usize::from(viewer.0)]
        {
            reads.push(TriggerEventRead::Stack {
                stack: H::from(handle),
                gone: txn.stack_handle_id(viewer, stack.id).as_ref() != Ok(&handle),
            });
        }
        reads
    }
}

impl OrderReads {
    /// CR 603.3b: the entry's bound, each seat's alias filled as the order
    /// choice would before the bound is frozen.
    pub(super) fn into_stack_bound(
        mut self,
        txn: &RulesTxn,
        trigger: TriggerId,
    ) -> Option<Box<StackBound>> {
        for viewer in (0..4).map(PlayerId) {
            if txn.trigger_handle(viewer, trigger).is_none() {
                self.event.fill(txn, viewer);
            }
        }
        self.into_event().map(Box::new)
    }

    /// The stack bound's operands, as recovery recaptures them.
    pub(super) fn into_event(self) -> Option<StackBound> {
        (!self.event.is_empty()).then_some(StackBound::Trigger(self.event))
    }

    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn capture(
        txn: &RulesTxn,
        (ability, source, key): (
            EffectiveTriggerAbility,
            Option<ObjectId>,
            Option<copiable_identity::ValuesKey>,
        ),
        (event, witness, binding): (&TriggerOccurrenceId, &TriggerEventWitness, &EventBinding),
    ) -> Result<Self, String> {
        // CR 717.2a: a Class level is a source-status match, not a
        // resolution operand. It contributes no TriggerEventRead. The
        // granted bearer still belongs to the order choice below.
        let mut reads = kir::EventReads::default();
        let mut add = |program: &SpellProgram| -> Result<(), String> {
            let next = kir::event_reads(program).map_err(|err| err.to_string())?;
            reads.objects.extend(next.objects);
            reads.members.extend(next.members);
            reads.players.extend(next.players);
            reads.amount |= next.amount;
            reads.stack |= next.stack;
            Ok(())
        };
        match ability {
            EffectiveTriggerAbility::Gained { .. }
            | EffectiveTriggerAbility::FaceDown { .. }
            | EffectiveTriggerAbility::Intrinsic { .. }
            | EffectiveTriggerAbility::Granted { .. }
            | EffectiveTriggerAbility::Emblem { .. } => {
                let definition = txn.effective_trigger(key, ability)?;
                for program in definition.programs() {
                    add(program)?;
                }
                // CR 603.4: the players the "if" is about; what else it
                // reads is not shown.
                if let Some(condition) = definition.condition.intervening_if() {
                    reads.players.extend(kir::event_players(condition));
                }
            }
            EffectiveTriggerAbility::Followup { creator, cursor } => {
                add(txn.resolution_trigger_program(ResolutionTriggerKey { creator, cursor })?)?
            }
            EffectiveTriggerAbility::Rule { .. } => {}
        }

        let mut objects: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for role in reads.objects {
            if let Some(row) = binding.objects.get(&role) {
                objects
                    .entry(role)
                    .or_default()
                    .push(ObjectRead::capture(txn, row.facts.object));
            }
        }
        if let TriggerEventWitness::Grouped { members, .. } = witness {
            for role in reads.members {
                let ids: BTreeSet<_> = members
                    .iter()
                    .filter_map(|member| Some(member.witness.object_evidence(role)?.id))
                    .collect();
                let row = objects.entry(role).or_default();
                for id in ids {
                    if !row.iter().any(|read| read.object == id) {
                        row.push(ObjectRead::capture(txn, id));
                    }
                }
            }
        }
        let players: BTreeMap<_, _> = reads
            .players
            .into_iter()
            .filter_map(|role| Some((role, binding.role_player(role)?)))
            .collect();
        let controller_object = players
            .contains_key(&EventPlayerRole::ControllerOfEventObject)
            .then(|| binding.controller_object(witness))
            .flatten()
            .map(|facts| ObjectRead::capture(txn, facts.object));
        let amount = if reads.amount {
            binding
                .role_amount(EventAmountRole::Occurrence)
                .map(|value| {
                    let mut ids = BTreeSet::new();
                    amount_objects(witness, &mut ids);
                    AmountRead {
                        value: value.clone(),
                        objects: ids
                            .into_iter()
                            .map(|id| ObjectRead::capture(txn, id))
                            .collect(),
                    }
                })
        } else {
            None
        };
        let stack = if reads.stack {
            stack_operand::trigger_stack_operand(event, witness)
                .ok()
                .map(|operand| StackRead {
                    id: operand.id,
                    handles: std::array::from_fn(|viewer| {
                        txn.published_trigger_stack(PlayerId(viewer as u8), operand.id)
                            .cloned()
                    }),
                })
        } else {
            None
        };
        let bearer = source
            .filter(|_| ability.granted().is_some())
            .map(|id| ObjectRead::capture(txn, id));
        Ok(Self {
            event: TriggerReads {
                objects,
                players,
                controller_object,
                amount,
                stack,
            },
            bearer,
        })
    }

    fn check_witness(&mut self, txn: &RulesTxn) -> bool {
        self.event.check_witness(txn)
            && self
                .bearer
                .as_mut()
                .is_none_or(|read| read.check_witness(txn))
    }

    pub(super) fn validate(txn: &RulesTxn, trigger: &PendingTrigger) -> Result<(), String> {
        let mut expected = Self::capture(
            txn,
            (trigger.ability, trigger.source, trigger.source_key),
            (&trigger.event, &trigger.witness, &trigger.binding),
        )?;
        let mut saved = trigger.order_reads.clone();
        // Compare the checked operands independently of publication. A
        // departed alias has no live join; accepted-input replay proves
        // that exact historical value.
        if !expected.check_witness(txn) || !saved.check_witness(txn) || expected != saved {
            return Err("snapshot trigger order read invariant".into());
        }
        Ok(())
    }

    fn fill(&mut self, txn: &RulesTxn, viewer: PlayerId) {
        self.event.fill(txn, viewer);
        if let Some(bearer) = &mut self.bearer {
            bearer.fill(txn, viewer);
        }
    }

    fn project(
        &self,
        txn: &RulesTxn,
        viewer: PlayerId,
        trigger: &PendingTrigger,
        label: &mut CandidateLabel,
    ) {
        let reads = (self.event).project(txn, viewer, &trigger.witness, &trigger.binding);
        label.event_reads.extend(reads);
        label.trigger_source = self.bearer.as_ref().and_then(|object| {
            let (object, gone) = object.project(txn, viewer)?;
            Some(TriggerSourceRef {
                object: object.into(),
                gone,
            })
        });
    }
}

/// CR 400.7: the object a card became is told by the move that made it; a
/// group's by the move all its members made.
fn told(role: EventObjectRole, witness: &TriggerEventWitness) -> EventObjectRole {
    if role != EventObjectRole::ZoneChangeSuccessor {
        return role;
    }
    match witness {
        TriggerEventWitness::Grouped { members, .. } => {
            let mut moves = members.iter().map(|member| told(role, &member.witness));
            let first = moves.next().unwrap_or(role);
            if moves.all(|next| next == first) {
                first
            } else {
                role
            }
        }
        witness if witness.dies() => EventObjectRole::Died,
        witness if witness.enters() => EventObjectRole::Entered,
        witness if witness.leaves() => EventObjectRole::LeftBattlefield,
        _ => role,
    }
}

fn amount_objects(witness: &TriggerEventWitness, objects: &mut BTreeSet<ObjectId>) {
    match witness {
        TriggerEventWitness::DamageDealt { damage, .. } => {
            if let DamageRecipient::Permanent { object } = damage.recipient {
                objects.insert(object);
            }
        }
        TriggerEventWitness::CounterChanged { holder, .. }
        | TriggerEventWitness::PermanentDamaged {
            recipient: holder, ..
        } => {
            objects.insert(holder.object);
        }
        TriggerEventWitness::Grouped { members, .. } => {
            for member in members {
                amount_objects(&member.witness, objects);
            }
        }
        // A life gain and damage to a player are public whether or not
        // a subsequent life-total change is allowed (CR 120.3a, 119.8).
        _ => {}
    }
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn fill_trigger_order_reads(&mut self) {
        fill_trigger_order_reads(self)
    }

    #[inline]
    pub(in crate::engine) fn trigger_option_label(
        &self,
        viewer: PlayerId,
        trigger: &PendingTrigger,
    ) -> CandidateLabel {
        trigger_option_label(self, viewer, trigger)
    }
}

fn fill_trigger_order_reads(txn: &mut RulesTxn) {
    let updates: Vec<_> = txn
        .state
        .rules
        .pending_triggers
        .iter()
        .enumerate()
        .filter(|(_, trigger)| !trigger.order_reads.is_empty())
        .filter_map(|(i, trigger)| {
            let mut reads = trigger.order_reads.clone();
            for viewer in (0..4).map(PlayerId) {
                // The meaning of an offered index stays fixed until the
                // decision is answered. Joining a saved handle is display.
                if txn.trigger_handle(viewer, trigger.id).is_none() {
                    reads.fill(txn, viewer);
                }
            }
            (reads != trigger.order_reads).then_some((i, reads))
        })
        .collect();
    for (i, reads) in updates {
        txn.rules_mut().pending_triggers[i].order_reads = reads;
    }
}

fn trigger_option_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    trigger: &PendingTrigger,
) -> CandidateLabel {
    let mut label = txn.trigger_order_source_label(viewer, trigger);
    (trigger.order_reads).project(txn, viewer, trigger, &mut label);
    label
}
