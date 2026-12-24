use super::*;
use crate::compose::condition::Read;

/// A condition reading the announced target its branch acts on, now.
pub(super) struct OwnRead {
    /// Whether an earlier instruction or step may have moved an object.
    pub(super) moved_before: bool,
    /// The target slot the condition reads now, if any.
    pub(super) read: std::cell::Cell<Option<u32>>,
}

/// The instructions before a reader in its sequence, and the names it takes
/// for those whose results it reads (CR 608.2c).
pub(super) struct Siblings<'a> {
    pub(super) nodes: &'a [Node],
    vars: &'a VarIds,
    named: std::cell::RefCell<Vec<(usize, u32)>>,
}

impl<'a> Siblings<'a> {
    pub(super) fn new(nodes: &'a [Node], vars: &'a VarIds) -> Self {
        Self {
            nodes,
            vars,
            named: Default::default(),
        }
    }

    /// The entry of the instruction at `index`.
    pub(super) fn past(&self, index: usize) -> kir::Past {
        let mut named = self.named.borrow_mut();
        let given = named.iter().find(|(at, _)| *at == index);
        let id = self.nodes[index]
            .kept()
            .or(given.map(|(_, id)| *id))
            .unwrap_or_else(|| {
                let id = self.vars.names.next();
                named.push((index, id));
                id
            });
        kir::Past::Kept { id }
    }

    /// The names taken for instructions that had none.
    pub(super) fn named(self) -> Vec<(usize, u32)> {
        self.named.into_inner()
    }
}

/// What a test of a card says of it, "has the chosen name" included.
fn card_filter(filter: &ast::ObjectFilter) -> Option<ast::ObjectFilter> {
    let card = Some(ast::ObjectFilterCls::Card);
    let named = filter.cls.is_none() && filter.chosen_name.is_some();
    (named || filter.cls == card).then(|| ast::ObjectFilter {
        cls: card,
        ..filter.clone()
    })
}

impl Site<'_> {
    /// CR 608.2c: a resolving "if", lowered by the one condition lowerer
    /// ([`crate::compose::condition::lower`]) at this block's resolution site and
    /// admitted by the kernel checker's [`kir::CondSite::Resolution`].
    /// `siblings` are the earlier instructions, where a printed count may
    /// read a card result. `own` is an
    /// "instead" condition's, which may read its announced target now.
    /// `unmoved`: no earlier unit may have moved anything; `unless`: the
    /// site applies its body when the condition is false.
    pub(super) fn condition(
        &self,
        path: &str,
        printed: &ast::Condition,
        siblings: Option<&Siblings<'_>>,
        own: Option<&OwnRead>,
        (source_moved, unmoved, unless): (bool, bool, bool),
    ) -> Result<Cond, Failure> {
        let now_read = std::cell::Cell::new(None::<u32>);
        let leaf = |at: &str, clause: &ast::Condition| {
            if let Some(read) =
                self.source_comparison(clause, source_moved || siblings.is_none())?
            {
                return Ok(Some(read));
            }
            self.leaf(at, path, clause, siblings)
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
            // CR 607.2a: the cards exiled with the source.
            None => match crate::compose::linked_exile::counted(filter)? {
                Some(exiled) => Ok(exiled),
                None => {
                    match crate::operands::lower_count_with(filter, self.context, None, |filter| {
                        crate::operands::board_filter(filter, self.context, false)
                    })? {
                        kir::Amount::Count { set } => Ok(set),
                        _ => reject("count_condition"),
                    }
                }
            },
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
        let object = |at: &str, what: &ast::ObjectRef, read: Read| -> Result<Ref, Failure> {
            let previous = read == Read::Was;
            if let Some(mut found) =
                self.mention_now(at, own, source_moved, unmoved && !previous)?
                && (!previous || matches!(found, Ref::EventObject { .. }))
            {
                match &mut found {
                    Ref::Target { slot, .. } => now_read.set(Some(*slot)),
                    // CR 400.7e, 708.2a: the card, not the permanent it was.
                    Ref::EventObject { role }
                        if read == Read::CardNow
                            && role.departed()
                            && self.trigger.is_some_and(|trigger| {
                                (trigger.roles)
                                    .supplies_object(kir::EventObjectRole::ZoneChangeSuccessor)
                            }) =>
                    {
                        *role = kir::EventObjectRole::ZoneChangeSuccessor;
                    }
                    _ => {}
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
            if previous || siblings.is_some_and(|siblings| moved_to_hidden(siblings.nodes, slot)) {
                return Ok(Ref::Target { slot, member: None });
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
                    Ok(Ref::Target { slot, member: None })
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
                .map(|slot| Ref::Target { slot, member: None }),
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
    ) -> Result<Option<usize>, Failure> {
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
        // An exile that may not happen leaves the reader to its own condition.
        let exiled = match nodes[last].verb() {
            Some(kir::Verb::ExileLibraryTop {
                player: PlayerExpr::Is { .. },
                amount,
                until: None,
                linked: _,
            }) => slot.is_none() && one(amount),
            Some(kir::Verb::Move {
                to: kir::Destination::Exile { .. },
                what,
            }) => match (slot, what) {
                (
                    Some(slot),
                    SetExpr::One {
                        object: Ref::Target { slot: exiled, .. },
                    },
                ) => *exiled == slot,
                (Some(slot), SetExpr::Targets { slots }) => slots == &[slot],
                (None, SetExpr::One { .. }) => true,
                _ => false,
            },
            _ => false,
        };
        Ok(exiled.then_some(last))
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
        siblings: Option<&Siblings<'_>>,
    ) -> Result<Cond, Failure> {
        // CR 118.12: the sibling immediately before the reader, when it
        // records a decision: one player's action or a resolution payment,
        // possibly under its own condition. An intervening instruction cannot
        // supply the dependency, except the reader of
        // the opposite outcome ([`decision_sentence`]).
        let (siblings, index, decided, conditional) = siblings
            .filter(|_| path == top)
            .and_then(|siblings| {
                let last = siblings.nodes.len().checked_sub(1)?;
                let index = match kir::decided_step(&siblings.nodes[last]) {
                    Some(_) => last,
                    None => {
                        let of = decision_of(&siblings.nodes[last])?;
                        (siblings.nodes.iter()).position(|node| node.kept() == Some(of))?
                    }
                };
                let (decided, below) = kir::decided_step(&siblings.nodes[index])?;
                Some((siblings, index, decided, !below.is_empty()))
            })
            .ok_or_else(|| unsupported("compose.control", "decision_step"))?;
        // CR 118.12, 608.2c: a conditional step whose condition failed made
        // no decision, so only "if [player] does" reads through it: what
        // "doesn't" or "can't" means when nothing was offered is unsettled.
        if conditional && outcome != ast::PlayerFilterPrecedingAction::Performed {
            return reject("decision:conditional_step");
        }
        let decider = match (who, decided) {
            // "If a player does", of those just asked.
            (Some(ast::PlayerRef::APlayer(_) | ast::PlayerRef::They(_)), Node::Pay(pay))
                if pay.who.is_group() =>
            {
                pay.who.clone()
            }
            (Some(_), _) => self.player(&format!("{path}/who"))?,
            (None, _) => PlayerExpr::you(self.context),
        };
        if decider_of(decided) != Some(&decider) {
            return reject("decision_player");
        }
        // CR 400.2, 402.3: whether a pick of hidden cards was impossible is
        // the chooser's to know.
        let hidden = decided.decided_choice().is_some_and(|(_, from)| {
            !matches!(
                from,
                SetExpr::Past { .. }
                    | SetExpr::Matching {
                        zone: kir::ZoneExpr::Battlefield | kir::ZoneExpr::Graveyard { .. },
                        ..
                    }
            )
        });
        if outcome == ast::PlayerFilterPrecedingAction::Unable && hidden {
            return reject("decision:hidden_choice");
        }
        let of = siblings.past(index);
        use ast::PlayerFilterPrecedingAction as O;
        let is = |is| Cond::Past { of, is };
        let not_done = || Cond::Not {
            condition: Box::new(is(kir::StepDecision::Accepted)),
        };
        Ok(match outcome {
            O::Performed => is(kir::StepDecision::Accepted),
            O::NotPerformed => not_done(),
            // CR 608.2b: a required action skipped with its illegal target
            // leaves no record.
            O::Unable if matches!(decided, Node::Attempt { .. }) => not_done(),
            O::Unable => is(kir::StepDecision::Unable),
        })
    }

    fn leaf(
        &self,
        path: &str,
        top: &str,
        condition: &ast::Condition,
        siblings: Option<&Siblings<'_>>,
    ) -> Result<Option<Cond>, Failure> {
        use ast::Condition as C;
        if let Some(read) = decision_read(condition) {
            return self.decision(path, top, read, siblings).map(Some);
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
                Some(Some(Ref::target(slot)))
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
                    && let Some((var, _)) = crate::references::inspection(&is.what)
                    && let Some(filter) = card_filter(&is.filter) =>
            {
                Cond::Exists {
                    set: SetExpr::Revealed {
                        var,
                        filter: if self.context == Context::Triggered {
                            crate::operands::lower_linked_card_filter(&filter)?
                        } else {
                            crate::operands::lower_card_filter(&filter)?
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
                let Some(siblings) = siblings else {
                    return Ok(None);
                };
                let Some(step) = self.exiled_result(path, &is.what, siblings.nodes)? else {
                    return Ok(None);
                };
                Cond::Compare {
                    left: kir::Amount::Count {
                        set: SetExpr::Past {
                            of: siblings.past(step),
                            reached: Some(kir::ZoneExpr::Exile),
                            filter: crate::operands::lower_card_filter(&is.filter)?,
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
                    && let Some(siblings) = siblings
                    && match count.of.relation.as_deref() {
                        Some(ast::ObjectRelation::EventResult(_)) => true,
                        Some(ast::ObjectRelation::ZoneChange(change)) => change.scope.is_some(),
                        _ => false,
                    } =>
            {
                use crate::rules::card_result::{ResultFamily, producer, this_way};
                let Some(way) = this_way(&count.of)?.filter(|way| way.family != ResultFamily::Tap)
                else {
                    return reject("count_condition");
                };
                let who = (way.who.is_some())
                    .then(|| self.player(&format!("{path}/of/relation/who")))
                    .transpose()?;
                let step = producer(siblings.nodes, way.family)?;
                let (cmp, value) = compare_fixed(&count.comparison)?;
                let of = siblings.past(step);
                Cond::Compare {
                    left: kir::Amount::Count {
                        set: way.members(&siblings.nodes[step], of, who, self.context, false)?,
                    },
                    cmp,
                    right: kir::Amount::Fixed { value },
                }
            }
            // CR 701.30d: "if you win" of the clash printed just before it.
            C::ClashResult(clash)
                if path == top
                    && matches!(*clash.who, ast::PlayerRef::You(_))
                    && let Some(siblings) = siblings
                    && let Some(last) = siblings.nodes.len().checked_sub(1)
                    && siblings.nodes[last].done_by().is_some() =>
            {
                let kir::Past::Kept { id } = siblings.past(last) else {
                    return Ok(None);
                };
                Cond::Among {
                    player: PlayerExpr::you(self.context),
                    players: PlayerExpr::Is {
                        who: Ref::kept(id, kir::StepRole::Player),
                    },
                }
            }
            C::PutActionHistory(put) if let Some(siblings) = siblings => {
                self.put_this_way(path, put, siblings)?
            }
            // CR 607.2i, 702.33d: "if this spell was kicked", "if this
            // spell's prowl cost was paid" and "if the {1}{B} cost was paid"
            // read the spell's own declared options.
            C::Kicked(_) | C::KeywordChoice(_) | C::Beheld(_) | C::AlternativeCostPaid(_)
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

    /// CR 608.2c, 614.6: "if you put [a card] into [a zone] this way" counts
    /// the cards of an earlier step that reached that zone, however the step
    /// was decided. "If you don't put the card into [a zone]" asks it of the
    /// one card the instruction just before was to move there.
    fn put_this_way(
        &self,
        path: &str,
        put: &ast::ConditionPutActionHistory,
        siblings: &Siblings<'_>,
    ) -> Result<Cond, Failure> {
        use crate::rules::card_result::{producer, put_this_way, this_way};
        use ast::PutActionSubject as Subject;
        let refused = || unsupported("compose.control", "condition:put_card");
        let you = matches!(*put.who, ast::PlayerRef::You(_));
        let contextual = put.scope == ast::AmountVariantLifeChangeScope::Contextual;
        let (set, (cmp, value)) = match &*put.subject {
            Subject::Filter(cards) if you && !contextual => {
                let printed = put_this_way(&cards.filter, &put.to);
                let way = this_way(&printed)?.ok_or_else(refused)?;
                let step = producer(siblings.nodes, way.family)?;
                let of = siblings.past(step);
                let set = way.members(&siblings.nodes[step], of, None, self.context, false)?;
                (set, compare_fixed(&cards.comparison)?)
            }
            subject @ (Subject::DefiniteDescription(_) | Subject::Object(_))
                if you && contextual =>
            {
                let step = siblings.nodes.len().checked_sub(1).ok_or_else(refused)?;
                let (what, to) = match kir::step_producer_verb(&siblings.nodes[step]) {
                    Some(kir::Producer {
                        verb: kir::Verb::Move { what, to },
                        ..
                    }) => (what, to),
                    _ => return Err(refused()),
                };
                let same = match (subject, what.clone()) {
                    (
                        Subject::DefiniteDescription(card),
                        SetExpr::Revealed { except: None, .. },
                    ) => crate::rules::card_result::bare_card_filter(&card.filter),
                    (
                        Subject::Object(card),
                        SetExpr::Revealed {
                            var, except: None, ..
                        },
                    ) => crate::references::inspection(&card.what).is_some_and(|(at, _)| at == var),
                    (
                        Subject::Object(_),
                        SetExpr::One {
                            object: Ref::Target { slot, .. },
                        },
                    ) => {
                        let named = format!("{path}/subject/what");
                        self.resolution.target_slot_at(self.index, &named)? == Some(slot)
                    }
                    _ => false,
                };
                let reached = match (put.to.zone, to) {
                    (ast::Zone::Hand, kir::Destination::OwnerHand) => kir::ZoneExpr::Hand {
                        of: PlayerExpr::you(self.context),
                    },
                    (ast::Zone::Battlefield, kir::Destination::Battlefield { .. }) => {
                        kir::ZoneExpr::Battlefield
                    }
                    _ => return Err(refused()),
                };
                if !same {
                    return Err(refused());
                }
                let set = SetExpr::Past {
                    of: siblings.past(step),
                    reached: Some(reached),
                    filter: kir::Pred::default(),
                };
                (set, (Cmp::AtLeast, Quantity::from(1)))
            }
            _ => return Err(refused()),
        };
        Ok(Cond::Compare {
            left: kir::Amount::Count { set },
            cmp,
            right: kir::Amount::Fixed { value },
        })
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
        let mut pred = board_filter(filter, self.context, false)?;
        pred.0.push(kir::Atom::ControlledBy { player });
        Ok(SetExpr::battlefield(pred))
    }
}

/// The one player who makes the decision `decided` records: its chooser or
/// payer (CR 118.12, 608.2d).
fn decider_of(decided: &Node) -> Option<&PlayerExpr> {
    match decided {
        Node::Optional { chooser: actor, .. } | Node::Attempt { actor, .. } => Some(actor),
        Node::Choose { .. } => Some(decided.decided_choice()?.0),
        Node::Pay(pay) => Some(&pay.who),
        _ => None,
    }
}

/// The step whose decision `reader` reads as its condition.
fn decision_of(reader: &Node) -> Option<u32> {
    let Node::If { condition, .. } = reader.unnamed() else {
        return None;
    };
    let read = match condition {
        Cond::Not { condition } => condition,
        condition => condition,
    };
    match read {
        Cond::Past {
            of: kir::Past::Kept { id },
            ..
        } => Some(*id),
        _ => None,
    }
}

/// CR 118.12, 608.2c: the sentence whose decision the sentence at `reader`
/// reads: the one before it, or before a reader of the opposite outcome with
/// no choice of its own ("You may A. If you do, B. If you don't, C").
pub(crate) fn decision_sentence<'e>(
    reader: usize,
    at: impl Fn(usize) -> Option<&'e ast::Sentence>,
) -> Option<usize> {
    use ast::PlayerFilterPrecedingAction as O;
    let read = |index| {
        let sentence: &'e ast::Sentence = at(index)?;
        let read = decision_read(sentence.condition.as_deref()?)?;
        (sentence.condition_kind == Some(ast::SentenceConditionKind::If))
            .then_some((sentence, read))
    };
    let prior = reader.checked_sub(1)?;
    if let Some((_, (who, outcome))) = read(reader)
        && let Some((first, (before, other))) = read(prior)
        && who == before
        && matches!(
            (other, outcome),
            (O::Performed, O::NotPerformed) | (O::NotPerformed, O::Performed)
        )
        && first.otherwise.is_none()
        && !first.steps.iter().any(may_choose)
    {
        return prior.checked_sub(1);
    }
    Some(prior)
}

fn may_choose(step: &ast::Effect) -> bool {
    step.modifiers().optional || matches!(step, ast::Effect::OptionalGroup(_))
}

/// CR 118.12: a sentence's one required action, whose outcome the "if you
/// do / don't / can't" sentence after it reads.
pub(crate) fn required_action(sentence: &ast::Sentence) -> Option<&ast::Effect> {
    match sentence.steps.as_slice() {
        [step] if !may_choose(step) => Some(step),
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
            object: Ref::Target { slot: read, .. },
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
        | Cond::Past { .. }
        | Cond::DeclaredAttackers { .. }
        | Cond::CurrentPhase { .. }
        | Cond::DayNight { .. }
        | Cond::ChoseWord { .. } => false,
    }
}

/// Whether `node` is one verb acting on announced target `slot` alone, so
/// an illegal target leaves it nothing to do (CR 608.2b).
pub(super) fn acts_only_on(node: &Node, slot: u32) -> bool {
    let only = |what: &SetExpr| match what {
        SetExpr::One {
            object: Ref::Target { slot: s, .. },
        } => *s == slot,
        SetExpr::Targets { slots } => slots == &[slot],
        _ => false,
    };
    match node.unnamed() {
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
            kir::step_producer_verb(node).map(|step| step.verb),
            Some(
                kir::Verb::Move {
                    what,
                    to: kir::Destination::OwnerHand
                        | kir::Destination::Library { .. },
                },
            ) if match what {
                SetExpr::One { object: Ref::Target { slot: s, .. } } => *s == slot,
                SetExpr::Targets { slots } => slots == &[slot],
                _ => false,
            }
        )
    })
}
