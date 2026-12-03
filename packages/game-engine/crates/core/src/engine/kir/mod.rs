//! Kernel IR interpreter.
//!
//! One instruction of a resolving program is one kernel node. The interpreter
//! evaluates the node's references, players and amounts against the frozen
//! invocation, then performs the verb through the same event primitives every
//! other executor uses. It owns no rules of its own: it decides *which*
//! players, objects and numbers a verb acts on, never what the action does.
//!
//! Admission checks each operation and operand with
//! `mtg_contracts::kir::check`. An unsupported operation at runtime is an
//! invariant fault.
//!
//! CR 608.2b-c: legality of each target is the frame's resolution-start
//! snapshot; an instruction whose only recipient is an illegal target does
//! nothing. CR 608.2h: everything else is read as the verb is performed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use history_query::HistoryContext;
use mtg_contracts::kir::{
    Amount, Atom, Destination, Node, PlayerExpr, PlayerMeasure, PlayerTest, Pred, Ref, SetExpr,
    Verb, ZoneExpr,
};

mod control;
mod exec;
pub(super) use exec::library::{EntryQuestion, EntryReveals};
mod object_choice;
pub use control::Task;

/// CR 608.2h: an upper bound on a resolution count recorded when its step
/// was performed. Later instructions of the same program may change the
/// number, so a saved value is bounded, never re-derived. A count is bounded
/// by every object that could exist; a greatest stat or devotion only by
/// being nonnegative.
pub(super) fn resolution_count_bound(amount: &Amount) -> Option<Quantity> {
    match amount {
        Amount::Count { .. } => Some(Quantity::from(
            (4 * capacities::OWNED_LIMIT + capacities::TOKEN_CAPACITY as usize) as i64,
        )),
        Amount::Times { factor, of } => resolution_count_bound(of).map(|mut bound| {
            bound.multiply(factor);
            bound
        }),
        _ => None,
    }
}

/// CR 608.2c: a filter reading "the chosen" value is evaluated only after
/// its enclosing choice's binding is substituted. A reader without that
/// binding is an error, never a set that silently matches nothing.
pub(super) fn unbound_values(filter: &Pred) -> Result<(), String> {
    fn reads(pred: &Pred) -> bool {
        pred.0.iter().any(|atom| match atom {
            Atom::ChosenValue { .. } => true,
            Atom::AnyOf { alternatives } => alternatives.iter().any(reads),
            _ => false,
        })
    }
    if reads(filter) {
        return Err("chosen value read without its binding".into());
    }
    Ok(())
}

/// The players a player expression denotes for one resolving invocation.
pub(super) enum Players {
    One(PlayerId),
    /// The only denoted player is an illegal target or an absent event
    /// player: the verb is performed on no one (CR 608.2b).
    Nobody,
    /// CR 102.3, 101.4: every opponent of the controller.
    EachOpponent,
}

impl RulesTxn {
    pub(crate) fn execute_kernel(
        &mut self,
        frame: Resolving,
        node: Node,
        source_block: u32,
    ) -> Result<(), String> {
        if matches!(node, Node::Do(Verb::CopySpell { .. })) {
            return self.begin_spell_copies(frame);
        }
        if matches!(node, Node::ChooseSubjects { .. }) {
            self.rules_mut().frame = Frame::ResolutionChoice {
                frame,
                choice: ResolutionChoice::Subjects {},
            };
            return Ok(());
        }
        if let Node::Delayed { capture_from, .. } = &node {
            return self.execute_delayed_trigger(frame, *capture_from);
        }
        if let Node::Do(Verb::MoveCapturedPermanent { to }) = node {
            return self.execute_captured_permanent_move(frame, to, source_block);
        }
        if node.verb().is_some_and(Verb::is_evaluated) {
            return self.begin_kernel_control(frame);
        }
        if !matches!(node, Node::Do(_)) {
            return self.begin_kernel_control(frame);
        }
        if let Node::Do(Verb::InstallReplacement { rule, until }) = &node {
            return self.install_replacement(frame, rule, until, source_block);
        }
        if let Node::Do(Verb::RestrictCombat {
            affects,
            restriction,
            until,
        }) = &node
        {
            return self.kernel_restrict_combat(frame, affects, *restriction, until, source_block);
        }
        if let Node::Do(verb @ Verb::Continuous { .. }) = &node {
            return self.kernel_continuous(frame, verb, source_block);
        }
        let Node::Do(verb) = node else {
            return Err("kernel control node has no audited executor".into());
        };
        match verb {
            Verb::ReturnFromLinkedExile => {
                self.release_linked_exile(self.entry(frame.stack_id)?.source_id()?);
                self.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
            }
            Verb::SetDesignation {
                designation,
                holder,
            } => {
                self.designate_player(&frame, designation, &holder)?;
                self.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
            }
            Verb::GiveCounters {
                player,
                counter,
                amount,
            } => self.give_counters(frame, &player, counter, &amount, source_block),
            Verb::RemoveCounters {
                from: Ref::Target { slot },
                counter,
                amount,
            } => self.remove_counters_from_target(frame, slot, &counter, &amount, source_block),
            Verb::Fight { first, second } => {
                self.execute_fight(frame, &first, &second, source_block)
            }
            Verb::Attach {
                what: Ref::Source,
                to: Ref::Target { slot: 0 },
            } => self.kernel_equip(frame, source_block),
            Verb::AddMana {
                production,
                spend_restriction,
                ..
            } => {
                let entry = self.entry(frame.stack_id)?;
                let player = entry.controller;
                let source = entry.source_id()?;
                let units = self.mana_production_units(player, &production, None, |count| {
                    self.kernel_amount(&frame, count)
                })?;
                let cause = self.instruction_cause(&frame, source_block)?;
                let mut actuals =
                    self.credit_mana_production(player, source, spend_restriction, cause, units)?;
                let outcome = if actuals.len() <= 1 {
                    InstructionOutcome::Effect {
                        actual: actuals.pop(),
                    }
                } else {
                    InstructionOutcome::Kernel {
                        outcomes: actuals
                            .into_iter()
                            .map(|actual| InstructionOutcome::Effect {
                                actual: Some(actual),
                            })
                            .collect(),
                    }
                };
                self.finish_instruction(frame, outcome)
            }
            Verb::Move {
                what: SetExpr::One {
                    object: Ref::Source,
                },
                to: Destination::BattlefieldWithEffects { .. },
            } => self.move_graveyard_source_to_battlefield(frame, source_block),
            // CR 608.2n: the resolving spell shuffles itself as it leaves.
            Verb::Move {
                what: SetExpr::One {
                    object: Ref::Source,
                },
                to: Destination::OwnerLibraryShuffled,
            } => self.shuffle_resolving_spell(frame, source_block),
            _ => Err("kernel verb has no audited executor".into()),
        }
    }

    /// CR 115.3, 608.2b: distinct occurrences may name the same permanent.
    /// The instruction applies its single status change or destruction once.
    pub(in crate::engine) fn legal_kernel_object_targets(
        &self,
        frame: &Resolving,
        slots: &[u32],
    ) -> Result<Vec<ObjectId>, String> {
        let entry = self.entry(frame.stack_id)?;
        if self.program_for(entry)?.variable_target_count().is_some() {
            if slots != [0] {
                return Err("variable target set must read its sole occurrence".into());
            }
            return Ok(entry
                .targets
                .iter()
                .zip(&frame.legal_targets)
                .filter_map(|(&object, &legal)| legal.then_some(object))
                .collect());
        }
        let mut seen = std::collections::BTreeSet::new();
        Ok(slots
            .iter()
            .filter_map(|&slot| {
                let slot = slot as usize;
                if frame.legal_targets.get(slot) != Some(&true) {
                    return None;
                }
                self.bound_object_target(entry, slot)
                    .copied()
                    .filter(|object| seen.insert(*object))
            })
            .collect())
    }

    /// CR 102.2-102.3, 608.2h: how many of `members` pass `test` against
    /// `value`, the number read for the controller.
    pub(super) fn count_players(
        &self,
        frame: &Resolving,
        members: Vec<PlayerId>,
        test: Option<&PlayerTest>,
        value: Option<&Quantity>,
    ) -> Result<Quantity, String> {
        let mut count = 0i64;
        for player in members {
            if let Some(test) = test {
                let value = value.ok_or("missing player test value")?;
                if !test.holds(&self.player_measure(frame, player, &test.measure)?, value) {
                    continue;
                }
            }
            count += 1;
        }
        Ok(Quantity::from(count))
    }

    /// CR 109.4, 402.1: a player's own measure as the step reads it.
    fn player_measure(
        &self,
        frame: &Resolving,
        player: PlayerId,
        measure: &PlayerMeasure,
    ) -> Result<Quantity, String> {
        let count = match measure {
            PlayerMeasure::Controls { filter } => self
                .kernel_set(frame, &ZoneExpr::Battlefield, filter)?
                .0
                .into_iter()
                .filter(|id| self.current(*id).is_ok_and(|o| o.controller == player))
                .count(),
            PlayerMeasure::HandSize => self.player_hand_count(player),
        };
        Ok(Quantity::from(
            i64::try_from(count).map_err(|_| "player measure limit")?,
        ))
    }

    /// CR 608.2h, 109.5: the members of a board-wide or graveyard-wide set,
    /// relative to the invocation's controller, in object order.
    pub(super) fn kernel_set(
        &self,
        frame: &Resolving,
        zone: &ZoneExpr,
        filter: &Pred,
    ) -> Result<(Vec<ObjectId>, bool), String> {
        let graveyards = match zone {
            ZoneExpr::Battlefield => false,
            ZoneExpr::Graveyards => true,
            _ => return Err("kernel set zone has no audited evaluation".into()),
        };
        unbound_values(filter)?;
        let entry = self.entry(frame.stack_id)?;
        let you = entry.controller;
        fn bind_bounds(pred: &mut Pred, x: Option<&Quantity>) -> Result<(), String> {
            for atom in &mut pred.0 {
                if mtg_contracts::kir::mana_value_compares_to_announced_x(atom)
                    && let Atom::ManaValue { value, .. } = atom
                {
                    *value = Amount::fixed(x.ok_or("missing announced set bound")?.clone());
                }
                if let Atom::AnyOf { alternatives } = atom {
                    for alternative in alternatives {
                        bind_bounds(alternative, x)?;
                    }
                }
            }
            Ok(())
        }
        // CR 109.1: a top-level "other" excludes the exact source; the rest
        // of the filter is read as performed.
        let other = mtg_contracts::kir::Atom::IsNot {
            object: Ref::Source,
        };
        let excluded = entry.source.filter(|_| filter.0.contains(&other));
        fn has_bound(pred: &Pred) -> bool {
            pred.0.iter().any(|atom| {
                mtg_contracts::kir::mana_value_compares_to_announced_x(atom)
                    || matches!(atom, Atom::AnyOf { alternatives } if alternatives.iter().any(has_bound))
            })
        }
        let histories: Vec<_> = filter
            .0
            .iter()
            .filter_map(|atom| match atom {
                Atom::History { query, cmp, value } => Some((query, *cmp, value)),
                _ => None,
            })
            .collect();
        let bound;
        let filter = if !histories.is_empty() || excluded.is_some() || has_bound(filter) {
            let mut resolved = filter.clone();
            resolved
                .0
                .retain(|a| *a != other && !matches!(a, Atom::History { .. }));
            bind_bounds(&mut resolved, self.announced_x(entry)?.as_ref())?;
            bound = resolved;
            &bound
        } else {
            filter
        };
        let mut objects = Vec::new();
        for object in self.state.rules.objects.values() {
            if Some(object.id) == excluded
                || !crate::query::matches_zone_pred(&self.object_facts(object), you, zone, filter)
                    .is_yes()
            {
                continue;
            }
            let mut matched = true;
            for (query, cmp, value) in &histories {
                let observed = self.read_history(
                    query,
                    HistoryContext {
                        source: entry.source,
                        candidate_controller: Some(object.controller),
                        ..HistoryContext::for_controller(you)
                    },
                )?;
                if !condition::compare(&observed, *cmp, value) {
                    matched = false;
                    break;
                }
            }
            if matched {
                objects.push(object.id);
            }
        }
        Ok((objects, graveyards))
    }

    pub(super) fn kernel_players(
        &self,
        frame: &Resolving,
        player: &PlayerExpr,
    ) -> Result<Players, String> {
        Ok(match player {
            PlayerExpr::Is {
                who: Ref::Controller { .. },
            } => Players::One(self.entry(frame.stack_id)?.controller),
            PlayerExpr::Is {
                who:
                    Ref::EventPlayer {
                        role: role @ mtg_contracts::kir::EventPlayerRole::ControllerOfEventObject,
                    },
            } => self
                .entry(frame.stack_id)?
                .kind
                .event_binding()?
                .role_player(*role)
                .map_or(Players::Nobody, Players::One),
            PlayerExpr::Is {
                who:
                    Ref::EventPlayer {
                        role: mtg_contracts::kir::EventPlayerRole::AttackingOpponent,
                    },
            } => {
                let entry = self.entry(frame.stack_id)?;
                entry
                    .kind
                    .event_player()?
                    .filter(|player| *player != entry.controller)
                    .map_or(Players::Nobody, Players::One)
            }
            PlayerExpr::Is {
                who: Ref::EventPlayer { .. },
            } => self
                .entry(frame.stack_id)?
                .kind
                .event_player()?
                .map_or(Players::Nobody, Players::One),
            PlayerExpr::Is {
                who: Ref::Target { slot },
            } => {
                let slot = *slot as usize;
                if frame.legal_targets.get(slot) != Some(&true) {
                    Players::Nobody
                } else {
                    Players::One(
                        *self
                            .entry(frame.stack_id)?
                            .player_targets
                            .get(slot)
                            .ok_or("missing kernel player target")?,
                    )
                }
            }
            PlayerExpr::EachOpponent => Players::EachOpponent,
            // CR 702.21a: the controller of the spell or ability that
            // targeted this trigger's permanent.
            PlayerExpr::ControllerOf {
                object: Ref::EventStackObject,
            } => Players::One(self.event_stack_controller(frame.stack_id)?),
            PlayerExpr::ControllerOf {
                object:
                    Ref::EventObject {
                        role: mtg_contracts::kir::EventObjectRole::DealtDamage,
                    },
            } => {
                let binding = self.entry(frame.stack_id)?.kind.event_binding()?;
                let facts = binding
                    .object
                    .as_deref()
                    .ok_or("missing damage source facts")?;
                let player = self
                    .current(facts.object)
                    .ok()
                    .filter(|o| o.present_on_battlefield())
                    .map_or_else(
                        || binding.last_known.as_deref().unwrap_or(facts).controller,
                        |o| o.controller,
                    );
                Players::One(player)
            }
            PlayerExpr::ControllerOf {
                object: Ref::Target { slot },
            } => {
                if frame.legal_targets.get(*slot as usize) != Some(&true) {
                    Players::Nobody
                } else {
                    Players::One(self.kernel_target_facts(frame, *slot)?.controller())
                }
            }
            _ => return Err("kernel player expression has no audited evaluation".into()),
        })
    }

    fn kernel_target_facts<'a>(
        &self,
        frame: &'a Resolving,
        slot: u32,
    ) -> Result<&'a removal::TargetFacts, String> {
        frame
            .target_facts
            .get(slot as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| "missing current or last-known target facts".into())
    }

    fn count_graveyard(&self, owner: PlayerId, you: PlayerId, filter: &Pred) -> usize {
        if let Some(last) = &self.state.rules.players[owner.0 as usize].last_known {
            return last
                .graveyard
                .iter()
                .filter(|facts| {
                    let card = triggers::Frozen {
                        facts,
                        token: false,
                        commander: None,
                        live: false,
                    };
                    crate::query::matches_zone_pred(&card, you, &ZoneExpr::Graveyards, filter)
                        .is_yes()
                })
                .count();
        }
        self.state
            .rules
            .objects
            .values()
            .filter(|object| {
                object.zone == (Zone::Graveyard { owner })
                    && crate::query::matches_zone_pred(
                        &self.object_facts(object),
                        you,
                        &ZoneExpr::Graveyards,
                        filter,
                    )
                    .is_yes()
            })
            .count()
    }

    pub(in crate::engine) fn greatest_stat(
        &self,
        objects: Vec<ObjectId>,
        stat: mtg_contracts::kir::Stat,
    ) -> Result<Quantity, String> {
        let mut greatest: Option<Quantity> = None;
        for object in objects {
            let c = self.characteristics(object)?;
            let value = match stat {
                mtg_contracts::kir::Stat::Power => c.power.unwrap_or_default(),
                mtg_contracts::kir::Stat::Toughness => c.toughness.unwrap_or_default(),
                mtg_contracts::kir::Stat::ManaValue => c.printed_mana_value(),
            };
            greatest = Some(match greatest {
                Some(previous) => previous.max(value),
                None => value,
            });
        }
        Ok(greatest.unwrap_or_default())
    }

    /// The X an entry's instructions read. CR 107.3m: an ability triggered
    /// by its source's entry reads the X of the spell whose resolution made
    /// that entry (cast or copied, CR 707.10); any other entry, including a
    /// created token's, supplies 0 (CR 107.3g). A spell or activated ability
    /// reads its own announced X; any other trigger has none.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    pub(crate) fn announced_x(&self, entry: &StackInstance) -> Result<Option<Quantity>, String> {
        match &entry.kind {
            StackKind::Triggered {
                witness: TriggerEventWitness::ZoneChange { member, change },
                ..
            } if entry.source == Some(change.successor) => {
                self.state.rules.history.entry_x(member, change).map(Some)
            }
            StackKind::Triggered {
                witness: TriggerEventWitness::TokenEntered { object },
                ..
            } if entry.source == Some(*object) => Ok(Some(Quantity::zero())),
            StackKind::Triggered { .. } => Ok(None),
            _ => Ok(entry.x.clone()),
        }
    }

    pub(super) fn kernel_amount(
        &self,
        frame: &Resolving,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        match amount {
            Amount::Fixed { value } => Ok(value.clone()),
            Amount::Var {
                of: Ref::AnnouncedX,
            } => self
                .announced_x(self.entry(frame.stack_id)?)?
                .ok_or("missing announced X".into()),
            // CR 608.2h: the number of matching battlefield objects now.
            Amount::Count {
                set: SetExpr::Matching { zone, filter },
            } => {
                let count = match zone {
                    ZoneExpr::Battlefield | ZoneExpr::Graveyards => {
                        self.kernel_set(frame, zone, filter)?.0.len()
                    }
                    ZoneExpr::Graveyard { of } if of.is_you() => {
                        unbound_values(filter)?;
                        let owner = self.entry(frame.stack_id)?.controller;
                        self.count_graveyard(owner, owner, filter)
                    }
                    ZoneExpr::Hand { of } if of.is_you() && filter.0.is_empty() => {
                        self.player_hand_count(self.entry(frame.stack_id)?.controller)
                    }
                    _ => return Err("kernel count set has no audited evaluation".into()),
                };
                Ok(Quantity::from(
                    i64::try_from(count).map_err(|_| "kernel count exceeds object limit")?,
                ))
            }
            // CR 608.2h: the greatest current power or toughness (CR 613.4)
            // or mana value (CR 202.3) among the matching permanents. Zero
            // when none match, and never below zero (CR 107.1b).
            Amount::Greatest {
                set:
                    SetExpr::Matching {
                        zone: zone @ ZoneExpr::Battlefield,
                        filter,
                    },
                stat,
            } => Ok(self
                .greatest_stat(self.kernel_set(frame, zone, filter)?.0, *stat)?
                .max(Quantity::zero())),
            // CR 122.1, 608.2h: the source's counters now, or as it last
            // existed on the battlefield.
            Amount::CountersOn {
                object: Ref::Source,
                counter,
            } => Ok(self
                .source_facts(self.entry(frame.stack_id)?)?
                .counter_balance(counter.as_ref())),
            Amount::Times { factor, of } => {
                let mut value = self.kernel_amount(frame, of)?;
                value.multiply(factor);
                Ok(value)
            }
            // CR 700.5: the controller's devotion as the verb reads it.
            Amount::Devotion { player, colors } if player.is_you() => {
                let player = self.entry(frame.stack_id)?.controller;
                if let Some(last) = &self.state.rules.players[player.0 as usize].last_known {
                    let mask = Characteristics::devotion_color_mask(colors.iter().copied());
                    Ok(Quantity::from(
                        last.devotion
                            .iter()
                            .filter(|(pips, _)| pips & mask != 0)
                            .map(|(_, count)| i64::from(*count))
                            .sum::<i64>(),
                    ))
                } else {
                    self.devotion(player, colors)
                }
            }
            Amount::History { query } => {
                let entry = self.entry(frame.stack_id)?;
                let event = match &entry.kind {
                    StackKind::Triggered { witness, .. } => witness.history_id(),
                    _ => None,
                };
                let event_player = match &entry.kind {
                    StackKind::Triggered { witness, .. } => witness.event_player(),
                    _ => None,
                };
                self.read_history(
                    query,
                    HistoryContext {
                        source: entry.source,
                        event: event.as_ref(),
                        event_player,
                        cast: Some(entry.id),
                        ..HistoryContext::for_controller(entry.controller)
                    },
                )
            }
            Amount::Difference {
                minuend,
                subtrahend,
            } => {
                let mut result = self.kernel_amount(frame, minuend)?;
                result.subtract(&self.kernel_amount(frame, subtrahend)?);
                Ok(result)
            }
            // CR 509.1g, 506.4, 702.23a-b: the creatures still blocking the
            // exact source now, read once; a blocker removed from combat or
            // phased out no longer blocks it (CR 702.26b).
            Amount::BlockersOf {
                object: Ref::Source,
                beyond,
            } => {
                let source = self.entry(frame.stack_id)?.source_id()?;
                let blocking = self
                    .state
                    .rules
                    .combat
                    .iter()
                    .find(|a| a.attacker == source)
                    .map_or(0, |a| {
                        a.blockers
                            .iter()
                            .filter(|b| {
                                self.state.rules.blocking_creatures.contains(b)
                                    && self
                                        .current(**b)
                                        .is_ok_and(|o| o.id == **b && o.present_on_battlefield())
                            })
                            .count()
                    });
                let count = blocking.saturating_sub(*beyond as usize);
                Ok(Quantity::from(
                    i64::try_from(count).map_err(|_| "blocker count limit")?,
                ))
            }
            // CR 102.2-102.3, 800.4a: the controller's opponents or all
            // players still in the game, those passing the test if any.
            Amount::CountPlayers {
                players: players @ (PlayerExpr::EachOpponent | PlayerExpr::EachPlayer),
                such_that,
            } => {
                let controller = self.entry(frame.stack_id)?.controller;
                let members = match players {
                    PlayerExpr::EachOpponent => self.opponents(controller),
                    _ => self.live_players(),
                };
                let value = match such_that {
                    Some(test) => Some(self.kernel_amount(frame, &test.value)?),
                    None => None,
                };
                self.count_players(frame, members, such_that.as_ref(), value.as_ref())
            }
            Amount::StatOf {
                object: Ref::Target { slot },
                stat: mtg_contracts::kir::Stat::ManaValue,
            } => Ok(self.kernel_target_facts(frame, *slot)?.mana_value().clone()),
            Amount::StatOf {
                object: Ref::Target { slot },
                stat: mtg_contracts::kir::Stat::Power,
            } => self
                .kernel_target_facts(frame, *slot)?
                .power()
                .cloned()
                .map(|power| power.max(Quantity::zero()))
                .ok_or_else(|| "measured target has no power".into()),
            Amount::StatOf {
                object: Ref::Target { slot },
                stat: mtg_contracts::kir::Stat::Toughness,
            } => Ok(self
                .kernel_target_facts(frame, *slot)?
                .toughness()
                .cloned()
                .unwrap_or_default()
                .max(Quantity::zero())),
            Amount::StatOf {
                object: Ref::Source,
                stat,
            } => {
                let facts = self.source_facts(self.entry(frame.stack_id)?)?;
                let value = match stat {
                    mtg_contracts::kir::Stat::ManaValue => {
                        facts.characteristics.printed_mana_value()
                    }
                    mtg_contracts::kir::Stat::Power => {
                        facts.characteristics.power.unwrap_or_default()
                    }
                    mtg_contracts::kir::Stat::Toughness => {
                        facts.characteristics.toughness.unwrap_or_default()
                    }
                };
                Ok(value.max(Quantity::zero()))
            }
            _ => Err("kernel amount has no audited evaluation".into()),
        }
    }
}
