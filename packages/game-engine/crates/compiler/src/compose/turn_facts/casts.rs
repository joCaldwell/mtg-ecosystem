//! Cast-history conditions, cast-mana checks, and paid-cost / kicker queries.

use mtg_contracts::kir::{
    self, Cmp, HistoryAggregate, HistoryCast, HistoryPlayer, HistoryQuery, HistoryWindow,
    HistoryZone,
};
use mtg_contracts::{CardKind, CastKeyword, Color, PaidOptions, Quantity};

use super::{Check, actor, fixed_comparison};
use crate::ast;
use crate::compose::{Pred, cast_options, condition, present_fields};
use crate::resolution::{RefEntry, ResolvedRef, object_role_label};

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

pub(super) fn cast(clause: &ast::ConditionCastCount) -> Option<Check> {
    use ast::ObjectFilterCls::Spell;
    let ast::ConditionCastCount {
        who,
        what,
        comparison,
        during,
        from,
    } = clause;
    use ast::{AmountPlayerActionCountWho as Who, ConditionCastCountDuring as During, PlayerRef};
    let window = match during {
        During::ThisTurn => HistoryWindow::Turn,
        During::LastTurn => HistoryWindow::PreviousTurn,
        During::ThisGame => return None,
    };
    let (player, aggregate) = match who.as_ref() {
        Who::PlayerRef(who) if matches!(who.as_ref(), PlayerRef::You(_)) => {
            (HistoryPlayer::Controller, HistoryAggregate::Count {})
        }
        Who::AllPlayersCombined => (HistoryPlayer::Any, HistoryAggregate::Count {}),
        Who::PlayerRef(who)
            if matches!(comparison.op, ast::ComparisonOp::Ge | ast::ComparisonOp::Gt)
                && let Some(player @ (HistoryPlayer::Any | HistoryPlayer::Opponents)) =
                    actor(who) =>
        {
            (player, HistoryAggregate::MaxPerPlayer { field: None })
        }
        _ => return None,
    };
    let filter = Filter::of(what).unwrap_or_default();
    let cast = match from.as_deref() {
        Some(ast::ZoneRef {
            zone: ast::Zone::Hand,
            owner: Some(owner),
            position: None,
            depth: None,
        }) if matches!(
            owner.as_ref(),
            ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your
        ) && filter == Filter::class(Spell) =>
        {
            HistoryCast {
                from: Some(HistoryZone::OwnHand),
                ..HistoryCast::default()
            }
        }
        None if filter == Filter::class(Spell) => HistoryCast::default(),
        None if filter
            == (Filter {
                non_types: Some(vec!["creature".into()]),
                ..Filter::class(Spell)
            }) =>
        {
            HistoryCast {
                spell: Pred(vec![kir::Atom::NotType {
                    kind: CardKind::Creature,
                }]),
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
        // CR 702.185c: "a spell was warped" was cast for its warp cost.
        None if what.cls == Some(Spell)
            && present_fields(what) == ["cls", "cast_for_keyword_cost"] =>
        {
            let Some(ast::LitWarp::Warp) = what.cast_for_keyword_cost else {
                return None;
            };
            HistoryCast {
                paid_cost: Some(PaidOptions::Keyword(CastKeyword::Warp)),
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
            let printed = ast::ObjectFilter {
                cls: None,
                ..what.as_ref().clone()
            };
            HistoryCast {
                spell: crate::operands::lower_event_filter(&printed).ok()?,
                ..HistoryCast::default()
            }
        }
        _ => return None,
    };
    if cast.from == Some(HistoryZone::OwnHand) && player != HistoryPlayer::Controller {
        return None;
    }
    Check::compared(
        HistoryQuery {
            aggregate,
            ..HistoryQuery::casts(window, player, cast)
        },
        comparison,
    )
}

pub(in super::super) fn spell_cast(
    clause: &ast::Condition,
    window: HistoryWindow,
) -> Option<Check> {
    use ast::{Condition as C, PhaseName};
    let this_spell =
        |what: &ast::ObjectRef| matches!(what, ast::ObjectRef::This(this) if this.noun == "spell");
    match clause {
        C::WasCast(cast) => {
            let ast::ConditionWasCast {
                what,
                by: Some(by),
                from: None,
                not_from: None,
                when: Some(when),
            } = cast.as_ref()
            else {
                return None;
            };
            if !this_spell(what)
                || !matches!(by.as_ref(), ast::PlayerRef::You(_))
                || !matches!(when.whose.as_ref(), ast::PlayerRef::You(_))
            {
                return None;
            }
            let phase = match when.phase {
                PhaseName::Main => kir::HistoryPhase::Main,
                PhaseName::PrecombatMain => kir::HistoryPhase::PrecombatMain,
                PhaseName::PostcombatMain => kir::HistoryPhase::PostcombatMain,
                PhaseName::Combat => kir::HistoryPhase::Combat,
                _ => return None,
            };
            Some(Check::occurred(HistoryQuery::casts(
                window,
                HistoryPlayer::Controller,
                HistoryCast {
                    phase: Some(phase),
                    own_turn: true,
                    ..HistoryCast::default()
                },
            )))
        }
        C::ManaSpentToCast(mana)
            if window == HistoryWindow::CommittedCast && this_spell(&mana.what) =>
        {
            cast_mana(mana)
        }
        _ => None,
    }
}

/// CR 400.7d, 603.6a: both the event subject and the condition's own
/// object mention name this permanent. At a self-entry the Entered role
/// and the source denote the same incarnation.
pub(in super::super) fn entry_mana(
    trigger: Option<&ast::Trigger>,
    refs: &[RefEntry],
    path: &str,
    clause: &ast::Condition,
) -> Option<Check> {
    let ast::Condition::ManaSpentToCast(mana) = clause else {
        return None;
    };
    if !matches!(trigger, Some(ast::Trigger::Enters(_))) || !names_own_entry(refs, path) {
        return None;
    }
    cast_mana(mana).filter(|check| check.cmp == Cmp::AtLeast && check.value == Quantity::from(1))
}

/// CR 601.2h, 608.2c, 608.2h: a cast trigger's resolving "if ... mana was
/// spent to cast that spell" reads its event spell's committed payment.
pub(in super::super) fn event_mana(
    refs: &[RefEntry],
    path: &str,
    clause: &ast::Condition,
) -> Option<Check> {
    let ast::Condition::ManaSpentToCast(mana) = clause else {
        return None;
    };
    matches!(reference(refs, &format!("{path}/what")), Some(ResolvedRef::EventObject(object))
        if object.role == object_role_label(kir::EventObjectRole::CastSpell))
    .then(|| cast_mana(mana))
    .flatten()
}

/// The block account's unscoped referent at `path`.
pub(in super::super) fn reference<'a>(refs: &'a [RefEntry], path: &str) -> Option<&'a ResolvedRef> {
    refs.iter().find_map(|entry| match entry {
        RefEntry::Ref(row) if row.path == path && row.scope.is_none() => Some(row.r#ref.as_ref()),
        _ => None,
    })
}

fn names_own_entry(refs: &[RefEntry], path: &str) -> bool {
    matches!(
        reference(refs, "/trigger/what"),
        Some(ResolvedRef::Source(_))
    ) && match reference(refs, &format!("{path}/what")) {
        Some(ResolvedRef::Source(_)) => true,
        Some(ResolvedRef::EventObject(object)) => {
            object.role == object_role_label(kir::EventObjectRole::Entered)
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
        Some(_) => names_own_entry(refs, path),
        None => matches!(
            reference(refs, "/trigger/what"),
            Some(ResolvedRef::Source(_))
        ),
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
        ast::Condition::WasCast(cast)
            if *pattern == kir::EventPattern::self_enters()
                && names_own_entry(refs, path)
                && condition::own_hand_cast(cast) =>
        {
            Some(Check::occurred(HistoryQuery::own_cast_from(
                HistoryZone::OwnHand,
            )))
        }
        ast::Condition::Kicked(kicked)
            if matches!(pattern, kir::EventPattern::Cast { .. })
                && !pattern.casts_source()
                && matches!(reference(refs, &format!("{path}/what")), Some(ResolvedRef::EventObject(object))
                    if object.role == object_role_label(kir::EventObjectRole::CastSpell))
                && is_kicked(kicked) =>
        {
            // CR 702.33d: another spell's kicker is any it was printed with.
            let paid = PaidOptions::Keyword(CastKeyword::Kicker);
            Some(Check::occurred(HistoryQuery::paid_cost(paid)))
        }
        // CR 601.2h, 603.4: the mana spent on another spell this trigger saw.
        ast::Condition::ManaSpentToCast(_)
            if matches!(pattern, kir::EventPattern::Cast { .. }) && !pattern.casts_source() =>
        {
            event_mana(refs, path, clause)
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
                _ => return None,
            };
            Some((k.what.as_deref(), own_paid(keyword)))
        }
        // "If the {1}{B} cost was paid": the one alternative cost printed.
        ast::Condition::AlternativeCostPaid(_) => {
            let paid = PaidOptions::Own(cast_options::own_alternative());
            Some((None, HistoryQuery::paid_cost(paid)))
        }
        _ => None,
    }
}

/// CR 607.2i: this card's own options with the keyword.
pub(crate) fn own_paid(keyword: CastKeyword) -> HistoryQuery {
    HistoryQuery::paid_cost(PaidOptions::Own(cast_options::own(keyword)))
}

/// CR 702.33d: this card's kicker, including multikicker.
pub(in super::super) fn kicked_cost(kicked: &ast::ConditionKicked) -> Option<Check> {
    is_kicked(kicked).then(|| Check::occurred(own_paid(CastKeyword::Kicker)))
}

/// CR 702.33d: at least one payment of any kicker cost.
fn is_kicked(kicked: &ast::ConditionKicked) -> bool {
    kicked.kicker_cost.is_none()
        && kicked.comparison.op == ast::ComparisonOp::Ge
        && fixed_comparison(&kicked.comparison) == Some((Cmp::AtLeast, 1))
}

fn cast_mana(mana: &ast::ConditionManaSpentToCast) -> Option<Check> {
    use ast::ConditionManaSpentToCastMana as Mana;
    if mana.source.is_some() {
        return None;
    }
    let color = match mana.mana {
        Mana::Any => None,
        Mana::White => Some(Color::W),
        Mana::Blue => Some(Color::U),
        Mana::Black => Some(Color::B),
        Mana::Red => Some(Color::R),
        Mana::Green => Some(Color::G),
        Mana::Colorless => Some(Color::C),
        _ => return None,
    };
    Check::compared(HistoryQuery::mana_spent(color), &mana.comparison)
}
