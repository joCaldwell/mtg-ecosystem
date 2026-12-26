use super::*;
use crate::compose::condition::Read;
use crate::operands::{Printed, Thing};
use crate::rules::{card_result, named};
use mtg_contracts::kir::Past;

/// The instructions before a reader in its sequence, and the names it takes
/// for those whose results it reads (CR 608.2c).
pub(super) struct Siblings<'a> {
    pub(super) nodes: &'a [Node],
    /// The program instruction each of `nodes` begins at, where it is known.
    starts: &'a [usize],
    vars: &'a VarIds<'a>,
    named: std::cell::RefCell<Vec<(usize, u32)>>,
}

impl<'a> Siblings<'a> {
    pub(super) fn new(nodes: &'a [Node], starts: &'a [usize], vars: &'a VarIds<'a>) -> Self {
        Self {
            nodes,
            starts,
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
        kir::Past::Step { id }
    }

    /// The instruction whose entry is `id`.
    fn at(&self, id: u32) -> Option<&'a Node> {
        let given = self
            .named
            .borrow()
            .iter()
            .find(|(_, name)| *name == id)
            .copied();
        (self.nodes.iter().find(|node| node.kept() == Some(id)))
            .or_else(|| self.nodes.get(given?.0))
    }

    /// What the step at `index` leaves.
    fn supply(&self, index: usize) -> Option<kir::Supply> {
        let nodes: Vec<_> = self.nodes.iter().collect();
        named::supplied(&nodes, index)
    }

    /// The step the archive path `step` lowered to.
    fn step(&self, step: &str) -> Option<usize> {
        self.at_path(step, |index| self.supply(index).is_some())
    }

    /// CR 608.2h: where the number that `definition` says X is was read.
    fn number(&self, definition: &str) -> Option<usize> {
        self.at_path(definition, |index| {
            matches!(self.nodes[index].unnamed(), Node::Read { .. })
        })
    }

    /// The one node that `is` what the archive path `path` lowered to.
    fn at_path(&self, path: &str, is: impl Fn(usize) -> bool) -> Option<usize> {
        let at = crate::references::instruction_of(path)?;
        let start = *self.starts.iter().rfind(|start| **start <= at)?;
        let mut here =
            (0..self.nodes.len()).filter(|index| self.starts[*index] == start && is(*index));
        here.next().filter(|_| here.next().is_none())
    }

    /// CR 400.7j: the last step that moved the announced target `slot`, when
    /// it moved nothing else.
    fn mover(&self, slot: u32) -> Option<usize> {
        let target = Ref::target(slot);
        let last = (self.nodes.iter()).rposition(|node| kir::moves_object(node, target))?;
        (kir::step_of(&self.nodes[last])?.on() == Some(&SetExpr::One { object: target }))
            .then_some(last)
    }

    /// The names taken for instructions that had none.
    pub(super) fn named(self) -> Vec<(usize, u32)> {
        self.named.into_inner()
    }
}

impl card_result::Steps for &Siblings<'_> {
    fn nodes(&self) -> Vec<&Node> {
        self.nodes.iter().collect()
    }
    fn past(&mut self, at: usize) -> kir::Past {
        Siblings::past(self, at)
    }
}

/// What a test of a shown card says of it: "a land card", "snow", "a land".
fn card_filter(filter: &ast::ObjectFilter) -> Option<ast::ObjectFilter> {
    let card = Some(ast::ObjectFilterCls::Card);
    (filter.cls.is_none() || filter.cls == card).then(|| ast::ObjectFilter {
        cls: card,
        ..filter.clone()
    })
}

impl Site<'_> {
    /// CR 608.2c: a resolving "if", lowered by the one condition lowerer
    /// ([`crate::compose::condition::lower`]) at this block's resolution site.
    /// `siblings` are the earlier instructions, where a printed count may
    /// read a card result. `source_moved` and `moved`: whether an earlier
    /// unit may have moved the source, or anything.
    pub(super) fn condition(
        &self,
        path: &str,
        printed: &ast::Condition,
        siblings: Option<&Siblings<'_>>,
        (source_moved, moved): (bool, bool),
    ) -> Result<Cond, Failure> {
        let leaf = |at: &str, clause: &ast::Condition| self.leaf(at, path, clause, siblings);
        let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| match controller {
            Some(player) if filter.zone.is_none() => self.controlled(player, filter),
            // CR 607.2a: the cards exiled with the source.
            owner => match crate::compose::links::counted(filter)? {
                Some(exiled) if owner.is_none() => Ok(exiled),
                _ => crate::operands::held(filter, owner, self.place()),
            },
        };
        let resolved = |at: &str| self.named_player(at);
        // CR 608.2h: the thing the account says is named, as it is or, once
        // gone, as it last was. A step that may have put it back, or a card
        // read of a permanent that went to a public zone, would mean its new
        // object (CR 400.7j).
        let settled = |moved: bool, read: Read| {
            !moved
                || read != Read::CardNow
                    && siblings.is_some_and(|earlier| !earlier.nodes.iter().any(may_return))
        };
        let object = |at: &str, what: &ast::ObjectRef, read: Read| -> Result<Ref, Failure> {
            let previous = read == Read::Was;
            if let Some(of) = crate::references::paid_as(what) {
                return Ok(Ref::Past {
                    of,
                    role: kir::StepRole::Objects,
                    side: Some(kir::Side::Was),
                });
            }
            if let Some(slot) = self.target_slot(at)? {
                let hidden = siblings.is_some_and(|s| moved_to_hidden(s.nodes, slot));
                if previous || hidden || settled(moved, read) {
                    return Ok(Ref::Target { slot, member: None });
                }
                return match self.left(at, what, siblings)? {
                    Some(left) => Ok(left),
                    None => reject("condition:object_moved"),
                };
            }
            if let Some(left) = self.left(at, what, siblings)? {
                return Ok(left);
            }
            // CR 113.7a, 608.2h: this ability's source, now or as it last was.
            let own = match self.trigger {
                Some(trigger) => {
                    trigger.zone == mtg_contracts::FunctioningZone::Battlefield
                        && crate::compose::condition::names_own_source(what, trigger.roles)
                }
                None => self.context == Context::Activated && crate::references::names_source(what),
            };
            if own && !previous {
                return match settled(source_moved, read) {
                    true => Ok(Ref::Source),
                    false => reject("condition:source_moved"),
                };
            }
            match self.mention_now(at, !settled(moved, read))? {
                // CR 400.7e, 708.2a: the card, not the permanent it was.
                Some(Ref::EventObject { role })
                    if read == Read::CardNow
                        && self.trigger.is_some_and(|trigger| {
                            trigger.roles.departs(role)
                                && (trigger.roles)
                                    .supplies_object(kir::EventObjectRole::ZoneChangeSuccessor)
                        }) =>
                {
                    Ok(Ref::EventObject {
                        role: kir::EventObjectRole::ZoneChangeSuccessor,
                    })
                }
                Some(found) if !previous || matches!(found, Ref::EventObject { .. }) => Ok(found),
                _ => reject("condition:is_filter"),
            }
        };
        let site = crate::compose::condition::Site {
            you: PlayerExpr::you(self.context),
            resolved: Some(&resolved),
            event_pattern: None,
            set: &set,
            // CR 107.3a, 608.2c: "if X is N or more" reads the X the block
            // account bound at the compared value.
            amount: Some(&|at, value| match value {
                ast::Amount::X(_) => {
                    match crate::compose::turn_facts::reference(
                        self.resolution.block_refs(self.index)?,
                        at,
                    ) {
                        Some(ResolvedRef::AnnouncedX(_)) => Ok(Some(kir::Amount::announced_x())),
                        // CR 107.3i: what an earlier sentence says X is.
                        Some(ResolvedRef::BoundVar(x)) => {
                            let (siblings, step) = siblings
                                .and_then(|siblings| Some((siblings, siblings.number(&x.id)?)))
                                .ok_or_else(|| {
                                    unsupported("compose.control", "condition:compare_x_binding")
                                })?;
                            Ok(Some(kir::Amount::Var {
                                of: Ref::Past {
                                    of: siblings.past(step),
                                    role: kir::StepRole::Amount,
                                    side: None,
                                },
                            }))
                        }
                        _ => reject("condition:compare_x_binding"),
                    }
                }
                measured => self.measured(at, measured, siblings),
            }),
            reject: &|what| unsupported("compose.control", format!("condition:{what}")),
            object: Some(&object),
            asker: None,
            leaf: Some(&leaf),
            vars: self.vars,
            defending: None,
        };
        crate::compose::condition::lower(&site, path, printed)
    }

    /// CR 608.2h: the object a resolving condition's mention names, read as
    /// it is now: the source's host and a trigger's event object.
    pub(super) fn mention_now(&self, at: &str, moved: bool) -> Result<Option<Ref>, Failure> {
        let refs = self.resolution.block_refs(self.index)?;
        Ok(match crate::compose::turn_facts::reference(refs, at) {
            Some(ResolvedRef::AttachedTo(_)) if self.context != Context::Spell && !moved => {
                Some(Ref::AttachedTo)
            }
            Some(ResolvedRef::EventObject(row)) => self.trigger.and_then(|trigger| {
                resolution::object_role(&row.role)
                    .filter(|&role| trigger.roles.supplies_object(role))
                    .map(|role| Ref::EventObject { role })
            }),
            _ => None,
        })
    }

    /// CR 400.7j, 608.2c: the step of `siblings` that left the one thing the
    /// mention at `at` names, as the account's step result or the announced
    /// target it moved.
    fn earlier(
        &self,
        at: &str,
        siblings: Option<&Siblings<'_>>,
    ) -> Result<Option<(usize, kir::Supply)>, Failure> {
        let Some(siblings) = siblings else {
            return Ok(None);
        };
        let step = match self.target_slot(at)? {
            Some(slot) => siblings.mover(slot),
            None => (self.resolution.step_objects_at(self.index, at)?)
                .and_then(|step| siblings.step(step)),
        };
        Ok(step
            .and_then(|step| Some((step, siblings.supply(step)?)))
            .filter(|(_, supply)| supply.one))
    }

    /// [`Self::earlier`], as the condition reads it.
    fn left(
        &self,
        at: &str,
        what: &ast::ObjectRef,
        siblings: Option<&Siblings<'_>>,
    ) -> Result<Option<Ref>, Failure> {
        let (Some((step, supply)), Some(siblings)) = (self.earlier(at, siblings)?, siblings) else {
            return Ok(None);
        };
        let of = siblings.past(step);
        let card = named::names_card(what);
        Ok(Some(named::left(&siblings.nodes[step], of, &supply, card)))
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
        (who, outcome): (
            Option<&ast::PlayerRef>,
            ast::ConditionPrecedingActionOutcome,
        ),
        siblings: Option<&Siblings<'_>>,
    ) -> Result<Cond, Failure> {
        // CR 107.1c, 608.2d: "you may discard any number of cards. If you do,
        // ...": they did when it was at least one.
        if let Some(took) = siblings.and_then(|siblings| {
            let last = siblings.nodes.len().checked_sub(1)?;
            let (kir::Verb::Discard {
                player,
                up_to: true,
                ..
            }
            | kir::Verb::Sacrifice {
                player,
                up_to: true,
                ..
            }) = siblings.nodes[last].verb()?
            else {
                return None;
            };
            (who.is_none() && player.is_you()).then(|| siblings.past(last))
        }) {
            let took = Cond::Compare {
                left: kir::Amount::Var {
                    of: Ref::Past {
                        of: took,
                        role: kir::StepRole::Amount,
                        side: None,
                    },
                },
                cmp: kir::Cmp::AtLeast,
                right: kir::Amount::fixed(1),
            };
            return match outcome {
                ast::ConditionPrecedingActionOutcome::Performed => Ok(took),
                ast::ConditionPrecedingActionOutcome::NotPerformed => Ok(Cond::Not {
                    condition: Box::new(took),
                }),
                _ => reject("decision:up_to_unable"),
            };
        }
        // CR 118.12: the sibling immediately before the reader, when it
        // records a decision: one player's action or a resolution payment,
        // possibly under its own condition. An intervening instruction cannot
        // supply the dependency, except the reader of
        // the opposite outcome ([`decision_sentence`]).
        let (siblings, index, decided, conditional) = siblings
            .filter(|_| (path.strip_prefix(top)).is_some_and(|at| !at.contains("/condition/")))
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
        // A card nobody was offered was not cast.
        let plays = kir::plays(decided);
        if plays && outcome == ast::ConditionPrecedingActionOutcome::Unable {
            return reject("decision:play_unable");
        }
        if conditional && !plays && outcome != ast::ConditionPrecedingActionOutcome::Performed {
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
                SetExpr::Past {
                    of: kir::Past::Step { .. },
                    ..
                } | SetExpr::Matching {
                    zone: kir::ZoneExpr::Battlefield | kir::ZoneExpr::Graveyard { .. },
                    ..
                }
            )
        });
        if outcome == ast::ConditionPrecedingActionOutcome::Unable && hidden {
            return reject("decision:hidden_choice");
        }
        let of = siblings.past(index);
        use ast::ConditionPrecedingActionOutcome as O;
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
            && let Some(check) = turn_facts::spell_mana(condition)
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
                let slot = self.target_slot(at).ok()??;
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
                    && let Some(crate::references::Shown { var, .. }) = crate::references::shown(&is.what)
                    && let Some(filter) = card_filter(&is.filter) =>
            {
                Cond::Exists {
                    set: SetExpr::shown(
                        var,
                        self.place().describe(&filter, Thing::Card(None))?,
                    ),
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
                let exiled = |(_, supply): &(usize, kir::Supply)| {
                    supply.home == kir::Home::Reached(kir::ZoneExpr::Exile)
                };
                let step = self.earlier(&format!("{path}/what"), siblings)?;
                // CR 400.7j, 701.20a: when a conditional move is skipped,
                // the revealed card is still there. Its successor alone
                // cannot answer a later question about that card.
                if let (Some((at, _)), Some(previous)) = (&step, siblings)
                    && let Node::If { then, .. } = previous.nodes[*at].unnamed()
                    && matches!(then.verb(), Some(kir::Verb::Move {
                        what: SetExpr::Past { of: Past::Shown { .. }, .. }, ..
                    }))
                {
                    return reject("condition:conditional_card_move");
                }
                let (Some((step, _)), Some(siblings)) = (step.filter(exiled), siblings) else {
                    return Ok(None);
                };
                Cond::Compare {
                    left: kir::Amount::Count {
                        set: SetExpr::Past {
                            of: siblings.past(step),
                            reached: Some(kir::ZoneExpr::Exile),
                            filter: self.place()
                                .describe(&is.filter, Thing::Card(None))?,
                        },
                    },
                    cmp: kir::Cmp::AtLeast,
                    right: kir::Amount::Fixed {
                        value: Quantity::from(1),
                    },
                }
            }
            // CR 608.2c, 614.6: "if that creature dies this way" asks the step
            // that acted on that one thing what became of it.
            C::IsFilter(is)
                if is.time.is_none()
                    && let Some(siblings) = siblings
                    && card_result::says_this_way(&is.filter) =>
            {
                let refused = || unsupported("compose.control", "condition:this_way");
                let what = self.acted_on(&format!("{path}/what"), &is.what)?;
                let left = self
                    .this_way(&is.filter, None, siblings)?
                    .ok_or_else(refused)?;
                let kir::Amount::Count {
                    set:
                        SetExpr::Past {
                            of: Past::Step { id },
                            ..
                        },
                } = &left
                else {
                    return Err(refused());
                };
                let step = siblings.at(*id).and_then(kir::step_of);
                if !step.is_some_and(|step| step.on() == Some(&SetExpr::One { object: what })) {
                    return Err(refused());
                }
                Cond::Compare {
                    left,
                    cmp: kir::Cmp::AtLeast,
                    right: kir::Amount::fixed(1),
                }
            }
            // CR 608.2c: a printed count of an earlier card result reads
            // that step's objects.
            C::Count(count)
                if let Some(siblings) = siblings
                    && card_result::says_this_way(&count.of) =>
            {
                let who = (card_result::acting(&count.of).is_some())
                    .then(|| self.player(&format!("{path}/of/relation/who")))
                    .transpose()?;
                let left = self
                    .this_way(&count.of, who, siblings)?
                    .ok_or_else(|| unsupported("compose.control", "count_condition"))?;
                let (cmp, value) = compare_fixed(&count.comparison)?;
                Cond::Compare {
                    left,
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
                let kir::Past::Step { id } = siblings.past(last) else {
                    return Ok(None);
                };
                Cond::Among {
                    player: PlayerExpr::you(self.context),
                    players: PlayerExpr::Is {
                        who: Ref::kept(id, kir::StepRole::Player),
                    },
                }
            }
            // CR 608.2c, 701.23a: "if you search your library this way".
            C::Happened(said)
                if let Some(siblings) = siblings
                    && let Some((ast::HappenedWho::PlayerRef(who), zone)) =
                        turn_facts::happened::searched(&said.of)
                    && matches!(**who, ast::PlayerRef::You(_))
                    && zone.zone == ast::Zone::Library
                    && matches!(zone.owner.as_deref(), None | Some(ast::ZoneRefOwner::Your))
                    && let Some(step) =
                        siblings.nodes.iter().rposition(|node| node.searches_library()) =>
            {
                let kir::Past::Step { id } = siblings.past(step) else {
                    return Ok(None);
                };
                Cond::Among {
                    player: PlayerExpr::you(self.context),
                    players: PlayerExpr::Is {
                        who: Ref::kept(id, kir::StepRole::Player),
                    },
                }
            }
            C::Happened(said)
                if said.of.act == ast::HappenedAct::PutIntoZone
                    && said.of.scope.is_some()
                    && let Some(siblings) = siblings =>
            {
                self.put_this_way(&format!("{path}/of"), &said.of, siblings)?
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
            C::Happened(said)
                if (path == top || said.of.when.is_some())
                    && self.context == Context::Spell
                    && turn_facts::own_cast(&said.of).is_some_and(turn_facts::names_this_spell)
                    && let Some(was) = turn_facts::was_cast(&said.of, None) =>
            {
                was
            }
            C::Variant19(_)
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

    /// The target, source or event object an earlier step acted on that the
    /// mention at `at` still names.
    fn acted_on(&self, at: &str, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        if let Some(slot) = self.target_slot(at)? {
            return Ok(Ref::Target { slot, member: None });
        }
        if crate::references::names_source(what) && self.context != Context::Spell {
            return Ok(Ref::Source);
        }
        self.mention_now(at, false)?
            .ok_or_else(|| unsupported("compose.control", "condition:this_way"))
    }

    /// CR 120.10, 608.2h: "if excess damage was dealt this way": the
    /// number the account's step or event holds.
    fn measured(
        &self,
        at: &str,
        amount: &ast::Amount,
        siblings: Option<&Siblings<'_>>,
    ) -> Result<Option<kir::Amount>, Failure> {
        use crate::resolution::vocabulary::Past as Left;
        let refused = || unsupported("compose.control", "condition:measured");
        // CR 202.3, 701.20a: of the card an earlier step showed.
        if let (ast::Amount::Attribute(attribute), Some(siblings)) = (amount, siblings)
            && let Some(set) = crate::rules::shown_card(siblings.nodes.iter(), &attribute.of)?
        {
            let (_, stat) = crate::operands::measured_attribute(amount).ok_or_else(refused)?;
            return Ok(Some(kir::Amount::Total { set, stat }));
        }
        let (ast::Amount::Variant(quantity), Some(siblings)) = (amount, siblings) else {
            return Ok(None);
        };
        let ast::AmountVariant::Damage(damage) = &**quantity else {
            return Ok(None);
        };
        let refs = self.resolution.block_refs(self.index)?;
        let Some(ResolvedRef::Past(Left::Number(step))) =
            crate::compose::turn_facts::reference(refs, at)
        else {
            return Err(refused());
        };
        let step = siblings.step(step).ok_or_else(refused)?;
        let to = match damage.to.as_deref() {
            None => None,
            Some(ast::ObjectFilterAttachedTo::ObjectRef(what)) => {
                Some(self.acted_on(&format!("{at}/to"), what)?)
            }
            Some(_) => return Err(refused()),
        };
        let role = card_result::damage_role(damage);
        let dealt = kir::step_of(&siblings.nodes[step])
            .is_some_and(|step| card_result::measures_damage(step.verb, role, None, to.as_ref()));
        if damage.by.is_some() || !dealt {
            return Err(refused());
        }
        Ok(Some(kir::Amount::Var {
            of: Ref::Past {
                of: siblings.past(step),
                role,
                side: None,
            },
        }))
    }

    /// How many of `filter` an earlier step moved or drew this way.
    fn this_way(
        &self,
        filter: &ast::ObjectFilter,
        who: Option<PlayerExpr>,
        mut siblings: &Siblings<'_>,
    ) -> Result<Option<kir::Amount>, Failure> {
        let announced = |player: &PlayerExpr| {
            (self.targets.iter()).any(|target| *player == PlayerExpr::target(target.slot))
        };
        card_result::count_this_way(&mut siblings, filter, who, self.context, &announced)
    }

    /// CR 608.2c, 614.6: "if you put [a card] into [a zone] this way" counts
    /// the cards of an earlier step that reached that zone, however the step
    /// was decided. "If you don't put the card into [a zone]" asks it of the
    /// one card the instruction just before was to move there.
    fn put_this_way(
        &self,
        path: &str,
        put: &ast::Happened,
        siblings: &Siblings<'_>,
    ) -> Result<Cond, Failure> {
        use ast::HappenedThing as Thing;
        let refused = || unsupported("compose.control", "condition:put_card");
        turn_facts::happened::only(put, &["scope", "who", "what", "comparison", "to"])
            .map_err(|_| refused())?;
        let you = matches!(put.who.as_deref(), Some(ast::HappenedWho::PlayerRef(who))
            if matches!(**who, ast::PlayerRef::You(_)));
        let contextual = put.scope == Some(ast::ObjectRelationEventResultScope::Contextual);
        let (Some(what), Some(put_to)) = (put.what.as_deref(), put.to.as_deref()) else {
            return Err(refused());
        };
        let some = (Cmp::AtLeast, Quantity::from(1));
        let (set, (cmp, value)) = match what {
            Thing::Filter(cards) if you && !contextual => {
                let printed = card_result::put_this_way(&cards.filter, put_to);
                let Some(kir::Amount::Count { set }) = self.this_way(&printed, None, siblings)?
                else {
                    return Err(refused());
                };
                (
                    set,
                    (put.comparison.as_deref()).map_or(Ok(some), compare_fixed)?,
                )
            }
            subject @ (Thing::DefiniteDescription(_) | Thing::Object(_))
                if you && contextual && put.comparison.is_none() =>
            {
                let step = siblings.nodes.len().checked_sub(1).ok_or_else(refused)?;
                let (moved, to) = match kir::step_of(&siblings.nodes[step]) {
                    Some(kir::Step {
                        verb: kir::Verb::Move { what, to },
                        ..
                    }) => (what, to),
                    _ => return Err(refused()),
                };
                let same = match (subject, moved.clone()) {
                    (
                        Thing::DefiniteDescription(card),
                        SetExpr::Past {
                            of: Past::Shown { .. },
                            ..
                        },
                    ) => card_result::bare_card_filter(&card.filter),
                    (
                        Thing::Object(_),
                        SetExpr::Past {
                            of: Past::Shown { var },
                            ..
                        },
                    ) => (turn_facts::happened::named(Some(what)))
                        .and_then(crate::references::shown)
                        .is_some_and(|shown| shown.var == var),
                    (
                        Thing::Object(_),
                        SetExpr::One {
                            object: Ref::Target { slot, .. },
                        },
                    ) => {
                        let named = format!("{path}/what/what");
                        self.target_slot(&named)? == Some(slot)
                    }
                    _ => false,
                };
                let reached = match (put_to.zone, to) {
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
                (set, some)
            }
            _ => return Err(refused()),
        };
        Ok(Cond::Compare {
            left: kir::Amount::Count { set },
            cmp,
            right: kir::Amount::Fixed { value },
        })
    }

    /// A resolving condition's own words.
    fn place(&self) -> Printed<'_> {
        Printed::within(self.context, self.vars).lasting_if(false)
    }

    /// The matching permanents "you" or an existential member controls.
    fn controlled(
        &self,
        player: PlayerExpr,
        filter: &ast::ObjectFilter,
    ) -> Result<SetExpr, Failure> {
        if filter.control.is_some() || filter.zone.is_some() {
            return reject("control_filter");
        }
        let mut pred = (self.place()).describe(filter, Thing::Permanent)?;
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
        Node::Do(kir::Verb::Play { permit }) => match &permit.who {
            kir::PermitHolder::Is(who) => Some(who),
            kir::PermitHolder::Owner => None,
        },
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
            of: kir::Past::Step { id },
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
    use ast::ConditionPrecedingActionOutcome as O;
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
) -> Option<(
    Option<&ast::PlayerRef>,
    ast::ConditionPrecedingActionOutcome,
)> {
    use ast::ConditionPrecedingActionOutcome as O;
    match condition {
        ast::Condition::YouDo(_) => Some((None, O::Performed)),
        ast::Condition::YouDont(_) => Some((None, O::NotPerformed)),
        ast::Condition::PrecedingAction(read) => Some((Some(&read.who), read.outcome)),
        // "If you don't cast it": the instruction just before offers it.
        ast::Condition::NotCast(read) => Some((Some(&read.who), O::NotPerformed)),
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

/// CR 400.7j: an earlier step moved announced target `slot` to its owner's
/// hand or library, a hidden zone.
fn moved_to_hidden(nodes: &[Node], slot: u32) -> bool {
    nodes.iter().any(|node| {
        matches!(
            kir::step_of(node).map(|step| step.verb),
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

/// CR 400.7, 702.26b: whether `node` may put a thing onto the battlefield, or
/// leave one there that a later read treats as missing.
fn may_return(node: &Node) -> bool {
    use kir::Verb as V;
    node.any_along(kir::Edges::RESOLUTION, &mut |node| {
        matches!(
            node,
            Node::Do(
                V::Move {
                    to: kir::Destination::Battlefield { .. },
                    ..
                } | V::ReturnFromLinkedExile
                    | V::PhaseOut { .. }
                    | V::EndTurn {}
                    | V::GameResult { .. }
            )
        )
    })
}
