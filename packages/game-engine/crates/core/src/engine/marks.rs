//! What permanents and players have become (`mtg_contracts::marks`): the one
//! place that gives, moves and ends a mark. CR 726, 729: the monarch and rad
//! counters bring inherent, source-independent triggered abilities.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{
    Amount, Atom, Cmp, Context, EventObjectRole, EventPlayerRole, MarkChange, MarkHolder, Node,
    Past, PlayerCounterKind, PlayerExpr, Pred, Ref, SetExpr, StaticRule, Verb,
};
use mtg_contracts::marks::{MAX_SPEED, MarkShare};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleTriggeredAbility {
    MonarchDraws,
    MonarchIsDealtDamage,
    /// CR 727.2.
    InitiativeUpkeep,
    InitiativeIsDealtDamage,
    InitiativeTaken,
    /// CR 729.1: the active player's rad counters, as their precombat main
    /// phase begins.
    Radiation,
    /// CR 702.179d.
    SpeedRises,
}

impl RuleTriggeredAbility {
    pub(super) fn designation(self) -> Option<MarkName> {
        match self {
            Self::MonarchDraws | Self::MonarchIsDealtDamage => Some(MarkName::Monarch),
            Self::InitiativeUpkeep | Self::InitiativeTaken | Self::InitiativeIsDealtDamage => {
                Some(MarkName::Initiative)
            }
            Self::Radiation | Self::SpeedRises => None,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::MonarchDraws | Self::MonarchIsDealtDamage => "The Monarch",
            Self::InitiativeUpkeep | Self::InitiativeTaken | Self::InitiativeIsDealtDamage => {
                "The Initiative"
            }
            Self::Radiation => "Rad counters",
            Self::SpeedRises => "Speed",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::MonarchDraws => "The monarch draws a card",
            Self::InitiativeUpkeep | Self::InitiativeTaken => "Venture into Undercity",
            Self::InitiativeIsDealtDamage => "The creatures’ controller takes the initiative",
            Self::MonarchIsDealtDamage => "The creature's controller becomes the monarch",
            Self::Radiation => "Rad counters: mill, then lose life for each nonland card",
            Self::SpeedRises => "Your speed increases by 1",
        }
    }

    pub(super) fn program(self) -> &'static SpellProgram {
        // CR 707.10, 726.2, 727.2: "that player" comes from the event,
        // including when another player controls a copy of the trigger.
        static DRAW: LazyLock<SpellProgram> = LazyLock::new(|| {
            program(Node::Do(Verb::Draw {
                player: PlayerExpr::event(EventPlayerRole::ActivePlayer),
                amount: Amount::fixed(1),
            }))
        });
        fn transfer(name: MarkName, recipient: PlayerExpr) -> SpellProgram {
            program(Node::Do(Verb::Mark {
                on: MarkHolder::Player(recipient),
                name,
                change: MarkChange::Give,
            }))
        }
        // CR 608.2h, 726.2: the monarch trigger asks for the one
        // creature's controller as it resolves.
        static CROWN: LazyLock<SpellProgram> = LazyLock::new(|| {
            transfer(
                MarkName::Monarch,
                PlayerExpr::ControllerOf {
                    object: Ref::EventObject {
                        role: EventObjectRole::DealtDamage,
                    },
                },
            )
        });
        // CR 510.2, 603.2c, 608.2i, 727.2: the common controller at
        // damage time defines the group. The effect acts on that player,
        // even if the creatures now have different controllers.
        static FLAG: LazyLock<SpellProgram> = LazyLock::new(|| {
            transfer(
                MarkName::Initiative,
                PlayerExpr::event(EventPlayerRole::ControllerOfEventObject),
            )
        });
        fn venture(role: EventPlayerRole) -> SpellProgram {
            program(Node::Do(Verb::Venture {
                player: PlayerExpr::event(role),
                into: Some(mtg_contracts::dungeons::DungeonName::Undercity),
            }))
        }
        static UPKEEP: LazyLock<SpellProgram> =
            LazyLock::new(|| venture(EventPlayerRole::ActivePlayer));
        static TAKEN: LazyLock<SpellProgram> =
            LazyLock::new(|| venture(EventPlayerRole::ActingPlayer));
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
        // CR 603.4: it rises only if it is still below the maximum.
        static SPEED: LazyLock<SpellProgram> = LazyLock::new(|| {
            let you = || PlayerExpr::you(Context::Triggered);
            program(Node::If {
                condition: mtg_contracts::kir::Cond::Marked {
                    name: MarkName::Speed,
                    is: Some(MarkIs::Number {
                        cmp: Cmp::AtMost,
                        number: MAX_SPEED - 1,
                    }),
                    players: you(),
                },
                then: Box::new(Node::Do(Verb::Mark {
                    on: MarkHolder::Player(you()),
                    name: MarkName::Speed,
                    change: MarkChange::Raise(1),
                })),
                otherwise: None,
            })
        });
        match self {
            Self::MonarchDraws => &DRAW,
            Self::MonarchIsDealtDamage => &CROWN,
            Self::InitiativeIsDealtDamage => &FLAG,
            Self::InitiativeUpkeep => &UPKEEP,
            Self::InitiativeTaken => &TAKEN,
            Self::Radiation => &RADIATION,
            Self::SpeedRises => &SPEED,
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

/// The keywords among `printed` that can give a permanent's controller a mark.
pub(super) fn automatic(
    printed: &[mtg_contracts::Keyword],
) -> impl Iterator<Item = KeywordAbility> + '_ {
    (AUTOMATIC.iter().map(|one| one.keyword))
        .chain([KeywordAbility::StartYourEngines])
        .filter(|keyword| printed.has(*keyword))
}

/// Whether a card in this game prints `keyword`. No effect gives one of these.
fn in_game(txn: &RulesTxn, keyword: KeywordAbility) -> bool {
    txn.card_index.data.automatic_marks.contains(&keyword)
}

/// Whether `permanent` prints `keyword` and still has it.
fn keeps(txn: &RulesTxn, permanent: ObjectId, keyword: KeywordAbility) -> Result<bool, String> {
    Ok(txn.copiable_definition(permanent)?.keywords.has(keyword)
        && txn.has_keyword(permanent, keyword)?)
}

/// CR 704.5aa: who has no speed and controls a permanent that starts it.
pub(super) fn starting_engines(txn: &RulesTxn) -> Result<Vec<ProposedEvent>, String> {
    let without = |player: PlayerId| !txn.player(player).marks.has(MarkName::Speed);
    if !in_game(txn, KeywordAbility::StartYourEngines)
        || !txn.live_players().into_iter().any(without)
    {
        return Ok(vec![]);
    }
    let mut starts = BTreeSet::new();
    for permanent in txn.state.rules.objects.values() {
        let player = permanent.controller;
        if permanent.present_on_battlefield()
            && txn.is_live(player)
            && without(player)
            && !starts.contains(&player)
            && keeps(txn, permanent.id, KeywordAbility::StartYourEngines)?
        {
            starts.insert(player);
        }
    }
    let start = |player| ProposedEvent::Mark {
        holder: AttachmentHost::Player { player },
        mark: Mark::number(MarkName::Speed, 1),
        by: player,
    };
    Ok(starts.into_iter().map(start).collect())
}

/// CR 702.131b-d, 702.195a-c, 702.26b. Read all recipients from the same
/// layered board. Each nonempty wave gives at least one player a mark and
/// nobody loses one.
pub(super) fn grant_automatic(txn: &mut RulesTxn) -> Result<(), String> {
    loop {
        let wants = |player: PlayerId, one: &Automatic| {
            in_game(txn, one.keyword)
                && txn.is_live(player)
                && !txn.player(player).marks.has(one.name)
        };
        if !(txn.seating().all()).any(|p| AUTOMATIC.iter().any(|one| wants(p, one))) {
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
                    if keeps(txn, permanent, one.keyword)? {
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
                events.push(publish::table_events::Beat::Marked(
                    player, holder, mark, false,
                ));
            }
        }
        txn.reconcile_controllers()?;
    }
}

/// CR 726.4, 727.4. Pass every unique designation at the same departure.
pub(super) fn pass_on(txn: &mut RulesTxn, left: PlayerId) -> Result<(), String> {
    let next = txn
        .state
        .rules
        .active
        .filter(|p| txn.is_live(*p))
        .or_else(|| txn.next_live(txn.state.rules.turn_owner));
    let names: Vec<_> = txn
        .player(left)
        .marks
        .iter()
        .map(|m| m.name)
        .filter(|n| n.share() == MarkShare::One)
        .collect();
    let mut occurrences = vec![];
    for name in names {
        if let Some(player) = next {
            occurrences.push(ProposedEvent::Mark {
                holder: AttachmentHost::Player { player },
                mark: Mark::flag(name),
                by: player,
            });
        } else {
            take(txn, AttachmentHost::Player { player: left }, name);
        }
    }
    if !occurrences.is_empty() {
        txn.commit_batch(
            BatchCause::Departure { player: left },
            EventGroup::Simultaneous { occurrences },
        )?;
    }
    Ok(())
}

/// CR 726.2, 727.2, 729.1. Read designations at the event. A player can
/// hold both, so a single hit may trigger both transfers.
fn rule_triggered(
    witness: &TriggerEventWitness,
    holds: impl Fn(PlayerId, MarkName) -> bool,
) -> Vec<(RuleTriggeredAbility, PlayerId)> {
    use RuleTriggeredAbility::*;
    match witness {
        TriggerEventWitness::StepBegan {
            turn,
            active: Some(active),
            owner,
        } if active == owner => match turn.step {
            TurnStep::End if holds(*active, MarkName::Monarch) => vec![(MonarchDraws, *active)],
            TurnStep::Upkeep if holds(*active, MarkName::Initiative) => {
                vec![(InitiativeUpkeep, *active)]
            }
            TurnStep::PrecombatMain => vec![(Radiation, *active)],
            _ => vec![],
        },
        TriggerEventWitness::MarkGained {
            player: Some(player),
            mark,
            ..
        } if mark.name == MarkName::Initiative => vec![(InitiativeTaken, *player)],
        TriggerEventWitness::DamageDealt {
            kind: DamageKind::Combat,
            damage,
            match_source,
            ..
        } if let DamageRecipient::Player { player } = damage.recipient
            && damage.amount > Quantity::zero()
            && match_source
                .as_deref()
                .unwrap_or(&damage.source)
                .characteristics
                .has_type(CardKind::Creature) =>
        {
            [
                (MarkName::Monarch, MonarchIsDealtDamage),
                (MarkName::Initiative, InitiativeIsDealtDamage),
            ]
            .into_iter()
            .filter_map(|(name, ability)| holds(player, name).then_some((ability, player)))
            .collect()
        }
        _ => vec![],
    }
}
/// CR 702.179d: whose speed a loss of life can raise.
fn speeding(txn: &RulesTxn, witness: &TriggerEventWitness) -> Option<PlayerId> {
    let TriggerEventWitness::LifeChanged {
        player,
        gain: false,
        ..
    } = witness
    else {
        return None;
    };
    (txn.state.rules.active).filter(|active| active != player && txn.is_live(*active))
}
fn validate_rule_trigger(
    txn: &RulesTxn,
    ability: RuleTriggeredAbility,
    controller: PlayerId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    // The counters or the crown it triggered on may have gone since (CR 603.4).
    let matches = match ability {
        RuleTriggeredAbility::SpeedRises => matches!(
            witness,
            TriggerEventWitness::LifeChanged { player, gain: false, .. } if *player != controller
        ),
        _ => rule_triggered(witness, |player, _| player == controller)
            .contains(&(ability, controller)),
    };
    if !txn.seating().has(controller) || !matches {
        return Err("rule trigger does not match its occurrence".into());
    }
    match witness {
        TriggerEventWitness::LifeChanged { .. } | TriggerEventWitness::MarkGained { .. } => Ok(()),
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
    hits: &mut BTreeSet<PlayerId>,
) -> Result<(), String> {
    if let Some(player) = speeding(txn, witness) {
        let turn = txn.state.rules.turn.number;
        let row = txn.player(player);
        let speed = row.marks.number(MarkName::Speed);
        if (1..MAX_SPEED).contains(&speed) && row.speed_rose != Some(turn) {
            txn.player_mut(player).speed_rose = Some(turn);
            let ability = RuleTriggeredAbility::SpeedRises;
            return enqueue_rule_trigger(txn, occurrence, ability, player, witness.clone());
        }
        return Ok(());
    }
    let mut observed;
    let mut witness = witness;
    if let TriggerEventWitness::DamageDealt {
        kind: DamageKind::Combat,
        damage,
        ..
    } = witness
        && let DamageRecipient::Player { player } = damage.recipient
        && (txn.holds_mark(player, MarkName::Monarch)
            || txn.holds_mark(player, MarkName::Initiative))
        && txn
            .current(damage.source.object)
            .is_ok_and(|o| o.present_on_battlefield())
    {
        observed = witness.clone();
        if let TriggerEventWitness::DamageDealt { match_source, .. } = &mut observed {
            *match_source = Some(Box::new(txn.object_before(damage.source.object)?));
        }
        witness = &observed;
    }
    for (ability, player) in rule_triggered(witness, |p, name| txn.holds_mark(p, name)) {
        if ability == RuleTriggeredAbility::Radiation
            && !txn
                .player_counter_total(player, Some(PlayerCounterKind::Rad))
                .is_positive()
        {
            continue;
        }
        // CR 727.2: "one or more creatures a player controls", once per
        // controller within this simultaneous damage batch.
        if ability == RuleTriggeredAbility::InitiativeIsDealtDamage
            && let TriggerEventWitness::DamageDealt {
                damage,
                match_source,
                ..
            } = witness
            && !hits.insert(match_source.as_deref().unwrap_or(&damage.source).controller)
        {
            continue;
        }
        enqueue_rule_trigger(txn, occurrence, ability, player, witness.clone())?;
    }
    Ok(())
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
        hits: &mut BTreeSet<PlayerId>,
    ) -> Result<(), String> {
        collect_rule_trigger(self, occurrence, witness, hits)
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
    let changed = |marks: &Marks| match change {
        MarkChange::Give | MarkChange::Take => given_by(name, by),
        MarkChange::Unlock(half) | MarkChange::Lock(half) => Mark::unlocked(half),
        MarkChange::Set(number) => Mark::number(name, number.into()),
        MarkChange::Raise(more) => Mark::number(name, marks.number(name) + u32::from(more)),
    };
    if !changed(&Marks::default()).formed() {
        return Err("a mark no instruction gives".into());
    }
    let mut objects = vec![];
    match on {
        MarkHolder::Player(player) => {
            for player in txn.control_players(task, player)? {
                let marks = &txn.player(player).marks;
                let mark = changed(marks);
                // CR 727.5: taking the initiative again is still an event.
                if txn.is_live(player) && (name == MarkName::Initiative || !marks.contains(&mark)) {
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
                let holder = AttachmentHost::Object(object);
                let marks = txn.effective_marks(current)?;
                let mark = changed(&marks);
                if let MarkChange::Take | MarkChange::Lock(_) = change {
                    if current.marks.contains(&mark) {
                        events.push(ProposedEvent::Unmark { holder, mark, by });
                    }
                    continue;
                }
                let can = match name {
                    // CR 723.3a: only one with a prepare spell.
                    MarkName::Prepared => tokens::prepare_spell(txn, object)?.is_some(),
                    MarkName::Unlocked => rooms::is_room(txn, object)?,
                    MarkName::Suspected => {
                        txn.characteristics(object)?.has_type(CardKind::Creature)
                    }
                    _ => true,
                };
                if can && !marks.contains(&mark) {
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
    if !give(txn, holder, mark)? && mark.name != MarkName::Initiative {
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

pub(super) fn lose(
    txn: &mut RulesTxn,
    holder: AttachmentHost,
    mark: &Mark,
) -> Result<EventFacts, String> {
    let AttachmentHost::Object(object) = holder else {
        return Err("no instruction takes a mark from a player".into());
    };
    let row = (txn.rules_mut().objects.get_mut(&object.card)).filter(|o| o.id == object);
    let row = row.ok_or("missing marked permanent")?;
    if !row.marks.retain(|had| had != mark) {
        return Err("a mark it doesn't have".into());
    }
    if mark.name == MarkName::Suspected {
        row.suspected_at = None;
    }
    Ok(EventFacts {
        object: Some(object),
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
            // CR 613.7: when it got the abilities it has as a suspected one.
            let time = match name {
                MarkName::Suspected => Some(txn.allocate_timestamp(None)?),
                _ => None,
            };
            let row = txn.rules_mut().objects.get_mut(&object.card);
            let row = row.ok_or("missing marked permanent")?;
            row.suspected_at = time.or(row.suspected_at);
            Ok(row.marks.give(mark))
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

/// End the marks of permanents that `end` ends, given by one of `givers` if a
/// player gave them, also while a holder is phased out.
pub(super) fn expire(txn: &mut RulesTxn, end: MarkEnd, givers: &[PlayerId]) {
    let over = |mark: &Mark| mark.name.ends() == end && mark.by.is_none_or(|p| givers.contains(&p));
    txn.rules_mut().objects.mutate_where(
        |o| o.marks.iter().any(over),
        |o| {
            o.marks.retain(|mark| !over(mark));
        },
    );
}
