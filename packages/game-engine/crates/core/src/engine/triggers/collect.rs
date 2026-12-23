use super::*;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn collect_flip_triggers(
        &mut self,
        outcome: u64,
        player: PlayerId,
        won: bool,
    ) -> Result<(), String> {
        collect_flip_triggers(self, outcome, player, won)
    }

    #[inline]
    pub(crate) fn stack_limit(&self) -> usize {
        stack_limit(self)
    }

    // CR 603.2c/603.10/701.26a-b: observe a committed tap or untap. Entry
    // tapped or untapped, an attempted tap of a tapped object, a stun
    // counter's replaced untap and mana reversal have no tap occurrence.
    // The player who caused the change is irrelevant.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn tap_witness(
        &self,
        object: ObjectId,
        untapped: bool,
    ) -> Result<Option<TriggerEventWitness>, String> {
        tap_witness(self, object, untapped)
    }

    // CR 701.37, 702.37e, 708.8: observe the permanent after its change,
    // with the abilities it now has. Entry abilities do not trigger.
    #[inline]
    pub(super) fn status_witness(
        &self,
        status: mtg_contracts::kir::ObjectStatus,
        object: ObjectId,
    ) -> Result<Option<TriggerEventWitness>, String> {
        status_witness(self, status, object)
    }

    /// The witness a creation, entry or movement member offers matching:
    /// a zone change, a token entering without a move, or a permanent
    /// leaving the game (CR 603.6a, 603.6c, 111.13).
    #[inline]
    pub(in crate::engine) fn actual_witness(actual: &Actual) -> Option<TriggerEventWitness> {
        actual_witness(actual)
    }

    // CR 603.2c/603.3a/603.10a: one match per actual occurrence, with
    // pre-event lookback for dies and post-event observers for enters. An
    // atomic simultaneous group shares one observer view, including sources
    // that die together. LeaveGame/exile/replaced command moves are not dies.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(crate) fn collect_triggers(
        &mut self,
        before: &RulesTxn,
        occurrences: &[OccurrenceResult],
        actuals: &[Vec<Actual>],
        public_order: &[ObjectId],
    ) -> Result<(), String> {
        collect_triggers(self, before, occurrences, actuals, public_order)
    }

    // CR 601.2i/603.2g/603.3: only the complete successful casting path calls
    // this, after every cost and the real SpellCast event, before priority/SBAs.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    /// CR 115.9b, 601.2c: the cast spell's announced targets that are
    /// permanents still on the battlefield, in announcement order.
    #[inline]
    pub(super) fn present_targets<'a>(
        &'a self,
        cast: &'a CastOccurrence,
    ) -> impl Iterator<Item = &'a Object> {
        present_targets(self, cast)
    }

    #[inline]
    pub(crate) fn collect_cast_triggers(&mut self, entry: &StackInstance) -> Result<(), String> {
        collect_cast_triggers(self, entry)
    }

    /// CR 603.2c, 707.10: one spell copy was put onto the stack.
    #[inline]
    pub(crate) fn collect_copy_triggers(&mut self, copy: StackId) -> Result<(), String> {
        collect_copy_triggers(self, copy)
    }

    /// CR 602.2, 603.2: one non-mana activation was put onto the stack.
    #[inline]
    pub(crate) fn collect_activation_triggers(
        &mut self,
        activation: StackId,
        player: PlayerId,
    ) -> Result<(), String> {
        collect_activation_triggers(self, activation, player)
    }

    /// CR 106.6, 603.7a, 603.7e: each spent unit whose mana ability created
    /// a delayed trigger triggers it when its spell matches, controlled by
    /// that ability's controller, the caster whose pool held the unit. Its
    /// source is the producer, read now or as it last existed (CR 608.2h).
    #[inline]
    pub(super) fn collect_mana_spent_triggers(
        &mut self,
        cast: CastOccurrence,
    ) -> Result<(), String> {
        collect_mana_spent_triggers(self, cast)
    }

    /// CR 205.3m, 608.2h: read types from the objects in an audited set.
    #[inline]
    pub(super) fn set_creature_types(
        &self,
        player: PlayerId,
        set: &kir::SetExpr,
    ) -> Result<CreatureTypeSet, String> {
        set_creature_types(self, player, set)
    }
}

fn stack_limit(_txn: &RulesTxn) -> usize {
    #[cfg(feature = "testkit")]
    if let Some(limit) = _txn.prepared.stack_limit {
        return limit;
    }
    capacities::STACK_LIMIT
}

fn tap_witness(
    txn: &RulesTxn,
    object: ObjectId,
    untapped: bool,
) -> Result<Option<TriggerEventWitness>, String> {
    let current = txn.current(object)?;
    if !current.present_on_battlefield() || current.tapped == untapped {
        return Ok(None);
    }
    Ok(Some(TriggerEventWitness::Tapped {
        payment: None,
        object: Box::new(txn.object_before(object)?),
        untapped,
    }))
}

/// Whether a permanent or graveyard card has a trigger, printed or granted,
/// on an event `watches` accepts, so unobserved events record no witness.
fn observed(txn: &RulesTxn, watches: impl Fn(&EventPattern) -> bool) -> Result<bool, String> {
    for object in txn.state.rules.objects.values() {
        if (object.present_on_battlefield() || matches!(object.zone, Zone::Graveyard { .. }))
            && observes(txn, object.id, &watches)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn observes(
    txn: &RulesTxn,
    object: ObjectId,
    watches: impl Fn(&EventPattern) -> bool,
) -> Result<bool, String> {
    Ok(txn
        .object_triggered_abilities(object)?
        .into_iter()
        .any(|held| held.definition.condition.event_alternatives().any(&watches)))
}

fn status_witness(
    txn: &RulesTxn,
    status: mtg_contracts::kir::ObjectStatus,
    object: ObjectId,
) -> Result<Option<TriggerEventWitness>, String> {
    let current = txn.current(object)?;
    if !current.present_on_battlefield() {
        return Ok(None);
    }
    let watches = |pattern: &EventPattern| matches!(pattern, EventPattern::BecomesStatus { status: expected, .. } if *expected == status);
    let watched = if status.watched_by_others() {
        current.face_down.is_none() && observed(txn, watches)?
    } else {
        observes(txn, object, watches)?
    };
    Ok(if watched {
        Some(TriggerEventWitness::BecameStatus {
            status,
            object: Box::new(txn.object_before(object)?),
        })
    } else {
        None
    })
}

fn actual_witness(actual: &Actual) -> Option<TriggerEventWitness> {
    match actual.facet(FacetKind::Moved) {
        Some(Facet::Moved { change, .. }) => Some(TriggerEventWitness::ZoneChange {
            member: actual.id.clone(),
            change: change.clone(),
            card: None,
            part: None,
        }),
        Some(Facet::LeftGame {
            object,
            prior: Some(_),
            owner,
            ..
        }) => Some(TriggerEventWitness::PermanentLeftGame {
            object: *object,
            owner: *owner,
        }),
        Some(_) => None,
        None => actual
            .entrant()
            .map(|object| TriggerEventWitness::TokenEntered { object }),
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

/// CR 509.3a-d,f, 509.4: becoming a blocker, forming a pair and becoming
/// blocked are independent transitions, each counted once in a settlement.
#[derive(Default)]
pub struct BlockingChanges {
    pub blockers: BTreeSet<ObjectId>,
    pub pairs: BTreeSet<(ObjectId, ObjectId)>,
    pub attackers: BTreeSet<ObjectId>,
}

impl BlockingChanges {
    pub fn collect(
        &mut self,
        after: &RulesTxn,
        before: &RulesTxn,
        occurrence: &OccurrenceResult,
        witnesses: &mut Vec<TriggerEventWitness>,
    ) -> Result<(), String> {
        for &(blocker, attacker) in &occurrence.actual.blocks {
            let was = before
                .state
                .rules
                .combat
                .iter()
                .find(|a| a.attacker == attacker);
            let Some(now) = after
                .state
                .rules
                .combat
                .iter()
                .find(|a| a.attacker == attacker && a.blocked && a.blockers.contains(&blocker))
            else {
                return Err("unestablished blocking pair".into());
            };
            if was.is_some_and(|a| a.blockers.contains(&blocker))
                || !self.pairs.insert((blocker, attacker))
            {
                continue;
            }
            // A new incarnation entering blocking never "blocks". An effect
            // assigning an existing creature uses its pre-event status.
            let entering = occurrence
                .actual
                .moves()
                .any(|m| m.successor == blocker && m.destination == Zone::Battlefield);
            let b = Box::new(if entering { after } else { before }.object_before(blocker)?);
            let a = Box::new(before.object_before(attacker)?);
            if !entering {
                witnesses.push(TriggerEventWitness::BlockedCreature {
                    controller_at_match: b.controller,
                    blocker: b.clone(),
                    attacker: a.clone(),
                });
            }
            witnesses.push(TriggerEventWitness::BlockedByCreature {
                controller_at_match: a.controller,
                attacker: a.clone(),
                blocker: b.clone(),
            });
            if !entering
                && !before.state.rules.blocking_creatures.contains(&blocker)
                && self.blockers.insert(blocker)
            {
                witnesses.push(TriggerEventWitness::Blocked {
                    controller_at_match: b.controller,
                    blocker: b,
                });
            }
            if was.is_some_and(|old| !old.blocked) && self.attackers.insert(attacker) {
                witnesses.push(TriggerEventWitness::BecameBlocked {
                    controller_at_match: a.controller,
                    attacker: a,
                    defender: now.defender,
                });
            }
        }
        Ok(())
    }
}

/// CR 615.13: what each prevention effect prevented of the damage this event
/// would have dealt to each player, however many sources would deal it. Damage
/// whose recipient left is neither dealt nor prevented.
fn prevented_damage(
    group: &DamageGroup,
    settled: &DamageSettlement,
) -> impl Iterator<Item = TriggerEventWitness> {
    let mut prevented: Vec<(EffectKey, PlayerId, Quantity)> = vec![];
    for (hit, recipient, application) in group.received() {
        let DamageRecipient::Player { player } = recipient else {
            continue;
        };
        if settled.cancelled.contains(&hit.id) || application.prevented <= Quantity::zero() {
            continue;
        }
        let same = |row: &&mut (EffectKey, PlayerId, Quantity)| {
            (row.0, row.1) == (application.effect, player)
        };
        match prevented.iter_mut().find(same) {
            Some((_, _, amount)) => amount.add(&application.prevented),
            None => prevented.push((application.effect, player, application.prevented.clone())),
        }
    }
    let rows = prevented.into_iter().zip(0..);
    rows.map(
        |((_, player, amount), ordinal)| TriggerEventWitness::DamagePrevented {
            player,
            amount,
            ordinal,
            controller_at_match: player,
        },
    )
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
    let wave = (!public_order.is_empty()).then(|| {
        order_wave_members((0..occurrences.len()).collect(), |&i| {
            occurrences[i]
                .actual
                .moves()
                .filter_map(|movement| rank(movement.successor))
                .min()
        })
    });
    let mut blocking = BlockingChanges::default();
    for i in (0..occurrences.len()).map(|i| wave.as_ref().map_or(i, |wave| wave[i])) {
        let (occurrence, members) = (&occurrences[i], &actuals[i]);
        let mut taps = members
            .iter()
            .filter_map(|member| match member.facet(FacetKind::TapStatus) {
                Some(Facet::TapStatus { object, tapped, .. }) => {
                    Some((*object, !*tapped, &member.id))
                }
                _ => None,
            })
            .peekable();
        let tap_observed = taps.peek().is_some()
            && observed(txn, |pattern| {
                matches!(
                    pattern,
                    EventPattern::BecomesTapped {
                        activator: None,
                        ..
                    }
                )
            })?;
        let mut witnesses = match &occurrence.proposed {
            // CR 508.1f-m/508.2a-b/508.3a/508.4, 603.2c/g: only
            // the completed, validated declaration is an attack event.
            // Each member shares the real batch occurrence but freezes its
            // own exact attacker/defender. Taps, combat flags and entry
            // attacking never fabricate occurrences. Capture pre-event
            // attacker facts, not mutable later combat membership.
            // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
            ProposedEvent::DeclareAttackers { .. } => {
                let active = before
                    .state
                    .rules
                    .active
                    .ok_or("attack declaration has no active player")?;
                let mut witnesses = Vec::new();
                let mut declared = Vec::with_capacity(occurrence.actual.attacks.len());
                let mut by_defender: BTreeMap<_, Vec<_>> = BTreeMap::new();
                // CR 508.1k, 508.1m, 506.5, 702.149a, 702.105a:
                // only the actual attackers count. Power and life read
                // the completed declaration, after its costs and taps.
                let life = |p: PlayerId| &txn.state.rules.players[p.0 as usize].life;
                let most_life = txn.apnap_players().into_iter().map(life).max();
                for (attacker, defender, planeswalker) in &occurrence.actual.attacks {
                    let current = txn.object_before(*attacker)?;
                    if current.controller != active
                        || !current.characteristics.has_type(CardKind::Creature)
                    {
                        continue;
                    }
                    // CR 508.1b, 508.3a, 508.5, 506.4c: keep the
                    // announced destination even if payment removed the
                    // planeswalker from combat before the declaration settled.
                    let destination = match planeswalker {
                        Some(object) => AttackDestination::Planeswalker {
                            object: *object,
                            controller: *defender,
                        },
                        None => AttackDestination::Player {
                            player: *defender,
                            most_life: txn.is_live(*defender) && most_life == Some(life(*defender)),
                        },
                    };
                    let row = DeclaredAttacker {
                        attacker: current,
                        defender: destination,
                    };
                    by_defender
                        .entry(destination.key())
                        .or_default()
                        .push(row.clone());
                    declared.push(row);
                }
                let greatest_power = declared
                    .iter()
                    .filter_map(|row| row.attacker.characteristics.power.as_ref())
                    .max();
                for row in &declared {
                    let attacker = row.attacker.object;
                    // Consume only the declaration's CR 508.1f taps.
                    if taps
                        .next_if(|&(object, untapped, _)| object == attacker && !untapped)
                        .is_some()
                        && tap_observed
                        && let Some(tap) = txn.tap_witness(attacker, false)?
                    {
                        witnesses.push(tap);
                    }
                    witnesses.push(TriggerEventWitness::CreatureAttacked {
                        attacker: Box::new(before.object_before(attacker)?),
                        defender: row.defender,
                        alone: declared.len() == 1,
                        outpowered: row.attacker.characteristics.power.as_ref().is_some_and(
                            |own| greatest_power.is_some_and(|greatest| greatest > own),
                        ),
                    });
                }
                for attackers in by_defender.into_values() {
                    witnesses.push(TriggerEventWitness::AttackDeclared {
                        player: active,
                        attackers,
                        per_defender: true,
                    });
                }
                if !declared.is_empty() {
                    witnesses.push(TriggerEventWitness::AttackDeclared {
                        player: active,
                        attackers: declared,
                        per_defender: false,
                    });
                }
                witnesses
            }
            // CR 509.1h, 509.3g, 802.4: one declaration for each actual
            // defending player. A previously blocked attacker stays blocked.
            ProposedEvent::DeclareBlockers { player, .. } => txn
                .state
                .rules
                .combat
                .iter()
                .filter(|attack| attack.defender == *player && !attack.blocked)
                .map(|attack| {
                    let attacker = txn.object_before(attack.attacker)?;
                    Ok(TriggerEventWitness::AttackerUnblocked {
                        defender: *player,
                        controller_at_match: attacker.controller,
                        attacker: Box::new(attacker),
                    })
                })
                .collect::<Result<Vec<_>, String>>()?,
            // CR 732.1a: from neither, night didn't become day.
            ProposedEvent::SetDayNight { to } => (before.state.rules.day_night)
                .filter(|was| was != to)
                .map(|_| TriggerEventWitness::DayNightChanged { to: *to })
                .into_iter()
                .collect(),
            ProposedEvent::ChangeFace { object, change } => txn
                .status_witness(
                    match change {
                        FaceChange::RevealFront => kir::ObjectStatus::FaceUp,
                        FaceChange::OtherPrintedFace => kir::ObjectStatus::Transformed,
                    },
                    *object,
                )?
                .into_iter()
                .collect(),
            // CR 702.140d: every component's ability triggers.
            ProposedEvent::Mutate { object, .. } => txn
                .status_witness(mtg_contracts::kir::ObjectStatus::Mutated, *object)?
                .into_iter()
                .collect(),
            // CR 603.10: read the grant after the new level takes effect.
            ProposedEvent::SetClassLevel { object, level } => txn
                .status_witness(
                    mtg_contracts::kir::ObjectStatus::ClassLevel(*level),
                    *object,
                )?
                .into_iter()
                .collect(),
            ProposedEvent::DesignateObject {
                object,
                designation,
                ..
            } => txn
                .status_witness(
                    mtg_contracts::kir::ObjectStatus::Designated(*designation),
                    *object,
                )?
                .into_iter()
                .collect(),
            // CR 603.2b/503.1a/504.1/117.5: collect at the actual
            // boundary; EnterStep still owns the normal draw/replacement.
            // Stabilization/APNAP placement follows those entry actions.
            ProposedEvent::TurnTransition { advance } => {
                vec![TriggerEventWitness::StepBegan {
                    turn: advance.next.clone(),
                    owner: advance.owner,
                    active: txn.state.rules.active,
                }]
            }
            _ => vec![],
        };
        if let (ProposedEvent::Damage { group }, Some(settled)) =
            (&occurrence.proposed, &occurrence.actual.damage)
        {
            witnesses.extend(prevented_damage(group, settled));
        }
        for member in members {
            // CR 120.4b, 120.8, 510.2, 603.2g, 615.6: only positive
            // published hits witness damage dealt by a source.
            // Witness collection queues triggers without changing the
            // battlefield appearance already visible after this occurrence.
            if let Some(Facet::Damage {
                transaction,
                kind,
                hit,
                resolving_source,
                ..
            }) = member.facet(FacetKind::Damage)
                && hit.amount > Quantity::zero()
            {
                witnesses.push(TriggerEventWitness::DamageDealt {
                    kind: *kind,
                    transaction: *transaction,
                    damage: hit.clone(),
                    match_source: txn.settled_damage_source(hit, resolving_source.as_deref())?,
                    match_recipient: None,
                });
            }
        }
        for member in members {
            if let Some(Facet::Draw {
                player,
                status: DrawStatus::Completed,
            }) = member.facet(FacetKind::Draw)
            {
                witnesses.push(TriggerEventWitness::CardDrawn {
                    player: *player,
                    controller_at_match: *player,
                    member: member.id.clone(),
                });
            }
            if let Some(&Facet::StaticApplied { object, ability }) =
                member.facet(FacetKind::StaticApplied)
            {
                witnesses.push(TriggerEventWitness::StaticApplied {
                    object,
                    ability,
                    // CR 108.4: a card in no zone where it has a
                    // controller has its owner's abilities.
                    controller_at_match: match txn.current(object) {
                        Ok(o) if o.present_on_battlefield() => o.controller,
                        _ => {
                            txn.state
                                .rules
                                .cards
                                .get(&object.card)
                                .ok_or("missing static-applied card")?
                                .owner
                        }
                    },
                    member: member.id.clone(),
                });
            }
            if let Some(Facet::KeywordAction {
                player,
                action,
                completion,
            }) = member.facet(FacetKind::KeywordAction)
            {
                witnesses.push(TriggerEventWitness::KeywordAction {
                    player: *player,
                    action: *action,
                    // CR 603.10, 608.2h. Test the completed action against the
                    // current incarnation or its last battlefield appearance.
                    chosen: completion.as_deref().and_then(CompletedAction::chosen),
                    participant: completion
                        .as_deref()
                        .and_then(CompletedAction::object)
                        .map(|start| {
                            if txn
                                .current(start.object)
                                .is_ok_and(|o| o.present_on_battlefield())
                            {
                                txn.object_before(start.object).map(Box::new)
                            } else {
                                Ok(Box::new(start.clone()))
                            }
                        })
                        .transpose()?,
                    controller_at_match: *player,
                    member: member.id.clone(),
                });
            }
        }
        // Creation, entry and movement match their facets, never the
        // outcome or batch cause.
        // CR 731.3: a merged permanent leaves once, and each of its cards is
        // put into a graveyard.
        for whole in members.iter().filter_map(RulesTxn::actual_witness) {
            let parts = whole.parts();
            witnesses.push(whole);
            witnesses.extend(parts.into_iter().filter(|w| w.involves_graveyard()));
        }
        // CR 709.5h: a Room entering with a door unlocked unlocks it then;
        // phasing in is no move and unlocks nothing.
        for member in members {
            if let Some(Facet::Moved { change, .. }) = member.facet(FacetKind::Moved)
                && change.destination == Zone::Battlefield
                && let Ok(entrant) = txn.current(change.successor)
            {
                for &half in &entrant.designations.unlocked {
                    witnesses.extend(txn.status_witness(
                        mtg_contracts::kir::ObjectStatus::Designated(
                            mtg_contracts::kir::ObjectDesignation::Unlocked { half: half.into() },
                        ),
                        change.successor,
                    )?);
                }
            }
        }
        for (object, untapped, member) in taps.filter(|_| tap_observed) {
            let Some(mut tap) = txn.tap_witness(object, untapped)? else {
                continue;
            };
            if let Some(proof) = &occurrence.actual.contribution
                && let TriggerEventWitness::Tapped { payment, .. } = &mut tap
            {
                *payment = proof.witness(txn, member)?.map(Box::new);
            }
            witnesses.push(tap);
        }
        // CR 119.9, 120.3f: each source's positive life gain is its own
        // life-gain event; lifelink gains arrive grouped by source.
        for member in members {
            let Some(Facet::Life(change)) = member.facet(FacetKind::Life) else {
                continue;
            };
            if change.current > change.previous {
                witnesses.push(TriggerEventWitness::LifeGained {
                    player: change.player,
                    amount: change.amount(),
                    controller_at_match: change.player,
                    member: member.id.clone(),
                });
            }
        }
        blocking.collect(txn, before, occurrence, &mut witnesses)?;
        // CR 120.3, 603.2c: each permanent dealt positive damage by this
        // simultaneous event, once however many sources dealt it.
        let damaged = members.iter().filter_map(|member| {
            let Some(Facet::Damage { kind, hit, .. }) = member.facet(FacetKind::Damage) else {
                return None;
            };
            match hit.recipient {
                DamageRecipient::Permanent { object } => Some((*kind, object, &hit.amount)),
                DamageRecipient::Player { .. } => None,
            }
        });
        let mut totals: Vec<(DamageKind, ObjectId, Quantity)> = Vec::new();
        for (kind, object, amount) in damaged {
            match totals.iter_mut().find(|(_, seen, _)| *seen == object) {
                Some((_, _, total)) => total.add(amount),
                None => totals.push((kind, object, amount.clone())),
            }
        }
        for (kind, object, amount) in totals {
            if before
                .current(object)
                .is_ok_and(|o| o.present_on_battlefield())
            {
                let facts = before.object_before(object)?;
                witnesses.push(TriggerEventWitness::PermanentDamaged {
                    kind,
                    controller_at_match: facts.controller,
                    recipient: Box::new(facts),
                    amount,
                });
            }
        }
        // CR 701.9a, 701.21a, 702.29d: the action and the move share
        // one member. Cycle and discard are two predicates on one witness.
        for member in members {
            match member.facet(FacetKind::ZoneAction) {
                Some(Facet::ZoneAction(ZoneAction::Sacrifice { player })) => {
                    let (prior, _) = member.departure().ok_or("missing sacrifice prior")?;
                    witnesses.push(TriggerEventWitness::Sacrificed {
                        player: *player,
                        object: Box::new(prior.clone()),
                        controller_at_match: *player,
                    });
                }
                Some(Facet::ZoneAction(ZoneAction::Discard { player, cycled })) => {
                    witnesses.push(TriggerEventWitness::Discarded {
                        player: *player,
                        movement: member
                            .zone_change()
                            .ok_or("missing discard movement")?
                            .clone(),
                        controller_at_match: *player,
                        cycled: *cycled,
                        card: None,
                        member: member.id.clone(),
                    });
                }
                _ => {}
            }
            // CR 701.17a, 603.2c: a mill action that moved a card.
            if let Some(Facet::Mill { player, .. }) = member.facet(FacetKind::Mill) {
                let movements: Vec<_> = members
                    .iter()
                    .filter_map(|moved| moved.zone_change())
                    .filter(|moved| moved.from == (Zone::Library { owner: *player }))
                    .cloned()
                    .collect();
                if !movements.is_empty() {
                    witnesses.push(TriggerEventWitness::Milled {
                        player: *player,
                        movements,
                        controller_at_match: *player,
                        card: None,
                        member: member.id.clone(),
                    });
                }
            }
        }
        // CR 116.2a, 305.4: the played land's own entry move is the play;
        // a land an effect puts onto the battlefield isn't played.
        for member in members {
            if let BatchCause::LandPlay { player, source, .. } = &member.cause
                && let Some(movement) = member.zone_change()
                && movement.previous.card == source.card
                && movement.previous.incarnation == source.incarnation
                && movement.destination == Zone::Battlefield
            {
                witnesses.push(TriggerEventWitness::LandPlayed {
                    player: *player,
                    movement: movement.clone(),
                    controller_at_match: *player,
                    land: None,
                    member: member.id.clone(),
                });
            }
        }
        for member in members {
            if let Some(Facet::ManaProduced {
                recipient,
                production,
            }) = member.facet(FacetKind::ManaProduced)
                && production.producer_at_tap.is_some()
            {
                witnesses.push(TriggerEventWitness::ManaProduced {
                    member: member.id.clone(),
                    recipient: *recipient,
                    production: production.clone(),
                });
            }
            if let Some(change) = member.counters()
                && let CounterHolder::Object { object, .. } = change.holder
                && change.current != change.previous
                && txn.current(object).is_ok_and(Object::holds_counters)
            {
                witnesses.push(TriggerEventWitness::CounterChanged {
                    member: member.id.clone(),
                    change: Box::new(change.clone()),
                    holder: Box::new(txn.object_before(object)?),
                    ordinal: None,
                });
            }
        }
        if !public_order.is_empty() {
            witnesses = order_wave_members(witnesses, |witness| match witness {
                TriggerEventWitness::ZoneChange { change, .. } => rank(change.successor),
                TriggerEventWitness::Discarded { movement, .. } => rank(movement.successor),
                _ => None,
            });
        }
        let mut seen = BTreeSet::new();
        let batch = TriggerOccurrenceId::Batch(occurrence.id.clone());
        for witness in witnesses {
            txn.collect_designation_trigger(&occurrence.id, &witness)?;
            txn.collect_delayed_triggers(before, &batch, &witness)?;
            if witness.enters()
                || matches!(
                    witness,
                    TriggerEventWitness::StepBegan { .. }
                        | TriggerEventWitness::DayNightChanged { .. }
                        | TriggerEventWitness::CreatureAttacked { .. }
                        | TriggerEventWitness::AttackDeclared { .. }
                        | TriggerEventWitness::CardDrawn { .. }
                        | TriggerEventWitness::StaticApplied { .. }
                        | TriggerEventWitness::AttackerUnblocked { .. }
                        | TriggerEventWitness::DamageDealt { .. }
                        | TriggerEventWitness::Tapped { .. }
                        | TriggerEventWitness::ManaProduced { .. }
                        | TriggerEventWitness::BecameStatus { .. }
                        | TriggerEventWitness::LifeGained { .. }
                        | TriggerEventWitness::Discarded { .. }
                        | TriggerEventWitness::Milled { .. }
                        | TriggerEventWitness::KeywordAction { .. }
                        | TriggerEventWitness::LandPlayed { .. }
                        | TriggerEventWitness::Sacrificed { .. }
                        | TriggerEventWitness::Blocked { .. }
                        | TriggerEventWitness::BlockedCreature { .. }
                        | TriggerEventWitness::BlockedByCreature { .. }
                        | TriggerEventWitness::BecameBlocked { .. }
                        | TriggerEventWitness::PermanentDamaged { .. }
                        | TriggerEventWitness::DamagePrevented { .. }
                        | TriggerEventWitness::CounterChanged { .. }
                )
                || witness.leaves()
                || witness.involves_graveyard()
            {
                txn.collect_trigger_witness(
                    Some(ActualTriggerContext {
                        prior: before,
                        occurrence,
                        members,
                        all: actuals,
                        public_order,
                        member: witness.committed_member(|| witness.actual_member(members)),
                        seen: &mut seen,
                    }),
                    batch.clone(),
                    witness,
                )?;
            }
        }
    }
    Ok(())
}

fn present_targets<'a>(
    txn: &'a RulesTxn,
    cast: &'a CastOccurrence,
) -> impl Iterator<Item = &'a Object> {
    cast.targets
        .iter()
        .filter_map(|t| txn.current(*t).ok().filter(|o| o.present_on_battlefield()))
}

fn collect_cast_triggers(txn: &mut RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let completed = txn.top()?;
    if completed.id != entry.id || !completed.kind.is_spell() || completed.payment.paid.is_none() {
        return Err("cast occurrence requires a completed paid spell".into());
    }
    let from = entry.cast_facts()?.from;
    let witness = TriggerEventWitness::SpellCast {
        cast: Box::new(CastOccurrence {
            x: entry.declaration.x.clone(),
            stack_id: entry.id,
            caster: entry.controller,
            cast_from: from,
            priority_paid_exile: from == Zone::Exile,
            spell: txn.object_before(entry.source_id()?)?,
            announcement: None,
            targets: RulesTxn::targeted_permanents(entry).into_iter().collect(),
            target_facts: vec![],
            comparison_types: vec![],
        }),
    };
    let TriggerEventWitness::SpellCast { cast } = &witness else {
        return Err("cast occurrence witness invariant".into());
    };
    let cast = cast.clone();
    txn.collect_trigger_witness(
        None,
        TriggerOccurrenceId::Cast(CastOccurrenceId { cast: entry.id }),
        witness,
    )?;
    let mut staged = txn.fork();
    staged.in_rule_step = txn.in_rule_step;
    match staged.collect_mana_spent_triggers(*cast) {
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

fn collect_copy_triggers(txn: &mut RulesTxn, copy: StackId) -> Result<(), String> {
    let entry = txn.top()?;
    if entry.id != copy || !entry.kind.is_spell() || entry.payment.paid.is_some() {
        return Err("copy occurrence requires an unpaid spell copy".into());
    }
    let witness = TriggerEventWitness::SpellCopied {
        copy: Box::new(CopyOccurrence {
            x: entry.declaration.x.clone(),
            stack_id: entry.id,
            copier: entry.controller,
            spell: txn.object_before(entry.source_id()?)?,
        }),
    };
    txn.collect_trigger_witness(
        None,
        TriggerOccurrenceId::Copy(CopyOccurrenceId { copy }),
        witness,
    )
}

/// CR 602.2, 603.2c: a completed non-mana activation, its source as
/// announced or last known (CR 602.2b, 608.2h).
fn collect_activation_triggers(
    txn: &mut RulesTxn,
    activation: StackId,
    player: PlayerId,
) -> Result<(), String> {
    let entry = txn.entry(activation)?;
    let source = (entry.source_facts.clone()).ok_or("missing activation source facts")?;
    let witness = TriggerEventWitness::AbilityActivated {
        activation: Box::new(ActivationOccurrence {
            stack_id: activation,
            player,
            from: source.zone,
            source,
        }),
    };
    txn.collect_trigger_witness(
        None,
        TriggerOccurrenceId::Activation(ActivationOccurrenceId { activation }),
        witness,
    )
}

fn collect_mana_spent_triggers(txn: &mut RulesTxn, cast: CastOccurrence) -> Result<(), String> {
    let groups = txn
        .state
        .rules
        .history
        .cast(cast.stack_id)
        .ok_or("missing committed cast")?
        .spend_triggers
        .clone();
    let mut start = 0;
    for group in groups {
        let source = group.source;
        let key = group.key;
        let ability = group.ability;
        let units = start..group.end;
        start = group.end;
        let definition = txn
            .face_definition(key)?
            .triggered
            .get(ability as usize)
            .cloned()
            .ok_or("missing mana-spent trigger")?;
        let Some(EventPattern::ManaSpent { spell }) = definition.condition.event() else {
            return Err("mana-spent trigger pattern invariant".into());
        };
        let mut cast = cast.clone();
        cast.comparison_types = type_comparison_sets(spell)
            .map(|set| txn.set_creature_types(cast.caster, set))
            .collect::<Result<_, _>>()?;
        let matched = spent_on(txn, spell, &cast, cast.caster);
        if !matched {
            continue;
        }
        if spell_copy::freezes_announcement(&definition) {
            cast.announcement = Some(txn.freeze_spell_announcement(txn.top()?)?);
        }
        for unit in units {
            let occurrence = TriggerOccurrenceId::ManaSpent(ManaSpentOccurrenceId {
                cast: cast.stack_id,
                unit,
            });
            let facts = txn.mana_producer_facts(source)?;
            let witness = TriggerEventWitness::SpellCast {
                cast: Box::new(cast.clone()),
            };
            let binding = txn.followup_event_binding(&witness)?;
            txn.enqueue_trigger(
                (
                    EffectiveTriggerAbility::Intrinsic { index: ability },
                    Some(key),
                ),
                cast.caster.into(),
                Some(facts),
                None,
                None,
                None,
                (occurrence, witness, binding, 0),
            )?;
        }
    }
    Ok(())
}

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

/// CR 705.2: a called flip has one result regardless of how many abilities observe it.
fn collect_flip_triggers(
    txn: &mut RulesTxn,
    outcome: u64,
    player: PlayerId,
    won: bool,
) -> Result<(), String> {
    txn.collect_trigger_witness(
        None,
        TriggerOccurrenceId::Random(RandomOccurrenceId { outcome }),
        TriggerEventWitness::CoinFlip {
            player,
            won,
            controller_at_match: player,
        },
    )
}
