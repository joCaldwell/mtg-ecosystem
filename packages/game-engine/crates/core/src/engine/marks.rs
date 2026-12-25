//! What permanents and players have become (`mtg_contracts::marks`): the one
//! place that gives, moves and ends a mark. CR 726, 729: the monarch and rad
//! counters bring inherent, source-independent triggered abilities.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{
    Amount, Atom, Context, EventObjectRole, MarkChange, MarkHolder, Node, Past, PlayerCounterKind,
    PlayerExpr, Pred, Ref, SetExpr, StaticRule, Verb,
};
use mtg_contracts::marks::MarkShare;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleTriggeredAbility {
    MonarchDraws,
    MonarchIsDealtDamage,
    /// CR 729.1: the active player's rad counters, as their precombat main
    /// phase begins.
    Radiation,
}

impl RuleTriggeredAbility {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::MonarchDraws => "The monarch draws a card",
            Self::MonarchIsDealtDamage => "The creature's controller becomes the monarch",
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
            program(Node::Do(Verb::Mark {
                on: MarkHolder::Player(PlayerExpr::ControllerOf {
                    object: Ref::EventObject {
                        role: EventObjectRole::DealtDamage,
                    },
                }),
                name: MarkName::Monarch,
                change: MarkChange::Give,
            }))
        });
        // CR 603.4, 608.2h, 729.1: without rad counters as it resolves, the
        // player mills nothing and every later number is zero.
        static RADIATION: LazyLock<SpellProgram> = LazyLock::new(|| {
            let player = || PlayerExpr::you(Context::Triggered);
            let nonland_milled = || Amount::Count {
                set: SetExpr::Past {
                    of: Past::Step { id: 0 },
                    reached: None,
                    filter: Pred(vec![Atom::isnt(Atom::Type {
                        kind: CardKind::Land,
                    })]),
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
            Self::MonarchDraws => &DRAW,
            Self::MonarchIsDealtDamage => &TRANSFER,
            Self::Radiation => &RADIATION,
        }
    }
}

fn program(node: Node) -> SpellProgram {
    SpellProgram {
        timing: SpellTiming::Instant,
        resolution: SpellResolution::Instructions,
        functioning_zone: FunctioningZone::Stack,
        division: None,
        targets: vec![],
        instructions: vec![Instruction::Kernel {
            node,
            source_block: 0,
        }],
    }
}

/// CR 702.131b, 702.195a: what gives a player a mark for the rest of the game
/// any time they control a permanent with `keyword` and `enough` permanents
/// that `counts`.
struct Automatic {
    keyword: KeywordAbility,
    name: MarkName,
    enough: usize,
    counts: fn(&Characteristics) -> bool,
}

const AUTOMATIC: [Automatic; 2] = [
    Automatic {
        keyword: KeywordAbility::Ascend,
        name: MarkName::CitysBlessing,
        enough: 10,
        counts: |_| true,
    },
    Automatic {
        keyword: KeywordAbility::Storied,
        name: MarkName::EnduringStory,
        enough: 3,
        counts: |permanent| {
            permanent.has_type(CardKind::Artifact)
                || permanent.has_subtype("Saga")
                || permanent.legendary
        },
    },
];

/// Whether a card printing one of `keywords` can ever give its controller a
/// mark.
pub(super) fn automatic(keywords: &[mtg_contracts::Keyword]) -> bool {
    (AUTOMATIC.iter()).any(|one| keywords.has(one.keyword))
}

/// CR 702.131b-d, 702.195a-c, 702.26b. Read all recipients from the same
/// layered board. Each nonempty wave gives at least one player a mark and
/// nobody loses one.
pub(super) fn grant_automatic(txn: &mut RulesTxn) -> Result<(), String> {
    loop {
        let wants = |player: PlayerId, one: &Automatic| {
            txn.is_live(player) && !txn.player(player).marks.has(one.name)
        };
        if !(txn.seating().all()).any(|p| AUTOMATIC.iter().any(|one| wants(p, one))) {
            return Ok(());
        }
        let summary = txn.static_summary();
        if Arc::ptr_eq(&txn.state.rules.cards, &txn.card_index.cards)
            && !txn.card_index.data.has_automatic_marks
            && txn.state.rules.tokens.is_empty()
            && txn.state.rules.effects.is_empty()
            && txn.state.rules.emblems.is_empty()
            && !summary.unresolved
            && !summary.layer_ability
        {
            return Ok(());
        }
        let mut held = txn.seating().seats(|_| Vec::new());
        for permanent in txn.state.rules.objects.values() {
            if permanent.present_on_battlefield() {
                held[usize::from(permanent.controller.0)].push(permanent.id);
            }
        }
        let mut given = vec![];
        for player in txn.seating().all() {
            let permanents = &held[usize::from(player.0)];
            for one in &AUTOMATIC {
                if permanents.len() < one.enough || !wants(player, one) {
                    continue;
                }
                let mut keyword = false;
                for &permanent in permanents {
                    if txn.has_keyword(permanent, one.keyword)? {
                        keyword = true;
                        break;
                    }
                }
                if !keyword {
                    continue;
                }
                let mut counted = 0;
                for &permanent in permanents {
                    counted += usize::from((one.counts)(&txn.characteristics(permanent)?));
                }
                if counted >= one.enough {
                    given.push((player, Mark::flag(one.name)));
                }
            }
        }
        if given.is_empty() {
            return Ok(());
        }
        for (player, mark) in given {
            let holder = AttachmentHost::Player { player };
            give(txn, holder, mark)?;
            if let Some(events) = &mut txn.table_events {
                events.push(publish::table_events::Beat::Marked(player, holder, mark));
            }
        }
        txn.reconcile_controllers()?;
    }
}

/// CR 726.4: the crown of a player who left goes to the active player, else to
/// the next one in turn order.
pub(super) fn pass_on(txn: &mut RulesTxn, left: PlayerId) -> Result<(), String> {
    if !txn.player(left).marks.has(MarkName::Monarch) {
        return Ok(());
    }
    let next = (txn.state.rules.active)
        .filter(|p| txn.is_live(*p))
        .or_else(|| txn.next_live(txn.state.rules.turn_owner));
    let Some(player) = next else {
        take(
            txn,
            AttachmentHost::Player { player: left },
            MarkName::Monarch,
        );
        return Ok(());
    };
    let proposed = ProposedEvent::Mark {
        holder: AttachmentHost::Player { player },
        mark: Mark::flag(MarkName::Monarch),
        by: player,
    };
    txn.commit_batch(
        BatchCause::Departure { player: left },
        EventGroup::Occurrence { proposed },
    )?;
    Ok(())
}

fn monarch(txn: &RulesTxn) -> Option<PlayerId> {
    (txn.seating().all()).find(|p| txn.holds_mark(*p, MarkName::Monarch))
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
            Some(RuleTriggeredAbility::MonarchDraws)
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
            Some(RuleTriggeredAbility::MonarchIsDealtDamage)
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
        RuleTriggeredAbility::MonarchDraws | RuleTriggeredAbility::MonarchIsDealtDamage => {
            monarch_trigger(witness, controller) == Some(ability)
        }
    };
    if !txn.seating().has(controller) || !matches {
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
fn collect_rule_trigger(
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
    let Some(monarch) = monarch(txn) else {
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
    let Some(ability) = monarch_trigger(&witness, monarch) else {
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
    pub(super) fn holds_mark(&self, player: PlayerId, name: MarkName) -> bool {
        self.is_live(player) && self.player(player).marks.has(name)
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
    pub(super) fn collect_rule_trigger(
        &mut self,
        occurrence: &OccurrenceId,
        witness: &TriggerEventWitness,
    ) -> Result<(), String> {
        collect_rule_trigger(self, occurrence, witness)
    }

    /// What `object` is now, also through a static ability.
    #[inline]
    pub(super) fn effective_marks(&self, object: &Object) -> Result<Marks, String> {
        effective(self, object, None)
    }
}

/// CR 701.15b-d: read static marks from their current sources, never storing
/// them on the recipient or counting the same giver twice. CR 701.54e: a
/// phased-out permanent is nobody's Ring-bearer.
pub(super) fn effective(
    txn: &RulesTxn,
    object: &Object,
    sources: Option<&[CardId]>,
) -> Result<Marks, String> {
    let mut marks = object.marks.clone();
    if !object.present_on_battlefield() {
        marks.take(MarkName::RingBearer);
        return Ok(marks);
    }
    debug_assert!(sources.is_none_or(|s| s == txn.static_source_index()));
    let summary = txn.static_summary();
    if summary.unresolved || summary.marks {
        for (source, rule) in txn.static_declaration_rules_with_sources(sources, |rule| {
            matches!(rule, StaticRule::Mark { .. })
        })? {
            if let StaticRule::Mark { affects, name } = rule
                && txn.declaration_scope(affects, source, object.id)?
            {
                marks.give(given_by(*name, source.controller));
            }
        }
    }
    Ok(marks)
}

fn given_by(name: MarkName, giver: PlayerId) -> Mark {
    match name.form() {
        MarkForm::Giver => Mark::by(name, giver),
        MarkForm::Flag | MarkForm::Number | MarkForm::Half => Mark::flag(name),
    }
}

/// CR 608.2c: `Verb::Mark` and `Verb::MarkExiled` in one batch, and the
/// objects they acted on, also one that changes nothing about.
pub(super) fn proposed(
    txn: &RulesTxn,
    task: &kir::Task,
    verb: &Verb,
) -> Result<(Vec<ProposedEvent>, Vec<ObjectId>), String> {
    let by = txn.entry(txn.kernel_root()?.stack_id)?.controller;
    let mut events = vec![];
    let (on, name, change) = match verb {
        Verb::MarkExiled { on, designation } => {
            let objects = txn.control_objects(task, on)?;
            for &object in &objects {
                // CR 108.2b, 702.185a: a token is no card, and only the card
                // whose ability it is gets warped.
                if txn.current(object).is_ok_and(|o| o.zone == Zone::Exile)
                    && !txn.state.rules.tokens.contains_key(&object.card)
                    && casting::designates(txn.physical_definition(object.card)?, *designation)
                {
                    events.push(ProposedEvent::MarkExiled {
                        object,
                        designation: *designation,
                        by,
                    });
                }
            }
            return Ok((events, objects));
        }
        Verb::Mark { on, name, change } => (on, *name, *change),
        _ => return Err("not a mark instruction".into()),
    };
    let mark = match change {
        MarkChange::Give => given_by(name, by),
        MarkChange::Set(number) => Mark::number(name, number.into()),
    };
    if !mark.formed() {
        return Err("a mark no instruction gives".into());
    }
    let mut objects = vec![];
    match on {
        MarkHolder::Player(player) => {
            for player in txn.control_players(task, player)? {
                if txn.is_live(player) && !txn.player(player).marks.contains(&mark) {
                    let holder = AttachmentHost::Player { player };
                    events.push(ProposedEvent::Mark { holder, mark, by });
                }
            }
        }
        MarkHolder::Objects(on) => {
            objects = txn.control_objects(task, on)?;
            for &object in &objects {
                // CR 400.7, 702.26b, 603.2e: no change to an absent one or to
                // one that is this already.
                let Some(current) =
                    (txn.current(object).ok()).filter(|o| o.present_on_battlefield())
                else {
                    continue;
                };
                // CR 723.3a: only one with a prepare spell becomes prepared.
                if !txn.effective_marks(current)?.contains(&mark)
                    && (name != MarkName::Prepared || tokens::prepare_spell(txn, object)?.is_some())
                {
                    let holder = AttachmentHost::Object(object);
                    events.push(ProposedEvent::Mark { holder, mark, by });
                }
            }
        }
    }
    Ok((events, objects))
}

/// CR 702.170c-d, 702.185a: the exiled card's owner may cast it on a later
/// turn.
pub(super) fn apply_exiled(
    txn: &mut RulesTxn,
    object: ObjectId,
    designation: ExileDesignation,
) -> Result<EventFacts, String> {
    if txn.current(object)?.zone != Zone::Exile {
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

pub(super) fn apply(
    txn: &mut RulesTxn,
    holder: AttachmentHost,
    mark: Mark,
    by: PlayerId,
) -> Result<EventFacts, String> {
    // CR 701.54a: its controller chooses their own Ring-bearer.
    if let AttachmentHost::Object(object) = holder
        && mark.name.share() == MarkShare::OnePerController
        && txn.current(object)?.controller != by
    {
        return Err("selection no longer controlled".into());
    }
    if !give(txn, holder, mark)? {
        return Err("repeated mark".into());
    }
    let (object, player) = match holder {
        AttachmentHost::Object(object) => (Some(object), None),
        AttachmentHost::Player { player } => (None, Some(player)),
    };
    if mark.name == MarkName::Prepared
        && let Some(object) = object
        && let Some(spell) = tokens::prepare_spell(txn, object)?
    {
        tokens::create_prepare_copy(txn, object, spell)?;
    }
    Ok(EventFacts {
        object,
        player,
        ..Default::default()
    })
}

/// Give a permanent or a player in the game `mark`, and take it from whoever
/// it leaves. Whether the holder didn't have it.
pub(super) fn give(txn: &mut RulesTxn, holder: AttachmentHost, mark: Mark) -> Result<bool, String> {
    let name = mark.name;
    match holder {
        AttachmentHost::Player { player } => {
            if !txn.is_live(player) || !name.of_player() {
                return Err("a mark for no player in the game".into());
            }
            if name.share() == MarkShare::One {
                for other in txn.seating().all().filter(|other| *other != player) {
                    take(txn, AttachmentHost::Player { player: other }, name);
                }
            }
            Ok(txn.player_mut(player).marks.give(mark))
        }
        AttachmentHost::Object(object) => {
            let current = txn.current(object)?;
            if !current.present_on_battlefield() || name.of_player() {
                return Err("a mark for no permanent".into());
            }
            let controller = current.controller;
            // CR 701.54a: even a phased-out former bearer is superseded.
            if name.share() == MarkShare::OnePerController {
                let had =
                    |o: &Object| o.id != object && o.controller == controller && o.marks.has(name);
                txn.rules_mut().objects.mutate_where(had, |o| {
                    o.marks.take(name);
                });
            }
            let row = txn.rules_mut().objects.get_mut(&object.card);
            Ok(row.ok_or("missing marked permanent")?.marks.give(mark))
        }
    }
}

/// Take a mark away, if the holder has it.
pub(super) fn take(txn: &mut RulesTxn, holder: AttachmentHost, name: MarkName) {
    match holder {
        AttachmentHost::Player { player } => {
            if txn.player(player).marks.has(name) {
                txn.player_mut(player).marks.take(name);
            }
        }
        AttachmentHost::Object(object) => {
            if txn.current(object).is_ok_and(|o| o.marks.has(name))
                && let Some(row) = txn.rules_mut().objects.get_mut(&object.card)
            {
                row.marks.take(name);
            }
        }
    }
}

/// End the marks of permanents that `end` ends, given by one of `givers`,
/// also while a holder is phased out.
pub(super) fn expire(txn: &mut RulesTxn, end: MarkEnd, givers: &[PlayerId]) {
    let over =
        |mark: &Mark| mark.name.ends() == end && mark.by.is_some_and(|p| givers.contains(&p));
    if !givers.is_empty() {
        txn.rules_mut().objects.mutate_where(
            |o| o.marks.iter().any(over),
            |o| {
                o.marks.retain(|mark| !over(mark));
            },
        );
    }
}
