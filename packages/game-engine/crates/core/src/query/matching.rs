//! Predicate, zone-set, target-kind and stack-spell evaluators.

use std::borrow::Cow;
use std::convert::Infallible;

use super::facts::{InfallibleFacts, ObjectFacts, TryObjectFacts, known, present};
use super::{PlayerView, Tri, attacking_matches};
use crate::{PlayerId, Zone};
use mtg_contracts::kir::{
    Amount, Atom, ChosenValue, Cmp, Place, PlayerExpr, Pred, Ref, TargetKind, ZoneExpr,
};
use mtg_contracts::{CardKind, Characteristics, Quantity};

/// CR 102.2–102.3, 108.3, 109.5, 303.4m, 800.4a: whether `candidate` satisfies
/// a player expression read without an invocation. `require_live` checks that
/// `candidate` is still in the game for opponent / each-player tests
/// (CR 800.4a: a departed player controls nothing).
fn matches_player(
    object: &(impl ObjectFacts + ?Sized),
    view: PlayerView,
    expr: &PlayerExpr,
    candidate: PlayerId,
    require_live: bool,
) -> Tri {
    let you = view.you;
    let live = || {
        if require_live {
            object.player_is_live(candidate)
        } else {
            Tri::Yes
        }
    };
    match expr {
        PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        } => view
            .enchanted_player
            .map_or(Tri::Unknown, |p| (candidate == p).into()),
        PlayerExpr::Is {
            who: Ref::Controller { .. },
        } => (candidate == you).into(),
        // CR 102.2–102.3: with no teams, each other player is each opponent.
        expr if expr.is_opponents_of_you() || expr.is_each_other_than_you() => {
            Tri::from(candidate != you).and(live())
        }
        PlayerExpr::EachPlayer => live(),
        _ => Tri::Unknown,
    }
}

fn compare(actual: Option<&Quantity>, cmp: Cmp, value: &Amount) -> bool {
    let (Some(actual), Amount::Fixed { value }) = (actual, value) else {
        return false;
    };
    compare_quantities(actual, cmp, value)
}

fn compare_quantities(actual: &Quantity, cmp: Cmp, value: &Quantity) -> bool {
    match cmp {
        Cmp::AtLeast => actual >= value,
        Cmp::AtMost => actual <= value,
        Cmp::Exactly => actual == value,
    }
}

/// The sole Rust evaluator for a KIR [`Atom`] against an object's facts.
/// Card types, supertypes and subtypes read layer 4 (`try_structural`,
/// CR 205, 613.1d), colors layer 5 (`current`, CR 613.1e), keywords layer 6
/// (`has_keyword`, CR 613.1f), and power/toughness layer 7 (`derived`,
/// CR 208.3, 613.4). Any fact a reader does not supply yields [`Tri::Unknown`].
pub(crate) fn try_matches_atom<F: TryObjectFacts>(
    object: &F,
    view: PlayerView,
    atom: &Atom,
) -> Result<Tri, F::Error> {
    let base = object.facts();
    let you = view.you;
    let stat = |select: fn(&Characteristics) -> Option<&Quantity>,
                cmp: Cmp,
                value: &Amount,
                unmodified: bool|
     -> Result<Tri, F::Error> {
        let values = if unmodified {
            object.try_base()?
        } else {
            base.derived()
        };
        let Some(c) = values else {
            return Ok(Tri::Unknown);
        };
        let Some(bound) = object.try_stat_bound(value)? else {
            return Ok(Tri::No);
        };
        // CR 208.3: a noncreature permanent has no power or toughness; off the
        // battlefield, a noncreature object has its printed power and toughness.
        let has_pt = base.zone() != Zone::Battlefield || c.has_type(CardKind::Creature);
        Ok(
            (has_pt && select(&c).is_some_and(|actual| compare_quantities(actual, cmp, &bound)))
                .into(),
        )
    };
    Ok(match atom {
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::AnyType { .. }
        | Atom::Subtype { .. }
        | Atom::NotSubtype { .. }
        | Atom::Supertype { .. }
        | Atom::NotSupertype { .. } => known(object.try_structural()?, |c| {
            atom.matches_characteristics(c).unwrap()
        }),
        // CR 202.1, 613.2a: the mana cost is a copiable value.
        Atom::ManaCostX {} => known(base.copiable(), |c| {
            atom.matches_characteristics(c).unwrap()
        }),
        Atom::Color { .. } | Atom::NotColor { .. } => {
            known(base.current(), |c| atom.matches_characteristics(c).unwrap())
        }
        // CR 201.2, 708.2a: one of the object's names is (or none is) the
        // printed name; an object with no name is named nothing.
        Atom::Named { name } => object
            .try_names()?
            .map_or(Tri::Unknown, |names| names.contains(&name.as_str()).into()),
        Atom::NotNamed { name } => object.try_names()?.map_or(Tri::Unknown, |names| {
            (!names.contains(&name.as_str())).into()
        }),
        // CR 607.2d: read the source's linked entry choice.
        Atom::SourceChosenColor {} => match base.source_chosen_color() {
            None => Tri::Unknown,
            Some(None) => Tri::No,
            Some(Some(color)) => known(base.current(), |c| c.colors.contains(&color)),
        },
        Atom::SourceChosenCreatureType {} => match base.source_chosen_creature_type() {
            None => Tri::Unknown,
            Some(None) => Tri::No,
            Some(Some(kind)) => match (ChosenValue::CreatureType { kind }).atom(false) {
                Some(chosen) => try_matches_atom(object, view, &chosen)?,
                None => Tri::No,
            },
        },
        Atom::ControlledBy { player } => {
            matches_player(base, view, player, base.controller(), true)
        }
        // CR 903.3: commander designation is an attribute of the card itself.
        Atom::CommanderOf { player } => match base.commander_owner() {
            None => Tri::Unknown,
            Some(None) => Tri::No,
            Some(Some(owner)) => matches_player(base, view, player, owner, false),
        },
        Atom::OwnedBy { player } => base.owner().map_or(Tri::Unknown, |owner| {
            matches_player(base, view, player, owner, false)
        }),
        Atom::ClassLevel { cmp, level } => base.level_matches(*cmp, *level),
        Atom::Designated { designation } => object.try_designated(*designation)?,
        // CR 110.5d: neither status applies to a card or spell.
        Atom::FaceUp | Atom::FaceDown if base.zone() != Zone::Battlefield => Tri::No,
        Atom::FaceDown => base.face_down(),
        Atom::FaceUp => base.face_down().negate(),
        Atom::Tapped => base.tapped(),
        Atom::Untapped => base.tapped().negate(),
        Atom::Attacking { defender } => attacking_matches(base.attacked(), defender.as_ref(), you),
        Atom::Unblocked => base.unblocked(),
        Atom::Blocking { attacker: None } => base.blocking(),
        Atom::Blocked { by: None } => base.blocked(),
        Atom::Token => base.is_token(),
        Atom::NotToken => base.is_token().negate(),
        Atom::Keyword { keyword } => base.has_keyword(*keyword),
        Atom::NotKeyword { keyword } => base.has_keyword(*keyword).negate(),
        Atom::Power { cmp, value, base } => stat(|c| c.power.as_ref(), *cmp, value, *base)?,
        Atom::Toughness { cmp, value, base } => stat(|c| c.toughness.as_ref(), *cmp, value, *base)?,
        Atom::ManaValue { cmp, value } => object
            .try_mana_value()?
            .map_or(Tri::Unknown, |v| compare(Some(&v), *cmp, value).into()),
        Atom::Counters {
            counter,
            cmp,
            value,
        } => base
            .counters(counter.as_ref())
            .map_or(Tri::Unknown, |actual| {
                compare_quantities(&actual, *cmp, value).into()
            }),
        Atom::Modified => object.try_modified()?,
        Atom::Equipped => object.try_bears("Equipment")?,
        Atom::Enchanted => object.try_bears("Aura")?,
        Atom::Transformed => base.transformed(),
        Atom::Is { object: reference } => base.matches_identity(reference),
        Atom::IsNot { object: reference } => base.matches_identity(reference).negate(),
        Atom::AttachedTo { .. }
        | Atom::Blocking { attacker: Some(_) }
        | Atom::Blocked { by: Some(_) } => {
            (atom.relation()).map_or(Tri::Unknown, |(how, other)| base.related(how, other))
        }
        // CR 608.2h: these compare the object with something else, which
        // whoever asks answers first.
        Atom::SharesValue { .. }
        | Atom::ChosenValue { .. }
        | Atom::History { .. }
        | Atom::Targets { .. }
        | Atom::From { .. } => {
            base.unsupplied();
            Tri::Unknown
        }
        Atom::AnyOf { alternatives } => {
            match_alternatives(alternatives, &|atom| try_matches_atom(object, view, atom))?
        }
    })
}

/// One conjunct of a kernel predicate. Delegates to [`try_matches_atom`].
pub fn matches_atom(object: &impl ObjectFacts, view: PlayerView, atom: &Atom) -> Tri {
    try_matches_atom(&InfallibleFacts(object), view, atom).unwrap_or_else(|never| match never {})
}

/// CR 608.2h: whether an object satisfies every conjunct of a kernel
/// predicate, propagating errors from [`TryObjectFacts`].
pub(crate) fn try_matches_pred<F: TryObjectFacts>(
    object: &F,
    view: PlayerView,
    pred: &Pred,
) -> Result<Tri, F::Error> {
    match_pred(pred, &|atom| try_matches_atom(object, view, atom))
}

/// CR 608.2h: whether an object satisfies every conjunct of a kernel
/// predicate, relative to `you`. Zone membership is the caller's question.
pub fn matches_pred(object: &impl ObjectFacts, you: PlayerId, pred: &Pred) -> Tri {
    try_matches_pred(&InfallibleFacts(object), you.into(), pred)
        .unwrap_or_else(|never| match never {})
}

/// CR 608.2h: a description read atom by atom: every one, or one of a list of
/// alternatives.
pub(crate) fn match_pred<E>(
    pred: &Pred,
    leaf: &impl Fn(&Atom) -> Result<Tri, E>,
) -> Result<Tri, E> {
    let mut all = Tri::Yes;
    for atom in &pred.0 {
        let matched = match atom {
            Atom::AnyOf { alternatives } => match_alternatives(alternatives, leaf)?,
            _ => leaf(atom)?,
        };
        all = all.and(matched);
        if all == Tri::No {
            return Ok(Tri::No);
        }
    }
    Ok(all)
}

fn match_alternatives<E>(
    alternatives: &[Pred],
    leaf: &impl Fn(&Atom) -> Result<Tri, E>,
) -> Result<Tri, E> {
    let mut found = Tri::No;
    for pred in alternatives {
        found = match (found, match_pred(pred, leaf)?) {
            (Tri::Yes, _) | (_, Tri::Yes) => return Ok(Tri::Yes),
            (Tri::No, Tri::No) => Tri::No,
            _ => Tri::Unknown,
        };
    }
    Ok(found)
}

/// CR 110.1, 702.26b, 608.2h: whether a phased-in battlefield permanent
/// satisfies a kernel predicate.
pub fn matches_battlefield_pred(object: &impl ObjectFacts, you: PlayerId, pred: &Pred) -> Tri {
    matches_zone_pred(object, you, &ZoneExpr::Battlefield, pred)
}

/// CR 903.4f, 702.124c: no commander has undefined identity. Partners
/// contribute the union, which can itself be empty.
pub(crate) fn commander_colors<'a>(
    histories: impl Iterator<Item = &'a crate::CommanderHistory>,
    player: PlayerId,
) -> Option<std::collections::BTreeSet<mtg_contracts::Color>> {
    let mut owned = histories.filter(|c| c.owner == player).peekable();
    owned.peek()?;
    Some(
        owned
            .flat_map(|c| c.color_identity.iter().copied())
            .collect(),
    )
}

/// CR 106.1a, 608.2h: all colors present after layer 5, once each.
/// The player's current set remains readable after sacrificing the source.
pub(crate) fn mana_among(
    objects: impl Iterator<Item = impl ObjectFacts>,
    player: PlayerId,
    set: &mtg_contracts::kir::SetExpr,
) -> Option<mtg_contracts::ManaProduction> {
    let mtg_contracts::kir::SetExpr::Matching {
        zone: ZoneExpr::Battlefield,
        filter,
    } = set
    else {
        return None;
    };
    let mut colors = std::collections::BTreeSet::new();
    for object in objects {
        match matches_battlefield_pred(&object, player, filter) {
            Tri::Yes => colors.extend(object.current()?.colors.iter().copied()),
            Tri::No => (),
            Tri::Unknown => return None,
        }
    }
    colors.remove(&mtg_contracts::Color::C);
    Some(mtg_contracts::ManaProduction::Fixed {
        symbols: colors.into_iter().collect(),
    })
}

/// CR 608.2h: whether an object belongs to a kernel zone set.
pub fn matches_zone_pred(
    object: &impl ObjectFacts,
    you: PlayerId,
    zone: &ZoneExpr,
    pred: &Pred,
) -> Tri {
    matches_zone_pred_with(object, you, zone, pred, &|_| Ok::<_, Infallible>(None))
        .unwrap_or_else(|never| match never {})
}

/// [`matches_zone_pred`], where `bound` answers an atom that reads more than
/// the object: its source, the event or the game's history.
pub(crate) fn matches_zone_pred_with<E>(
    object: &impl ObjectFacts,
    you: PlayerId,
    zone: &ZoneExpr,
    pred: &Pred,
    bound: &impl Fn(&Atom) -> Result<Option<Tri>, E>,
) -> Result<Tri, E> {
    if let ZoneExpr::Anywhere = zone {
        // CR 702.26b, 903.3e: all zones are visible to this comparison, and
        // a phased-out permanent is treated as absent.
        return Ok(match pred.0.as_slice() {
            [atom @ Atom::CommanderOf { player }] if player.is_you() => {
                if object.phased_out() {
                    Tri::No
                } else {
                    matches_atom(object, you.into(), atom)
                }
            }
            _ => Tri::Unknown,
        });
    }
    let there = in_zone(object, you, zone);
    if there != Tri::Yes {
        return Ok(there);
    }
    matches_pred_with(object, you.into(), pred, bound)
}

/// [`matches_pred`], where `bound` answers an atom that reads more than the
/// object.
pub(crate) fn matches_pred_with<E>(
    object: &impl ObjectFacts,
    view: PlayerView,
    pred: &Pred,
    bound: &impl Fn(&Atom) -> Result<Option<Tri>, E>,
) -> Result<Tri, E> {
    match_pred(pred, &|atom| {
        Ok(match bound(atom)? {
            Some(answer) => answer,
            None => matches_atom(object, view, atom),
        })
    })
}

/// CR 404.1, 111.8: whether an object is in a kernel zone. A token is never a
/// card there.
fn in_zone(object: &impl ObjectFacts, you: PlayerId, zone: &ZoneExpr) -> Tri {
    let card = (object.is_token() == Tri::No).into();
    match (zone, object.zone()) {
        (ZoneExpr::Battlefield, _) if present(object) => {
            if object.copiable().is_some() {
                Tri::Yes
            } else {
                Tri::Unknown
            }
        }
        (ZoneExpr::Battlefield, _) => Tri::No,
        (ZoneExpr::Graveyards, Zone::Graveyard { .. }) | (ZoneExpr::Exile, Zone::Exile) => card,
        (ZoneExpr::Graveyard { of }, Zone::Graveyard { owner }) => {
            card.and(matches_player(object, you.into(), of, owner, false))
        }
        (ZoneExpr::Graveyard { .. } | ZoneExpr::Graveyards | ZoneExpr::Exile, _) => Tri::No,
        _ => Tri::Unknown,
    }
}

/// CR 110.1, 110.2: a phased-in permanent controlled by this player.
pub fn is_controlled_permanent(object: &impl ObjectFacts, player: PlayerId) -> bool {
    present(object) && object.controller() == player
}

/// CR 115.1: whether an object is of a target's kind, relative to `you`. A
/// player or an object on the stack is asked elsewhere.
pub fn matches_target_kind(object: &impl ObjectFacts, you: PlayerId, kind: &TargetKind) -> Tri {
    match &kind.place {
        Place::Battlefield => matches_battlefield_pred(object, you, &kind.is),
        Place::Cards { zone } => matches_zone_pred(object, you, zone, &kind.is),
        Place::Stack { .. } | Place::Players { .. } => Tri::No,
    }
}

/// CR 109.4, 112.1, 113.1c: a spell as it is on the stack, or an ability,
/// which has a controller and no characteristics.
struct StackFacts<'a> {
    spell: Option<(&'a Characteristics, &'a Quantity)>,
    controller: PlayerId,
}

impl StackFacts<'_> {
    fn characteristics(&self) -> Option<Cow<'_, Characteristics>> {
        self.spell.map(|(spell, _)| Cow::Borrowed(spell))
    }
}

impl ObjectFacts for StackFacts<'_> {
    fn zone(&self) -> Zone {
        Zone::Stack
    }
    fn controller(&self) -> PlayerId {
        self.controller
    }
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics()
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics()
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics()
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics()
    }
    fn mana_value(&self) -> Option<Quantity> {
        self.spell.map(|(_, mana_value)| mana_value.clone())
    }
}

/// CR 202.3e, 601.2c, 608.2b: whether a spell (its characteristics and stack
/// mana value), or an ability when `spell` is `None`, is what `pred`
/// describes to `you`. `bound` answers a term that reads more than the
/// object: its targets, or an ability's source. An ability has no
/// characteristic, so it neither is nor isn't of one (CR 113.1c).
pub fn matches_stack_pred<E>(
    spell: Option<(&Characteristics, &Quantity)>,
    controller: PlayerId,
    you: PlayerId,
    pred: &Pred,
    bound: &impl Fn(&Atom) -> Result<Option<Tri>, E>,
) -> Result<Tri, E> {
    let facts = StackFacts { spell, controller };
    match_pred(pred, &|atom| {
        if let Some(answer) = bound(atom)? {
            return Ok(answer);
        }
        Ok(match matches_atom(&facts, you.into(), atom) {
            Tri::Unknown if spell.is_none() => Tri::No,
            answer => answer,
        })
    })
}
