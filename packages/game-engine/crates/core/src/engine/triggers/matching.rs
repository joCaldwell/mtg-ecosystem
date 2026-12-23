//! Trigger event predicate evaluation and frozen-fact matching helpers.
#[cfg(feature = "testkit")]
use super::grouping;
use super::{AttackDestination, CastOccurrence, CopyOccurrence, TriggerEventWitness};
use crate::engine::history_query;
#[cfg(feature = "testkit")]
use crate::engine::{ActualDamage, DamageKind, TriggerCondition};
use crate::engine::{
    BeginningStep, Characteristics, Color, CounterChange, KeywordAbility, ManaProductionFacts,
    ObjectBefore, ObjectId, PlayerId, Quantity, RulesTxn, StackId, TurnState, TurnStep, Zone,
    chosen_cost,
};
use crate::query::{self, Attacked, ObjectFacts, PlayerView, Tri, player_in};
use mtg_contracts::kir::{self, Atom, EventObjectRole, EventPattern, Pred, Ref};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// CR 205.3m, 308.2, 903.3: creature types shared with commanders.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreatureTypeSet {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub every: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
}

impl CreatureTypeSet {
    pub(crate) fn add(&mut self, c: &Characteristics) {
        if !c.can_have_creature_types() {
            return;
        }
        self.every |= c.all_creature_types;
        for subtype in c.subtypes.iter().filter(|s| kir::is_creature_subtype(s)) {
            if let Err(at) = self.types.binary_search(subtype) {
                self.types.insert(at, subtype.clone());
            }
        }
    }
    /// Whether the object shares at least one creature type with the set.
    pub(crate) fn shared_by(&self, c: &Characteristics) -> bool {
        let mut own = CreatureTypeSet::default();
        own.add(c);
        (own.every && (self.every || !self.types.is_empty()))
            || (self.every && !own.types.is_empty())
            || own
                .types
                .iter()
                .any(|t| self.types.binary_search(t).is_ok())
    }
    pub(super) fn valid(&self) -> bool {
        self.types.windows(2).all(|pair| pair[0] < pair[1])
            && self.types.iter().all(|t| kir::is_creature_subtype(t))
    }
}

/// CR 201.2a, 205.3m, 105.2c: bind the comparison once, testing each
/// candidate once even when several values overlap.
pub(in crate::engine) enum SharedValues<'a> {
    Names(Vec<&'a str>),
    CreatureTypes(CreatureTypeSet),
    Colors(Vec<Color>),
}

impl<'a> SharedValues<'a> {
    pub(in crate::engine) fn measured(
        txn: &'a RulesTxn,
        facts: &ObjectBefore,
        characteristic: kir::SharedCharacteristic,
    ) -> Result<Self, String> {
        Ok(match characteristic {
            kir::SharedCharacteristic::Name => Self::Names(txn.fact_names(facts)?),
            kir::SharedCharacteristic::CreatureType => {
                let mut types = CreatureTypeSet::default();
                types.add(&facts.characteristics);
                Self::CreatureTypes(types)
            }
            kir::SharedCharacteristic::Color => Self::Colors(facts.characteristics.colors.clone()),
        })
    }

    pub(in crate::engine) fn shared_by(&self, candidate: &impl ObjectFacts) -> bool {
        match self {
            Self::Names(names) => candidate
                .names()
                .is_some_and(|other| other.iter().any(|name| names.contains(name))),
            Self::CreatureTypes(types) => {
                candidate.structural().is_some_and(|c| types.shared_by(&c))
            }
            Self::Colors(colors) => candidate
                .current()
                .is_some_and(|c| c.colors.iter().any(|color| colors.contains(color))),
        }
    }
}

/// CR 106.6, 903.3: whether a mana-spent trigger's spell predicate holds of
/// the cast spell. Set comparisons read the witness; every other
/// atom reads the spell's frozen facts on the stack (CR 601.2i), its mana
/// value counting each X (CR 202.3e).
pub(super) fn spent_on(txn: &RulesTxn, spell: &Pred, cast: &CastOccurrence, you: PlayerId) -> bool {
    // CR 707.12: a cast copy of a card is no card (`token`).
    let spent = || Frozen {
        live: true,
        ..txn.frozen_event_fact(&cast.spell)
    };
    let mana_value = cast.spell.characteristics.stack_mana_value(cast.x.as_ref());
    let identity = |_: &Ref| None;
    let mut comparisons = cast.comparison_types.iter();
    spell.0.iter().all(|atom| match atom {
        Atom::SharesValue {
            characteristic: kir::SharedCharacteristic::CreatureType,
            ..
        } => comparisons
            .next()
            .is_some_and(|types| types.shared_by(&cast.spell.characteristics)),
        atom => spell_facts_hold(
            &Pred(vec![atom.clone()]),
            spent(),
            Some(&mana_value),
            you.into(),
            &identity,
        ),
    })
}

/// CR 102.1, 102.3, 500.1: an event occurring now is in an event trigger's
/// turn window for `controller`, by the active player. With no active player
/// (CR 800.4j) no window holds: a player who has left is no one's opponent.
pub(super) fn in_turn_window(
    txn: &RulesTxn,
    window: Option<mtg_contracts::TurnWindow>,
    controller: PlayerId,
) -> bool {
    let active = txn.state.rules.active;
    match window {
        None => true,
        Some(mtg_contracts::TurnWindow::Controller) => active == Some(controller),
        Some(mtg_contracts::TurnWindow::Opponent) => {
            active.is_some_and(|p| p != controller && txn.is_live(p))
        }
    }
}

pub(super) fn type_comparison_sets(spell: &Pred) -> impl Iterator<Item = &kir::SetExpr> {
    spell.0.iter().filter_map(|atom| match atom {
        Atom::SharesValue {
            characteristic: kir::SharedCharacteristic::CreatureType,
            set,
        } => Some(set),
        _ => None,
    })
}

/// CR 603.10: the facts an event froze for its object, read as the object
/// was at that moment: the entering permanent, the declared attacker, the
/// cast spell or the damage source's battlefield appearance.
pub(in crate::engine) struct Frozen<'a> {
    pub(in crate::engine) names: Option<Vec<&'a str>>,
    pub(in crate::engine) facts: &'a ObjectBefore,
    pub(in crate::engine) token: bool,
    pub(in crate::engine) live: bool,
    pub(in crate::engine) commander: Option<PlayerId>,
}

impl ObjectFacts for Frozen<'_> {
    fn zone(&self) -> Zone {
        self.facts.zone
    }
    // CR 122.1, 603.2, 608.2h: use the recorded appearance even if the object has changed.
    fn counters(&self, kind: Option<&kir::CounterKind>) -> Option<Quantity> {
        Some(self.facts.counter_balance(kind))
    }
    fn owner(&self) -> Option<PlayerId> {
        Some(self.facts.owner)
    }
    fn commander_owner(&self) -> Option<Option<PlayerId>> {
        Some(self.commander)
    }
    fn controller(&self) -> PlayerId {
        self.facts.controller
    }
    fn phased_out(&self) -> bool {
        false
    }
    fn level_matches(&self, cmp: mtg_contracts::kir::Cmp, level: u8) -> Tri {
        self.facts
            .effective_designations
            .level_matches(cmp, level)
            .into()
    }
    fn designated(&self, designation: mtg_contracts::kir::ObjectDesignation) -> Tri {
        self.facts.effective_designations.has(designation).into()
    }
    fn face_down(&self) -> Tri {
        self.facts.face_down.is_some().into()
    }
    fn tapped(&self) -> Tri {
        self.facts.tapped.into()
    }
    fn is_token(&self) -> Tri {
        self.token.into()
    }
    fn names(&self) -> Option<Vec<&str>> {
        self.names.clone()
    }
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.facts.characteristics))
    }
    fn has_keyword(&self, keyword: KeywordAbility) -> Tri {
        self.facts.keywords.contains(&keyword).into()
    }
    fn controller_is_live(&self) -> Tri {
        self.live.into()
    }
    // Last-known facts record no combat (CR 506.4), so a frozen object
    // never matches an attacking test.
    fn attacked(&self) -> Option<Option<Attacked>> {
        None
    }
    fn blocking(&self) -> Tri {
        Tri::Unknown
    }
}

/// CR 603.10a, 701.54a: the roles a condition reads as the appearance the
/// event froze; other event objects are measured at each check.
pub(in crate::engine) fn frozen_role(role: EventObjectRole) -> bool {
    matches!(
        role,
        EventObjectRole::Died | EventObjectRole::LeftBattlefield | EventObjectRole::Chosen
    )
}

/// CR 603.2: whether an event's object `subject` satisfies an event
/// predicate for an ability controlled by `you`. `identity` resolves the
/// source and its host; `facts` are the object's facts at the event, absent
/// when only identity is compared.
pub(in crate::engine) fn holds<F: ObjectFacts>(
    pred: &Pred,
    facts: Option<&F>,
    players: PlayerView,
    subject: ObjectId,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    predicate_holds(pred, Some(subject), identity, &|atom| {
        facts.is_some_and(|f| query::matches_atom(f, players, atom) == Tri::Yes)
    })
}

/// CR 106.12a: a settled production includes the type the event names,
/// whatever its amount.
pub(super) fn produced_type_holds(
    required: Option<kir::ProducedType>,
    production: &ManaProductionFacts,
) -> bool {
    required.is_none_or(|required| {
        required.among(
            production
                .buckets
                .iter()
                .filter(|bucket| bucket.amount > Quantity::zero())
                .map(|bucket| bucket.color),
        )
    })
}

/// CR 106.12a, 607.3: one tap can match any linked name, once. The
/// producer's appearance is frozen, the linked cards are read at match.
pub(super) fn mana_producer_holds(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    pred: &Pred,
    producer: Frozen<'_>,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let subject = producer.facts.object;
    if !pred.0.iter().any(Atom::shares_linked_name) {
        return holds(pred, Some(&producer), players, subject, identity);
    }
    let Some(source) = source else { return false };
    let Ok(names) = txn.fact_names(producer.facts) else {
        return false;
    };
    if names.is_empty() {
        return false;
    }
    let producer = Frozen {
        names: Some(names),
        ..producer
    };
    let names = txn
        .linked_cards(source)
        .into_iter()
        .filter_map(|id| txn.current(id).ok())
        .flat_map(|object| txn.object_names(object).unwrap_or_default())
        .collect();
    let comparison = SharedValues::Names(names);
    predicate_holds(pred, Some(subject), identity, &|atom| {
        if atom.shares_linked_name() {
            comparison.shared_by(&producer)
        } else {
            query::matches_atom(&producer, players, atom) == Tri::Yes
        }
    })
}

/// CR 601.2a, 305.4: the zone a spell was cast or a land played from
/// against a pattern's `from`/`not_from`, "your" zones read for the
/// ability's controller `you`.
pub(in crate::engine) fn cast_zone_holds(
    from: Option<mtg_contracts::kir::HistoryZone>,
    not_from: Option<mtg_contracts::kir::HistoryZone>,
    origin: Zone,
    you: PlayerId,
) -> bool {
    let at = |zone| history_query::zone_matches(zone, Some(origin), you);
    from.is_none_or(at) && not_from.is_none_or(|zone| !at(zone))
}

/// CR 702.122b. A qualified tap must match the paid ability and its
/// source using the same event predicate reader as the contributor.
pub(super) fn tap_payment_holds<'a>(
    required: Option<&kir::TapPayment>,
    paid: Option<&'a chosen_cost::contribution::TapWitness>,
    matches: impl FnOnce(&Pred, &'a ObjectBefore) -> bool,
) -> bool {
    required.is_none_or(|pattern| {
        paid.is_some_and(|p| p.keyword == pattern.keyword && matches(&pattern.source, &p.source))
    })
}

/// CR 601.2i, 202.3e, 708.2: use the spell's frozen appearance and the
/// mana value of the committed cast, including announced X.
pub(in crate::engine) fn cast_spell_holds(
    txn: &RulesTxn,
    pattern: &EventPattern,
    cast: &CastOccurrence,
    players: PlayerView,
    live: bool,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let EventPattern::Cast {
        caster,
        spell,
        from,
        not_from,
        ..
    } = pattern
    else {
        return false;
    };
    player_in(caster, Some(cast.caster), players)
        && cast_zone_holds(*from, *not_from, cast.cast_from, players.you)
        && cast_facts_hold(
            txn,
            spell,
            cast.stack_id,
            &cast.spell,
            players,
            live,
            identity,
        )
}

/// [`cast_spell_holds`] for the spell `facts` cast as `stack_id`.
pub(in crate::engine) fn cast_facts_hold(
    txn: &RulesTxn,
    spell: &Pred,
    stack_id: StackId,
    facts: &ObjectBefore,
    players: PlayerView,
    live: bool,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let mana_value = txn
        .state
        .rules
        .history
        .cast(stack_id)
        .map(|cast| &cast.mana_value);
    // CR 707.12: a cast copy of a card is no card (`token`).
    let copy = txn.state.rules.tokens.contains_key(&facts.object.card);
    let frozen = cast_facts(facts, copy, live);
    spell_facts_hold(spell, frozen, mana_value, players, identity)
}

/// CR 603.2c, 707.10: the copy matches on its stack characteristics as it
/// was put onto the stack, its mana value counting the copied X (CR 202.3e).
pub(super) fn copy_spell_holds(
    spell: &Pred,
    copy: &CopyOccurrence,
    players: PlayerView,
    live: bool,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let mana_value = copy.spell.characteristics.stack_mana_value(copy.x.as_ref());
    spell_facts_hold(
        spell,
        cast_facts(&copy.spell, true, live),
        Some(&mana_value),
        players,
        identity,
    )
}

/// A cast or copied spell's facts, whose events no commander atom filters.
pub(super) fn cast_facts(facts: &ObjectBefore, copy: bool, live: bool) -> Frozen<'_> {
    Frozen {
        names: None,
        facts,
        token: copy,
        commander: None,
        live,
    }
}

struct SpellFrozen<'a> {
    frozen: &'a Frozen<'a>,
    mana_value: Option<&'a Quantity>,
}

impl<'a> query::TryObjectFacts for SpellFrozen<'a> {
    type Error = std::convert::Infallible;
    type Facts = Frozen<'a>;

    fn base(&self) -> &Self::Facts {
        self.frozen
    }
    fn try_mana_value(&self) -> Result<Option<Quantity>, Self::Error> {
        Ok(self.mana_value.cloned())
    }
}

pub(super) fn spell_facts_hold(
    spell: &Pred,
    frozen: Frozen<'_>,
    mana_value: Option<&Quantity>,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let object = frozen.facts.object;
    let spell_facts = SpellFrozen {
        frozen: &frozen,
        mana_value,
    };
    predicate_holds(spell, Some(object), identity, &|atom| {
        query::try_matches_atom(&spell_facts, players, atom).unwrap_or_else(|never| match never {})
            == Tri::Yes
    })
}

/// CR 122.6, 603.2c, 614.6: the settled placement has its own actor and
/// quantity. A threshold checks the old and new balances of the same member.
pub(super) fn counter_pattern_holds(
    pattern: &EventPattern,
    change: &CounterChange,
    facts: &Frozen<'_>,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    // CR 109.2, 702.62a: a permanent filter never sees an exiled
    // card. A threshold on the source observes its own incarnation.
    if facts.facts.zone != Zone::Battlefield
        && !matches!(pattern,
        EventPattern::CounterThreshold { object, .. } if *object == Pred::source())
    {
        return false;
    }
    let (pred, counter) = match pattern {
        EventPattern::CounterThreshold {
            object,
            counter,
            threshold,
            increasing,
        } if change.crosses(*threshold, *increasing) => (object, Some(counter)),
        EventPattern::CountersPlaced {
            object,
            counter,
            placer,
            ..
        } if change.current > change.previous
            && change.placed_by.iter().copied().any(|player| {
                placer
                    .as_ref()
                    .is_none_or(|who| player_in(who, Some(player), players))
            }) =>
        {
            (object, counter.as_ref())
        }
        _ => return false,
    };
    counter.is_none_or(|kind| change.counter == *kind)
        && holds(pred, Some(facts), players, facts.facts.object, identity)
}

pub(in crate::engine) fn predicate_holds(
    pred: &Pred,
    subject: Option<ObjectId>,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
    evaluates: &impl Fn(&Atom) -> bool,
) -> bool {
    pred.0.iter().all(|atom| match atom {
        Atom::Is { object } => subject.is_some_and(|id| identity(object) == Some(id)),
        // A sampled appearance without a handle cannot be a visible source incarnation.
        Atom::IsNot { object } => !subject.is_some_and(|id| identity(object) == Some(id)),
        Atom::AnyOf { alternatives } => alternatives
            .iter()
            .any(|p| predicate_holds(p, subject, identity, evaluates)),
        _ => evaluates(atom),
    })
}

/// The identity atoms alone: what a snapshot can recheck for an event that
/// retained no facts for its object.
pub(super) fn identity_holds(
    pred: &Pred,
    subject: ObjectId,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    pred.0.iter().all(|atom| match atom {
        Atom::Is { object } => identity(object) == Some(subject),
        Atom::IsNot { object } => identity(object) != Some(subject),
        Atom::AnyOf { alternatives } => alternatives
            .iter()
            .any(|p| identity_holds(p, subject, identity)),
        _ => true,
    })
}

pub(super) fn attack_defender_holds(
    test: Option<&kir::AttackDefenderTest>,
    defender: AttackDestination,
    players: PlayerView,
) -> bool {
    let Some(test) = test else {
        return true;
    };
    match defender {
        AttackDestination::Player { player, most_life } => match &test.player {
            Some(kir::AttackPlayerTest::Player { who }) => player_in(who, Some(player), players),
            Some(kir::AttackPlayerTest::MostLife) => most_life,
            None => false,
        },
        AttackDestination::Planeswalker { controller, .. } => test
            .planeswalker_controller
            .as_ref()
            .is_some_and(|who| player_in(who, Some(controller), players)),
    }
}

/// CR 506.5, 506.6, 508.3a, 509.3a, 509.3c, 509.3e: one creature attacks,
/// blocks or becomes blocked. Matching and restore read it here alike.
pub(super) fn combatant_holds<'a>(
    pattern: &EventPattern,
    witness: &'a TriggerEventWitness,
    players: PlayerView,
    facts: impl Fn(&'a ObjectBefore, &Pred) -> bool,
) -> bool {
    use TriggerEventWitness as W;
    let opposed = |others: &'a [ObjectBefore], test: &Option<kir::OpposingCreatures>| {
        test.as_ref().is_none_or(|test| {
            let matching = |creature: &&'a ObjectBefore| facts(creature, &test.creature);
            others.iter().filter(matching).count() >= test.at_least as usize
        })
    };
    match (pattern, witness) {
        (
            EventPattern::Attacks {
                attacker: pred,
                defender: test,
            },
            W::CreatureAttacked {
                attacker, defender, ..
            },
        ) => attack_defender_holds(test.as_ref(), *defender, players) && facts(attacker, pred),
        (
            EventPattern::AttacksAlone {
                attacker: pred,
                defender: test,
            },
            W::CreatureAttacked {
                attacker,
                defender,
                alone,
                alone_there,
                ..
            },
        ) => {
            (if test.is_some() { *alone_there } else { *alone })
                && attack_defender_holds(test.as_ref(), *defender, players)
                && facts(attacker, pred)
        }
        (
            EventPattern::AttacksWithGreaterPower { attacker: pred },
            W::CreatureAttacked {
                attacker,
                outpowered,
                ..
            },
        ) => *outpowered && facts(attacker, pred),
        (
            EventPattern::Blocks {
                blocker: pred,
                attackers: test,
            },
            W::Blocked {
                blocker: creature,
                attackers: others,
                ..
            },
        )
        | (
            EventPattern::BecomesBlocked {
                attacker: pred,
                blockers: test,
            },
            W::BecameBlocked {
                attacker: creature,
                blockers: others,
                ..
            },
        ) => facts(creature, pred) && opposed(others, test),
        _ => false,
    }
}

/// CR 508.3a, c–d, 603.2c: evaluate the whole declaration, independently of how many
/// separate attackers also cause ordinary attack triggers.
pub(super) fn attack_declaration_holds<'a>(
    pattern: &EventPattern,
    witness: &'a TriggerEventWitness,
    players: PlayerView,
    facts: impl Fn(&'a ObjectBefore, &Pred) -> bool,
) -> bool {
    attack_count(pattern, witness, players, facts).is_some()
}

/// How many attackers of a declaration that `pattern` holds for it counts.
pub(super) fn attack_count<'a>(
    pattern: &EventPattern,
    witness: &'a TriggerEventWitness,
    players: PlayerView,
    facts: impl Fn(&'a ObjectBefore, &Pred) -> bool,
) -> Option<usize> {
    let EventPattern::AttackDeclaration {
        player,
        attackers: pred,
        including,
        cmp,
        count,
        defender,
        per_defender,
    } = pattern
    else {
        return None;
    };
    let TriggerEventWitness::AttackDeclared {
        player: active,
        attackers,
        per_defender: grouped,
        ..
    } = witness
    else {
        return None;
    };
    if per_defender != grouped || !player_in(player, Some(*active), players) {
        return None;
    }
    if let Some(required) = including
        && !attackers.iter().any(|row| facts(&row.attacker, required))
    {
        return None;
    }
    let matches = attackers
        .iter()
        .filter(|row| {
            attack_defender_holds(defender.as_ref(), row.defender, players)
                && facts(&row.attacker, pred)
        })
        .count();
    let holds = match cmp {
        mtg_contracts::kir::Cmp::AtLeast => matches >= *count as usize,
        mtg_contracts::kir::Cmp::Exactly => matches == *count as usize,
        mtg_contracts::kir::Cmp::AtMost => false,
    };
    holds.then_some(matches)
}

/// Whether `step` begins as the turn enters `turn`. CR 505.1b: the second
/// main phase is the turn's second main phase, which an added main phase
/// can be (CR 500.8).
pub(in crate::engine) fn step_begins(step: BeginningStep, turn: &TurnState) -> bool {
    let begins = match step {
        BeginningStep::Upkeep => TurnStep::Upkeep,
        BeginningStep::Draw => TurnStep::Draw,
        BeginningStep::PrecombatMain => TurnStep::PrecombatMain,
        BeginningStep::End => TurnStep::End,
        BeginningStep::BeginningOfCombat => TurnStep::BeginningCombat,
        BeginningStep::EndOfCombat => TurnStep::EndCombat,
        BeginningStep::PostcombatMain => TurnStep::PostcombatMain,
        BeginningStep::SecondMain if turn.schedule.main_phases() != 2 => return false,
        BeginningStep::SecondMain => TurnStep::PostcombatMain,
        BeginningStep::Main => {
            return matches!(
                turn.step,
                TurnStep::PrecombatMain | TurnStep::PostcombatMain
            );
        }
        BeginningStep::Cleanup => TurnStep::Cleanup,
    };
    begins == turn.step
}

pub(in crate::engine) fn step_pattern_holds(
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    players: PlayerView,
) -> bool {
    matches!((pattern, witness), (
        EventPattern::StepBegins { step, active: player },
        TriggerEventWitness::StepBegan { turn, active, .. },
    ) if step_begins(*step, turn) && player_in(player, *active, players))
}

// CR 109.5/603.3a/603.10: an ordinary trigger observes its source's
// controller at the occurrence, independently of the controller of the damage
// invocation. A pattern reads the source's battlefield appearance, or the
// source as it last existed (CR 113.7a, 608.2h).
// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[cfg(feature = "testkit")]
pub fn damage_matches(
    condition: &TriggerCondition,
    source: ObjectId,
    controller: PlayerId,
    kind: DamageKind,
    damage: &ActualDamage,
    match_source: Option<&ObjectBefore>,
) -> bool {
    let identity = |r: &Ref| (*r == Ref::Source).then_some(source);
    condition.event_alternatives().any(|pattern| {
        let appearance = Frozen {
            names: None,
            facts: match_source.unwrap_or(&damage.source),
            token: false,
            commander: None,
            live: true,
        };
        grouping::damage_holds(
            pattern,
            kind,
            damage,
            (appearance, None),
            controller.into(),
            &identity,
        )
    })
}
