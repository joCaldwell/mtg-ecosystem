//! Trigger event predicate evaluation and frozen-fact matching helpers.
use super::Deed;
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
fn card_types(c: &Characteristics) -> impl Iterator<Item = mtg_contracts::CardKind> {
    std::iter::once(c.kind).chain(c.additional_types.iter().copied())
}

/// CR 106.6, 903.3: whether a mana-spent trigger's spell predicate holds of
/// the cast spell. Set comparisons read the witness; every other
/// atom reads the spell's frozen facts on the stack (CR 601.2i), its mana
/// value counting each X (CR 202.3e).
pub(in crate::engine) fn spent_on(txn: &RulesTxn, spell: &Pred, cast: &Deed, you: PlayerId) -> bool {
    let (Some(facts), Some(occurrence)) = (cast.facts(), cast.cast()) else {
        return false;
    };
    // CR 707.12: a cast copy of a card is no card (`token`).
    let spent = || Frozen {
        live: true,
        ..txn.frozen_event_fact(facts)
    };
    let mana_value = facts.characteristics.stack_mana_value(cast.x.as_ref());
    let identity = |_: &Ref| None;
    let mut comparisons = occurrence.comparison_types.iter();
    spell.0.iter().all(|atom| match atom {
        Atom::SharesValue {
            characteristic: kir::SharedCharacteristic::CreatureType,
            ..
        } => comparisons
            .next()
            .is_some_and(|types| types.shared_by(&facts.characteristics)),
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

pub(in crate::engine) fn type_comparison_sets(spell: &Pred) -> impl Iterator<Item = &kir::SetExpr> {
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

impl RulesTxn {
    pub(in crate::engine) fn frozen_event_fact<'a>(
        &'a self,
        facts: &'a ObjectBefore,
    ) -> Frozen<'a> {
        Frozen {
            mana_value: None,
            game: self,
            facts,
            token: self.is_token_card(facts.components()),
            live: self.is_live(facts.controller),
            commander: self.commander_of(facts.components()),
        }
    }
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

/// CR 601.2i, 202.3e, 708.2: whether `spell` holds of the spell `facts` cast as
/// `stack_id`, by its frozen appearance and the mana value of the committed
/// cast, including announced X.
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
pub(in crate::engine) fn cast_as_holds(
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

/// A cast or copied spell's facts. A copy is no commander (CR 903.3).
pub(in crate::engine) fn cast_facts<'a>(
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

pub(in crate::engine) fn spell_facts_hold(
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
