use super::*;
use crate::engine::*;
use proposals::CastAction;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn decision(
        &self,
        player: PlayerId,
        reason: Reason<Rules>,
        candidates: Vec<Candidate<Rules>>,
        shape: Shape<Rules>,
    ) -> Decision<Rules> {
        decision(self, player, reason, candidates, shape)
    }

    /// Order object candidates by the viewer's known facts and issued handles
    /// (CR 400.2, 708.5-708.6). Remap shape indices to the same candidates.
    #[inline]
    fn public_candidate_order(
        &self,
        player: PlayerId,
        reason: &Reason<Rules>,
        candidates: Vec<Candidate<Rules>>,
        shape: Shape<Rules>,
    ) -> (Vec<Candidate<Rules>>, Shape<Rules>) {
        public_candidate_order(self, player, reason, candidates, shape)
    }

    #[inline]
    pub(in crate::engine) fn pick(
        &self,
        player: PlayerId,
        reason: Reason<Rules>,
        candidates: Vec<Candidate<Rules>>,
        min: u32,
        max: u32,
    ) -> Decision<Rules> {
        pick(self, player, reason, candidates, min, max)
    }

    /// Offer Accept or Decline, binding the choice to its subject when present.
    #[inline]
    pub(in crate::engine) fn optional_effect_decision(
        &self,
        controller: PlayerId,
        subject: Option<ObjectId>,
    ) -> Decision<Rules> {
        optional_effect_decision(self, controller, subject)
    }

    #[inline]
    pub(in crate::engine) fn pick_flags(
        &self,
        player: PlayerId,
        reason: Reason<Rules>,
        flags: &[Flag],
    ) -> Decision<Rules> {
        pick_flags(self, player, reason, flags)
    }

    #[inline]
    pub(in crate::engine) fn pick_objects(
        &self,
        player: PlayerId,
        reason: Reason<Rules>,
        objects: Vec<ObjectId>,
        count: usize,
    ) -> Decision<Rules> {
        pick_objects(self, player, reason, objects, count)
    }

    /// Any number of `objects`, or none.
    pub(in crate::engine) fn pick_up_to(
        &self,
        player: PlayerId,
        reason: Reason<Rules>,
        objects: Vec<ObjectId>,
    ) -> Decision<Rules> {
        let most = objects.len() as u32;
        let objects = objects.into_iter();
        let objects = objects.map(|object| Candidate::Object { object }).collect();
        self.pick(player, reason, objects, 0, most)
    }

    #[inline]
    pub(in crate::engine) fn order(
        &self,
        player: PlayerId,
        reason: Reason<Rules>,
        candidates: Vec<Candidate<Rules>>,
        count: u32,
    ) -> Decision<Rules> {
        order(self, player, reason, candidates, count)
    }

    #[inline]
    fn beginning_candidates(
        &self,
        player: PlayerId,
        priority: bool,
    ) -> Result<Vec<Candidate<Rules>>, String> {
        beginning_candidates(self, player, priority)
    }

    #[inline]
    pub(in crate::engine) fn priority_decision(
        &self,
        player: PlayerId,
    ) -> Result<Decision<Rules>, String> {
        priority_decision(self, player)
    }

    #[inline]
    pub(in crate::engine) fn payment_decision(
        &self,
        player: PlayerId,
        anchor: Option<PaymentAnchor<Rules>>,
        cost: ManaCost,
        life: Option<Quantity>,
        source: Option<ObjectId>,
        produce: bool,
    ) -> Result<Decision<Rules>, String> {
        payment_decision(self, player, anchor, cost, life, source, produce)
    }

    #[inline]
    pub(in crate::engine) fn hybrid_decision(&self) -> Result<Decision<Rules>, String> {
        hybrid_decision(self)
    }

    /// CR 107.4e-f, 601.2b, 602.2b: one pick of the symbols' distinct
    /// announcements ([`mtg_contracts::hybrid_outcomes`]).
    #[inline]
    pub(in crate::engine) fn hybrid_pick(
        &self,
        player: PlayerId,
        symbols: &[ColorHybridSymbol],
    ) -> Result<Decision<Rules>, String> {
        hybrid_pick(self, player, symbols)
    }

    #[inline]
    pub(in crate::engine) fn target_decision(&self) -> Result<Decision<Rules>, String> {
        target_decision(self)
    }

    /// CR 601.2c: the fewest and most targets `entry` may announce for its
    /// counted occurrence among `eligible` ones. Once announced, the number
    /// never changes.
    #[inline]
    pub(in crate::engine) fn announced_target_bounds(
        &self,
        entry: &StackInstance,
        program: &SpellProgram,
        eligible: u32,
    ) -> Result<(u32, u32), String> {
        announced_target_bounds(self, entry, program, eligible)
    }
}

fn decision(
    txn: &RulesTxn,
    player: PlayerId,
    reason: Reason<Rules>,
    candidates: Vec<Candidate<Rules>>,
    shape: Shape<Rules>,
) -> Decision<Rules> {
    let (candidates, shape) = txn.public_candidate_order(player, &reason, candidates, shape);
    Decision {
        id: txn.state.rules.revision,
        player,
        reason,
        candidates,
        shape,
        cancel: false,
        back: false,
        mana_hint: None,
    }
}
fn public_candidate_order(
    txn: &RulesTxn,
    player: PlayerId,
    reason: &Reason<Rules>,
    mut candidates: Vec<Candidate<Rules>>,
    shape: Shape<Rules>,
) -> (Vec<Candidate<Rules>>, Shape<Rules>) {
    let object = |c: &Candidate<Rules>| match c {
        Candidate::Object { object } => Some(*object),
        _ => None,
    };
    // CR 608.2d, 701.20a: the kernel already ordered this offer by
    // reveal position or viewer handle. Entry timestamps must not reorder it.
    // Cards picked from a hand or graveyard have the order of a search.
    if *reason != Reason::ResolveCardChoice
        && matches!(&txn.state.rules.frame, Frame::Kernel { task } if task.has_public_object_choice())
    {
        return (candidates, shape);
    }
    // These choices already present the sequence of cards the viewer
    // looked at (CR 701.20e, 701.22a, 701.25a). Searching a library
    // does not grant that positional information (CR 701.23a).
    // Ordering cards that enter the library from another zone uses the
    // same reasons. In that case present the usual viewer-handle order,
    // never physical IDs.
    if matches!(
        reason,
        Reason::ChooseInspected | Reason::SeparatePiles | Reason::LibraryPartition { .. }
    ) || (matches!(reason, Reason::OrderLibraryTop | Reason::OrderLibraryBottom)
        && candidates.iter().filter_map(object).all(|id| {
            txn.current(id)
                .is_ok_and(|o| matches!(o.zone, Zone::Library { .. }))
        }))
    {
        return (candidates, shape);
    }
    let positions: Vec<usize> = (0..candidates.len())
        .filter(|i| object(&candidates[*i]).is_some())
        .collect();
    if positions.len() < 2 {
        return (candidates, shape);
    }
    let setup_time = TimestampAllocator::default().next();
    let key = |o: ObjectId| {
        let live = txn.current(o).ok();
        let zone = live.map(|o| o.zone);
        let public = match zone {
            Some(Zone::Battlefield) => (
                0,
                live.and_then(|o| {
                    // A configured setup permanent has rules time but no
                    // observed entry. Its viewer handle orders it until
                    // a public event gives it a new timestamp.
                    o.keyword_timestamp.filter(|&time| {
                        time != setup_time || o.battlefield_entry_timestamp.is_some()
                    })
                })
                .unwrap_or(u64::MAX),
            ),
            Some(Zone::Stack) => (
                1,
                txn.state
                    .rules
                    .stack
                    .iter()
                    .position(|e| e.source == Some(o))
                    .map_or(u64::MAX, |p| p as u64),
            ),
            _ => (2, 0),
        };
        // Publication discovers the decider before minting newly visible
        // handles. That discovery discards the candidate table. A
        // projected decision requires an issued handle for every object.
        (public, txn.object_handle_id(player, o).ok())
    };
    let mut sorted = positions.clone();
    sorted.sort_by_cached_key(|i| key(object(&candidates[*i]).expect("object candidate")));
    // `map[old] = new` for every candidate index.
    let mut map: Vec<u32> = (0..candidates.len() as u32).collect();
    for (slot, old) in positions.iter().zip(&sorted) {
        map[*old] = *slot as u32;
    }
    let mut reordered = candidates.clone();
    for (old, row) in candidates.drain(..).enumerate() {
        reordered[map[old] as usize] = row;
    }
    let m = |i: &u32| map.get(*i as usize).copied().unwrap_or(*i);
    let shape = match shape {
        Shape::Pick { slots, rules } => {
            let slots: Vec<Slot> = slots
                .into_iter()
                .map(|slot| {
                    let mut allowed: Vec<u32> = slot.allowed.iter().map(m).collect();
                    allowed.sort_unstable();
                    Slot {
                        subject: slot.subject.as_ref().map(m),
                        allowed,
                        ..slot
                    }
                })
                .collect();
            // Slots about one object each follow their subjects' public order among the subject slots;
            // other slots keep their places. Joint rules name slots by
            // ordinal and are remapped with them.
            let subjects: Vec<usize> = (0..slots.len())
                .filter(|i| slots[*i].subject.is_some())
                .collect();
            let mut by_subject = subjects.clone();
            by_subject.sort_by_key(|i| slots[*i].subject);
            let mut slot_map: Vec<u32> = (0..slots.len() as u32).collect();
            for (place, old) in subjects.iter().zip(&by_subject) {
                slot_map[*old] = *place as u32;
            }
            let mut ordered = slots.clone();
            for (old, slot) in slots.into_iter().enumerate() {
                ordered[slot_map[old] as usize] = slot;
            }
            let s = |i: &u32| slot_map.get(*i as usize).copied().unwrap_or(*i);
            Shape::Pick {
                slots: ordered,
                rules: rules
                    .into_iter()
                    .map(|rule| match rule {
                        JointRule::WeightAtLeast { weights, min } => {
                            let mut ordered = weights.clone();
                            for (old, weight) in weights.into_iter().enumerate() {
                                ordered[map[old] as usize] = weight;
                            }
                            JointRule::WeightAtLeast {
                                weights: ordered,
                                min,
                            }
                        }
                        JointRule::PickedAtMost { candidates, count } => {
                            let mut candidates: Vec<u32> = candidates.iter().map(m).collect();
                            candidates.sort_unstable();
                            JointRule::PickedAtMost { candidates, count }
                        }
                        JointRule::Distinct { slots } => {
                            let mut slots: Vec<u32> = slots.iter().map(s).collect();
                            slots.sort_unstable();
                            JointRule::Distinct { slots }
                        }
                        // A slot listed twice counts twice: sort, no dedup.
                        JointRule::Filled { slots, min, max } => {
                            let mut slots: Vec<u32> = slots.iter().map(s).collect();
                            slots.sort_unstable();
                            JointRule::Filled { slots, min, max }
                        }
                    })
                    .collect(),
            }
        }
        Shape::Declare(mut problem) => {
            for row in &mut problem.rows {
                row.subject = m(&row.subject);
                row.allowed = row.allowed.iter().map(m).collect();
                row.allowed.sort_unstable();
            }
            // Rows follow their creatures' public order.
            let mut order: Vec<usize> = (0..problem.rows.len()).collect();
            order.sort_by_key(|i| problem.rows[*i].subject);
            let mut places = vec![0; order.len()];
            for (place, old) in (0..).zip(&order) {
                places[*old] = place;
            }
            problem.rows.sort_by_key(|row| row.subject);
            for pair in &mut problem.pairs {
                pair.row = places[pair.row as usize];
                pair.candidate = m(&pair.candidate);
            }
            problem.pairs.sort_by_key(|p| (p.row, p.candidate));
            for price in &mut problem.prices {
                price.row = places[price.row as usize];
            }
            // A charge number shows only which pairs are bought together.
            for row in problem.pairs.chunk_by_mut(|a, b| a.row == b.row) {
                let mut charges = BTreeMap::from([(0, 0)]);
                let at = row[0].row;
                for pair in row {
                    let next = charges.len() as u32;
                    pair.charge = *charges.entry(pair.charge).or_insert(next);
                }
                for price in problem.prices.iter_mut().filter(|price| price.row == at) {
                    price.charge = charges[&price.charge];
                }
            }
            (problem.prices).sort_by_key(|price| (price.row, price.charge));
            for end in &mut problem.ends {
                end.candidate = m(&end.candidate);
            }
            problem.ends.sort_by_key(|end| end.candidate);
            for limit in &mut problem.limits {
                for candidate in limit.candidates.iter_mut().flatten() {
                    *candidate = m(candidate);
                }
            }
            (problem.limits).sort_by(|a, b| a.candidates.cmp(&b.candidates));
            Shape::Declare(problem)
        }
        Shape::Order { items, min, max } => {
            let mut items: Vec<u32> = items.iter().map(m).collect();
            items.sort_unstable();
            Shape::Order { items, min, max }
        }
        Shape::Distribute {
            total,
            buckets,
            gates,
            default_amounts,
        } => {
            // Buckets follow their candidates' public order; gates name
            // bucket ordinals.
            let mut order: Vec<usize> = (0..buckets.len()).collect();
            order.sort_by_key(|b| m(&buckets[*b].candidate));
            let mut ordinal = vec![0u32; buckets.len()];
            for (new, old) in order.iter().enumerate() {
                ordinal[*old] = new as u32;
            }
            let o = |b: &u32| ordinal.get(*b as usize).copied().unwrap_or(*b);
            Shape::Distribute {
                total,
                default_amounts: (order.iter())
                    .map(|b| default_amounts[*b].clone())
                    .collect(),
                buckets: order
                    .iter()
                    .map(|b| Bucket {
                        candidate: m(&buckets[*b].candidate),
                        ..buckets[*b].clone()
                    })
                    .collect(),
                gates: gates
                    .into_iter()
                    .map(|gate| Gate {
                        bucket: o(&gate.bucket),
                        requires: {
                            let mut requires: Vec<_> = gate
                                .requires
                                .iter()
                                .map(|(b, q)| (o(b), q.clone()))
                                .collect();
                            requires.sort_by_key(|(b, _)| *b);
                            requires
                        },
                    })
                    .collect(),
            }
        }
        Shape::CombatDistribute {
            mut groups,
            lethal,
            default_amounts,
        } => {
            for group in &mut groups {
                group.source = m(&group.source);
                group.recipients = group.recipients.iter().map(m).collect();
            }
            Shape::CombatDistribute {
                groups,
                lethal,
                default_amounts,
            }
        }
        Shape::Pay {
            anchor,
            cost,
            any_mana,
            life,
            damage_due,
            pool,
            step:
                PayStep::Produce {
                    mut sources,
                    mut tap_payers,
                    mut tapped,
                    waterbend,
                    delve,
                    equivalent,
                },
        } => {
            for source in &mut sources {
                source.candidate = m(&source.candidate);
            }
            sources.sort_unstable_by_key(|s| s.candidate);
            for payer in &mut tap_payers {
                payer.candidate = m(&payer.candidate);
            }
            tap_payers.sort_unstable_by_key(|p| p.candidate);
            for pick in &mut tapped {
                pick.candidate = m(&pick.candidate);
            }
            Shape::Pay {
                anchor,
                cost,
                any_mana,
                life,
                damage_due,
                pool,
                step: PayStep::Produce {
                    sources,
                    tap_payers,
                    tapped,
                    waterbend,
                    delve,
                    equivalent,
                },
            }
        }
        shape @ (Shape::Number { .. } | Shape::Pay { .. }) => shape,
    };
    (reordered, shape)
}
fn pick(
    txn: &RulesTxn,
    player: PlayerId,
    reason: Reason<Rules>,
    candidates: Vec<Candidate<Rules>>,
    min: u32,
    max: u32,
) -> Decision<Rules> {
    let allowed = (0..candidates.len() as u32).collect();
    txn.decision(
        player,
        reason,
        candidates,
        Shape::Pick {
            slots: vec![Slot {
                role: SlotRole::Choice,
                subject: None,
                allowed,
                min,
                max,
                repeat: false,
            }],
            rules: vec![],
        },
    )
}
fn optional_effect_decision(
    txn: &RulesTxn,
    controller: PlayerId,
    subject: Option<ObjectId>,
) -> Decision<Rules> {
    let mut candidates = vec![
        Candidate::Flag { flag: Flag::Accept },
        Candidate::Flag {
            flag: Flag::Decline,
        },
    ];
    candidates.extend(subject.map(|object| Candidate::Object { object }));
    txn.decision(
        controller,
        Reason::OptionalEffect,
        candidates,
        Shape::Pick {
            slots: vec![Slot {
                role: SlotRole::Choice,
                subject: subject.map(|_| 2),
                allowed: vec![0, 1],
                min: 1,
                max: 1,
                repeat: false,
            }],
            rules: vec![],
        },
    )
}

fn pick_flags(
    txn: &RulesTxn,
    player: PlayerId,
    reason: Reason<Rules>,
    flags: &[Flag],
) -> Decision<Rules> {
    txn.pick(
        player,
        reason,
        flags
            .iter()
            .map(|flag| Candidate::Flag { flag: *flag })
            .collect(),
        1,
        1,
    )
}
fn pick_objects(
    txn: &RulesTxn,
    player: PlayerId,
    reason: Reason<Rules>,
    objects: Vec<ObjectId>,
    count: usize,
) -> Decision<Rules> {
    let count = u32::try_from(count).expect("objects are bounded by the admitted card capacity");
    txn.pick(
        player,
        reason,
        objects
            .into_iter()
            .map(|object| Candidate::Object { object })
            .collect(),
        count,
        count,
    )
}
fn order(
    txn: &RulesTxn,
    player: PlayerId,
    reason: Reason<Rules>,
    candidates: Vec<Candidate<Rules>>,
    count: u32,
) -> Decision<Rules> {
    let items = (0..candidates.len() as u32).collect();
    txn.decision(
        player,
        reason,
        candidates,
        Shape::Order {
            items,
            min: count,
            max: count,
        },
    )
}
fn beginning_candidates(
    txn: &RulesTxn,
    player: PlayerId,
    priority: bool,
) -> Result<Vec<Candidate<Rules>>, String> {
    let land_play =
        priority && txn.main_phase_action(player) && txn.has_land_play_allowance(player)?;
    let mut actions = Vec::new();
    if priority {
        actions.push(Action::Pass);
    }
    let summary = txn.static_summary();
    let has_external_play_permissions =
        summary.unresolved || summary.play_permissions || !txn.state.rules.effects.is_empty();
    let has_granted_abilities =
        summary.unresolved || summary.grant_ability || !txn.state.rules.effects.is_empty();
    let has_type_changes =
        summary.unresolved || summary.layer_type || !txn.state.rules.effects.is_empty();
    let has_copy_effects = !txn.state.rules.copy_effects().is_empty();
    let has_tokens = !txn.state.rules.tokens.is_empty();
    let visible = &txn.state.knowledge.visibility[player.0 as usize]
        .handles
        .entries;
    for &id in visible.values() {
        // Visibility retains handles for known earlier incarnations.
        let Some(obj) = txn.current_opt(id) else {
            continue;
        };
        if !priority {
            if !obj.present_on_battlefield() || obj.controller != player {
                continue;
            }
        } else {
            let relevant = match obj.zone {
                Zone::Battlefield => obj.phased_out.is_none() && obj.controller == player,
                Zone::Hand { owner }
                | Zone::Command { owner }
                | Zone::Graveyard { owner }
                | Zone::Library { owner } => owner == player,
                Zone::Exile => true,
                Zone::Stack => false,
            };
            if !relevant {
                continue;
            }
        }
        if matches!(obj.zone, Zone::Library { .. }) && !txn.visible_to(player, obj) {
            continue;
        }
        let hand = obj.zone == (Zone::Hand { owner: player });
        let command = obj.zone == (Zone::Command { owner: player });
        let controlled = obj.present_on_battlefield() && obj.controller == player;
        // CR 712.8b-c, 712.9: evaluate each candidate using its chosen
        // face, including when the front and back have different types.
        let graveyard = obj.zone == (Zone::Graveyard { owner: player });
        // CR 723.3c, 611.2a, 716.3d: only a prepare copy, a resolved
        // permission or an Adventure's exile lets a player use an exiled
        // card another player owns.
        let exile = obj.zone == Zone::Exile
            && (txn.card_owner(id.card) == Some(player)
                || !txn.state.rules.effects.is_empty()
                || obj.exile_permission.is_some_and(|p| p.player == player)
                || (has_tokens
                    && txn
                        .state
                        .rules
                        .tokens
                        .get(&id.card)
                        .and_then(tokens::TokenIdentity::prepare_source)
                        .is_some()));
        let library_top = obj.zone == (Zone::Library { owner: player })
            && txn.top_library_card(player) == Some(id.card);
        let mut cached_root = None;
        if priority && (hand || command || graveyard || exile || library_top) {
            let root = txn.card_definition(id.card)?;
            cached_root = Some(root);
            let resolved_grants = exile && !txn.state.rules.effects.is_empty();
            let check_grants = (graveyard || library_top || resolved_grants)
                && (resolved_grants
                    || has_external_play_permissions
                    || root.static_abilities.iter().any(|a| {
                        a.functioning_zone == FunctioningZone::Graveyard
                            && matches!(
                                a.effect,
                                mtg_contracts::kir::StaticEffect::Rule {
                                    rule: mtg_contracts::kir::StaticRule::PlayPermission { .. },
                                    ..
                                }
                            )
                    }));
            for face in root.faces() {
                let face_def = root.face(face);
                if land_play
                    && face_def.is_some_and(|f| f.characteristics.has_type(CardKind::Land))
                    && txn.playable_land_face(player, id.card, face)?
                {
                    actions.extend(Action::play_land(id, face));
                }
                if face_def.is_some_and(|f| f.spell.is_some())
                    && txn.can_propose(player, CastAction::ordinary(id.card, face))?
                {
                    actions.push(Action::cast(id, face));
                }
                if check_grants {
                    for source in txn.granted_cast_choices(player, obj, face)? {
                        actions.push(Action::CastGranted {
                            card: id,
                            face: face.into(),
                            source,
                        });
                    }
                }
            }
            // CR 702.102a: a split card with fuse, also fused from hand.
            if hand
                && root.fused.is_some()
                && txn.can_propose(player, CastAction::ordinary(id.card, CardFace::Fused))?
            {
                actions.push(Action::cast(id, CardFace::Fused));
            }
            // CR 702.37a: a card with morph may also be cast face down.
            if root.face_down.is_some()
                && txn.can_propose(player, CastAction::face_down(id.card))?
            {
                actions.push(Action::CastFaceDown { card: id });
            }
            // CR 116.2b, 702.143a: the exile-from-hand special action.
            if hand
                && root.hand_exile.is_some()
                && txn
                    .validate_special_action(
                        face_down::SpecialActionKind::ExileFromHand,
                        player,
                        id,
                    )
                    .is_ok()
            {
                actions.push(Action::ExileFromHand { card: id });
            }
        }
        // CR 116.2b, 702.37e, 701.40b: the turn-face-up special action, once
        // per permission.
        if priority && controlled && obj.face_down.is_some() {
            for route in [FaceUpRoute::Morph, FaceUpRoute::ManaCost] {
                let kind = face_down::SpecialActionKind::TurnFaceUp { route };
                if txn.validate_special_action(kind, player, id).is_ok() {
                    actions.push(Action::TurnFaceUp { object: id, route });
                }
            }
        }
        let mut may_be_room = has_copy_effects || obj.copy.is_some();
        let copiable_def =
            if controlled || (priority && (hand || graveyard) && obj.exiled_face_down.is_none()) {
                if obj.face_down.is_none()
                    && obj.copy.is_none()
                    && obj.face() == CardFace::Front
                    && !has_copy_effects
                {
                    let def = match cached_root {
                        Some(root) => root,
                        None => txn.card_definition(id.card)?,
                    };
                    if def.room.is_some() {
                        may_be_room = true;
                        if obj.zone == Zone::Battlefield {
                            Some(txn.copiable_definition(id)?)
                        } else {
                            Some(def)
                        }
                    } else {
                        Some(def)
                    }
                } else {
                    may_be_room = true;
                    Some(txn.copiable_definition(id)?)
                }
            } else {
                None
            };
        // CR 709.5e, 116.2m: unlock each locked half of a Room.
        if priority && controlled && may_be_room && rooms::is_room(txn, id)? {
            for half in [
                mtg_contracts::kir::SplitHalf::Left,
                mtg_contracts::kir::SplitHalf::Right,
            ] {
                let kind = face_down::SpecialActionKind::Unlock { half };
                if txn.validate_special_action(kind, player, id).is_ok() {
                    actions.push(Action::UnlockDoor {
                        permanent: id,
                        half: half.into(),
                    });
                }
            }
        }
        if controlled
            && (has_granted_abilities
                || has_type_changes
                || copiable_def.is_none_or(|d| {
                    (!obj.tapped || d.mana_abilities.iter().any(|m| !m.taps_source()))
                        && (!d.mana_abilities.is_empty()
                            || d.characteristics.has_type(CardKind::Land))
                }))
            && txn.validate_mana_activation(player, id).is_ok()
        {
            actions.push(Action::ActivateMana { object: id });
        }
        if priority && (controlled || hand || graveyard) && obj.exiled_face_down.is_none() {
            for (index, _) in copiable_def
                .expect("computed above")
                .activated
                .iter()
                .enumerate()
            {
                let ability = ActivatedAbilityIdentity::Printed {
                    index: u32::try_from(index).map_err(|_| "activated ability index limit")?,
                };
                if txn.validate_activation(player, id, ability).is_ok() {
                    actions.push(Action::ActivateAbility {
                        object: id,
                        ability,
                    });
                }
            }
            // CR 707.9a: abilities copy exceptions added to its values.
            if has_copy_effects || has_tokens || obj.copy.is_some() {
                for (index, key) in txn.gained_abilities(obj).iter().enumerate() {
                    match key.resolve(txn)? {
                        copiable_identity::Gained::Triggered(_) => continue,
                        copiable_identity::Gained::Activated(_) => {}
                    }
                    let ability = ActivatedAbilityIdentity::Gained {
                        index: u32::try_from(index).map_err(|_| "gained ability index limit")?,
                    };
                    if txn.validate_activation(player, id, ability).is_ok() {
                        actions.push(Action::ActivateAbility {
                            object: id,
                            ability,
                        });
                    }
                }
            }
        }
        // CR 113.10a, 602.1: abilities a static grants this permanent.
        if priority && controlled && has_granted_abilities {
            let mut grants = txn.granted_activated_abilities(id)?;
            ability_layers::order_grant_offers(txn, &mut grants, |(grant, _)| {
                let handle = grant
                    .grantor()
                    .and_then(|g| txn.object_handle_id(player, *g).ok());
                Some((*grant, handle))
            });
            for (grant, _) in grants {
                let ability = ActivatedAbilityIdentity::Granted { grant };
                if txn.validate_activation(player, id, ability).is_ok() {
                    actions.push(Action::ActivateAbility {
                        object: id,
                        ability,
                    });
                }
            }
        }
    }
    Ok(actions
        .into_iter()
        .map(|action| Candidate::Action { action })
        .collect())
}
fn priority_decision(txn: &RulesTxn, player: PlayerId) -> Result<Decision<Rules>, String> {
    Ok(txn.pick(
        player,
        Reason::Priority,
        txn.beginning_candidates(player, true)?,
        1,
        1,
    ))
}
#[allow(clippy::too_many_arguments)]
fn payment_decision(
    txn: &RulesTxn,
    player: PlayerId,
    anchor: Option<PaymentAnchor<Rules>>,
    cost: ManaCost,
    life: Option<Quantity>,
    source: Option<ObjectId>,
    produce: bool,
) -> Result<Decision<Rules>, String> {
    let use_on = payments::payment_use(txn)?;
    let pool = txn.mana_payment_pool(player, &use_on)?;
    // CR 609.4b, 118.14, 702.51a: only mana is spent as though of another
    // kind, so taps still pay the symbols the spell owes.
    let owed = match &txn.state.rules.frame {
        Frame::Mana { cast } | Frame::SpendMana { cast } => txn.mana_owed(txn.top()?, cast)?,
        _ => cost,
    };
    let cost = use_on.due(&owed);
    let any_mana = use_on
        .spend()
        .filter(|_| owed != cost)
        .map(|spend| AnyMana { owed, spend });
    let (reason, step, candidates) = if produce {
        let mut candidates = txn.beginning_candidates(player, false)?;
        let mut plain = true;
        let asked = payments::asked_marks(txn, player, &use_on)?;
        let mut sources = Vec::with_capacity(candidates.len());
        for (candidate, row) in (0..candidates.len() as u32).zip(&candidates) {
            let (creature, options) = match row {
                Candidate::Action {
                    action: Action::ActivateMana { object },
                } => {
                    plain &= plain_mana_source(txn, *object)?;
                    (
                        creature_payer(txn, *object)?,
                        txn.mana_options(player, *object, Some((&use_on, asked))),
                    )
                }
                _ => (None, vec![]),
            };
            sources.push(ManaSource {
                candidate,
                creature,
                options,
            });
        }
        // CR 701.67a, 702.51a, 702.66a, 702.126a: tapping or exiling for it
        // is another way to pay. Tapping anything but a plain land may
        // matter beyond its mana.
        let mut tap_payers = vec![];
        let mut tapped = vec![];
        let (mut waterbend, mut delve) = (None, None);
        let mut alternatives = !plain;
        if let Frame::Mana { cast } = &txn.state.rules.frame {
            let staged = cast.tap_payment.as_deref().unwrap_or_default();
            let entry = txn.top()?;
            let eligible = txn.tap_payment_candidates(entry)?;
            // Use local indices until the full-cost domains have excluded
            // impossible payers. Each staged object still gets just one row.
            for (candidate, (object, pays)) in eligible.iter().enumerate() {
                tap_payers.push(TapPayer {
                    candidate: candidate as u32,
                    creature: creature_payer(txn, *object)?,
                    pays: pays.clone(),
                });
            }
            for &(object, pay) in staged {
                let index = eligible
                    .iter()
                    .position(|(id, _)| *id == object)
                    .ok_or("ineligible staged payer")?;
                tapped.push(TapPick {
                    candidate: index as u32,
                    pay: Some(pay),
                });
            }
            let owed = any_mana.as_ref().map_or(&cost, |any| &any.owed);
            // CR 701.67b: a reduction can leave less generic mana than that.
            let cap = payments::entry_tap_keywords(txn, entry)?.waterbend;
            if cap > 0 {
                let bent = |&&(_, pay): &&(_, mtg_view::TapPay)| pay.via == TapPayKind::Waterbend;
                let used = staged.iter().filter(bent).count() as u32;
                let left = owed.generic.to_u32().unwrap_or(u32::MAX);
                waterbend = Some(cap.saturating_sub(used).min(left));
            }
            delve = txn.delve_cards(entry, &owed.generic)?;
            TapPayer::retain_payable(&mut tap_payers, owed, waterbend, &tapped)?;
            tap_payers.retain(|p| !p.pays.is_empty());
            let mut indices = vec![None; eligible.len()];
            let mut candidate = |index: u32| {
                *indices[index as usize].get_or_insert_with(|| {
                    let id = candidates.len() as u32;
                    candidates.push(Candidate::Object {
                        object: eligible[index as usize].0,
                    });
                    id
                })
            };
            for pick in &mut tapped {
                pick.candidate = candidate(pick.candidate);
            }
            for payer in &mut tap_payers {
                payer.candidate = candidate(payer.candidate);
            }
            alternatives |= !tap_payers.is_empty() || delve.is_some();
        }
        (
            Reason::Mana { source },
            PayStep::Produce {
                equivalent: mtg_view::equivalent_payments(&cost, &pool, &sources, alternatives),
                sources,
                tap_payers,
                tapped,
                waterbend,
                delve,
            },
            candidates,
        )
    } else {
        let forced = mtg_view::only_spend(&cost, &pool);
        (
            Reason::SpendMana { source },
            PayStep::Spend { forced },
            vec![],
        )
    };
    let life = life.filter(|n| *n > Quantity::zero());
    let damage_due = match source {
        None if produce => triggers::witness::tap_damage_due(txn, player)?,
        _ => None,
    };
    Ok(txn.decision(
        player,
        reason,
        candidates,
        Shape::Pay {
            anchor,
            cost,
            any_mana,
            life,
            damage_due,
            pool,
            step,
        },
    ))
}
fn creature_payer(txn: &RulesTxn, object: ObjectId) -> Result<Option<CreaturePayer>, String> {
    if !txn.characteristics(object)?.has_type(CardKind::Creature) {
        return Ok(None);
    }
    let own = !txn.printed_mana_abilities(object)?.is_empty()
        || !txn.intrinsic_mana_colors(object)?.is_empty();
    Ok(Some(match own {
        true => CreaturePayer::Own,
        false => CreaturePayer::Other,
    }))
}
/// CR 305.6: a noncreature land whose only mana is from its basic land
/// types and with no activated or triggered ability, so tapping it changes
/// nothing beyond the mana.
fn plain_mana_source(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    let definition = txn.copiable_definition(object)?;
    Ok(!txn.is_permanent_mana(object)?
        && !txn.characteristics(object)?.has_type(CardKind::Creature)
        && definition.activated.is_empty()
        && definition.triggered.is_empty()
        && txn.gained_abilities(txn.current(object)?).is_empty())
}
fn hybrid_decision(txn: &RulesTxn) -> Result<Decision<Rules>, String> {
    let entry = txn.top()?;
    txn.hybrid_pick(entry.controller, &txn.entry_hybrid_symbols(entry)?)
}
fn hybrid_pick(
    txn: &RulesTxn,
    player: PlayerId,
    symbols: &[ColorHybridSymbol],
) -> Result<Decision<Rules>, String> {
    let candidates: Vec<_> = mtg_contracts::hybrid_outcomes(symbols)?
        .into_iter()
        .map(|outcome| Candidate::CostOutcome {
            cost: outcome.cost,
            life: outcome.life,
        })
        .collect();
    let allowed = (0..candidates.len() as u32).collect();
    Ok(txn.decision(
        player,
        Reason::ManaCostChoices,
        candidates,
        Shape::Pick {
            slots: vec![Slot {
                role: SlotRole::Choice,
                subject: None,
                allowed,
                min: 1,
                max: 1,
                repeat: false,
            }],
            rules: vec![],
        },
    ))
}
fn announced_target_bounds(
    txn: &RulesTxn,
    entry: &StackInstance,
    program: &SpellProgram,
    eligible: u32,
) -> Result<(u32, u32), String> {
    let variable = program.variable_target_count();
    let announced = match variable {
        Some(_) => txn.announced_x(entry)?,
        None => None,
    };
    let (min, max) = program
        .target_count_bounds(eligible, announced.as_ref())
        .ok_or("invalid X target count")?;
    if let Some(count) = division::exact_target_count(txn, program, entry)? {
        return Ok((count, count));
    }
    Ok(
        match division::computed_target_count(txn, program, entry)? {
            Some(count) => (min, max.min(count)),
            None => (min, max),
        },
    )
}
fn target_decision(txn: &RulesTxn) -> Result<Decision<Rules>, String> {
    let entry = txn.top()?;
    let mut candidates = vec![];
    let mut slots = vec![];
    let program = txn.program()?;
    // CR 115.3, 601.2c: one counted occurrence is one pick of distinct
    // objects: exactly its count, or any number up to it.
    // CR 601.2c: a per-player occurrence offers one optional pick for each
    // live player of its set, in turn order from the controller, of the
    // objects that player controls.
    if let Some(players) = program.per_player_targets() {
        let spec = program
            .targets
            .first()
            .ok_or("per-player pick without a spec")?;
        let mut ranked = vec![];
        for player in txn.live_players() {
            if let Some(rank) = staples::per_player_rank(entry.controller, players, player)? {
                ranked.push((rank, player));
            }
        }
        ranked.sort();
        for (_, player) in ranked {
            let subject = candidate_index(&mut candidates, Candidate::Player { player });
            let mut allowed = Vec::new();
            for object in txn.state.rules.objects.values() {
                if txn.object_target_legal_for(entry, object.id, spec, Some(player))? {
                    allowed.push(candidate_index(
                        &mut candidates,
                        Candidate::Object { object: object.id },
                    ));
                }
            }
            slots.push(Slot {
                role: SlotRole::Target { spec: spec.slot },
                subject: Some(subject),
                min: 0,
                max: u32::from(!allowed.is_empty()),
                allowed,
                repeat: false,
            });
        }
        return Ok(txn.decision(
            entry.controller,
            Reason::Targets {
                specs: vec![spec.clone()],
            },
            candidates,
            Shape::Pick {
                slots,
                rules: vec![],
            },
        ));
    }
    let grouped = program.target_group().is_some();
    let specs = if grouped {
        &program.targets[..1]
    } else {
        &program.targets
    };
    for (slot, spec) in specs.iter().enumerate() {
        let allowed = match spec.route() {
            Some(TargetRoute::Entity) => txn
                .eligible_entities(slot)?
                .into_iter()
                .map(|entity| {
                    let target = match entity {
                        TargetEntity::Player { player } => Candidate::Player { player },
                        TargetEntity::Object { object } => Candidate::Object { object },
                    };
                    candidate_index(&mut candidates, target)
                })
                .collect(),
            Some(TargetRoute::Player) => txn
                .eligible_players(&spec.domain, entry.controller)?
                .into_iter()
                .map(|player| candidate_index(&mut candidates, Candidate::Player { player }))
                .collect(),
            Some(TargetRoute::Stack) => txn
                .eligible_stack_targets_for(spec, entry.controller, Some(entry.id))
                .into_iter()
                .map(|stack| candidate_index(&mut candidates, Candidate::Stack { stack }))
                .collect(),
            Some(TargetRoute::Object | TargetRoute::StackOrBattlefield) => {
                let mut allowed = Vec::new();
                for object in txn.state.rules.objects.values() {
                    if txn.object_target_legal_for(entry, object.id, spec, None)? {
                        allowed.push(candidate_index(
                            &mut candidates,
                            Candidate::Object { object: object.id },
                        ));
                    }
                }
                if spec.domain == TargetDomain::StackOrBattlefield {
                    allowed.extend(
                        txn.eligible_stack_targets_for(spec, entry.controller, Some(entry.id))
                            .into_iter()
                            .map(|stack| {
                                candidate_index(&mut candidates, Candidate::Stack { stack })
                            }),
                    );
                }
                allowed
            }
            None => {
                return Err("target domain outside the admitted decision algebra".into());
            }
        };
        // CR 601.2c, 115.6: one occurrence's bounds; an independent slot
        // announces one object, or none when optional.
        let (min, max) = if grouped || program.variable_target_count().is_some() {
            let eligible = u32::try_from(candidates.len()).map_err(|_| "target choice limit")?;
            announced_target_bounds(txn, entry, program, eligible)?
        } else {
            (u32::from(!spec.announcement.optional), 1)
        };
        slots.push(Slot {
            role: SlotRole::Target { spec: spec.slot },
            subject: None,
            allowed,
            min,
            max,
            repeat: false,
        });
    }
    // CR 115.3: "other" refers to the already-announced occurrence.
    let rules = specs
        .iter()
        .flat_map(|spec| {
            spec.announcement
                .distinct_from
                .iter()
                .map(move |&other| JointRule::Distinct {
                    slots: vec![other, spec.slot],
                })
        })
        .collect();
    Ok(txn.decision(
        entry.controller,
        Reason::Targets {
            specs: specs.to_vec(),
        },
        candidates,
        Shape::Pick { slots, rules },
    ))
}

pub(in crate::engine) fn candidate_index(
    candidates: &mut Vec<Candidate<Rules>>,
    candidate: Candidate<Rules>,
) -> u32 {
    if let Some(index) = candidates.iter().position(|row| *row == candidate) {
        return index as u32;
    }
    let index = candidates.len() as u32;
    candidates.push(candidate);
    index
}
