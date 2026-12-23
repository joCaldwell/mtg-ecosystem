use super::*;

/// A condition reading the announced target its branch acts on, now.
pub(super) struct OwnRead {
    /// Whether an earlier instruction or step may have moved an object.
    pub(super) moved_before: bool,
    /// The target slot the condition reads now, if any.
    pub(super) read: std::cell::Cell<Option<u32>>,
}

impl Site<'_> {
    /// CR 608.2c: a resolving "if", lowered by the one condition lowerer
    /// ([`crate::compose::condition::lower`]) at this block's resolution site and
    /// admitted by the kernel checker's [`kir::CondSite::Resolution`].
    /// `result` is the instruction's earlier steps, where a printed count
    /// may read an earlier card result, and whether it does. `own` is an
    /// "instead" condition's, which may read its announced target now.
    /// `unmoved`: no earlier unit may have moved anything; `unless`: the
    /// site applies its body when the condition is false.
    pub(super) fn condition(
        &self,
        path: &str,
        printed: &ast::Condition,
        result: Option<(&[Node], &mut bool)>,
        own: Option<&OwnRead>,
        (source_moved, unmoved, unless): (bool, bool, bool),
    ) -> Result<Cond, Failure> {
        let used = std::cell::Cell::new(false);
        let now_read = std::cell::Cell::new(None::<u32>);
        let siblings = result.as_ref().map(|(siblings, _)| *siblings);
        let leaf = |at: &str, clause: &ast::Condition| {
            if let Some(read) =
                self.source_comparison(clause, source_moved || siblings.is_none())?
            {
                return Ok(Some(read));
            }
            self.leaf(at, path, clause, siblings, &used)
        };
        let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| match controller {
            Some(player) => self.controlled(player, filter),
            None if matches!(
                filter.zone.as_deref(),
                Some(ast::ZoneRef {
                    zone: ast::Zone::Graveyard,
                    ..
                })
            ) =>
            {
                let kir::Amount::Count { set } = crate::operands::lower_count_with(
                    filter,
                    self.context,
                    None,
                    crate::operands::lower_card_filter,
                )?
                else {
                    return reject("count_condition");
                };
                Ok(set)
            }
            None => reject("count_condition"),
        };
        let resolved = |at: &str| {
            self.resolution
                .control_player(self.index, self.typed, at, self.context)
        };
        // CR 608.2h: "it" is the announced object an earlier instruction may
        // have moved; "was" reads it as it last existed. A present-tense read
        // is taken only once an earlier step moved it to a hidden zone, where
        // nothing can find the new object (CR 400.7j); after a move to a
        // public zone it may name that object, which is E1 PR 2's.
        //
        // CR 608.2c: an "instead" condition is read before either branch,
        // so "that [object]" there is the announced target as it is now,
        // provided nothing earlier in this resolution may have moved it
        // (CR 400.7). `node` checks what the read may decide (CR 608.2b).
        let object = |at: &str, what: &ast::ObjectRef, previous: bool| -> Result<Ref, Failure> {
            if let Some(found) = self.mention_now(at, own, source_moved, unmoved && !previous)?
                && (!previous || matches!(found, Ref::EventObject { .. }))
            {
                if let Ref::Target { slot } = found {
                    now_read.set(Some(slot));
                }
                return Ok(found);
            }
            let named = match what {
                ast::ObjectRef::It(_) => true,
                ast::ObjectRef::That(_) => own.is_some(),
                _ => false,
            };
            if !named {
                return reject("condition:is_filter");
            }
            let slot = self
                .resolution
                .target_slot_at(self.index, at)?
                .ok_or_else(|| unsupported("compose.control", "unbound_previous_card"))?;
            if previous || siblings.is_some_and(|nodes| moved_to_hidden(nodes, slot)) {
                return Ok(Ref::Target { slot });
            }
            match own {
                None => reject("condition:object_now"),
                Some(own) if own.moved_before => reject("condition:object_moved"),
                // Each branch acts on one announced target only.
                Some(own) if own.read.get().is_some_and(|read| read != slot) => {
                    reject("condition:target_branch_scope")
                }
                Some(own) => {
                    own.read.set(Some(slot));
                    Ok(Ref::Target { slot })
                }
            }
        };
        let site = crate::compose::condition::Site {
            you: PlayerExpr::you(self.context),
            resolved: Some(&resolved),
            event_pattern: None,
            set: &set,
            // CR 107.3a, 608.2c: "if X is N or more" reads the announced X
            // the block account bound at the compared value.
            amount: &|at, value| match value {
                ast::Amount::X(_) => {
                    match crate::compose::turn_facts::reference(
                        self.resolution.block_refs(self.index)?,
                        at,
                    ) {
                        Some(ResolvedRef::AnnouncedX(_)) => Ok(kir::Amount::announced_x()),
                        _ => reject("condition:compare_x_binding"),
                    }
                }
                _ => reject("condition:compare"),
            },
            reject: &|what| unsupported("compose.control", format!("condition:{what}")),
            object: Some(&object),
            at: crate::compose::condition::ReadAt::Resolution,
            leaf: Some(&leaf),
            vars: self.vars,
        };
        let condition = crate::compose::condition::lower(&site, path, printed)?;
        // CR 608.2b: an illegal target reads false; under a negation,
        // printed or an "unless", that false would choose the branch.
        if let Some(slot) = now_read.get()
            && negates_target(&condition, slot, unless)
        {
            return reject("condition:negated_target_read");
        }
        if let Some((_, uses_result)) = result {
            *uses_result |= used.get();
        }
        Ok(condition)
    }

    /// CR 608.2h: the object a resolving condition's mention names, read as
    /// it is now. An announced target only while no
    /// earlier instruction may have moved anything (CR 400.7); the source's
    /// host and a trigger's event object through their 608.2h readers; the
    /// source only while it has not moved. `None` leaves the mention to the
    /// existing reads.
    fn mention_now(
        &self,
        at: &str,
        own: Option<&OwnRead>,
        source_moved: bool,
        unmoved: bool,
    ) -> Result<Option<Ref>, Failure> {
        let refs = self.resolution.block_refs(self.index)?;
        Ok(match crate::compose::turn_facts::reference(refs, at) {
            Some(ResolvedRef::Target(_)) if own.is_none() && unmoved => self
                .resolution
                .target_slot_at(self.index, at)?
                .map(|slot| Ref::Target { slot }),
            Some(ResolvedRef::AttachedTo(_)) if self.context != Context::Spell && unmoved => {
                Some(Ref::AttachedTo)
            }
            Some(ResolvedRef::EventObject(row)) => self.trigger.and_then(|trigger| {
                resolution::object_role(&row.role)
                    .filter(|&role| trigger.roles.supplies_object(role))
                    .map(|role| Ref::EventObject { role })
            }),
            Some(ResolvedRef::Source(_))
                if !source_moved
                    && self
                        .trigger
                        .is_some_and(|t| t.zone == mtg_contracts::FunctioningZone::Battlefield) =>
            {
                Some(Ref::Source)
            }
            _ => None,
        })
    }

    /// CR 113.7a, 122.1, 608.2c/h: read this ability's source's power or
    /// counters now, using retained facts after departure or phasing. A
    /// move by this effect could change the referent (CR 400.7).
    fn source_comparison(
        &self,
        clause: &ast::Condition,
        source_moved: bool,
    ) -> Result<Option<Cond>, Failure> {
        let own = |what: &ast::ObjectRef| match (self.context, self.trigger) {
            (Context::Triggered, Some(trigger)) => {
                crate::compose::condition::names_own_source(what, trigger.roles)
            }
            // An activated ability reads its source's counters alone.
            (Context::Activated, _) => {
                matches!(clause, ast::Condition::IsFilter(is)
                    if crate::compose::condition::counter_comparison(is).is_some())
                    && crate::references::names_source(what)
            }
            _ => false,
        };
        let power = |comparison: &ast::Comparison| -> Result<_, Failure> {
            let (cmp, n) = compare_fixed(comparison)?;
            // CR 107.1b: StatOf clamps negative values to zero, which
            // preserves comparison against a positive lower bound.
            if cmp != Cmp::AtLeast || n <= Quantity::zero() {
                return reject("condition:source_power");
            }
            Ok((
                kir::Amount::StatOf {
                    object: Ref::Source,
                    stat: kir::Stat::Power,
                },
                cmp,
                n,
            ))
        };
        let (left, cmp, value) = match clause {
            ast::Condition::IsFilter(is) if is.time.is_none() && own(&is.what) => {
                if let Some(constraint) = crate::compose::condition::counter_comparison(is) {
                    let (counter, cmp, value) =
                        crate::operands::lower_counter_comparison(constraint, "condition")
                            .map_err(|_| {
                                unsupported("compose.control", "condition:counter_comparison")
                            })?;
                    let Some(kind) = counter.filter(kir::CounterKind::admitted) else {
                        return reject("condition:counter_kind");
                    };
                    (
                        kir::Amount::CountersOn {
                            object: Ref::Source,
                            counter: Some(kind),
                        },
                        cmp,
                        value,
                    )
                } else if let Some([property]) = is.filter.properties.as_deref()
                    && property.property == ast::PropertyConstraintProperty::Power
                    && crate::operands::present_fields(&is.filter) == ["properties"]
                {
                    power(&property.comparison)?
                } else {
                    return Ok(None);
                }
            }
            ast::Condition::Compare(test)
                if let ast::Amount::Attribute(attribute) = test.value.as_ref()
                    && attribute.attribute == ast::PropertyConstraintProperty::Power
                    && own(&attribute.of) =>
            {
                power(&test.comparison)?
            }
            _ => return Ok(None),
        };
        if (self.trigger)
            .is_some_and(|trigger| trigger.zone != mtg_contracts::FunctioningZone::Battlefield)
        {
            return reject("condition:source_zone");
        }
        if source_moved {
            return reject("condition:source_moved");
        }
        Ok(Some(Cond::Compare {
            left,
            cmp,
            right: kir::Amount::fixed(value),
        }))
    }

    /// CR 400.7, 608.2h: the step of `nodes` whose result the present-tense
    /// "it" of the condition at `path` reads, if any. Four guards: the
    /// mention is bound to one object (the account's step result, or an
    /// announced target); the last step of `nodes` that may move an object
    /// is a performed exile of exactly that one object; the exile is face up
    /// (the kernel producer's result zone is exile; a face-down exile does
    /// not lower, `verb:exile:exiled_state`); and the site is this
    /// instruction's resolving condition, not a cast-time one.
    fn exiled_result(
        &self,
        path: &str,
        what: &ast::ObjectRef,
        nodes: &[Node],
    ) -> Result<Option<u32>, Failure> {
        if !matches!(what, ast::ObjectRef::It(_) | ast::ObjectRef::That(_)) {
            return Ok(None);
        }
        let at = format!("{path}/what");
        let slot = self.resolution.target_slot_at(self.index, &at)?;
        // A mention bound to a step's result must name an exile step's, and
        // that step must be the last printed one before this instruction, so
        // the last moving node below is that step's: the result of a reveal,
        // a choice or an earlier exile is not what a later exile moved.
        if slot.is_none()
            && !self
                .resolution
                .step_objects_at(self.index, &at)?
                .is_some_and(|step| {
                    self.exiles_at(step) && self.last_step_before(path).as_deref() == Some(step)
                })
        {
            return Ok(None);
        }
        let Some(last) = nodes.iter().rposition(|node| !keeps_objects(node)) else {
            return Ok(None);
        };
        let one = |amount: &kir::Amount| amount.as_fixed() == Some(&Quantity::from(1));
        let exiled = match kir::step_producer_verb(&nodes[last]) {
            Some((
                kir::Verb::ExileLibraryTop {
                    player: PlayerExpr::Is { .. },
                    amount,
                    until: None,
                },
                None,
            )) => slot.is_none() && one(amount),
            Some((
                kir::Verb::Move {
                    to: kir::Destination::Exile { .. },
                    what,
                },
                None,
            )) => match (slot, what) {
                (
                    Some(slot),
                    SetExpr::One {
                        object: Ref::Target { slot: exiled },
                    },
                ) => *exiled == slot,
                (Some(slot), SetExpr::Targets { slots }) => slots == &[slot],
                (None, SetExpr::One { .. }) => true,
                _ => false,
            },
            _ => false,
        };
        if !exiled {
            return Ok(None);
        }
        u32::try_from(last)
            .map(Some)
            .map_err(|_| invalid("compose.control", "step index overflow"))
    }

    /// Whether the printed instruction at `step` exiles what it names.
    fn exiles_at(&self, step: &str) -> bool {
        let mut exiles = false;
        self.typed.visit_nodes(|at, node| {
            if at == step
                && let ast::AbilityNode::Effect(effect) = node
            {
                exiles |= match effect {
                    ast::Effect::Exile(_) => true,
                    ast::Effect::MoveZone(effect) => effect.to.zone == ast::Zone::Exile,
                    _ => false,
                };
            }
        });
        exiles
    }

    /// The path of the last printed step of the instructions before the one
    /// whose condition is at `path` (`…/effects/<i>/condition`).
    fn last_step_before(&self, path: &str) -> Option<String> {
        let owner = path.strip_suffix("/condition")?;
        let (prefix, index) = owner.rsplit_once("/effects/")?;
        let index: usize = index.parse().ok()?;
        let mut last: Option<((usize, usize), String)> = None;
        self.typed.visit_nodes(|at, node| {
            let ast::AbilityNode::Effect(_) = node else {
                return;
            };
            let Some((instruction, step)) = at
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_prefix("/effects/"))
                .and_then(|rest| rest.split_once("/steps/"))
            else {
                return;
            };
            if let (Ok(instruction), Ok(step)) = (instruction.parse(), step.parse()) {
                let order = (instruction, step);
                if instruction < index && last.as_ref().is_none_or(|(seen, _)| order > *seen) {
                    last = Some((order, at.to_owned()));
                }
            }
        });
        last.map(|(_, at)| at)
    }

    /// The printed conditions only a resolving instruction reads, at any
    /// level of the condition printed at `top`.
    /// CR 118.12: "if [player] does / doesn't / can't" reads the decision
    /// the one earlier decision step of this instruction recorded
    /// (`block_account::decisions_linked` ties it to the preceding
    /// sentence), and only that step's own decider may be named. "Doesn't"
    /// is any other record: declined, or unable.
    pub(super) fn decision(
        &self,
        path: &str,
        top: &str,
        (who, outcome): (Option<&ast::PlayerRef>, ast::PlayerFilterPrecedingAction),
        siblings: Option<&[Node]>,
        uses_result: &std::cell::Cell<bool>,
    ) -> Result<Cond, Failure> {
        // CR 608.2d: "you may exile a card from your hand" is the one choice
        // of a card, so "if you do" asks whether that step exiled one.
        if let (None, ast::PlayerFilterPrecedingAction::Performed) = (who, outcome)
            && path == top
            && let Some((Node::Do(kir::Verb::Search { player, search }), before)) =
                siblings.and_then(<[Node]>::split_last)
            && search.optional
            && *player == PlayerExpr::you(self.context)
            && let Some(zone @ kir::ResultZone::Exile) = search.result_zone()
        {
            uses_result.set(true);
            return Ok(Cond::Compare {
                left: kir::Amount::Count {
                    set: SetExpr::LiveResult {
                        step: u32::try_from(before.len())
                            .map_err(|_| invalid("compose.control", "step index overflow"))?,
                        zone,
                        filter: Pred::default(),
                    },
                },
                cmp: Cmp::AtLeast,
                right: kir::Amount::fixed(1),
            });
        }
        let (step, conditional) = (path == top)
            .then(|| siblings.and_then(decision_step))
            .flatten()
            .ok_or_else(|| unsupported("compose.control", "decision_step"))?;
        // CR 118.12, 608.2c: a conditional step whose condition failed made
        // no decision, so only "if [player] does" reads through it: what
        // "doesn't" or "can't" means when nothing was offered is unsettled.
        if conditional && outcome != ast::PlayerFilterPrecedingAction::Performed {
            return reject("decision:conditional_step");
        }
        let decider = match who {
            Some(_) => self.player(&format!("{path}/who"))?,
            None => PlayerExpr::you(self.context),
        };
        if siblings.and_then(|nodes| decider_of(&nodes[step as usize])) != Some(&decider) {
            return reject("decision_player");
        }
        uses_result.set(true);
        use ast::PlayerFilterPrecedingAction as O;
        let is = |is| Cond::Decision { step, is };
        Ok(match outcome {
            O::Performed => is(kir::StepDecision::Accepted),
            O::NotPerformed => Cond::Not {
                condition: Box::new(is(kir::StepDecision::Accepted)),
            },
            O::Unable => is(kir::StepDecision::Unable),
        })
    }

    fn leaf(
        &self,
        path: &str,
        top: &str,
        condition: &ast::Condition,
        siblings: Option<&[Node]>,
        uses_result: &std::cell::Cell<bool>,
    ) -> Result<Option<Cond>, Failure> {
        use ast::Condition as C;
        if let Some(read) = decision_read(condition) {
            return self
                .decision(path, top, read, siblings, uses_result)
                .map(Some);
        }
        // CR 601.2, 702.33d: this spell's committed cast: its phase and the
        // mana spent on it.
        // CR 608.2c, 707.10. The Time Spiral Remastered release notes,
        // Return to Dust entry, confirm the cast phase controls resolution
        // and leaves the second announced target intact, including on copies.
        // https://media.wizards.com/2021/downloads/TSR_Release_Notes/EN_MTGTSR_FAQ_20210118.pdf#page=70
        if self.context == Context::Spell
            && let Some(check) =
                crate::compose::turn_facts::spell_cast(condition, kir::HistoryWindow::CommittedCast)
        {
            return Ok(Some(check.query.compare(check.cmp, check.value)));
        }
        if self.context == Context::Triggered
            && let ast::Ability::Triggered(ability) = self.typed
            && matches!(&*ability.trigger, ast::Trigger::Enters(_))
            && let refs = self.resolution.block_refs(self.index)?
            && let Some(query) = crate::compose::turn_facts::entry_paid(refs, path, condition)
        {
            return Ok(Some(query.compare(kir::Cmp::AtLeast, Quantity::from(1))));
        }
        let refs = self.resolution.block_refs(self.index)?;
        let cast = |at: &str, what: &ast::ObjectRef| match self.typed {
            ast::Ability::Triggered(ability) if self.context == Context::Triggered => {
                turn_facts::trigger_reads_cast(Some(&ability.trigger), refs, at).then_some(None)
            }
            _ if self.context != Context::Spell => None,
            _ if matches!(what, ast::ObjectRef::This(this) if this.noun == "spell")
                || crate::references::names_source(what) =>
            {
                Some(None)
            }
            _ => {
                let slot = self.resolution.target_slot_at(self.index, at).ok()??;
                Some(Some(Ref::Target { slot }))
            }
        };
        if let Some(read) = turn_facts::mana_spent(condition, path, &cast) {
            return read
                .map(Some)
                .map_err(|why| unsupported("compose.control", format!("condition:{why}")));
        }
        Ok(Some(match condition {
            // CR 608.2c, 701.20a, 701.20e: "if it's a [card filter]" of the
            // card an earlier inspection of this block looked at or revealed
            // reads that card while it stays where it was inspected. With no
            // card (an empty library) the condition is false.
            C::IsFilter(is)
                if path == top
                    && is.time.is_none()
                    && is.filter.cls == Some(ast::ObjectFilterCls::Card)
                    && let Some((var, _)) = crate::references::inspection(&is.what) =>
            {
                Cond::Exists {
                    set: SetExpr::Revealed {
                        var,
                        filter: if self.context == Context::Triggered {
                            crate::operands::lower_linked_card_filter(&is.filter)?
                        } else {
                            crate::operands::lower_card_filter(&is.filter)?
                        },
                        except: None,
                    },
                }
            }
            // CR 608.2h: "if it's a [card filter]" of the one object an
            // earlier step of this instruction exiled face up reads that
            // step's result: as it is in exile while it stays there, by its
            // recorded facts after it leaves. With no result (an empty
            // library) the condition is false. Only the whole condition:
            // a negation stays inside the filter ("nonland"), so "not" over
            // an empty result is never true.
            C::IsFilter(is)
                if path == top
                    && is.time.is_none()
                    && is.filter.cls == Some(ast::ObjectFilterCls::Card) =>
            {
                let Some(step) = siblings
                    .map(|nodes| self.exiled_result(path, &is.what, nodes))
                    .transpose()?
                    .flatten()
                else {
                    return Ok(None);
                };
                uses_result.set(true);
                Cond::Compare {
                    left: kir::Amount::Count {
                        set: SetExpr::Result {
                            step,
                            filter: crate::operands::lower_card_filter(&is.filter)?,
                            destination: Some(kir::ZoneExpr::Exile),
                        },
                    },
                    cmp: kir::Cmp::AtLeast,
                    right: kir::Amount::Fixed {
                        value: Quantity::from(1),
                    },
                }
            }
            // CR 608.2c: a printed count of an earlier card result reads
            // that step's objects.
            C::Count(count)
                if path == top
                    && siblings.is_some()
                    && matches!(
                        count.of.relation.as_deref(),
                        Some(ast::ObjectRelation::EventResult(_))
                    ) =>
            {
                let Some((family, filter)) =
                    crate::rules::card_result::card_result(&count.of, self.context)?
                else {
                    return reject("count_condition");
                };
                let producer =
                    crate::rules::card_result::producer(siblings.expect("guarded"), family)?;
                let step = u32::try_from(producer)
                    .map_err(|_| invalid("compose.control", "step index overflow"))?;
                let (cmp, value) = compare_fixed(&count.comparison)?;
                uses_result.set(true);
                Cond::Compare {
                    left: kir::Amount::Count {
                        set: SetExpr::Result {
                            step,
                            filter,
                            destination: None,
                        },
                    },
                    cmp,
                    right: kir::Amount::Fixed { value },
                }
            }
            // CR 607.2i, 702.33d: "if this spell was kicked", "if this
            // spell's prowl cost was paid" and "if the {1}{B} cost was paid"
            // read the spell's own declared options.
            C::Kicked(_) | C::KeywordChoice(_) | C::AlternativeCostPaid(_)
                if self.context == Context::Spell
                    && let Some((what, paid)) = turn_facts::paid_cost_read(condition)
                    && what.is_none_or(|what| {
                        matches!(what, ast::ObjectRef::This(source) if source.noun == "spell")
                    }) =>
            {
                paid.compare(Cmp::AtLeast, Quantity::from(1))
            }
            // CR 601.2a, 707.10: "if this spell was [not] cast from Z" reads
            // the spell's own committed cast; a copy was not cast, so it
            // reads false both ways. Only the whole condition: a printed
            // "not" over it would read true for a copy.
            C::WasCast(cast)
                if path == top
                    && self.context == Context::Spell
                    && matches!(cast.what.as_ref(), ast::ObjectRef::This(source) if source.noun == "spell")
                    && cast.by.is_none()
                    && cast.when.is_none()
                    && let Some((zone, negated)) =
                        match (cast.from.as_deref(), cast.not_from.as_deref()) {
                            (Some(zone), None) => rules::cast_origin(zone).map(|z| (z, false)),
                            (None, Some(zone)) => rules::cast_origin(zone).map(|z| (z, true)),
                            _ => None,
                        } =>
            {
                let read =
                    |query: kir::HistoryQuery| query.compare(Cmp::AtLeast, Quantity::from(1));
                let from = read(kir::HistoryQuery::own_cast_from(zone));
                if negated {
                    Cond::All {
                        conditions: vec![
                            read(kir::HistoryQuery::own_cast()),
                            Cond::Not {
                                condition: Box::new(from),
                            },
                        ],
                    }
                } else {
                    from
                }
            }
            C::Variant28(_)
                if self.context == Context::Spell
                    && crate::compose::costs::this_spell_cost_paid(condition)
                    && self.optional_sentence =>
            {
                kir::HistoryQuery::paid_cost(PaidOptions::Own(cast_options::own_sentence()))
                    .compare(kir::Cmp::AtLeast, Quantity::from(1))
            }
            _ => return Ok(None),
        }))
    }

    /// The matching permanents "you" or an existential member controls.
    fn controlled(
        &self,
        player: PlayerExpr,
        filter: &ast::ObjectFilter,
    ) -> Result<SetExpr, Failure> {
        if !player.is_you()
            && !matches!(
                player,
                PlayerExpr::Is {
                    who: Ref::BoundVar { .. }
                }
            )
        {
            return reject("controller");
        }
        if filter.control.is_some() || filter.zone.is_some() {
            return reject("control_filter");
        }
        let mut pred = lower_filter(filter, self.context)?;
        pred.0.push(kir::Atom::ControlledBy { player });
        Ok(SetExpr::battlefield(pred))
    }
}

/// CR 118.12: the sibling immediately before the reader, when it records a
/// decision: one player's optional action or a resolution payment, possibly
/// under its own condition (`kir::decided_step`). An intervening instruction
/// cannot supply the dependency (as for `paid_sentence`). The flag says the
/// decision sits under a condition.
fn decision_step(siblings: &[Node]) -> Option<(u32, bool)> {
    let (last, _) = siblings.split_last()?;
    let (_, below) = kir::decided_step(last)?;
    Some((u32::try_from(siblings.len() - 1).ok()?, !below.is_empty()))
}

/// The one player who makes a decision step's decision: its chooser or
/// payer (CR 118.12, 608.2d).
fn decider_of(node: &Node) -> Option<&PlayerExpr> {
    let (node, _) = kir::decided_step(node)?;
    match node {
        Node::Optional { chooser, .. } => Some(chooser),
        Node::Choose { .. } => node.tap_choice(),
        Node::IfPays { payer, .. } | Node::UnlessPays { payer, .. } => Some(payer),
        _ => None,
    }
}

/// CR 118.12: "If [player] does / doesn't / can't": the printed decider
/// (`None` is "you") and the outcome the sentence reads. The one reading of
/// every decision condition.
pub(crate) fn decision_read(
    condition: &ast::Condition,
) -> Option<(Option<&ast::PlayerRef>, ast::PlayerFilterPrecedingAction)> {
    use ast::PlayerFilterPrecedingAction as O;
    match condition {
        ast::Condition::YouDo(_) => Some((None, O::Performed)),
        ast::Condition::YouDont(_) => Some((None, O::NotPerformed)),
        ast::Condition::PrecedingAction(read) => Some((Some(&read.who), read.outcome)),
        _ => None,
    }
}

/// A fixed comparison: `ge`, `le` and `eq` directly, `gt`/`lt` as their
/// inclusive integer neighbour.
/// A comparison against a fixed non-negative amount, as an integer bound.
pub(in super::super) fn compare_fixed(
    comparison: &ast::Comparison,
) -> Result<(Cmp, Quantity), Failure> {
    let ast::Amount::Fixed(fixed) = comparison.value.as_ref() else {
        return reject("comparison_shape");
    };
    let fixed = fixed.value;
    if fixed < 0 {
        return reject("comparison_shape");
    }
    let (cmp, n) = match comparison.op {
        ast::ComparisonOp::Ge => (Cmp::AtLeast, fixed),
        ast::ComparisonOp::Gt => (
            Cmp::AtLeast,
            fixed
                .checked_add(1)
                .ok_or_else(|| unsupported("compose.control", "comparison_range"))?,
        ),
        ast::ComparisonOp::Le => (Cmp::AtMost, fixed),
        ast::ComparisonOp::Lt if fixed > 0 => (Cmp::AtMost, fixed - 1),
        ast::ComparisonOp::Eq => (Cmp::Exactly, fixed),
        ast::ComparisonOp::Lt => return reject("comparison_op"),
    };
    Ok((cmp, Quantity::from(n)))
}

/// Whether `condition` reads announced target `slot` under a negation.
pub(super) fn negates_target(condition: &Cond, slot: u32, negated: bool) -> bool {
    match condition {
        Cond::Satisfies {
            object: Ref::Target { slot: read },
            ..
        } => negated && *read == slot,
        Cond::Not { condition } => negates_target(condition, slot, !negated),
        Cond::AnyPlayer { condition, .. } => negates_target(condition, slot, negated),
        Cond::All { conditions } => conditions
            .iter()
            .any(|condition| negates_target(condition, slot, negated)),
        Cond::Satisfies { .. }
        | Cond::Compare { .. }
        | Cond::Among { .. }
        | Cond::Exists { .. }
        | Cond::Designated { .. }
        | Cond::Measured { .. }
        | Cond::Decision { .. }
        | Cond::DeclaredAttackers { .. }
        | Cond::CurrentPhase { .. }
        | Cond::DayNight { .. } => false,
    }
}

/// Whether `node` is one verb acting on announced target `slot` alone, so
/// an illegal target leaves it nothing to do (CR 608.2b).
pub(super) fn acts_only_on(node: &Node, slot: u32) -> bool {
    let only = |what: &SetExpr| match what {
        SetExpr::One {
            object: Ref::Target { slot: s },
        } => *s == slot,
        SetExpr::Targets { slots } => slots == &[slot],
        _ => false,
    };
    match node {
        Node::Do(
            kir::Verb::Move { what, .. }
            | kir::Verb::Destroy { what, .. }
            | kir::Verb::Tap { what }
            | kir::Verb::Untap { what },
        ) => only(what),
        _ => false,
    }
}

/// CR 400.7j: an earlier step moved announced target `slot` to its owner's
/// hand or library, a hidden zone.
fn moved_to_hidden(nodes: &[Node], slot: u32) -> bool {
    nodes.iter().any(|node| {
        matches!(
            kir::step_producer_verb(node),
            Some((
                kir::Verb::Move {
                    what,
                    to: kir::Destination::OwnerHand
                        | kir::Destination::OwnerLibraryTop
                        | kir::Destination::OwnerLibraryBottom
                        | kir::Destination::OwnerLibraryNth { .. }
                        | kir::Destination::OwnerLibraryBottomRandom
                        | kir::Destination::OwnerLibraryShuffled,
                },
                _,
            )) if match what {
                SetExpr::One { object: Ref::Target { slot: s } } => *s == slot,
                SetExpr::Targets { slots } => slots == &[slot],
                _ => false,
            }
        )
    })
}
