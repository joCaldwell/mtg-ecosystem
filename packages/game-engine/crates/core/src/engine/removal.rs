//! Finite permanent removal. Pinned CR 115, 202.3a, 406.1–3, 601.2c/h,
//! 602.2b, 603.3d/5, 608.2b/c/h, 701.6a/8a-b/13a/19c, 704.5d/m/n,
//! 903.9a and 903.10a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

// See docs/game-engine-architecture.md#runtime-invariants.
// Historical derivations remain linked from docs/game-engine-evidence.md.

/// Current facts refresh while the exact target remains in its expected public
/// zone, then survive as its last appearance. A successor never supplies them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetFacts {
    controller: PlayerId,
    power: Option<Quantity>,
    mana_value: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    toughness: Option<Quantity>,
    /// CR 122.1, 608.2h: the exact target incarnation's counters.
    #[serde(default, skip_serializing_if = "tokens::quantity_is_zero")]
    plus_one_counters: Quantity,
    #[serde(default, skip_serializing_if = "tokens::quantity_is_zero")]
    loyalty_counters: Quantity,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    counters: Vec<state::CounterStack>,
    /// CR 608.2h: the exact object target as last captured, which a
    /// resolving condition reads once the target has left. A stack target
    /// has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    object: Option<Box<ObjectBefore>>,
}
impl TargetFacts {
    pub(in crate::engine) fn object(&self) -> Option<&ObjectBefore> {
        self.object.as_deref()
    }

    pub(in crate::engine) fn controller(&self) -> PlayerId {
        self.controller
    }

    pub(in crate::engine) fn mana_value(&self) -> &Quantity {
        &self.mana_value
    }

    pub(in crate::engine) fn toughness(&self) -> Option<&Quantity> {
        self.toughness.as_ref()
    }

    pub(in crate::engine) fn power(&self) -> Option<&Quantity> {
        self.power.as_ref()
    }

    pub(in crate::engine) fn counter_balance(
        &self,
        kind: Option<&mtg_contracts::kir::CounterKind>,
    ) -> Quantity {
        crate::query::counter_balance(
            kind,
            &self.plus_one_counters,
            &self.loyalty_counters,
            self.counters
                .iter()
                .map(|stack| (&stack.kind, &stack.count)),
        )
    }
}
/// CR 601.2c, 603.3d, 608.2b: what a target's description reads beyond its
/// source: the targeting spell or ability once it is on the stack (its
/// event and the source's last known facts) and the player a per-player
/// pick was made for.
#[derive(Clone, Copy, Default)]
pub(crate) struct TargetBinding<'a> {
    pub(crate) entry: Option<&'a StackInstance>,
    pub(crate) pick: Option<PlayerId>,
}

impl<'a> TargetBinding<'a> {
    pub(crate) fn entry(entry: Option<&'a StackInstance>) -> Self {
        Self { entry, pick: None }
    }

    /// The triggered ability's frozen event.
    pub(crate) fn event(&self) -> Option<&'a triggers::EventBinding> {
        self.entry?.kind.event_binding().ok()
    }
}

impl RulesTxn {
    #[inline]
    fn tracks_stack_target_facts(domain: &TargetDomain) -> bool {
        tracks_stack_target_facts(domain)
    }

    #[inline]
    fn tracks_target_slot(domain: &TargetDomain) -> bool {
        tracks_target_slot(domain)
    }

    #[inline]
    fn tracks_target_facts(program: &SpellProgram) -> bool {
        tracks_target_facts(program)
    }

    /// CR608.2h: read current information when an effect applies, retaining the
    /// last expected-zone appearance before a move/departure. Refresh on every
    /// atomic step, including concessions between instructions. This never
    /// repeats the resolution-start target legality check (CR608.2b).
    #[inline]
    pub(super) fn refresh_removal_target_facts(&mut self) -> Result<(), String> {
        refresh_removal_target_facts(self)
    }

    /// CR 109.2, 201.5, 601.2c, 608.2b: a battlefield target's criteria for
    /// `controller`. "Another" (`IsNot` the source) excludes `source`, the
    /// targeting object's own identity.
    #[inline]
    pub(crate) fn permanent_target_legal(
        &self,
        object: ObjectId,
        controller: PlayerId,
        source: Option<ObjectId>,
        spec: &TargetSpec,
        binding: TargetBinding<'_>,
    ) -> Result<bool, String> {
        permanent_target_legal(self, object, controller, source, spec, binding)
    }

    /// CR 115.1, 303.4a/c, 601.2c, 608.2b: whether `object` meets the
    /// battlefield domain and criteria of `spec` for `controller` ("you"),
    /// apart from targetability. A target and an Aura's enchant restriction
    /// read the same criteria. `binding` holds the players a bound
    /// controller term reads (CR 601.2c, 603.3d, 608.2b).
    #[inline]
    pub(crate) fn permanent_spec_matches(
        &self,
        object: ObjectId,
        controller: PlayerId,
        source: Option<ObjectId>,
        spec: &TargetSpec,
        binding: TargetBinding<'_>,
    ) -> Result<crate::query::Tri, String> {
        permanent_spec_matches(self, object, controller, source, spec, binding)
    }

    #[inline]
    pub(crate) fn eligible_stack_targets_for(
        &self,
        spec: &TargetSpec,
        controller: PlayerId,
        exclude: Option<StackId>,
    ) -> Vec<StackId> {
        eligible_stack_targets_for(self, spec, controller, exclude)
    }

    /// CR 115.1, 601.2c, 605.3b, 608.2b: only complete on-stack
    /// invocations satisfy a stack domain. Spell predicates do not read abilities.
    #[inline]
    pub(super) fn stack_target_legal(
        &self,
        entry: &StackInstance,
        chooser: PlayerId,
        domain: &TargetDomain,
    ) -> bool {
        stack_target_legal(self, entry, chooser, domain)
    }

    #[inline]
    pub(super) fn capture_target_facts(
        &self,
        entry: &StackInstance,
        legal: &[bool],
    ) -> Result<Vec<Option<TargetFacts>>, String> {
        capture_target_facts(self, entry, legal)
    }

    #[inline]
    pub(super) fn validate_target_facts(&self, frame: &Resolving) -> Result<(), String> {
        validate_target_facts(self, frame)
    }
}

fn tracks_stack_target_facts(domain: &TargetDomain) -> bool {
    matches!(domain, TargetDomain::Stack { .. })
}
fn tracks_target_slot(domain: &TargetDomain) -> bool {
    domain.records_controller()
        || matches!(
            domain,
            TargetDomain::GraveyardCard { .. }
                | TargetDomain::OwnGraveyardCard
                | TargetDomain::OwnGraveyardCreatureCard
        )
}
fn tracks_target_facts(program: &SpellProgram) -> bool {
    program
        .targets
        .iter()
        .any(|spec| RulesTxn::tracks_target_slot(&spec.domain))
}
fn target_information_frame_ref<'a>(
    mut frame: &'a Frame,
    mut frames: &'a [Frame],
) -> Option<&'a Resolving> {
    loop {
        let resume = match frame {
            Frame::Stabilize { resume, .. }
            | Frame::LegendRule { resume, .. }
            | Frame::CommanderReturn {
                continuation:
                    CommanderContinuation::StateBased { resume }
                    | CommanderContinuation::StateBasedBatch { resume, .. },
                ..
            } => *resume,
            Frame::ReplacementOrder { order } => order.resume,
            _ => break,
        };
        let (rest, top) = frames.split_at(resume.0);
        frame = &top[0];
        frames = rest;
    }

    if matches!(frame, Frame::Kernel { .. })
        || matches!(frame, Frame::SettleBatch { batch } if matches!(batch.completion, BatchCompletion::Evaluated { .. }))
        || matches!(frame, Frame::CounterPlacement { transaction } if transaction.kernel.is_some())
    {
        return match frames.first() {
            Some(Frame::Resolve { frame }) => Some(frame),
            _ => None,
        };
    }

    match frame {
        Frame::Resolve { frame } | Frame::ResolutionChoice { frame, .. } => Some(frame),
        Frame::SettleBatch { batch } => match &batch.completion {
            BatchCompletion::Instruction { frame, .. } => Some(frame),
            BatchCompletion::Fight { frame } => Some(frame),
            _ => None,
        },
        Frame::CounterPlacement { transaction } => Some(&transaction.frame),
        _ => None,
    }
}
fn target_information_frame<'a>(
    mut frame: &'a mut Frame,
    mut frames: &'a mut [Frame],
) -> Option<&'a mut Resolving> {
    loop {
        let resume = match frame {
            Frame::Stabilize { resume, .. }
            | Frame::LegendRule { resume, .. }
            | Frame::CommanderReturn {
                continuation:
                    CommanderContinuation::StateBased { resume }
                    | CommanderContinuation::StateBasedBatch { resume, .. },
                ..
            } => *resume,
            Frame::ReplacementOrder { order } => order.resume,
            _ => break,
        };
        let (rest, top) = frames.split_at_mut(resume.0);
        frame = &mut top[0];
        frames = rest;
    }

    if matches!(frame, Frame::Kernel { .. })
        || matches!(frame, Frame::SettleBatch { batch } if matches!(batch.completion, BatchCompletion::Evaluated { .. }))
        || matches!(frame, Frame::CounterPlacement { transaction } if transaction.kernel.is_some())
    {
        return match frames.first_mut() {
            Some(Frame::Resolve { frame }) => Some(frame),
            _ => None,
        };
    }

    match frame {
        Frame::Resolve { frame } | Frame::ResolutionChoice { frame, .. } => Some(frame),
        Frame::SettleBatch { batch } => batch.completion.frame_mut(),
        Frame::CounterPlacement { transaction } => Some(&mut transaction.frame),
        _ => None,
    }
}
fn refresh_removal_target_facts(txn: &mut RulesTxn) -> Result<(), String> {
    let held = (txn.state.rules.levels().enumerate())
        .filter_map(|(level, (frame, frames))| {
            Some((level, target_information_frame_ref(frame, frames)?))
        })
        .filter(|(_, frame)| !frame.target_facts.is_empty())
        .map(|(level, frame)| (level, frame.stack_id, frame.legal_targets.clone()))
        .collect::<Vec<_>>();
    for (level, id, legal) in held {
        refresh_target_facts(txn, level, id, &legal)?;
    }
    Ok(())
}
fn refresh_target_facts(
    txn: &mut RulesTxn,
    level: usize,
    id: StackId,
    legal: &[bool],
) -> Result<(), String> {
    let entry = txn.entry(id)?;
    let current = txn
        .program_for(entry)?
        .targets
        .iter()
        .enumerate()
        .map(|(slot, spec)| {
            legal.get(slot) == Some(&true)
                && if RulesTxn::tracks_stack_target_facts(&spec.domain) {
                    txn.bound_stack_target(entry, slot)
                        .is_some_and(|id| txn.state.rules.stack.iter().any(|entry| entry.id == *id))
                } else {
                    txn.bound_object_target(entry, slot).is_some_and(|id| {
                        txn.current(*id)
                            .is_ok_and(|object| object.present_on_battlefield())
                    })
                }
        })
        .collect::<Vec<_>>();
    let fresh = txn.capture_target_facts(entry, &current)?;
    let (frame, frames) =
        (txn.rules_mut().level_mut(level)).ok_or("missing target information level")?;
    let frame =
        target_information_frame(frame, frames).ok_or("missing target information frame")?;
    for (slot, fact) in fresh.into_iter().enumerate() {
        if fact.is_some() {
            *frame
                .target_facts
                .get_mut(slot)
                .ok_or("missing target information slot")? = fact;
        }
    }
    Ok(())
}
fn permanent_target_legal(
    txn: &RulesTxn,
    object: ObjectId,
    controller: PlayerId,
    source: Option<ObjectId>,
    spec: &TargetSpec,
    binding: TargetBinding<'_>,
) -> Result<bool, String> {
    Ok(txn.targetable_by(object, controller)?
        && txn
            .permanent_spec_matches(object, controller, source, spec, binding)?
            .is_yes())
}
fn permanent_spec_matches(
    txn: &RulesTxn,
    object: ObjectId,
    controller: PlayerId,
    source: Option<ObjectId>,
    spec: &TargetSpec,
    binding: TargetBinding<'_>,
) -> Result<crate::query::Tri, String> {
    use crate::query::Tri;
    let (Some(filter), Ok(current)) = (&spec.filter, txn.current(object)) else {
        return Ok(Tri::No);
    };
    if spec.domain == TargetDomain::ControlledBattlefieldPermanent
        && current.controller != controller
    {
        return Ok(Tri::No);
    }
    crate::query::matches_permanent_filter_with_source(
        &txn.object_facts(current),
        controller,
        filter,
        Some(source == Some(object)),
        |atom| match atom {
            mtg_contracts::kir::Atom::History { query, cmp, value } => {
                let observed = txn.read_history(
                    query,
                    history_query::HistoryContext {
                        candidate: Some(object),
                        source,
                        ..history_query::HistoryContext::for_controller(controller)
                    },
                )?;
                Ok(Some(condition::compare(&observed, *cmp, value).into()))
            }
            // CR 702.140a: the same owner as the spell.
            mtg_contracts::kir::Atom::OwnedBy {
                player:
                    mtg_contracts::kir::PlayerExpr::OwnerOf {
                        object: mtg_contracts::kir::Ref::Source,
                    },
            } => {
                let source = source.ok_or("a target owner without its source")?;
                let owner = |id: ObjectId| txn.state.rules.cards.get(&id.card).map(|c| c.owner);
                Ok(Some((owner(object) == owner(source)).into()))
            }
            // CR 301.5, 303.4: "other than enchanted creature".
            mtg_contracts::kir::Atom::IsNot {
                object: mtg_contracts::kir::Ref::AttachedTo,
            } => {
                let host = match (binding.entry, source) {
                    (Some(entry), _) => txn.source_host(entry)?,
                    (None, Some(source)) => {
                        let source = txn.current_source_facts(source)?;
                        source.attached_to.and_then(AttachmentHost::object)
                    }
                    (None, None) => None,
                };
                Ok(Some((host != Some(object)).into()))
            }
            // CR 603.3d, 608.2b: the object the trigger's event named.
            mtg_contracts::kir::Atom::IsNot {
                object: mtg_contracts::kir::Ref::EventObject { role },
            } => {
                let named = (binding.event())
                    .and_then(|event| event.named_object(*role))
                    .ok_or_else(|| format!("excluded {role:?} outside its trigger"))?;
                Ok(Some((named != object).into()))
            }
            // CR 603.3d, 608.2b: the player the trigger bound, frozen with it.
            mtg_contracts::kir::Atom::ControlledBy {
                player:
                    mtg_contracts::kir::PlayerExpr::Is {
                        who: mtg_contracts::kir::Ref::EventPlayer { role },
                    },
            } => {
                let player = binding
                    .event()
                    .and_then(|event| event.role_player(*role))
                    .ok_or_else(|| format!("target controller {role:?} outside its trigger"))?;
                Ok(Some((current.controller == player).into()))
            }
            // CR 601.2c, 608.2b, 800.4a: the player a per-player pick was
            // made for, while that player is in the game.
            mtg_contracts::kir::Atom::ControlledBy {
                player:
                    mtg_contracts::kir::PlayerExpr::Is {
                        who: mtg_contracts::kir::Ref::PickPlayer,
                    },
            } => {
                let player = binding
                    .pick
                    .ok_or("pick player outside a per-player pick")?;
                Ok(Some(
                    (current.controller == player && txn.is_live(player)).into(),
                ))
            }
            _ => Ok(None),
        },
    )
}
fn eligible_stack_targets_for(
    txn: &RulesTxn,
    spec: &TargetSpec,
    controller: PlayerId,
    exclude: Option<StackId>,
) -> Vec<StackId> {
    txn.state
        .rules
        .stack
        .iter()
        .filter(|entry| {
            Some(entry.id) != exclude && txn.stack_target_legal(entry, controller, &spec.domain)
        })
        .map(|entry| entry.id)
        .collect()
}
fn stack_target_legal(
    txn: &RulesTxn,
    entry: &StackInstance,
    chooser: PlayerId,
    domain: &TargetDomain,
) -> bool {
    let (classes, predicate, target_count) = match domain {
        TargetDomain::Stack {
            classes,
            predicate,
            target_count,
        } => (classes.as_slice(), predicate.as_ref(), *target_count),
        TargetDomain::StackOrBattlefield => {
            (&[mtg_contracts::StackTargetClass::Spell][..], None, None)
        }
        _ => return false,
    };
    txn.stack_entry_complete(entry)
        && target_count.is_none_or(|count| txn.bound_target_count(entry) == count as usize)
        && (entry.kind.target_class()).is_some_and(|class| classes.contains(&class))
        && predicate.is_none_or(|predicate| {
            if !entry.kind.is_spell() {
                return crate::query::stack_object_matches_predicate(
                    None,
                    entry.controller,
                    chooser,
                    predicate,
                );
            }
            txn.targeting_characteristics(entry).is_ok_and(|spell| {
                txn.stack_mana_value(entry).is_ok_and(|mana_value| {
                    crate::query::stack_object_matches_predicate(
                        Some((&spell, &mana_value)),
                        entry.controller,
                        chooser,
                        predicate,
                    )
                })
            })
        })
}
fn capture_target_facts(
    txn: &RulesTxn,
    entry: &StackInstance,
    legal: &[bool],
) -> Result<Vec<Option<TargetFacts>>, String> {
    let p = txn.program_for(entry)?;
    if !RulesTxn::tracks_target_facts(p) {
        return Ok(vec![]);
    }
    p.targets
        .iter()
        .enumerate()
        .map(|(slot, t)| {
            if legal.get(slot) != Some(&true) || !RulesTxn::tracks_target_slot(&t.domain) {
                return Ok(None);
            }
            if RulesTxn::tracks_stack_target_facts(&t.domain) {
                let e = txn
                    .state
                    .rules
                    .stack
                    .iter()
                    .find(|e| Some(&e.id) == txn.bound_stack_target(entry, slot))
                    .ok_or("missing LKI stack target")?;
                // CR 604.3, 613.4a: a creature spell's CDA defines its
                // power on the stack. An ability supplies its controller.
                let (power, mana_value) = if e.kind.is_spell() {
                    let mut c = txn.targeting_characteristics(e)?.into_owned();
                    txn.characteristic_power_toughness(e.source_id()?, &mut c)?;
                    (c.power, txn.stack_mana_value(e)?)
                } else {
                    (None, Quantity::zero())
                };
                Ok(Some(TargetFacts {
                    controller: e.controller,
                    power,
                    mana_value,
                    toughness: None,
                    plus_one_counters: Quantity::zero(),
                    loyalty_counters: Quantity::zero(),
                    counters: vec![],
                    object: None,
                }))
            } else {
                let object = *txn
                    .bound_object_target(entry, slot)
                    .ok_or("missing LKI permanent target")?;
                let before = txn.object_before(object)?;
                let c = &before.characteristics;
                Ok(Some(TargetFacts {
                    controller: before.controller,
                    mana_value: c.printed_mana_value(),
                    power: c.power.clone(),
                    toughness: c.toughness.clone(),
                    plus_one_counters: before.plus_one_counters.clone(),
                    loyalty_counters: before.loyalty_counters.clone(),
                    counters: before.counters.clone(),
                    object: Some(Box::new(before)),
                }))
            }
        })
        .collect()
}
fn validate_target_facts(txn: &RulesTxn, frame: &Resolving) -> Result<(), String> {
    let entry = txn.entry(frame.stack_id)?;
    let program = txn.program_for(entry)?;
    let expected = RulesTxn::tracks_target_facts(program);
    if (!expected && !frame.target_facts.is_empty())
        || (expected
            && (frame.target_facts.len() != program.targets.len()
                || frame.target_facts.iter().enumerate().any(|(slot, fact)| {
                    let legal = frame.legal_targets.get(slot) == Some(&true)
                        && RulesTxn::tracks_target_slot(&program.targets[slot].domain);
                    fact.is_some() != legal
                        || fact.as_ref().is_some_and(|f| {
                            f.object.is_some()
                                == RulesTxn::tracks_stack_target_facts(
                                    &program.targets[slot].domain,
                                )
                                || f.controller.0 >= 4
                                || f.mana_value.is_negative()
                                || f.plus_one_counters.is_negative()
                                || f.loyalty_counters.is_negative()
                                || !tokens::counter_kinds_admitted(&f.counters)
                                || !tokens::counter_stacks_valid(&f.counters)
                        })
                })))
    {
        return Err("snapshot removal target facts invariant".into());
    }
    Ok(())
}
