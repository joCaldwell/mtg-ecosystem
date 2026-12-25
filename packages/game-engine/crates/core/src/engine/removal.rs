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
    /// CR 608.2h: the exact object or spell as last captured, which a
    /// resolving condition reads once the target has left. An ability has
    /// none.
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
impl RulesTxn {
    /// CR608.2h: read current information when an effect applies, retaining the
    /// last expected-zone appearance before a move/departure. Refresh on every
    /// atomic step, including concessions between instructions. This never
    /// repeats the resolution-start target legality check (CR608.2b).
    #[inline]
    pub(super) fn refresh_removal_target_facts(&mut self) -> Result<(), String> {
        refresh_removal_target_facts(self)
    }

    #[inline]
    pub(super) fn capture_target_facts(
        &self,
        entry: &StackInstance,
        legal: &[Vec<bool>],
    ) -> Result<Vec<Vec<Option<TargetFacts>>>, String> {
        capture_target_facts(self, entry, legal)
    }

    #[inline]
    pub(super) fn validate_target_facts(&self, frame: &Resolving) -> Result<(), String> {
        validate_target_facts(self, frame)
    }
}

/// CR 608.2h: whether the group can name an object, whose facts are
/// remembered ("that player or that planeswalker's controller").
fn tracks_target_slot(spec: &TargetSpec) -> bool {
    !matches!(
        spec.route(),
        None | Some(mtg_contracts::TargetRoute::Player)
    )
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
    legal: &[Vec<bool>],
) -> Result<(), String> {
    let entry = txn.entry(id)?;
    let current: Vec<Vec<bool>> = (entry.targets.groups().iter().zip(legal))
        .map(|(group, legal)| {
            (group.iter().zip(legal))
                .map(|(pick, &legal)| {
                    legal
                        && match pick.target {
                            AnnouncedTarget::Player { .. } => false,
                            AnnouncedTarget::Object { object, .. } => (txn.current(object))
                                .is_ok_and(|object| object.present_on_battlefield()),
                            AnnouncedTarget::Stack { stack, .. } => {
                                txn.state.rules.stack.iter().any(|entry| entry.id == stack)
                            }
                        }
                })
                .collect()
        })
        .collect();
    let fresh = txn.capture_target_facts(entry, &current)?;
    let (frame, frames) =
        (txn.rules_mut().level_mut(level)).ok_or("missing target information level")?;
    let frame =
        target_information_frame(frame, frames).ok_or("missing target information frame")?;
    for (kept, fresh) in frame.target_facts.iter_mut().zip(fresh) {
        for (kept, fresh) in kept.iter_mut().zip(fresh) {
            if fresh.is_some() {
                *kept = fresh;
            }
        }
    }
    Ok(())
}
fn capture_target_facts(
    txn: &RulesTxn,
    entry: &StackInstance,
    legal: &[Vec<bool>],
) -> Result<Vec<Vec<Option<TargetFacts>>>, String> {
    let targets = &txn.program_for(entry)?.targets;
    if !(targets.iter()).any(tracks_target_slot) {
        return Ok(vec![]);
    }
    let groups = targets.iter().zip(entry.targets.groups()).zip(legal);
    groups
        .map(|((spec, group), legal)| {
            (group.iter().zip(legal))
                .map(|(pick, &legal)| {
                    if legal && tracks_target_slot(spec) {
                        pick_facts(txn, &pick.target)
                    } else {
                        Ok(None)
                    }
                })
                .collect()
        })
        .collect()
}
fn pick_facts(txn: &RulesTxn, target: &AnnouncedTarget) -> Result<Option<TargetFacts>, String> {
    match *target {
        AnnouncedTarget::Player { .. } => Ok(None),
        AnnouncedTarget::Stack { stack, .. } => {
            let e = (txn.state.rules.stack.iter())
                .find(|e| e.id == stack)
                .ok_or("missing LKI stack target")?;
            // CR 604.3, 613.4a: a creature spell's CDA defines its
            // power on the stack. An ability supplies its controller.
            let (power, mana_value, object) = if e.kind.is_spell() {
                let mut c = txn.targeting_characteristics(e)?.into_owned();
                txn.characteristic_power_toughness(e.source_id()?, &mut c)?;
                let mut spell = txn.object_before(e.source_id()?)?;
                spell.characteristics = c.clone();
                (c.power, txn.stack_mana_value(e)?, Some(Box::new(spell)))
            } else {
                (None, Quantity::zero(), None)
            };
            Ok(Some(TargetFacts {
                controller: e.controller,
                power,
                mana_value,
                toughness: None,
                plus_one_counters: Quantity::zero(),
                loyalty_counters: Quantity::zero(),
                counters: vec![],
                object,
            }))
        }
        AnnouncedTarget::Object { object, .. } => {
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
    }
}
fn validate_target_facts(txn: &RulesTxn, frame: &Resolving) -> Result<(), String> {
    let entry = txn.entry(frame.stack_id)?;
    let targets = &txn.program_for(entry)?.targets;
    if !(targets.iter()).any(tracks_target_slot) {
        return if frame.target_facts.is_empty() {
            Ok(())
        } else {
            Err("snapshot removal target facts invariant".into())
        };
    }
    let valid = |target: &AnnouncedTarget, facts: &TargetFacts| {
        (facts.object.is_some() || matches!(target, AnnouncedTarget::Stack { .. }))
            && txn.seating().has(facts.controller)
            && !facts.mana_value.is_negative()
            && !facts.plus_one_counters.is_negative()
            && !facts.loyalty_counters.is_negative()
            && tokens::counter_kinds_admitted(&facts.counters)
            && tokens::counter_stacks_valid(&facts.counters)
    };
    let shaped =
        (frame.target_facts.iter().map(Vec::len)).eq(entry.targets.groups().iter().map(Vec::len));
    let sound = (0..).zip(targets).all(|(slot, spec)| {
        (0..).zip(entry.targets.group(slot)).all(|(member, pick)| {
            let at = mtg_contracts::kir::TargetUse {
                slot,
                member: Some(member),
            };
            let tracked =
                tracks_target_slot(spec) && !matches!(pick.target, AnnouncedTarget::Player { .. });
            match frame.facts(at) {
                Some(facts) => tracked && frame.legal(at) && valid(&pick.target, facts),
                None => !(tracked && frame.legal(at)),
            }
        })
    });
    if !shaped || !sound {
        return Err("snapshot removal target facts invariant".into());
    }
    Ok(())
}
