//! Projection index and cached static-source metadata for visibility.
use super::*;

// Scratch for one publication or one query's Work. Rules are stable while the
// observers' handles and histories are updated, and for as long as a
// Work's state token is current. Lists preserve object-table order.
#[derive(Clone)]
pub struct ProjectionIndex {
    pub(super) outside_libraries: Vec<CardId>,
    pub(super) hand_counts: Seats<usize>,
    pub(super) library_counts: Seats<usize>,
    pub(super) attachments: BTreeMap<ObjectId, Vec<ObjectId>>,
    pub(super) static_sources: Vec<CardId>,
    pub(super) core_static_sources: Vec<CardId>,
    pub(super) cda_cards: Vec<CardId>,
    pub(super) self_dynamic_sources: Vec<CardId>,
    /// Permanents whose static rows answer a condition.
    pub(super) conditional_sources: Vec<CardId>,
}
// Derived publication data. The index and characteristics are shared by forks
// and by every viewer. Each is carried forward only across its dependencies.
#[derive(Clone)]
pub(in crate::engine::publish) struct ProjectionCache {
    pub(super) layer_epoch: u64,
    pub(super) index: Arc<ProjectionIndex>,
    pub(super) static_summary: state::StaticSummary,
    pub(super) cores: Arc<BTreeMap<ObjectId, Arc<ObjectCore>>>,
    pub(super) has_visible_tops: bool,
}

impl ProjectionCache {
    /// Whether a row answers a static ability's condition, which may read
    /// anything of the game.
    pub(in crate::engine::publish) fn answers_conditions(&self) -> bool {
        !self.index.conditional_sources.is_empty()
    }
}

impl RulesTxn {
    // Keep unresolved sources so the rules layer still decides when to skip
    // or propagate a lookup error.
    #[inline]
    pub(super) fn indexed_static_source(&self, object: &Object) -> bool {
        indexed_static_source(self, object)
    }

    /// Object-table-ordered sources for `*_with_sources`, valid only while
    /// the rules state it was read from is unchanged.
    #[inline]
    pub(in crate::engine) fn static_source_index(&self) -> &[CardId] {
        static_source_index(self)
    }

    #[inline]
    pub(in crate::engine) fn projection_index(&self) -> ProjectionIndex {
        projection_index(self)
    }

    /// Update the projection index in table order. Tapping or damaging an
    /// existing permanent typically changes no index entry at all.
    #[inline]
    pub(super) fn update_projection_index(
        &self,
        old: &Published,
        dirty: &BTreeSet<CardId>,
    ) -> Arc<ProjectionIndex> {
        update_projection_index(self, old, dirty)
    }
}

fn indexed_static_source(txn: &RulesTxn, object: &Object) -> bool {
    if matches!(object.zone, Zone::Graveyard { .. }) {
        return txn
            .physical_definition(object.id.card)
            .is_ok_and(ability_layers::graveyard_grantor);
    }
    // The type change of being bestowed or reconfigured applies like a
    // static's.
    object.present_on_battlefield()
        && (object.bestowed
            || object.reconfigured
            || !(txn.copiable_definition(object.id))
                .is_ok_and(|definition| definition.static_abilities.is_empty()))
}
fn has_other_core_static(txn: &RulesTxn, object: &Object) -> bool {
    if matches!(object.zone, Zone::Graveyard { .. }) {
        return txn
            .physical_definition(object.id.card)
            .map_or(true, ability_layers::graveyard_grantor);
    }
    if !object.present_on_battlefield() {
        return false;
    }
    txn.copiable_definition(object.id).map_or(true, |def| {
        def.static_abilities.iter().any(|ability| {
            if ability.functioning_zone != FunctioningZone::Battlefield {
                return false;
            }
            match &ability.effect {
                mtg_contracts::kir::StaticEffect::Continuous(mtg_contracts::kir::Lasting {
                    hold: mtg_contracts::kir::Open { scope: affects, .. },
                    changes,
                }) => {
                    !ability_layers::is_self_pt_only_continuous(affects, changes)
                        && !matches!(affects, mtg_contracts::kir::Scope::Source)
                }
                mtg_contracts::kir::StaticEffect::Rule { rule, .. } => match rule {
                    mtg_contracts::kir::StaticRule::Combat { affects, rules } => {
                        !matches!(affects, mtg_contracts::kir::Scope::Source)
                            && rules.iter().any(|rule| rule.banned().is_some())
                    }
                    mtg_contracts::kir::StaticRule::Mark { affects, .. } => {
                        !matches!(affects, mtg_contracts::kir::Scope::Source)
                    }
                    mtg_contracts::kir::StaticRule::ActivationProhibition(ban) => {
                        !matches!(ban.affects, mtg_contracts::kir::Scope::Source)
                    }
                    mtg_contracts::kir::StaticRule::SpellAbility(_) => true,
                    // CR 602.5: shown on each permanent it covers.
                    mtg_contracts::kir::StaticRule::PlayerRestriction(ban) => {
                        matches!(
                            ban.action,
                            mtg_contracts::kir::PlayerAction::Activate { .. }
                        )
                    }
                    _ => false,
                },
                _ => false,
            }
        })
    })
}
pub(super) fn static_source_unchanged_for_others(old: &Object, now: &Object) -> bool {
    // Exhaustive destructure: every `Object` field is either verified equal
    // or explicitly known to be purely self-local when `!board_dependent_core_statics`.
    let Object {
        id: old_id,
        zone: old_zone,
        controller: old_controller,
        default_controller: old_default_controller,
        choices: old_choices,
        completion_costs: old_completion_costs,
        exiled_face_down: old_exiled_face_down,
        exile_permission: old_exile_permission,
        phased_out: old_phased_out,
        attached_to: old_attached_to,
        attachment_timestamp: old_attachment_timestamp,
        keyword_timestamp: old_keyword_timestamp,
        keyword_rank: old_keyword_rank,
        battlefield_entry_turn: old_battlefield_entry_turn,
        battlefield_entry_timestamp: old_battlefield_entry_timestamp,
        plus_one_counters: old_plus_one_counters,
        loyalty_counters: old_loyalty_counters,
        counters: old_counters,
        transforms: old_transforms,
        face_down: old_face_down,
        copy: old_copy,
        copy_ends: old_copy_ends,
        merged: old_merged,
        bestowed: old_bestowed,
        reconfigured: old_reconfigured,
        entered_with: old_entered_with,
        marks: old_marks,
        suspected_at: old_suspected_at,
        // Purely self-local state that cannot alter static effects on other
        // objects when no board-dependent static is active:
        control_upkeeps: _,
        loyalty_used_turn: _,
        marked_damage: _,
        deathtouch_damage: _,
        attack_ready: _,
        tapped: _,
    } = old;
    old.present_on_battlefield()
        && now.present_on_battlefield()
        && *old_id == now.id
        && *old_zone == now.zone
        && *old_controller == now.controller
        && *old_default_controller == now.default_controller
        && *old_choices == now.choices
        && *old_completion_costs == now.completion_costs
        && *old_exiled_face_down == now.exiled_face_down
        && *old_exile_permission == now.exile_permission
        && *old_phased_out == now.phased_out
        && *old_attached_to == now.attached_to
        && *old_attachment_timestamp == now.attachment_timestamp
        && *old_keyword_timestamp == now.keyword_timestamp
        && *old_keyword_rank == now.keyword_rank
        && *old_battlefield_entry_turn == now.battlefield_entry_turn
        && *old_battlefield_entry_timestamp == now.battlefield_entry_timestamp
        && *old_plus_one_counters == now.plus_one_counters
        && *old_loyalty_counters == now.loyalty_counters
        && *old_counters == now.counters
        && *old_transforms == now.transforms
        && *old_face_down == now.face_down
        && *old_copy == now.copy
        && *old_copy_ends == now.copy_ends
        && *old_merged == now.merged
        && *old_bestowed == now.bestowed
        && *old_reconfigured == now.reconfigured
        && *old_entered_with == now.entered_with
        && *old_marks == now.marks
        && *old_suspected_at == now.suspected_at
}
fn has_cda_static(txn: &RulesTxn, object: &Object) -> bool {
    let def = if object.present_on_battlefield() {
        txn.copiable_definition(object.id)
    } else {
        txn.physical_definition(object.id.card)
    };
    !def.is_ok_and(|definition| {
        !definition.static_abilities.iter().any(|ability| {
            matches!(
                ability.effect,
                mtg_contracts::kir::StaticEffect::DefinePowerToughness { .. }
            )
        })
    })
}
fn has_self_dynamic_pt_static(txn: &RulesTxn, object: &Object) -> bool {
    if !object.present_on_battlefield() {
        return false;
    }
    txn.copiable_definition(object.id).is_ok_and(|definition| {
        definition.static_abilities.iter().any(|ability| {
            if ability.functioning_zone != FunctioningZone::Battlefield {
                return false;
            }
            let mtg_contracts::kir::StaticEffect::Continuous(mtg_contracts::kir::Lasting {
                hold:
                    mtg_contracts::kir::Open {
                        scope: affects,
                        condition,
                    },
                changes,
            }) = &ability.effect
            else {
                return false;
            };
            ability_layers::is_self_pt_only_continuous(affects, changes)
                && (condition.is_some()
                    || changes.iter().any(|change| match change {
                        mtg_contracts::kir::Change::PowerToughness { power, toughness } => {
                            power.as_fixed().is_none() || toughness.as_fixed().is_none()
                        }
                        mtg_contracts::kir::Change::SetPowerToughness { power, toughness } => {
                            power.as_ref().is_some_and(|a| a.as_fixed().is_none())
                                || toughness.as_ref().is_some_and(|a| a.as_fixed().is_none())
                        }
                        _ => false,
                    }))
        })
    })
}
fn static_source_index(txn: &RulesTxn) -> &[CardId] {
    txn.state.rules.static_source_cache().get_or_init(|| {
        let mut sources: Vec<CardId> = txn
            .state
            .rules
            .battlefield_cards()
            .iter()
            .copied()
            .filter(|card| {
                txn.state
                    .rules
                    .objects
                    .get(card)
                    .is_some_and(|object| txn.indexed_static_source(object))
            })
            .collect();
        let mut has_grave = false;
        for gy in txn.state.rules.graveyards.iter() {
            for id in gy {
                if let Some(object) = txn.state.rules.objects.get(&id.card)
                    && object.id == *id
                    && txn.indexed_static_source(object)
                {
                    sources.push(id.card);
                    has_grave = true;
                }
            }
        }
        if has_grave {
            sources.sort_unstable();
            sources.dedup();
        }
        sources.into()
    })
}
fn projection_index(txn: &RulesTxn) -> ProjectionIndex {
    let mut index = ProjectionIndex {
        outside_libraries: vec![],
        hand_counts: txn.seating().seats(|_| 0),
        library_counts: txn.seating().seats(|_| 0),
        attachments: BTreeMap::new(),
        static_sources: vec![],
        core_static_sources: vec![],
        cda_cards: vec![],
        self_dynamic_sources: vec![],
        conditional_sources: vec![],
    };
    for (card, object) in &txn.state.rules.objects {
        if !matches!(object.zone, Zone::Library { .. }) {
            index.outside_libraries.push(card);
        }
        match object.zone {
            Zone::Hand { owner } => {
                if let Some(count) = index.hand_counts.get_mut(owner.0 as usize) {
                    *count += 1;
                }
            }
            Zone::Library { owner } if !txn.state.rules.tokens.contains_key(&card) => {
                if let Some(count) = index.library_counts.get_mut(owner.0 as usize) {
                    *count += 1;
                }
            }
            Zone::Battlefield => {
                // Phased-out attachments are still shown in the view.
                if let Some(host) = object.attached_to.and_then(AttachmentHost::object) {
                    index.attachments.entry(host).or_default().push(object.id);
                }
            }
            _ => {}
        }
        if txn.indexed_static_source(object) {
            index.static_sources.push(card);
        }
        if has_other_core_static(txn, object) {
            index.core_static_sources.push(card);
        }
        if has_cda_static(txn, object) {
            index.cda_cards.push(card);
        }
        if has_self_dynamic_pt_static(txn, object) {
            index.self_dynamic_sources.push(card);
        }
        if static_rows::conditional(txn, object) {
            index.conditional_sources.push(card);
        }
    }
    index
}
fn update_projection_index(
    txn: &RulesTxn,
    old: &Published,
    dirty: &BTreeSet<CardId>,
) -> Arc<ProjectionIndex> {
    fn member<T: Ord>(rows: &mut Vec<T>, value: T, present: bool) {
        match (rows.binary_search(&value), present) {
            (Err(i), true) => rows.insert(i, value),
            (Ok(i), false) => {
                rows.remove(i);
            }
            _ => {}
        }
    }
    fn count(index: &mut ProjectionIndex, zone: Zone, entering: bool) {
        let slot = match zone {
            Zone::Hand { owner } => index.hand_counts.get_mut(owner.0 as usize),
            Zone::Library { owner } => index.library_counts.get_mut(owner.0 as usize),
            _ => None,
        };
        if let Some(n) = slot {
            if entering {
                *n += 1;
            } else {
                *n -= 1;
            }
        }
    }
    let mut index = old.cache.index.clone();
    for card in dirty {
        let was = old.rules.objects.get(card);
        let now = txn.state.rules.objects.get(card);
        let old_zone = was.map(|o| o.zone);
        let new_zone = now.map(|o| o.zone);
        if old_zone != new_zone {
            let index = Arc::make_mut(&mut index);
            if let Some(zone) = old_zone
                && !(matches!(zone, Zone::Library { .. }) && old.rules.tokens.contains_key(card))
            {
                count(index, zone, false);
            }
            if let Some(zone) = new_zone
                && !(matches!(zone, Zone::Library { .. })
                    && txn.state.rules.tokens.contains_key(card))
            {
                count(index, zone, true);
            }
            member(
                &mut index.outside_libraries,
                *card,
                new_zone.is_some_and(|zone| !matches!(zone, Zone::Library { .. })),
            );
        }
        let link = |o: &Object| {
            if o.zone == Zone::Battlefield {
                o.attached_to
                    .and_then(AttachmentHost::object)
                    .map(|host| (host, o.id))
            } else {
                None
            }
        };
        let before = was.and_then(link);
        let after = now.and_then(link);
        if before != after {
            let attachments = &mut Arc::make_mut(&mut index).attachments;
            if let Some((host, id)) = before
                && let Some(rows) = attachments.get_mut(&host)
            {
                member(rows, id, false);
                if rows.is_empty() {
                    attachments.remove(&host);
                }
            }
            if let Some((host, id)) = after {
                member(attachments.entry(host).or_default(), id, true);
            }
        }
        let is_static = now.is_some_and(|object| txn.indexed_static_source(object));
        if index.static_sources.binary_search(card).is_ok() != is_static {
            member(
                &mut Arc::make_mut(&mut index).static_sources,
                *card,
                is_static,
            );
        }
        let is_core_static = now.is_some_and(|object| has_other_core_static(txn, object));
        if index.core_static_sources.binary_search(card).is_ok() != is_core_static {
            member(
                &mut Arc::make_mut(&mut index).core_static_sources,
                *card,
                is_core_static,
            );
        }
        let is_cda = now.is_some_and(|object| has_cda_static(txn, object));
        if index.cda_cards.binary_search(card).is_ok() != is_cda {
            member(&mut Arc::make_mut(&mut index).cda_cards, *card, is_cda);
        }
        let is_self_dyn = now.is_some_and(|object| has_self_dynamic_pt_static(txn, object));
        if index.self_dynamic_sources.binary_search(card).is_ok() != is_self_dyn {
            member(
                &mut Arc::make_mut(&mut index).self_dynamic_sources,
                *card,
                is_self_dyn,
            );
        }
        let is_conditional = now.is_some_and(|object| static_rows::conditional(txn, object));
        if index.conditional_sources.binary_search(card).is_ok() != is_conditional {
            member(
                &mut Arc::make_mut(&mut index).conditional_sources,
                *card,
                is_conditional,
            );
        }
    }
    index
}
