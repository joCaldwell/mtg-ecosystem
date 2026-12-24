//! CR 701.15, 701.37: object designations. CR 726: the monarch. CR 729: rad
//! counters. The monarch and rad counters bring inherent, source-independent
//! triggered abilities.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{
    Amount, Atom, Context, EventObjectRole, Node, Past, PlayerCounterKind, PlayerDesignation,
    PlayerExpr, Pred, Ref, SetExpr, Verb,
};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleTriggeredAbility {
    DrawAtDesignatedEndStep,
    TransferDesignationOnCombatDamage,
    /// CR 729.1: the active player's rad counters, as their precombat main
    /// phase begins.
    Radiation,
}

impl RuleTriggeredAbility {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::DrawAtDesignatedEndStep => "The monarch draws a card",
            Self::TransferDesignationOnCombatDamage => {
                "The creature's controller becomes the monarch"
            }
            Self::Radiation => "Rad counters: mill, then lose life for each nonland card",
        }
    }

    pub(super) fn program(self) -> &'static SpellProgram {
        static DRAW: LazyLock<SpellProgram> = LazyLock::new(|| {
            program(Node::Do(Verb::Draw {
                player: PlayerExpr::you(Context::Triggered),
                amount: Amount::fixed(1),
            }))
        });
        static TRANSFER: LazyLock<SpellProgram> = LazyLock::new(|| {
            program(Node::Do(Verb::SetDesignation {
                designation: PlayerDesignation::Monarch,
                holder: PlayerExpr::ControllerOf {
                    object: Ref::EventObject {
                        role: EventObjectRole::DealtDamage,
                    },
                },
            }))
        });
        // CR 603.4, 608.2h, 729.1: without rad counters as it resolves, the
        // player mills nothing and every later number is zero.
        static RADIATION: LazyLock<SpellProgram> = LazyLock::new(|| {
            let player = || PlayerExpr::you(Context::Triggered);
            let nonland_milled = || Amount::Count {
                set: SetExpr::Past {
                    of: Past::Kept { id: 0 },
                    reached: None,
                    filter: Pred(vec![Atom::NotType {
                        kind: CardKind::Land,
                    }]),
                },
            };
            program(Node::Seq(vec![
                Node::Do(Verb::Mill {
                    player: player(),
                    amount: Amount::PlayerCounters {
                        player: player(),
                        counter: Some(PlayerCounterKind::Rad),
                    },
                })
                .keep(0),
                Node::Do(Verb::LoseLife {
                    player: player(),
                    amount: nonland_milled(),
                }),
                Node::Do(Verb::RemovePlayerCounters {
                    player: player(),
                    counter: PlayerCounterKind::Rad,
                    amount: nonland_milled(),
                }),
            ]))
        });
        match self {
            Self::DrawAtDesignatedEndStep => &DRAW,
            Self::TransferDesignationOnCombatDamage => &TRANSFER,
            Self::Radiation => &RADIATION,
        }
    }
}

fn program(node: Node) -> SpellProgram {
    SpellProgram {
        timing: SpellTiming::Instant,
        resolution: SpellResolution::Instructions,
        functioning_zone: FunctioningZone::Stack,
        variable_target_count: None,
        division: None,
        targets: vec![],
        instructions: vec![Instruction::Kernel {
            node,
            source_block: 0,
        }],
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn holds_designation(
        &self,
        player: PlayerId,
        designation: PlayerDesignation,
    ) -> bool {
        holds_designation(self, player, designation)
    }

    #[inline]
    pub(super) fn grant_ascend(&mut self) -> Result<(), String> {
        grant_ascend(self)
    }

    #[inline]
    fn set_designated_player(
        &mut self,
        designation: PlayerDesignation,
        next: Option<PlayerId>,
    ) -> Result<(), String> {
        set_designated_player(self, designation, next)
    }

    #[inline]
    pub(super) fn designate_player(
        &mut self,
        frame: &Resolving,
        designation: PlayerDesignation,
        holder: &PlayerExpr,
    ) -> Result<(), String> {
        designate_player(self, frame, designation, holder)
    }

    #[inline]
    pub(super) fn transfer_departing_designation(
        &mut self,
        player: PlayerId,
    ) -> Result<(), String> {
        transfer_departing_designation(self, player)
    }

    #[inline]
    fn monarch_trigger(
        witness: &TriggerEventWitness,
        monarch: PlayerId,
    ) -> Option<RuleTriggeredAbility> {
        monarch_trigger(witness, monarch)
    }

    #[inline]
    pub(super) fn validate_rule_trigger(
        &self,
        ability: RuleTriggeredAbility,
        controller: PlayerId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        validate_rule_trigger(self, ability, controller, witness)
    }

    #[inline]
    pub(super) fn collect_designation_trigger(
        &mut self,
        occurrence: &OccurrenceId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        collect_designation_trigger(self, occurrence, witness)
    }
}

fn holds_designation(txn: &RulesTxn, player: PlayerId, designation: PlayerDesignation) -> bool {
    txn.is_live(player)
        && match designation {
            PlayerDesignation::Monarch => txn.state.rules.monarch == Some(player),
            PlayerDesignation::CitysBlessing => txn.state.rules.citys_blessing.contains(&player),
        }
}

// CR 702.131b–d, 702.26b. Read all recipients from the same layered board.
// Each nonempty wave adds at least one player and nobody loses the designation.
fn grant_ascend(txn: &mut RulesTxn) -> Result<(), String> {
    loop {
        if !txn
            .state
            .rules
            .original_seating
            .iter()
            .any(|&p| txn.is_live(p) && !txn.state.rules.citys_blessing.contains(&p))
        {
            return Ok(());
        }
        let summary = txn.static_summary();
        if Arc::ptr_eq(&txn.state.rules.cards, &txn.card_index.cards)
            && !txn.card_index.data.has_ascend
            && txn.state.rules.tokens.is_empty()
            && txn.state.rules.effects.is_empty()
            && txn.state.rules.emblems.is_empty()
            && !summary.unresolved
            && !summary.layer_ability
        {
            return Ok(());
        }
        let mut counts = [0usize; 4];
        let mut battlefield = Vec::new();
        for permanent in txn.state.rules.objects.values() {
            if permanent.present_on_battlefield() {
                counts[usize::from(permanent.controller.0)] += 1;
                battlefield.push(permanent);
            }
        }
        let mut recipients = Vec::new();
        for &player in txn.state.rules.original_seating.iter() {
            if counts[usize::from(player.0)] < 10
                || !txn.is_live(player)
                || txn.state.rules.citys_blessing.contains(&player)
            {
                continue;
            }
            for &permanent in &battlefield {
                if permanent.controller == player
                    && txn.has_keyword(permanent.id, KeywordAbility::Ascend)?
                {
                    recipients.push(player);
                    break;
                }
            }
        }
        if recipients.is_empty() {
            return Ok(());
        }
        txn.rules_mut().citys_blessing.extend(&recipients);
        for player in recipients {
            // Each acquisition has no predecessor, even if another seat holds it.
            txn.record_event(Event::DesignationChanged {
                designation: PlayerDesignation::CitysBlessing,
                previous: None,
                next: Some(player),
            })?;
        }
        txn.reconcile_controllers()?;
    }
}
fn set_designated_player(
    txn: &mut RulesTxn,
    designation: PlayerDesignation,
    next: Option<PlayerId>,
) -> Result<(), String> {
    let previous = match designation {
        PlayerDesignation::Monarch => txn.state.rules.monarch,
        PlayerDesignation::CitysBlessing => {
            return Err("only ascend grants the city's blessing".into());
        }
    };
    if previous == next {
        return Ok(());
    }
    txn.rules_mut().monarch = next;
    txn.record_event(Event::DesignationChanged {
        designation,
        previous,
        next,
    })
}
fn designate_player(
    txn: &mut RulesTxn,
    frame: &Resolving,
    designation: PlayerDesignation,
    holder: &PlayerExpr,
) -> Result<(), String> {
    match txn.kernel_players(frame, holder)?.as_slice() {
        [player] if txn.is_live(*player) => txn.set_designated_player(designation, Some(*player)),
        [_] | [] => Ok(()),
        _ => Err("designation requires one player".into()),
    }
}
fn transfer_departing_designation(txn: &mut RulesTxn, player: PlayerId) -> Result<(), String> {
    if txn.state.rules.monarch != Some(player) {
        return Ok(());
    }
    let next = txn
        .state
        .rules
        .active
        .filter(|p| txn.is_live(*p))
        .or_else(|| txn.next_live(txn.state.rules.turn_owner));
    txn.set_designated_player(PlayerDesignation::Monarch, next)
}
fn monarch_trigger(
    witness: &TriggerEventWitness,
    monarch: PlayerId,
) -> Option<RuleTriggeredAbility> {
    match witness {
        TriggerEventWitness::StepBegan {
            turn,
            active: Some(active),
            owner,
        } if turn.step == TurnStep::End && *active == monarch && *owner == monarch => {
            Some(RuleTriggeredAbility::DrawAtDesignatedEndStep)
        }
        // CR 726.2: "Whenever a creature deals combat damage to the monarch, ..."
        TriggerEventWitness::DamageDealt {
            kind: DamageKind::Combat,
            damage,
            match_source,
            ..
        } if damage.recipient == (DamageRecipient::Player { player: monarch })
            && damage.amount > Quantity::zero()
            && match_source
                .as_deref()
                .unwrap_or(&damage.source)
                .characteristics
                .has_type(CardKind::Creature) =>
        {
            Some(RuleTriggeredAbility::TransferDesignationOnCombatDamage)
        }
        _ => None,
    }
}
/// CR 505.1, 729.1: the player whose precombat main phase began.
fn precombat_main_player(witness: &TriggerEventWitness) -> Option<PlayerId> {
    match witness {
        TriggerEventWitness::StepBegan {
            turn,
            active: Some(active),
            owner,
        } if turn.step == TurnStep::PrecombatMain && active == owner => Some(*active),
        _ => None,
    }
}
fn validate_rule_trigger(
    txn: &RulesTxn,
    ability: RuleTriggeredAbility,
    controller: PlayerId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    let matches = match ability {
        // The counters it triggered on may have gone since (CR 603.4).
        RuleTriggeredAbility::Radiation => precombat_main_player(witness) == Some(controller),
        RuleTriggeredAbility::DrawAtDesignatedEndStep
        | RuleTriggeredAbility::TransferDesignationOnCombatDamage => {
            RulesTxn::monarch_trigger(witness, controller) == Some(ability)
        }
    };
    if !txn.state.rules.original_seating.contains(&controller) || !matches {
        return Err("rule trigger does not match its occurrence".into());
    }
    match witness {
        TriggerEventWitness::StepBegan { turn, .. }
            if turn.number <= txn.state.rules.turn.number =>
        {
            Ok(())
        }
        TriggerEventWitness::DamageDealt {
            damage,
            match_source,
            ..
        } if match_source
            .as_ref()
            .is_none_or(|facts| facts.object == damage.source.object) =>
        {
            txn.validate_fact_identity(&damage.source)
        }
        _ => Err("rule trigger has an invalid event witness".into()),
    }
}
fn collect_designation_trigger(
    txn: &mut RulesTxn,
    occurrence: &OccurrenceId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    if let Some(player) = precombat_main_player(witness)
        && txn
            .player_counter_total(player, Some(PlayerCounterKind::Rad))
            .is_positive()
    {
        return enqueue_rule_trigger(
            txn,
            occurrence,
            RuleTriggeredAbility::Radiation,
            player,
            witness.clone(),
        );
    }
    let Some(monarch) = txn.state.rules.monarch else {
        return Ok(());
    };
    let mut witness = witness.clone();
    if let TriggerEventWitness::DamageDealt {
        damage,
        match_source,
        ..
    } = &mut witness
        && txn
            .current(damage.source.object)
            .is_ok_and(|object| object.present_on_battlefield())
    {
        *match_source = Some(Box::new(txn.object_before(damage.source.object)?));
    }
    let Some(ability) = RulesTxn::monarch_trigger(&witness, monarch) else {
        return Ok(());
    };
    enqueue_rule_trigger(txn, occurrence, ability, monarch, witness)
}
fn enqueue_rule_trigger(
    txn: &mut RulesTxn,
    occurrence: &OccurrenceId,
    ability: RuleTriggeredAbility,
    controller: PlayerId,
    witness: TriggerEventWitness,
) -> Result<(), String> {
    let binding = txn.followup_event_binding(&witness)?;
    txn.enqueue_trigger(
        (EffectiveTriggerAbility::Rule { ability }, None),
        controller.into(),
        None,
        None,
        None,
        None,
        (
            TriggerOccurrenceId::Batch(occurrence.clone()),
            witness,
            binding,
            0,
        ),
    )?;
    Ok(())
}

impl RulesTxn {
    #[inline]
    pub(super) fn designation_batch(&self) -> Result<Option<(BatchCause, EventGroup)>, String> {
        designation_batch(self)
    }

    #[inline]
    pub(super) fn object_designations(
        &self,
        object: &Object,
    ) -> Result<mtg_view::ObjectDesignations, String> {
        object_designations_with_sources(self, object, None)
    }

    #[inline]
    pub(super) fn object_designations_with_sources(
        &self,
        object: &Object,
        sources: Option<&[CardId]>,
    ) -> Result<mtg_view::ObjectDesignations, String> {
        object_designations_with_sources(self, object, sources)
    }
}

/// CR 701.15b–d: read continuous goads from current sources, never
/// storing them on the recipient or counting the same goader twice.
fn object_designations_with_sources(
    txn: &RulesTxn,
    object: &Object,
    sources: Option<&[CardId]>,
) -> Result<mtg_view::ObjectDesignations, String> {
    use mtg_contracts::kir::{ObjectDesignation, StaticRule};
    let mut result = object.designations.clone();
    result.ring_bearer = object.ring_bearer();
    if object.present_on_battlefield() {
        debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
        let summary = txn.static_summary();
        if summary.unresolved || summary.designates {
            for (source, rule) in txn.static_declaration_rules_with_sources(sources, |rule| {
                matches!(
                    rule,
                    StaticRule::Designate {
                        designation: ObjectDesignation::Goaded,
                        ..
                    }
                )
            })? {
                if let StaticRule::Designate { affects, .. } = rule
                    && txn.declaration_scope(affects, source, object.id)?
                    && let Err(i) = result.goaders.binary_search(&source.controller)
                {
                    result.goaders.insert(i, source.controller);
                }
            }
        }
    }
    Ok(result)
}

/// CR 701.15c–d, 701.37: bind the actual transitions against a shared prior.
/// A static goad by this player also prevents adding a timed one.
fn designation_batch(txn: &RulesTxn) -> Result<Option<(BatchCause, EventGroup)>, String> {
    use mtg_contracts::kir::ObjectDesignation;
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return Err("designation outside kernel".into());
    };
    let (frame, node, block) = txn.active_kernel_node()?;
    if let Node::Do(Verb::SetClassLevel { level }) = node {
        let object = txn
            .entry(frame.stack_id)?
            .source
            .ok_or("level activation without source")?;
        // CR 400.7, 702.26b, 603.2e: no change to an absent or already matching source.
        if !txn
            .current(object)
            .is_ok_and(|o| o.present_on_battlefield() && o.designations.class_level != Some(*level))
        {
            return Ok(None);
        }
        let proposed = ProposedEvent::SetClassLevel {
            object,
            level: *level,
        };
        return Ok(Some((
            txn.instruction_cause(frame, block)?,
            EventGroup::Occurrence { proposed },
        )));
    }
    let Node::Do(Verb::DesignateObjects { on, designation }) = node else {
        return Err("missing designation instruction".into());
    };
    let controller = txn.entry(frame.stack_id)?.controller;
    let mut occurrences = vec![];
    for object in txn.control_objects(task, on)? {
        let Ok(o) = txn.current(object) else { continue };
        if let ObjectDesignation::Exiled { designation: mark } = designation {
            // CR 108.2b, 702.185a: a token is no card, and only the card
            // whose ability it is gets warped.
            if o.zone == Zone::Exile
                && !txn.state.rules.tokens.contains_key(&object.card)
                && casting::designates(txn.physical_definition(object.card)?, *mark)
            {
                occurrences.push(ProposedEvent::DesignateObject {
                    object,
                    designation: *designation,
                    controller,
                });
            }
            continue;
        }
        if !o.present_on_battlefield() {
            continue;
        }
        let prior = txn.object_designations(o)?;
        let already = match designation {
            ObjectDesignation::RingBearer => prior.ring_bearer,
            ObjectDesignation::Monstrous => prior.monstrous,
            // CR 723.3a: neither case is a designation event.
            ObjectDesignation::Prepared => {
                prior.prepared || tokens::prepare_spell(txn, object)?.is_none()
            }
            ObjectDesignation::Goaded => prior.goaders.contains(&controller),
            // CR 709.5f: no unlock instruction compiles; only the special
            // action and entry unlock a door.
            ObjectDesignation::Unlocked { .. } | ObjectDesignation::Exiled { .. } => {
                return Err("unlock instructions are not admitted".into());
            }
        };
        if !already {
            occurrences.push(ProposedEvent::DesignateObject {
                object,
                designation: *designation,
                controller,
            });
        }
    }
    let group = match occurrences.len() {
        0 => return Ok(None),
        1 => EventGroup::Occurrence {
            proposed: occurrences.remove(0),
        },
        _ => EventGroup::Simultaneous { occurrences },
    };
    Ok(Some((txn.instruction_cause(frame, block)?, group)))
}

/// CR 702.170c-d, 702.185a: the exiled card's owner may cast it on a later
/// turn.
fn designate_exiled(
    txn: &mut RulesTxn,
    object: ObjectId,
    designation: ExileDesignation,
    authority: BatchAuthority<'_>,
) -> Result<EventFacts, String> {
    if !matches!(authority, BatchAuthority::DesignateObjects)
        || txn.current(object)?.zone != Zone::Exile
    {
        return Err("designation without a bound exiled card".into());
    }
    let turn = txn.state.rules.turn.number;
    let exiled = (txn.rules_mut().objects.get_mut(&object.card)).ok_or("missing exiled card")?;
    // CR 702.170c: a card exiled face down is turned face up.
    exiled.exiled_face_down = None;
    exiled.exile_permission = Some(ExilePermission {
        player: exiled.controller,
        designation,
        action: mtg_contracts::kir::PlayAction::Cast,
        after_turn: Some(turn),
    });
    Ok(EventFacts {
        object: Some(object),
        ..Default::default()
    })
}

pub(super) fn apply_designation(
    txn: &mut RulesTxn,
    proposed: &ProposedEvent,
    authority: BatchAuthority<'_>,
) -> Result<EventFacts, String> {
    use mtg_contracts::kir::ObjectDesignation;
    let (ProposedEvent::DesignateObject { object, .. }
    | ProposedEvent::SetClassLevel { object, .. }) = proposed
    else {
        return Err("not a designation".into());
    };
    if let ProposedEvent::DesignateObject {
        designation: ObjectDesignation::Exiled { designation },
        ..
    } = proposed
    {
        return designate_exiled(txn, *object, *designation, authority);
    }
    if !matches!(
        authority,
        BatchAuthority::DesignateObjects | BatchAuthority::Unlock
    ) || !txn.current(*object)?.present_on_battlefield()
    {
        return Err("designation without a bound permanent".into());
    }
    if let ProposedEvent::DesignateObject {
        designation: ObjectDesignation::RingBearer,
        controller,
        ..
    } = proposed
    {
        if txn.current(*object)?.controller != *controller {
            return Err("selection no longer controlled".into());
        }
        // CR 701.54a: even a phased-out former bearer is superseded.
        if txn
            .state
            .rules
            .objects
            .values()
            .any(|p| p.controller == *controller && p.designations.ring_bearer)
        {
            txn.rules_mut().objects.mutate_where(
                |p| p.controller == *controller && p.designations.ring_bearer,
                |permanent| {
                    permanent.designations.ring_bearer = false;
                },
            );
        }
    }
    let marks = &mut txn
        .rules_mut()
        .objects
        .get_mut(&object.card)
        .ok_or("missing designation object")?
        .designations;
    match proposed {
        ProposedEvent::SetClassLevel { level, .. }
            if *level >= 2 && marks.class_level != Some(*level) =>
        {
            marks.class_level = Some(*level)
        }
        ProposedEvent::DesignateObject {
            designation: ObjectDesignation::RingBearer,
            ..
        } => marks.ring_bearer = true,
        ProposedEvent::DesignateObject {
            designation: ObjectDesignation::Monstrous,
            ..
        } if !marks.monstrous => marks.monstrous = true,
        ProposedEvent::DesignateObject {
            designation: ObjectDesignation::Prepared,
            ..
        } if !marks.prepared => {
            marks.prepared = true;
            if let Some(spell) = tokens::prepare_spell(txn, *object)? {
                tokens::create_prepare_copy(txn, *object, spell)?;
            }
        }
        ProposedEvent::DesignateObject {
            designation: ObjectDesignation::Goaded,
            controller,
            ..
        } if let Err(i) = marks.goaders.binary_search(controller) => {
            marks.goaders.insert(i, *controller)
        }
        // CR 709.5e: only the unlock special action's batch unlocks a door.
        ProposedEvent::DesignateObject {
            designation: ObjectDesignation::Unlocked { half },
            ..
        } if matches!(authority, BatchAuthority::Unlock)
            && let Err(i) = marks
                .unlocked
                .binary_search(&mtg_view::DoorHalf::from(*half)) =>
        {
            marks.unlocked.insert(i, (*half).into())
        }
        _ => return Err("repeated designation transition".into()),
    }
    Ok(EventFacts {
        object: Some(*object),
        ..Default::default()
    })
}
