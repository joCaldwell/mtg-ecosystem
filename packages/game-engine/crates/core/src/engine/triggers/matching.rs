//! Trigger event predicate evaluation and frozen-fact matching helpers.
use super::{AttackDestination, CastOccurrence, CopyOccurrence, TriggerEventWitness};
use crate::engine::{
    BeginningStep, Binder, Characteristics, Color, CounterChange, KeywordAbility,
    ManaProductionFacts, ObjectBefore, ObjectId, PlayerId, Quantity, RulesTxn, StackId, TurnState,
    TurnStep, Zone, chosen_cost,
};
use crate::engine::{condition, history_query};
use crate::query::{self, Attacked, ObjectFacts, PlayerView, Tri, player_in};
use mtg_contracts::KeywordList;
use mtg_contracts::kir::{self, Atom, EventObjectRole, EventPattern, Place, Pred, Ref, TargetKind};
use mtg_contracts::marks::{MarkIs, MarkName};
use mtg_view::Candidate;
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

/// CR 201.2a, 205.2a, 205.3m, 105.2c: bind the comparison once, testing each
/// candidate once even when several values overlap.
pub(in crate::engine) enum SharedValues {
    Names(Vec<String>),
    CreatureTypes(CreatureTypeSet),
    Colors(Vec<Color>),
    CardTypes(Vec<mtg_contracts::CardKind>),
}

impl SharedValues {
    /// Every value `objects` have between them.
    pub(in crate::engine) fn of(
        txn: &RulesTxn,
        characteristic: kir::SharedCharacteristic,
        objects: &[ObjectBefore],
    ) -> Result<Self, String> {
        Ok(match characteristic {
            kir::SharedCharacteristic::Name => {
                let mut names = vec![];
                for facts in objects {
                    let own = txn.fact_names(facts)?;
                    names.extend(own.into_iter().map(|name| name.to_owned()));
                }
                Self::Names(names)
            }
            what => {
                let objects = objects.iter().map(|facts| &facts.characteristics);
                Self::of_characteristics(what, objects)
            }
        })
    }

    /// The same of anything but a name, which no characteristics hold.
    pub(in crate::engine) fn of_characteristics<'c>(
        characteristic: kir::SharedCharacteristic,
        objects: impl Iterator<Item = &'c Characteristics>,
    ) -> Self {
        match characteristic {
            kir::SharedCharacteristic::Name => Self::Names(vec![]),
            kir::SharedCharacteristic::CreatureType => {
                let mut types = CreatureTypeSet::default();
                objects.for_each(|c| types.add(c));
                Self::CreatureTypes(types)
            }
            kir::SharedCharacteristic::CardType => {
                Self::CardTypes(objects.flat_map(card_types).collect())
            }
            kir::SharedCharacteristic::Color => {
                Self::Colors(objects.flat_map(|c| c.colors.iter().copied()).collect())
            }
        }
    }

    pub(in crate::engine) fn shared_by(&self, candidate: &impl ObjectFacts) -> bool {
        match self {
            Self::Names(names) => candidate
                .names()
                .is_some_and(|other| other.iter().any(|name| names.iter().any(|own| own == name))),
            Self::CreatureTypes(types) => {
                candidate.structural().is_some_and(|c| types.shared_by(&c))
            }
            Self::CardTypes(types) => (candidate.structural())
                .is_some_and(|c| card_types(&c).any(|kind| types.contains(&kind))),
            Self::Colors(colors) => candidate
                .current()
                .is_some_and(|c| c.colors.iter().any(|color| colors.contains(color))),
        }
    }
}

/// How many of `values` the one most of them are is.
pub(in crate::engine) fn most<T: Ord>(values: impl IntoIterator<Item = T>) -> usize {
    let mut counts = std::collections::BTreeMap::<T, usize>::new();
    for value in values {
        *counts.entry(value).or_default() += 1;
    }
    counts.into_values().max().unwrap_or(0)
}

/// CR 205.3m: how many of `objects` have the value most of them have.
pub(in crate::engine) fn most_alike<'c>(
    sharing: kir::SharedCharacteristic,
    objects: impl Iterator<Item = &'c Characteristics>,
) -> usize {
    let mut every = 0;
    let (mut colors, mut kinds, mut types) = (vec![], vec![], vec![]);
    for c in objects {
        match SharedValues::of_characteristics(sharing, std::iter::once(c)) {
            SharedValues::Names(_) => {}
            SharedValues::Colors(own) => colors.extend(own),
            SharedValues::CardTypes(own) => kinds.extend(own),
            SharedValues::CreatureTypes(own) if own.every => every += 1,
            SharedValues::CreatureTypes(own) => types.extend(own.types),
        }
    }
    every + most(colors) + most(kinds) + most(types)
}

/// CR 205.2a: an object's card types.
pub(in crate::engine) fn card_types(
    c: &Characteristics,
) -> impl Iterator<Item = mtg_contracts::CardKind> {
    std::iter::once(c.kind).chain(c.additional_types.iter().copied())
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
            &|_| None,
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
    pub(in crate::engine) game: &'a RulesTxn,
    pub(in crate::engine) facts: &'a ObjectBefore,
    pub(in crate::engine) token: bool,
    pub(in crate::engine) live: bool,
    pub(in crate::engine) commander: Option<PlayerId>,
    /// CR 202.3e: a spell's, counting its X.
    pub(in crate::engine) mana_value: Option<&'a Quantity>,
}

impl ObjectFacts for Frozen<'_> {
    fn mana_value(&self) -> Option<Quantity> {
        Some(match self.mana_value {
            Some(value) => value.clone(),
            None => self.facts.characteristics.printed_mana_value(),
        })
    }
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
    fn marked(&self, name: MarkName, is: Option<&MarkIs>) -> Tri {
        self.facts.effective_marks.passes(name, is).into()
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
        self.game.fact_names(self.facts).ok()
    }
    fn shares(
        &self,
        what: kir::SharedCharacteristic,
        set: &kir::SetExpr,
        source: Option<ObjectId>,
    ) -> Tri {
        // CR 607.3: the linked cards are read as the event is matched.
        let binder = Binder::sourced(self.facts.controller, source);
        match binder.shared(self.game, what, set) {
            Ok(values) => values.shared_by(self).into(),
            Err(_) => Tri::Unknown,
        }
    }
    fn did(
        &self,
        query: &kir::HistoryQuery,
        you: PlayerId,
        source: Option<ObjectId>,
    ) -> Option<Quantity> {
        self.game.history_before(self.facts, query, you, source)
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
        self.facts.keywords.has_any(keyword).into()
    }
    fn controller_is_live(&self) -> Tri {
        self.live.into()
    }
    // CR 506.4, 608.2h: as it was at the event, whatever combat is like now.
    fn attacked(&self) -> Option<Option<Attacked>> {
        Some(self.facts.combat.attacked)
    }
    fn unblocked(&self) -> Tri {
        self.facts.combat.unblocked.into()
    }
    fn blocked(&self) -> Tri {
        self.facts.combat.blocked.into()
    }
    fn blocking(&self) -> Tri {
        self.facts.combat.blocking.into()
    }
    fn bears(&self, attachment: &str) -> Tri {
        self.facts.bore(attachment).into()
    }
    fn modified(&self) -> Tri {
        self.facts.modified().into()
    }
    fn transformed(&self) -> Tri {
        self.game.was_transformed(self.facts).into()
    }
    fn printed_as(&self, layout: mtg_contracts::FaceLayout) -> crate::query::Tri {
        (self
            .game
            .printed_as(self.facts.object, self.facts.view(), layout))
        .into()
    }
    fn base(&self) -> Option<Cow<'_, Characteristics>> {
        Some(self.facts.base_characteristics())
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
    all_hold(pred, &|atom| match (atom, facts) {
        (
            Atom::SharesValue {
                characteristic,
                set,
            },
            Some(facts),
        ) => facts.shares(*characteristic, set, identity(&Ref::Source)),
        (Atom::History { query, cmp, value }, Some(facts)) => {
            (facts.did(query, players.you, identity(&Ref::Source))).map_or(Tri::Unknown, |found| {
                condition::compare(&found, *cmp, value).into()
            })
        }
        _ => names(atom, Some(subject), identity).unwrap_or_else(|| match facts {
            Some(facts) => query::matches_atom(facts, players, atom),
            None => Tri::Unknown,
        }),
    })
}

/// Whether `answer` says yes to all `pred` asks.
pub(in crate::engine) fn all_hold(pred: &Pred, answer: &impl Fn(&Atom) -> Tri) -> bool {
    query::match_pred(pred, &|atom| {
        Ok::<_, std::convert::Infallible>(answer(atom))
    })
    .is_ok_and(Tri::is_yes)
}

/// CR 109.1, 400.7: what "this" and "another" answer for `subject`; `None`
/// for any other term. An appearance with no identity is not the source.
pub(in crate::engine) fn names(
    atom: &Atom,
    subject: Option<ObjectId>,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> Option<Tri> {
    let is = |object| subject.is_some_and(|id| identity(object) == Some(id));
    match atom {
        Atom::Is { object } => Some(is(object).into()),
        Atom::IsNot { object } => Some((!is(object)).into()),
        _ => None,
    }
}

/// CR 106.12a: a settled production includes the type the event names,
/// whatever its amount.
pub(super) fn produced_type_holds(
    required: Option<kir::ProducedType>,
    production: &ManaProductionFacts,
) -> bool {
    required.is_none_or(|required| {
        required.among((production.units.iter()).map(|unit| unit.kind.color))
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
        && cast_as_holds(
            txn,
            spell,
            cast.stack_id,
            &cast.spell,
            players,
            live,
            identity,
            &|atom| match atom {
                Atom::Targets { things, only } => Some(cast_targets_hold(
                    txn, things, *only, cast, players, identity,
                )),
                Atom::History { query, cmp, value } => query.paid_options().map(|paid| {
                    let paid = i64::from(txn.cast_paid(cast.stack_id, paid));
                    condition::compare(&Quantity::from(paid), *cmp, value)
                }),
                _ => None,
            },
        )
}

/// CR 115.9b-c, 601.2c: whether a spell targets one of `things` as it becomes
/// cast, and with `only`, nothing else. A card in another zone, or a target
/// that left while costs were paid, is none.
fn cast_targets_hold(
    txn: &RulesTxn,
    things: &[TargetKind],
    only: bool,
    cast: &CastOccurrence,
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let permanent = |object: ObjectId, is: &Pred| {
        if let Some(facts) = cast.target_facts.iter().find(|f| f.object == object) {
            let frozen = txn.frozen_event_fact(facts);
            return holds(is, Some(&frozen), players, object, identity);
        }
        (txn.current(object)).is_ok_and(|row| {
            row.present_on_battlefield()
                && holds(is, Some(&txn.object_facts(row)), players, object, identity)
        })
    };
    (!only || cast.targets.len() == 1)
        && cast.targets.iter().any(|target| {
            things.iter().any(|kind| match (target, &kind.place) {
                (Candidate::Player { player }, Place::Players { who }) => {
                    player_in(who, Some(*player), players)
                }
                (Candidate::Object { object }, Place::Battlefield) => permanent(*object, &kind.is),
                _ => false,
            })
        })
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
    cast_as_holds(
        txn,
        spell,
        stack_id,
        facts,
        players,
        live,
        identity,
        &|_| None,
    )
}

/// [`cast_facts_hold`], where `told` answers a term about the cast itself.
fn cast_as_holds(
    txn: &RulesTxn,
    spell: &Pred,
    stack_id: StackId,
    facts: &ObjectBefore,
    players: PlayerView,
    live: bool,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
    told: &impl Fn(&Atom) -> Option<bool>,
) -> bool {
    let mana_value = txn
        .state
        .rules
        .history
        .cast(stack_id)
        .map(|cast| &cast.mana_value);
    // CR 707.12: a cast copy of a card is no card (`token`).
    let copy = txn.state.rules.tokens.contains_key(&facts.object.card);
    let frozen = cast_facts(txn, facts, copy, live);
    spell_facts_hold(spell, frozen, mana_value, players, identity, told)
}

/// CR 603.2c, 707.10: the copy matches on its stack characteristics as it
/// was put onto the stack, its mana value counting the copied X (CR 202.3e).
pub(super) fn copy_spell_holds(
    txn: &RulesTxn,
    spell: &Pred,
    copy: &CopyOccurrence,
    players: PlayerView,
    live: bool,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    let mana_value = copy.spell.characteristics.stack_mana_value(copy.x.as_ref());
    spell_facts_hold(
        spell,
        cast_facts(txn, &copy.spell, true, live),
        Some(&mana_value),
        players,
        identity,
        &|_| None,
    )
}

/// A cast or copied spell's facts. A copy is no commander (CR 903.3).
pub(super) fn cast_facts<'a>(
    txn: &'a RulesTxn,
    facts: &'a ObjectBefore,
    copy: bool,
    live: bool,
) -> Frozen<'a> {
    Frozen {
        mana_value: None,
        game: txn,
        facts,
        token: copy,
        commander: (!copy)
            .then(|| txn.commander_of(facts.components()))
            .flatten(),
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

    fn facts(&self) -> &Self::Facts {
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
    told: &impl Fn(&Atom) -> Option<bool>,
) -> bool {
    let object = frozen.facts.object;
    let spell_facts = SpellFrozen {
        frozen: &frozen,
        mana_value,
    };
    all_hold(spell, &|atom| match names(atom, Some(object), identity) {
        Some(answer) => answer,
        None if let Some(answer) = told(atom) => answer.into(),
        None => query::try_matches_atom(&spell_facts, players, atom)
            .unwrap_or_else(|never| match never {}),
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
        EventPattern::CountersChanged {
            object,
            occurs: mtg_contracts::kir::CounterOccurrence::Reaching(_),
            ..
        } if *object == Pred::source())
    {
        return false;
    }
    let EventPattern::CountersChanged {
        object,
        counter,
        removed,
        by,
        occurs,
    } = pattern
    else {
        return false;
    };
    let changed = match occurs {
        mtg_contracts::kir::CounterOccurrence::Reaching(count) => change.crosses(*count, !removed),
        _ => change.current != change.previous && (change.current < change.previous) == *removed,
    };
    changed
        && by.as_ref().is_none_or(|who| {
            (change.placed_by.iter()).any(|player| player_in(who, Some(*player), players))
        })
        && counter.named().is_none_or(|kind| change.counter == *kind)
        && holds(object, Some(facts), players, facts.facts.object, identity)
}

/// The identity atoms alone: what a snapshot can recheck for an event that
/// retained no facts for its object.
pub(super) fn identity_holds(
    pred: &Pred,
    subject: ObjectId,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> bool {
    query::match_pred(pred, &|atom| {
        Ok::<_, std::convert::Infallible>(
            names(atom, Some(subject), identity).unwrap_or(Tri::Unknown),
        )
    })
    .is_ok_and(|answer| answer != Tri::No)
}

pub(super) fn attack_defender_holds(
    test: Option<&kir::AttackDefenderTest>,
    defender: &AttackDestination,
    players: PlayerView,
) -> bool {
    let Some(test) = test else {
        return true;
    };
    match defender {
        AttackDestination::Player {
            player,
            most_life,
            marks,
        } => match &test.player {
            Some(kir::AttackPlayerTest::Player { who }) => who.marked().map_or_else(
                || player_in(who, Some(*player), players),
                |name| marks.has(name),
            ),
            Some(kir::AttackPlayerTest::MostLife) => *most_life,
            None => false,
        },
        AttackDestination::Planeswalker { controller, .. } => test
            .planeswalker_controller
            .as_ref()
            .is_some_and(|who| player_in(who, Some(*controller), players)),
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
        ) => attack_defender_holds(test.as_ref(), defender, players) && facts(attacker, pred),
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
                && attack_defender_holds(test.as_ref(), defender, players)
                && facts(attacker, pred)
        }
        (
            EventPattern::AttacksUnblocked {
                attacker: pred,
                defender: test,
            },
            W::AttackerUnblocked {
                attacker, defender, ..
            },
        ) => attack_defender_holds(test.as_ref(), defender, players) && facts(attacker, pred),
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
    counted_attackers(pattern, witness, players, facts).is_some()
}

/// The attackers `pattern` counts of a declaration that it holds for.
pub(super) fn counted_attackers<'a>(
    pattern: &EventPattern,
    witness: &'a TriggerEventWitness,
    players: PlayerView,
    facts: impl Fn(&'a ObjectBefore, &Pred) -> bool,
) -> Option<Vec<ObjectId>> {
    let EventPattern::AttackDeclaration {
        player,
        attackers: pred,
        including,
        cmp,
        count,
        defender,
        per_defender,
        unblocked,
    } = pattern
    else {
        return None;
    };
    let TriggerEventWitness::AttackDeclared {
        player: active,
        attackers,
        per_defender: grouped,
        unblocked: were,
    } = witness
    else {
        return None;
    };
    if per_defender != grouped || unblocked != were || !player_in(player, Some(*active), players) {
        return None;
    }
    if let Some(required) = including
        && !attackers.iter().any(|row| facts(&row.attacker, required))
    {
        return None;
    }
    let counted: Vec<_> = attackers
        .iter()
        .filter(|row| {
            attack_defender_holds(defender.as_ref(), &row.defender, players)
                && facts(&row.attacker, pred)
        })
        .map(|row| row.attacker.object)
        .collect();
    let matches = counted.len();
    let holds = match cmp {
        mtg_contracts::kir::Cmp::AtLeast => matches >= *count as usize,
        mtg_contracts::kir::Cmp::Exactly => matches == *count as usize,
        mtg_contracts::kir::Cmp::AtMost => false,
    };
    holds.then_some(counted)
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
