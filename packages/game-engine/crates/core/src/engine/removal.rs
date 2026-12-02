//! Finite permanent removal. Pinned CR 115, 202.3a, 406.1–3, 601.2c/h,
//! 602.2b, 603.3d/5, 608.2b/c/h, 701.6a/8a-b/13a/19c, 704.5d/m/n,
//! 903.9a and 903.10a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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
impl RulesTxn {
    fn tracks_stack_target_facts(domain: &TargetDomain) -> bool {
        domain.stack_allows(mtg_contracts::StackTargetClass::Spell)
    }

    fn tracks_target_slot(domain: &TargetDomain) -> bool {
        Self::tracks_stack_target_facts(domain)
            || matches!(
                domain,
                TargetDomain::BattlefieldPermanent
                    | TargetDomain::ControlledBattlefieldPermanent
                    | TargetDomain::BattlefieldCreature
                    | TargetDomain::ControlledBattlefieldCreature
                    | TargetDomain::BlockingBattlefieldCreature
                    | TargetDomain::CreatureOrPlaneswalker
                    | TargetDomain::GraveyardCard { .. }
                    | TargetDomain::OwnGraveyardCard
                    | TargetDomain::OwnGraveyardCreatureCard
            )
    }

    fn tracks_target_facts(program: &SpellProgram) -> bool {
        program
            .targets
            .iter()
            .any(|spec| Self::tracks_target_slot(&spec.domain))
    }

    fn target_information_frame(&mut self) -> Option<&mut Resolving> {
        let rules = self.rules_mut();
        let mut frame = &mut rules.frame;
        let mut frames = rules.frames.as_mut_slice();
        while let Frame::Stabilize { resume, .. }
        | Frame::LegendRule { resume, .. }
        | Frame::CommanderReturn {
            continuation:
                CommanderContinuation::StateBased { resume }
                | CommanderContinuation::StateBasedBatch { resume, .. },
            ..
        } = frame
        {
            let (rest, top) = frames.split_at_mut(resume.0);
            frame = &mut top[0];
            frames = rest;
        }

        if matches!(
            frame,
            Frame::Kernel { .. }
                | Frame::CommanderReturn {
                    continuation: CommanderContinuation::ResolutionDraw { .. },
                    ..
                }
        ) || matches!(frame, Frame::SettleBatch { batch } if matches!(batch.completion, BatchCompletion::Evaluated { .. }))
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
            Frame::CommanderReturn { continuation, .. } => match continuation {
                CommanderContinuation::BoardReturn { frame, .. }
                | CommanderContinuation::SpellMove { frame, .. } => Some(frame),
                CommanderContinuation::StateBased { .. }
                | CommanderContinuation::StateBasedBatch { .. } => None,

                CommanderContinuation::Draw { .. }
                | CommanderContinuation::ResolutionDraw { .. } => None,
            },
            _ => None,
        }
    }
    /// CR608.2h: read current information when an effect applies, retaining the
    /// last expected-zone appearance before a move/departure. Refresh on every
    /// atomic step, including concessions between instructions. This never
    /// repeats the resolution-start target legality check (CR608.2b).
    pub(super) fn refresh_removal_target_facts(&mut self) -> Result<(), String> {
        let (id, legal) = match self.target_information_frame() {
            Some(frame) if !frame.target_facts.is_empty() => {
                (frame.stack_id, frame.legal_targets.clone())
            }
            _ => return Ok(()),
        };
        let entry = self.entry(id)?;
        let current = self
            .program_for(entry)?
            .targets
            .iter()
            .enumerate()
            .map(|(slot, spec)| {
                legal.get(slot) == Some(&true)
                    && if Self::tracks_stack_target_facts(&spec.domain) {
                        self.bound_stack_target(entry, slot).is_some_and(|id| {
                            self.state.rules.stack.iter().any(|entry| entry.id == *id)
                        })
                    } else {
                        self.bound_object_target(entry, slot).is_some_and(|id| {
                            self.current(*id)
                                .is_ok_and(|object| object.present_on_battlefield())
                        })
                    }
            })
            .collect::<Vec<_>>();
        let fresh = self.capture_target_facts(entry, &current)?;
        let frame = self
            .target_information_frame()
            .ok_or("missing target information frame")?;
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
    /// CR 109.2, 201.5, 601.2c, 608.2b: a battlefield target's criteria for
    /// `controller`. "Another" (`IsNot` the source) excludes `source`, the
    /// targeting object's own identity; `source_power` is its power, current
    /// or last known (CR 702.134a).
    pub(crate) fn permanent_target_legal(
        &self,
        object: ObjectId,
        controller: PlayerId,
        source: Option<ObjectId>,
        source_power: Option<&Quantity>,
        spec: &TargetSpec,
    ) -> Result<bool, String> {
        if !self.targetable_by(object, controller)? {
            return Ok(false);
        }
        let (Some(filter), Ok(current)) = (&spec.filter, self.current(object)) else {
            return Ok(false);
        };
        if spec.domain == TargetDomain::ControlledBattlefieldPermanent
            && current.controller != controller
        {
            return Ok(false);
        }
        Ok(crate::query::matches_permanent_filter_with_source(
            &self.object_facts(current),
            controller,
            filter,
            Some(crate::query::TargetSource {
                is_source: source == Some(object),
                power: source_power,
            }),
            |query, cmp, value| {
                let observed = self.read_history(
                    query,
                    history_query::HistoryContext {
                        candidate: Some(object),
                        source,
                        ..history_query::HistoryContext::for_controller(controller)
                    },
                )?;
                Ok::<_, String>(condition::compare(&observed, cmp, value).into())
            },
        )?
        .is_yes())
    }

    pub(crate) fn eligible_stack_targets_for(
        &self,
        spec: &TargetSpec,
        controller: PlayerId,
        exclude: Option<StackId>,
    ) -> Vec<StackId> {
        self.state
            .rules
            .stack
            .iter()
            .filter(|entry| {
                Some(entry.id) != exclude
                    && self.stack_target_legal(entry, controller, &spec.domain)
            })
            .map(|entry| entry.id)
            .collect()
    }

    /// CR 115.1, 601.2c, 605.3b, 608.2b: only complete on-stack
    /// invocations satisfy a stack domain. Spell predicates do not read abilities.
    pub(super) fn stack_target_legal(
        &self,
        entry: &StackInstance,
        chooser: PlayerId,
        domain: &TargetDomain,
    ) -> bool {
        let TargetDomain::Stack { classes, predicate } = domain else {
            return false;
        };
        self.stack_entry_complete(entry)
            && classes.contains(&entry.kind.target_class())
            && (!entry.kind.is_spell()
                || predicate.as_ref().is_none_or(|predicate| {
                    self.targeting_characteristics(entry).is_ok_and(|spell| {
                        self.stack_mana_value(entry).is_ok_and(|mana_value| {
                            crate::query::spell_matches_predicate(
                                &spell,
                                &mana_value,
                                entry.controller,
                                chooser,
                                predicate,
                            )
                        })
                    })
                }))
    }

    pub(super) fn capture_target_facts(
        &self,
        entry: &StackInstance,
        legal: &[bool],
    ) -> Result<Vec<Option<TargetFacts>>, String> {
        let p = self.program_for(entry)?;
        if !Self::tracks_target_facts(p) {
            return Ok(vec![]);
        }
        p.targets
            .iter()
            .enumerate()
            .map(|(slot, t)| {
                if legal.get(slot) != Some(&true) || !Self::tracks_target_slot(&t.domain) {
                    return Ok(None);
                }
                if Self::tracks_stack_target_facts(&t.domain) {
                    let e = self
                        .state
                        .rules
                        .stack
                        .iter()
                        .find(|e| Some(&e.id) == self.bound_stack_target(entry, slot))
                        .ok_or("missing LKI stack target")?;
                    // CR 604.3, 613.4a: a creature spell's CDA defines its
                    // power on the stack. An ability supplies its controller.
                    let (power, mana_value) = if e.kind.is_spell() {
                        let mut c = self.targeting_characteristics(e)?.into_owned();
                        self.characteristic_power_toughness(e.source_id()?, &mut c)?;
                        (c.power, self.stack_mana_value(e)?)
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
                    let object = *self
                        .bound_object_target(entry, slot)
                        .ok_or("missing LKI permanent target")?;
                    let before = self.object_before(object)?;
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
    pub(super) fn validate_target_facts(&self, frame: &Resolving) -> Result<(), String> {
        let entry = self.entry(frame.stack_id)?;
        let program = self.program_for(entry)?;
        let expected = Self::tracks_target_facts(program);
        if (!expected && !frame.target_facts.is_empty())
            || (expected
                && (frame.target_facts.len() != program.targets.len()
                    || frame.target_facts.iter().enumerate().any(|(slot, fact)| {
                        let legal = frame.legal_targets.get(slot) == Some(&true)
                            && Self::tracks_target_slot(&program.targets[slot].domain);
                        fact.is_some() != legal
                            || fact.as_ref().is_some_and(|f| {
                                f.object.is_some()
                                    == Self::tracks_stack_target_facts(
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
}
