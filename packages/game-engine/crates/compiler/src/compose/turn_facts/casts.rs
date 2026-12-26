//! Cast-history conditions, cast-mana checks, and paid-cost / kicker queries.

use crate::operands::{Printed, Thing};
use mtg_contracts::kir::{
    self, Cmp, Cond, HistoryAggregate, HistoryCast, HistoryPlayer, HistoryQuery, HistoryWindow,
    HistoryZone, Ref,
};
use mtg_contracts::{CardKind, CastKeyword, Color, ManaTest, PaidOptions, SourceMark, SpendOnly};

use super::{Check, fixed_comparison, happened};
use crate::compose::{Pred, cast_options, condition, present_fields};
use crate::resolution::{RefEntry, ResolvedRef, object_role_label, printed_events};
use crate::{Failure, ast, unsupported};

// Restrict large object filters to the fields the ledger can distinguish.
#[derive(Default, PartialEq, Eq)]
struct Filter {
    cls: Option<ast::ObjectFilterCls>,
    types: Option<Vec<String>>,
    non_types: Option<Vec<String>>,
    all_of: Option<Vec<Self>>,
    any_of: Option<Vec<Self>>,
}

impl Filter {
    fn of(filter: &ast::ObjectFilter) -> Option<Self> {
        if present_fields(filter)
            .iter()
            .any(|field| !matches!(*field, "cls" | "types" | "non_types" | "all_of" | "any_of"))
        {
            return None;
        }
        fn children(filters: Option<&[ast::ObjectFilter]>) -> Option<Option<Vec<Filter>>> {
            match filters {
                None => Some(None),
                Some(filters) => filters
                    .iter()
                    .map(Filter::of)
                    .collect::<Option<_>>()
                    .map(Some),
            }
        }
        Some(Self {
            cls: filter.cls,
            types: filter.types.clone(),
            non_types: filter.non_types.clone(),
            all_of: children(filter.all_of.as_deref())?,
            any_of: children(filter.any_of.as_deref())?,
        })
    }

    fn class(cls: ast::ObjectFilterCls) -> Self {
        Self {
            cls: Some(cls),
            ..Self::default()
        }
    }

    fn kind(kind: &str) -> Self {
        Self {
            types: Some(vec![kind.into()]),
            ..Self::default()
        }
    }
}

/// CR 601.2i: spells cast, each as it was. A game keeps only how often its
/// commanders were cast from the command zone (CR 903.8).
pub(super) fn cast(
    said: &ast::Happened,
    member: Option<HistoryPlayer>,
) -> Result<(HistoryQuery, bool), &'static str> {
    use ast::ObjectFilterCls::Spell;
    if let Some(sum) = other_casts_mana_value(said) {
        return Ok((sum, false));
    }
    happened::only(said, &["who", "what", "from", "comparison", "detail"])?;
    let (player, one) = happened::player(said.who.as_deref(), member).ok_or("who")?;
    let what = happened::described(said.what.as_deref()).ok_or("subject")?;
    let window = happened::window(said)?;
    let origin = printed_origin(said).ok_or("from")?;
    let from = origin.as_ref();
    let cast = if window == HistoryWindow::Game {
        let commanders = what.cls == Some(Spell)
            && what.commander.is_some()
            && matches!(what.own, None | Some(ast::ObjectFilterOwn::You))
            && present_fields(what)
                .iter()
                .all(|field| matches!(*field, "cls" | "commander" | "own"));
        if !commanders || !from.is_some_and(in_command_zone) || player != HistoryPlayer::Controller
        {
            return Err("window");
        }
        HistoryCast {
            from: Some(HistoryZone::Command),
            ..HistoryCast::default()
        }
    } else if let Some(detail) = said.detail.as_deref() {
        // CR 702.185c: "a spell was warped" was cast for its warp cost.
        let warped = matches!(detail, ast::HappenedDetail::Keyword(by)
            if by.keyword == ast::HappenedDetailKeywordKeyword::Warp);
        if !warped || present_fields(what) != ["cls"] || from.is_some() {
            return Err("shape");
        }
        HistoryCast {
            paid_cost: Some(PaidOptions::Keyword(CastKeyword::Warp)),
            ..HistoryCast::default()
        }
    } else {
        spell_cast(what, from).ok_or("shape")?
    };
    if cast.from == Some(HistoryZone::OwnHand) && player != HistoryPlayer::Controller {
        return Err("from");
    }
    Ok((HistoryQuery::casts(window, player, cast), one))
}

/// CR 202.3, 601.2i: "the total mana value of other spells you've cast".
fn other_casts_mana_value(said: &ast::Happened) -> Option<HistoryQuery> {
    happened::only(said, &["who", "measure", "excluding"]).ok()?;
    let mine = matches!(said.who.as_deref(), Some(ast::HappenedWho::PlayerRef(who))
        if matches!(**who, ast::PlayerRef::You(_)));
    let but_this = said.excluding.as_deref().is_some_and(names_this_spell);
    let turn = happened::window(said) == Ok(HistoryWindow::Turn);
    let sum = said.measure == Some(ast::HappenedMeasure::ManaValue);
    (mine && but_this && turn && sum).then(|| HistoryQuery {
        aggregate: HistoryAggregate::Sum {
            field: kir::HistoryField::ManaValue {},
        },
        ..HistoryQuery::casts(
            HistoryWindow::Turn,
            HistoryPlayer::Controller,
            HistoryCast {
                exclude_invocation: true,
                ..HistoryCast::default()
            },
        )
    })
}

/// The zone the clause says something was cast from, if any. `None`: no zone.
fn printed_origin(said: &ast::Happened) -> Option<Option<ast::ZoneRef>> {
    match said.from.as_deref() {
        None => Some(None),
        Some(from) => super::moves::origin(from).map(Some),
    }
}

fn in_command_zone(zone: &ast::ZoneRef) -> bool {
    crate::compose::condition::is_zone(zone, ast::Zone::Command, false)
}

/// CR 903.8: the object whose casts from the command zone this game "the
/// number of times [it]'s been cast from the command zone" counts.
pub(crate) fn command_casts_of(said: &ast::Happened) -> Option<&ast::ObjectRef> {
    happened::only(said, &["what", "from"]).ok()?;
    let game =
        said.act == ast::HappenedAct::Casts && happened::window(said) == Ok(HistoryWindow::Game);
    let command = printed_origin(said)?.as_ref().is_some_and(in_command_zone);
    (game && command).then(|| happened::named(said.what.as_deref()))?
}

/// The spells `what` describes, cast from the printed zone.
fn spell_cast(what: &ast::ObjectFilter, from: Option<&ast::ZoneRef>) -> Option<HistoryCast> {
    use ast::ObjectFilterCls::Spell;
    let filter = Filter::of(what).unwrap_or_default();
    Some(match from {
        Some(ast::ZoneRef {
            zone: ast::Zone::Hand,
            owner: Some(owner),
            position: None,
            depth: None,
        }) if matches!(owner.as_ref(), ast::ZoneRefOwner::Your)
            && filter == Filter::class(Spell) =>
        {
            HistoryCast {
                from: Some(HistoryZone::OwnHand),
                ..HistoryCast::default()
            }
        }
        zone if super::any_graveyard(zone) && filter == Filter::class(Spell) => HistoryCast {
            from: Some(HistoryZone::Graveyard),
            ..HistoryCast::default()
        },
        None if filter == Filter::class(Spell) => HistoryCast::default(),
        None if filter
            == (Filter {
                non_types: Some(vec!["creature".into()]),
                ..Filter::class(Spell)
            }) =>
        {
            HistoryCast {
                spell: Pred(vec![kir::Atom::isnt(kir::Atom::Type {
                    kind: CardKind::Creature,
                })]),
                ..HistoryCast::default()
            }
        }
        None if filter
            == (Filter {
                all_of: Some(vec![Filter {
                    any_of: Some(vec![Filter::kind("instant"), Filter::kind("sorcery")]),
                    ..Filter::default()
                }]),
                ..Filter::class(Spell)
            }) =>
        {
            HistoryCast {
                spell: Pred(vec![kir::Atom::AnyType {
                    kinds: vec![CardKind::Instant, CardKind::Sorcery],
                }]),
                ..HistoryCast::default()
            }
        }
        // "A blue spell", "a creature spell", "a red instant or sorcery spell".
        None if (what.colors.is_some() || what.types.is_some())
            && what.cls == Some(Spell)
            && (present_fields(what).iter()).all(|field| {
                matches!(*field, "cls" | "colors" | "types" | "all_of" | "any_of")
            }) =>
        {
            HistoryCast {
                spell: Printed::event().describe(what, Thing::Spell).ok()?,
                ..HistoryCast::default()
            }
        }
        _ => return None,
    })
}

/// CR 601.2h, 707.10: the mana spent on "this spell", read of its own cast.
pub(in super::super) fn spell_mana(clause: &ast::Condition) -> Option<Check> {
    match clause {
        ast::Condition::ManaSpentToCast(mana) if names_this_spell(&mana.what) => {
            cast_mana(mana).ok()
        }
        _ => None,
    }
}

pub(in super::super) fn names_this_spell(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::This(this) if this.noun == "spell")
}

/// CR 400.7d: the thing a clause about the cast that made it names.
pub(in super::super) fn own_cast(said: &ast::Happened) -> Option<&ast::ObjectRef> {
    let own = said.act == ast::HappenedAct::Casts
        && matches!(said.during.as_deref(), Some(ast::HappenedPeriod::OwnCast));
    own.then(|| happened::named(said.what.as_deref()))?
}

/// CR 400.7d: "it was cast", with nothing said of who, where or when.
pub(crate) fn was_cast_at_all(clause: &ast::Condition) -> Option<&ast::ObjectRef> {
    let ast::Condition::Happened(clause) = clause else {
        return None;
    };
    happened::only(&clause.of, &["what"]).ok()?;
    own_cast(&clause.of)
}

/// CR 400.7d, 601.2, 707.10: "if [you] cast it [from / other than from a
/// zone] [during your main phase]", of the reader's own cast or the one `of`
/// names. A copy, or a thing that was never cast, answers no to each, so
/// "not from" asks for a cast too.
pub(in super::super) fn was_cast(cast: &ast::Happened, of: Option<Ref>) -> Option<Cond> {
    use ast::PhaseName;
    own_cast(cast)?;
    happened::only(cast, &["who", "what", "from", "not_from", "when"]).ok()?;
    let you = |who: &ast::PlayerRef| matches!(who, ast::PlayerRef::You(_));
    let player = match cast.who.as_deref() {
        None => HistoryPlayer::Any,
        Some(ast::HappenedWho::PlayerRef(who)) if you(who) => HistoryPlayer::Controller,
        Some(_) => return None,
    };
    let phase = match cast.when.as_deref() {
        None => None,
        Some(when)
            if matches!(when.whose.as_deref(),
                Some(ast::HappenedWhenWhose::PlayerRef(whose)) if you(whose)) =>
        {
            Some(match when.phase {
                PhaseName::Main => kir::HistoryPhase::Main,
                PhaseName::PrecombatMain => kir::HistoryPhase::PrecombatMain,
                PhaseName::PostcombatMain => kir::HistoryPhase::PostcombatMain,
                PhaseName::Combat => kir::HistoryPhase::Combat,
                _ => return None,
            })
        }
        Some(_) => return None,
    };
    let from = |from: Option<HistoryZone>| {
        let cast = HistoryCast {
            from,
            phase,
            own_turn: phase.is_some(),
            of,
            ..HistoryCast::default()
        };
        HistoryQuery::casts(HistoryWindow::CommittedCast, player, cast)
            .compare(Cmp::AtLeast, 1.into())
    };
    let zone = |zone: &ast::ZoneRef| crate::rules::cast_origin(zone);
    let origin = printed_origin(cast)?;
    Some(match (origin.as_ref(), cast.not_from.as_deref()) {
        (None, None) => from(None),
        (Some(printed), None) => from(Some(zone(printed)?)),
        (None, Some(printed)) => Cond::All {
            conditions: vec![
                from(None),
                Cond::Not {
                    condition: Box::new(from(Some(zone(printed)?))),
                },
            ],
        },
        (Some(_), Some(_)) => return None,
    })
}

/// CR 400.7d, 601.2h, 603.4, 608.2h: whose cast the mention at `at` of a
/// triggered ability names: its event's spell, or the source as the trigger
/// on its own cast or entry sees it.
pub(in super::super) fn trigger_reads_cast(
    trigger: Option<&ast::Trigger>,
    refs: &[RefEntry],
    at: &str,
) -> bool {
    let own = || own_event(refs);
    match reference(refs, at) {
        Some(ResolvedRef::EventObject(object)) => {
            object.role == object_role_label(kir::EventObjectRole::Subject)
                && trigger.is_some_and(|event| {
                    printed_events::of_spell(event) || printed_events::enters(event) && own()
                })
        }
        Some(ResolvedRef::Source(_)) => {
            printed_events::one(trigger).is_some_and(|event| {
                use ast::HappenedAct as Act;
                matches!(event.act, Act::Enters | Act::Casts)
            }) && own()
        }
        _ => false,
    }
}

/// CR 601.2h: a condition on the mana spent to cast a spell. `cast` says
/// whether it knows the mention at a path, and which announced spell it is if
/// it isn't the reader's own. `None`: the clause is about something else.
pub(crate) fn mana_spent(
    clause: &ast::Condition,
    path: &str,
    cast: &dyn Fn(&str, &ast::ObjectRef) -> Option<Option<kir::Ref>>,
) -> Option<Result<kir::Cond, &'static str>> {
    let of = |query: HistoryQuery, named: Option<kir::Ref>| match named {
        Some(object) => query.of_cast(object),
        None => query,
    };
    match clause {
        ast::Condition::ManaSpentToCast(mana) => {
            let Some(named) = cast(&format!("{path}/what"), &mana.what) else {
                return Some(Err("mana_spent:subject"));
            };
            let check = cast_mana(mana);
            Some(check.map(|check| of(check.query, named).compare(check.cmp, check.value)))
        }
        ast::Condition::Compare(compare)
            if let ast::Amount::ManaSpent(spent) = compare.value.as_ref() =>
        {
            let read = || {
                let named =
                    cast(&format!("{path}/value/what"), &spent.what).ok_or("mana_spent:subject")?;
                let left = of(spent_amount(spent)?, named).amount();
                if let Some((cmp, value)) = fixed_comparison(&compare.comparison) {
                    let right = kir::Amount::fixed(value);
                    return Ok(kir::Cond::Compare { left, cmp, right });
                }
                let (what, stat) = crate::operands::measured_attribute(&compare.comparison.value)
                    .ok_or("mana_spent:comparison")?;
                let right = match (cast(&format!("{path}/comparison/value/of"), what), stat) {
                    // CR 202.3: a spell copy has a mana value and no cast.
                    (Some(Some(object)), kir::Stat::ManaValue) if named == Some(object) => {
                        kir::Amount::StatOf { object, stat }
                    }
                    (Some(None), kir::Stat::ManaValue) if named.is_none() => {
                        HistoryQuery::cast_value().amount()
                    }
                    (_, kir::Stat::Power | kir::Stat::Toughness)
                        if crate::references::names_source(what) =>
                    {
                        let object = kir::Ref::Source;
                        kir::Amount::StatOf { object, stat }
                    }
                    _ => return Err("mana_spent:comparison"),
                };
                Ok(compared(left, compare.comparison.op, right))
            };
            Some(read())
        }
        _ => None,
    }
}

/// `left op right`, where an absent side leaves the test unmet.
pub(super) fn compared(left: kir::Amount, op: ast::ComparisonOp, right: kir::Amount) -> kir::Cond {
    use ast::ComparisonOp::*;
    let (cmp, negated) = match op {
        Ge => (Cmp::AtLeast, false),
        Le => (Cmp::AtMost, false),
        Eq => (Cmp::Exactly, false),
        Gt => (Cmp::AtMost, true),
        Lt => (Cmp::AtLeast, true),
    };
    let test = kir::Cond::Compare { left, cmp, right };
    if negated {
        kir::Cond::Not {
            condition: Box::new(test),
        }
    } else {
        test
    }
}

/// The block account's unscoped referent at `path`.
pub(in super::super) fn reference<'a>(refs: &'a [RefEntry], path: &str) -> Option<&'a ResolvedRef> {
    refs.iter().find_map(|entry| match entry {
        RefEntry::Ref(row) if row.path == path && row.scope.is_none() => Some(row.r#ref.as_ref()),
        _ => None,
    })
}

/// CR 400.7d: "you cast it from your hand", of the thing that entered.
pub(crate) fn own_hand_cast(cast: &ast::Happened) -> bool {
    happened::only(cast, &["who", "what", "from"]).is_ok()
        && matches!(own_cast(cast), Some(ast::ObjectRef::It(_)))
        && matches!(cast.who.as_deref(), Some(ast::HappenedWho::PlayerRef(who))
            if matches!(**who, ast::PlayerRef::You(_)))
        && printed_origin(cast)
            .flatten()
            .is_some_and(|zone| condition::is_zone(&zone, ast::Zone::Hand, true))
}

/// Whether the event names the source as its subject.
fn own_event(refs: &[RefEntry]) -> bool {
    matches!(
        reference(refs, printed_events::OBJECT),
        Some(ResolvedRef::Source(_))
    )
}

/// Whether the mention at `at` is the source as its own entry sees it.
fn entered_own(refs: &[RefEntry], at: &str) -> bool {
    own_event(refs)
        && match reference(refs, at) {
            Some(ResolvedRef::Source(_)) => true,
            Some(ResolvedRef::EventObject(object)) => {
                object.role == object_role_label(kir::EventObjectRole::Subject)
            }
            _ => false,
        }
}

/// CR 702.33d, 702.174m: the cost the entering permanent's own cast paid;
/// "if the gift was promised" names no object and means that same cast.
pub(in super::super) fn entry_paid(
    refs: &[RefEntry],
    path: &str,
    clause: &ast::Condition,
) -> Option<HistoryQuery> {
    let (what, query) = paid_cost_read(clause)?;
    let own = match what {
        Some(_) => entered_own(refs, &format!("{path}/what")),
        None => own_event(refs),
    };
    own.then_some(query)
}

/// CR 400.7d, 601.2b, 603.4, 707.10: own entry reads the origin of the
/// cast or the paid cost of the completing spell. A cast trigger reads
/// the paid costs of its event's spell.
pub(in super::super) fn trigger_cast(
    pattern: &kir::EventPattern,
    refs: &[RefEntry],
    path: &str,
    clause: &ast::Condition,
) -> Option<Check> {
    match clause {
        ast::Condition::Happened(cast)
            if *pattern == kir::EventPattern::self_enters()
                && own_hand_cast(&cast.of)
                && entered_own(refs, &format!("{path}/of/what/what")) =>
        {
            Some(Check::occurred(HistoryQuery::own_cast_from(
                HistoryZone::OwnHand,
            )))
        }
        ast::Condition::Kicked(kicked)
            if pattern.is(kir::EventAct::Casts)
                && !pattern.casts_source()
                && matches!(reference(refs, &format!("{path}/what")), Some(ResolvedRef::EventObject(object))
                    if object.role == object_role_label(kir::EventObjectRole::Subject))
                && kicked.kicker_cost.is_none()
                && is_kicked(kicked) =>
        {
            // CR 702.33d: another spell's kicker is any it was printed with.
            let paid = PaidOptions::Keyword(CastKeyword::Kicker);
            Some(Check::occurred(HistoryQuery::paid_cost(paid)))
        }
        _ if *pattern == kir::EventPattern::self_enters() => {
            entry_paid(refs, path, clause).map(Check::occurred)
        }
        _ => None,
    }
}

/// CR 702.33d, 702.137a, 702.138b: the paid-cost read of a "kicked",
/// "[keyword] cost was paid" or "escaped" condition, and the object it names.
pub(crate) fn paid_cost_read(
    clause: &ast::Condition,
) -> Option<(Option<&ast::ObjectRef>, HistoryQuery)> {
    match clause {
        ast::Condition::Kicked(kicked) => {
            kicked_cost(kicked).map(|c| (Some(&*kicked.what), c.query))
        }
        ast::Condition::KeywordChoice(k) => {
            use ast::LinkedChoiceKeyword as Linked;
            let keyword = match k.keyword {
                Linked::Escape => CastKeyword::Escape,
                Linked::Spectacle => CastKeyword::Spectacle,
                Linked::Prowl => CastKeyword::Prowl,
                Linked::Surge => CastKeyword::Surge,
                Linked::Freerunning => CastKeyword::Freerunning,
                Linked::Sneak => CastKeyword::Sneak,
                Linked::Mayhem => CastKeyword::Mayhem,
                Linked::Gift => CastKeyword::Gift,
                Linked::Bargain => CastKeyword::Bargain,
                Linked::Teamwork => CastKeyword::Teamwork,
                Linked::CollectEvidence => CastKeyword::CollectEvidence,
                _ => return None,
            };
            Some((k.what.as_deref(), own_paid(keyword)))
        }
        // CR 701.4b: what was beheld had the quality as the cost was paid.
        ast::Condition::Beheld(beheld) => {
            cast_options::beholds(&beheld.quality).then(|| (None, own_paid(CastKeyword::Behold)))
        }
        // "If the {1}{B} cost was paid": the one alternative cost printed.
        ast::Condition::AlternativeCostPaid(_) => {
            let paid = PaidOptions::Own(cast_options::own_alternative());
            Some((None, HistoryQuery::paid_cost(paid)))
        }
        _ => None,
    }
}

/// CR 702.104b: "tribute was paid", an answer given as the creature entered.
pub(crate) fn asks_tribute(clause: &ast::Condition) -> bool {
    matches!(clause, ast::Condition::KeywordChoice(asked)
        if asked.keyword == ast::LinkedChoiceKeyword::Tribute && asked.what.is_none())
}

/// CR 607.2i: this card's own options with the keyword.
pub(crate) fn own_paid(keyword: CastKeyword) -> HistoryQuery {
    HistoryQuery::paid_cost(PaidOptions::Own(cast_options::own(keyword)))
}

/// CR 702.33d, f: this card's kicker, including multikicker, or the one of
/// its two kickers that is named by its cost.
pub(in super::super) fn kicked_cost(kicked: &ast::ConditionKicked) -> Option<Check> {
    if !is_kicked(kicked) {
        return None;
    }
    let paid = match kicked.kicker_cost.as_deref() {
        None => own_paid(CastKeyword::Kicker),
        Some(cost) => {
            HistoryQuery::paid_cost(PaidOptions::Own(vec![cast_options::own_kicker(cost)?]))
        }
    };
    Some(Check::occurred(paid))
}

/// CR 702.33d: at least one payment of any kicker cost.
fn is_kicked(kicked: &ast::ConditionKicked) -> bool {
    kicked.comparison.op == ast::ComparisonOp::Ge
        && fixed_comparison(&kicked.comparison) == Some((Cmp::AtLeast, 1))
}

/// CR 106.1b, 106.3, 601.2h: "[at least N] [kind of] mana [from a source] was
/// spent".
pub(super) fn cast_mana(mana: &ast::ConditionManaSpentToCast) -> Result<Check, &'static str> {
    use ast::ConditionManaSpentToCastMana as Mana;
    let test = match mana.mana {
        Mana::Any | Mana::SameColor => ManaTest::ANY,
        Mana::White => ManaTest::color(Color::W),
        Mana::Blue => ManaTest::color(Color::U),
        Mana::Black => ManaTest::color(Color::B),
        Mana::Red => ManaTest::color(Color::R),
        Mana::Green => ManaTest::color(Color::G),
        Mana::Colorless => ManaTest::color(Color::C),
        Mana::Colored => ManaTest::colored(),
        Mana::Snow => ManaTest::from(SourceMark::Snow),
    };
    let mut query = spent_from(test, mana.source.as_deref())?;
    if mana.mana == Mana::SameColor {
        if mana.source.is_some() {
            return Err("mana_spent:source");
        }
        query.aggregate = HistoryAggregate::SameColor {};
    }
    Check::compared(query, &mana.comparison).ok_or("mana_spent:comparison")
}

/// The mana spent on one cast that passes `test` and was made by `source`.
fn spent_from(
    mut test: ManaTest,
    source: Option<&ast::ObjectFilter>,
) -> Result<HistoryQuery, &'static str> {
    if let Some(source) = source {
        if test.from.is_some() {
            return Err("mana_spent:source");
        }
        test.from = Some(source_mark(source)?);
    }
    Ok(HistoryQuery::mana_spent(test))
}

/// CR 106.3: the one thing a phrase like "mana from a Treasure" says of the
/// source.
fn source_mark(source: &ast::ObjectFilter) -> Result<SourceMark, &'static str> {
    let fields: Vec<_> = (crate::operands::present_fields(source).into_iter())
        .filter(|field| *field != "cls")
        .collect();
    let one = |names: &Option<Vec<String>>| match names.as_deref() {
        Some([name]) => name.clone(),
        _ => String::new(),
    };
    let name = match fields.as_slice() {
        ["subtypes"] => one(&source.subtypes),
        ["types"] => one(&source.types),
        ["supertypes", "types"] if one(&source.supertypes) == "basic" => "basic".into(),
        _ => String::new(),
    };
    let class = matches!(
        source.cls,
        None | Some(ast::ObjectFilterCls::Source | ast::ObjectFilterCls::Permanent)
    );
    match name.as_str() {
        _ if !class => Err("mana:source-mark:class"),
        "Treasure" => Ok(SourceMark::Treasure),
        "Cave" => Ok(SourceMark::Cave),
        "Desert" => Ok(SourceMark::Desert),
        "artifact" => Ok(SourceMark::Artifact),
        "creature" => Ok(SourceMark::Creature),
        "land" => Ok(SourceMark::Land),
        "basic" => Ok(SourceMark::Basic),
        _ => Err("mana:source-mark:unknown"),
    }
}

/// CR 601.2h, 602.2b: "Spend only [mana] on X" or "to cast this spell".
pub(in super::super) fn spend_only(
    restriction: &ast::PaymentRestriction,
) -> Result<SpendOnly, Failure> {
    use ast::PaymentRestrictionMana as Mana;
    let reject = |detail| unsupported("payment-restriction", detail);
    if restriction.maximum_per_color.is_some() {
        return Err(reject("maximum-per-color"));
    }
    let mana = match &*restriction.mana {
        Mana::Colors(only) => ManaTest {
            colors: only.colors.iter().map(crate::operands::color).collect(),
            ..ManaTest::ANY
        },
        Mana::Colored(_) => ManaTest::colored(),
        Mana::ProducedBy(only) => ManaTest::from(source_mark(&only.sources).map_err(reject)?),
    };
    Ok(SpendOnly {
        on_x: restriction.part == ast::PaymentRestrictionPart::X,
        mana,
    })
}

/// How much mana, or how many colors of it, one cast was paid with.
pub(crate) fn spent_amount(spent: &ast::AmountManaSpent) -> Result<HistoryQuery, &'static str> {
    let source = spent.source.as_deref();
    match spent.quantity {
        ast::AmountManaSpentQuantity::Total => spent_from(ManaTest::ANY, source),
        ast::AmountManaSpentQuantity::Snow => spent_from(ManaTest::from(SourceMark::Snow), source),
        ast::AmountManaSpentQuantity::DistinctColors if source.is_none() => {
            Ok(HistoryQuery::colors_spent())
        }
        ast::AmountManaSpentQuantity::DistinctColors => Err("mana_spent:source"),
    }
}

/// CR 400.7d, 601.2h, 608.2h: what the reader's own cast, or its trigger's,
/// was paid with.
pub(crate) fn reader_spent(spent: &ast::AmountManaSpent) -> Result<HistoryQuery, &'static str> {
    let what = &*spent.what;
    let own = matches!(what, ast::ObjectRef::This(_))
        || crate::references::names_source(what)
        || condition::event_role(what) == Some(kir::EventObjectRole::Subject)
            && crate::references::event_was_cast(what);
    if own {
        spent_amount(spent)
    } else {
        Err("mana_spent:subject")
    }
}
