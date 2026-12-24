//! Predicate, permanent-filter, zone-set, target-domain, and stack-spell evaluators.

use std::borrow::Cow;
use std::convert::Infallible;

use super::facts::{InfallibleFacts, ObjectFacts, TryObjectFacts, known, present};
use super::{PlayerView, Tri, attacking_matches};
use crate::{PlayerId, Zone};
use mtg_contracts::kir::{Amount, Atom, ChosenValue, Cmp, PlayerExpr, Pred, Ref, ZoneExpr};
use mtg_contracts::{
    CardKind, Characteristics, CreaturePowerFilter, PermanentFilter, Quantity, TargetDomain,
};

/// CR 205.2b, 613.1d: a creature can gain or retain other card types.
/// CR 601.2c/608.2b: whether a battlefield permanent satisfies a finite
/// filter, relative to `you`. An empty type list admits any permanent type.
pub fn matches_permanent_filter(
    object: &impl ObjectFacts,
    you: PlayerId,
    filter: &PermanentFilter,
) -> Tri {
    matches_permanent_filter_with_source(object, you, filter, None, |_| Ok::<_, Infallible>(None))
        .unwrap_or_else(|never| match never {})
}

/// `is_source`: whether the candidate is the targeting object itself
/// (CR 201.5); without it, "another" is unknown. `invocation` answers an
/// atom that reads the invocation (history, a bound player), or `None`.
pub(crate) fn matches_permanent_filter_with_source<E>(
    object: &impl ObjectFacts,
    you: PlayerId,
    filter: &PermanentFilter,
    is_source: Option<bool>,
    invocation: impl Fn(&Atom) -> Result<Option<Tri>, E>,
) -> Result<Tri, E> {
    if !present(object)
        || (filter.opponent && object.controller() == you)
        || (filter.tapped && object.tapped() == Tri::No)
    {
        return Ok(Tri::No);
    }
    let mut typed = if filter.tapped {
        object.tapped()
    } else {
        Tri::Yes
    }
    .and(known(object.current(), |c| {
        !matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            && (filter.types.is_empty() || filter.types.iter().any(|kind| c.has_type(*kind)))
            && !filter.non_types.iter().any(|kind| c.has_type(*kind))
            && !c
                .colors
                .iter()
                .any(|color| filter.non_colors.contains(color))
    }));
    if typed != Tri::No
        && let Some(predicate) = &filter.predicate
    {
        typed = typed.and(match_pred(predicate, &|atom| {
            if let Some(answer) = invocation(atom)? {
                return Ok(answer);
            }
            Ok(match (atom, is_source) {
                (
                    Atom::IsNot {
                        object: Ref::Source,
                    },
                    Some(is_source),
                ) => (!is_source).into(),
                (Atom::History { .. }, _) => Tri::Unknown,
                _ => matches_atom(object, you.into(), atom),
            })
        })?);
    }
    if typed == Tri::No {
        return Ok(Tri::No);
    }
    let Some(bound) = &filter.power else {
        return Ok(typed);
    };
    // CR 208.3: a noncreature permanent has no power, so a power bound matches only creatures.
    Ok(typed.and(known(object.derived(), |c| {
        c.has_type(CardKind::Creature)
            && c.power.as_ref().is_some_and(|power| match bound {
                CreaturePowerFilter::AtLeast { value } => power >= value,
                CreaturePowerFilter::AtMost { value } => power <= value,
            })
    })))
}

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
    let base = object.base();
    let you = view.you;
    let stat = |select: fn(&Characteristics) -> Option<&Quantity>,
                cmp: Cmp,
                value: &Amount|
     -> Result<Tri, F::Error> {
        let Some(c) = base.derived() else {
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
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::Snow => known(object.try_structural()?, |c| {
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
        // CR 608.2h: the candidate alone cannot supply a comparison set.
        Atom::SharesValue { .. } => Tri::Unknown,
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
        Atom::Blocking => base.blocking(),
        Atom::Token => base.is_token(),
        Atom::NotToken => base.is_token().negate(),
        Atom::Keyword { keyword } => base.has_keyword(*keyword),
        Atom::NotKeyword { keyword } => base.has_keyword(*keyword).negate(),
        Atom::Power { cmp, value } => stat(|c| c.power.as_ref(), *cmp, value)?,
        Atom::Toughness { cmp, value } => stat(|c| c.toughness.as_ref(), *cmp, value)?,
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
        Atom::Equipped => object.try_equipped()?,
        Atom::Is { object: reference } => base.matches_identity(reference),
        Atom::IsNot { object: reference } => base.matches_identity(reference).negate(),
        Atom::AttachedTo { host } => base.attached_to_ref(host),
        Atom::ChosenValue { .. } | Atom::History { .. } => Tri::Unknown,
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

fn match_pred<E>(pred: &Pred, leaf: &impl Fn(&Atom) -> Result<Tri, E>) -> Result<Tri, E> {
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
    if !present(object) {
        return Tri::No;
    }
    if object.copiable().is_none() {
        return Tri::Unknown;
    }
    matches_pred(object, you, pred)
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
/// CR 404.1, 111.8: a token is never a graveyard card.
pub fn matches_zone_pred(
    object: &impl ObjectFacts,
    you: PlayerId,
    zone: &ZoneExpr,
    pred: &Pred,
) -> Tri {
    match zone {
        ZoneExpr::Anywhere if matches!(pred.0.as_slice(), [Atom::CommanderOf { player }] if player.is_you()) =>
        {
            // CR 702.26b, 903.3e: all zones are visible to this comparison,
            // and a phased-out permanent is treated as absent.
            if object.phased_out() {
                Tri::No
            } else {
                matches_atom(object, you.into(), &pred.0[0])
            }
        }
        ZoneExpr::Battlefield => matches_battlefield_pred(object, you, pred),
        ZoneExpr::Graveyard { of } if of.is_you() => {
            if object.zone() == (Zone::Graveyard { owner: you }) && object.is_token() == Tri::No {
                matches_pred(object, you, pred)
            } else {
                Tri::No
            }
        }
        ZoneExpr::Exile => {
            if object.zone() == Zone::Exile && object.is_token() == Tri::No {
                matches_pred(object, you, pred)
            } else {
                Tri::No
            }
        }
        ZoneExpr::Graveyards => {
            if matches!(object.zone(), Zone::Graveyard { .. }) && object.is_token() == Tri::No {
                matches_pred(object, you, pred)
            } else {
                Tri::No
            }
        }
        _ => Tri::Unknown,
    }
}

/// CR 110.1, 110.2: a phased-in permanent controlled by this player.
pub fn is_controlled_permanent(object: &impl ObjectFacts, player: PlayerId) -> bool {
    present(object) && object.controller() == player
}

/// Whether an object inhabits a target domain, relative to `you`. Player and
/// stack domains have no object inhabitants. A `PlayerGraveyardCards` card
/// must be in the graveyard of the player bound to another slot; that binding
/// is no object fact, so a graveyard card answers `Unknown` to every reader.
pub fn matches_target_domain(
    object: &impl ObjectFacts,
    you: PlayerId,
    domain: &TargetDomain,
) -> Tri {
    let own_graveyard_card = || {
        if object.zone() != (Zone::Graveyard { owner: you }) || object.is_token() != Tri::No {
            return Tri::No;
        }
        object
            .owner()
            .map_or(Tri::Unknown, |owner| (owner == you).into())
    };
    match domain {
        TargetDomain::GraveyardCard { opponents_only } => match object.zone() {
            Zone::Graveyard { owner }
                if object.is_token() == Tri::No && (!*opponents_only || owner != you) =>
            {
                object
                    .owner()
                    .map_or(Tri::Unknown, |actual| (owner == actual).into())
            }
            _ => Tri::No,
        },
        TargetDomain::OwnGraveyardCard => own_graveyard_card(),
        // CR 109.2a: "creature card in your graveyard" is a card of that type in that zone.
        TargetDomain::OwnGraveyardCreatureCard => {
            own_graveyard_card().and(known(object.copiable(), |c| c.kind == CardKind::Creature))
        }
        // CR 115.4: damage targets may be creatures, players, planeswalkers or battles.
        TargetDomain::AnyDamageTarget => {
            if present(object) {
                known(object.structural(), |c| {
                    c.has_type(CardKind::Creature) || c.has_type(CardKind::Planeswalker)
                })
            } else {
                Tri::No
            }
        }
        TargetDomain::PlayerOrPlaneswalker => {
            if present(object) {
                known(object.structural(), |c| c.has_type(CardKind::Planeswalker))
            } else {
                Tri::No
            }
        }
        TargetDomain::BattlefieldPermanent => present(object).into(),
        TargetDomain::ControlledBattlefieldPermanent => {
            (present(object) && object.controller() == you).into()
        }
        TargetDomain::PlayerGraveyardCards {
            owner_slot: _,
            maximum: _,
        } => {
            if matches!(object.zone(), Zone::Graveyard { .. }) && object.is_token() == Tri::No {
                Tri::Unknown
            } else {
                Tri::No
            }
        }
        TargetDomain::OpponentPlayer
        | TargetDomain::Stack { .. }
        | TargetDomain::StackOrBattlefield
        | TargetDomain::AnyPlayer => Tri::No,
    }
}

struct StackSpellFacts<'a> {
    characteristics: &'a Characteristics,
    mana_value: &'a Quantity,
    controller: PlayerId,
}

impl ObjectFacts for StackSpellFacts<'_> {
    fn zone(&self) -> Zone {
        Zone::Stack
    }
    fn controller(&self) -> PlayerId {
        self.controller
    }
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(self.characteristics))
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(self.characteristics))
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(self.characteristics))
    }
    fn mana_value(&self) -> Option<Quantity> {
        Some(self.mana_value.clone())
    }
}

/// CR 202.3e, 601.2c, 608.2b: a stack object's characteristics and stack
/// mana value as it is on the stack, in any alternative, and whether the
/// chooser controls it (CR 109.5). An ability (`spell` is `None`) is read
/// only for its controller; spell characteristics narrow spells alone
/// (CR 113.1c, 115.1c-d).
pub fn stack_object_matches_predicate(
    spell: Option<(&Characteristics, &Quantity)>,
    controller: PlayerId,
    chooser: PlayerId,
    predicate: &Pred,
) -> bool {
    match spell {
        Some((characteristics, mana_value)) => matches_pred(
            &StackSpellFacts {
                characteristics,
                mana_value,
                controller,
            },
            chooser,
            predicate,
        )
        .is_yes(),
        None => match_pred(predicate, &|atom| {
            Ok::<_, Infallible>(match atom {
                Atom::ControlledBy { player } => (player.is_you() && controller == chooser).into(),
                _ => Tri::Yes,
            })
        })
        .unwrap_or_else(|never| match never {})
        .is_yes(),
    }
}
