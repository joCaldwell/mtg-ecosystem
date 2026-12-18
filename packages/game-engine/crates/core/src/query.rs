//! Shared object predicates for the rules core and for policies that read a
//! permitted view. The core evaluates permanent filters, board-wide sets,
//! chosen-cost predicates and stack-spell filters here, so a policy asking the same
//! question cannot diverge. `matches_target_domain` states the inhabitants the
//! core's own target legality selects; the core does not yet call it.
//!
//! Pinned CR 109.5, 110.5, 205.2b, 400.7, 506.4, 601.2c, 608.2b and 702.26b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! A predicate reads facts only through [`ObjectFacts`]. The core implements
//! it privately over derived state; this module implements it over the public
//! [`VisibleObject`] and [`PermittedView`]. A fact the viewer was not shown
//! yields [`Tri::Unknown`], never a guess, and nothing here reaches rules
//! state. Target legality additionally needs hexproof, shroud, protection, a
//! required filter and per-ability restrictions, which stay with the core.
pub(crate) mod production;

use crate::{PermittedView, PlayerId, PlayerStatus, VisibleObject, Zone};
use mtg_contracts::kir::{
    Amount, Atom, AttackDefenderTest, AttackPlayerTest, Cmp, CounterKind, PlayerExpr, Pred, Ref,
    ZoneExpr,
};
use mtg_contracts::{
    CardKind, Characteristics, CreaturePowerFilter, KeywordAbility, PermanentFilter, Quantity,
    TargetDomain,
};
use std::borrow::Cow;
use std::convert::Infallible;

/// Three-valued answer: `Unknown` when a needed fact is hidden from the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tri {
    Yes,
    No,
    Unknown,
}

impl Tri {
    pub fn is_yes(self) -> bool {
        self == Self::Yes
    }
    /// Kleene conjunction: a definite `No` decides it.
    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::No, _) | (_, Self::No) => Self::No,
            (Self::Yes, Self::Yes) => Self::Yes,
            _ => Self::Unknown,
        }
    }
    pub fn negate(self) -> Self {
        match self {
            Self::Yes => Self::No,
            Self::No => Self::Yes,
            Self::Unknown => Self::Unknown,
        }
    }
}

impl From<bool> for Tri {
    fn from(value: bool) -> Self {
        if value { Self::Yes } else { Self::No }
    }
}

/// CR 506.2, 508.1b, 508.4: whom an attacking creature attacks, from its
/// combat record (declared or put onto the battlefield attacking).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attacked {
    Player(PlayerId),
    Planeswalker(PlayerId),
    /// CR 506.4c: its planeswalker left combat; it attacks no one.
    Nothing,
}

impl Attacked {
    /// CR 506.4c, 508.1b: attacking a planeswalker does not attack its
    /// controller. Only the branch for the actual destination can match.
    pub fn passes(self, test: &AttackDefenderTest, you: PlayerId) -> bool {
        match self {
            Self::Player(player) => matches!(&test.player, Some(AttackPlayerTest::Player { who })
                if player_in(who, Some(player), you.into())),
            Self::Planeswalker(controller) => test
                .planeswalker_controller
                .as_ref()
                .is_some_and(|who| player_in(who, Some(controller), you.into())),
            Self::Nothing => false,
        }
    }
}

/// CR 506.4: `Atom::Attacking` over a reader's combat record: `None` when the
/// reader does not know it, `Some(None)` when the object is not attacking.
pub fn attacking_matches(
    attacked: Option<Option<Attacked>>,
    defender: Option<&AttackDefenderTest>,
    you: PlayerId,
) -> Tri {
    attacked.map_or(Tri::Unknown, |attacked| {
        attacked
            .is_some_and(|attacked| defender.is_none_or(|test| attacked.passes(test, you)))
            .into()
    })
}

/// CR 109.5, 303.4m: player facts available to an object or event test.
#[derive(Clone, Copy)]
pub struct PlayerView {
    pub(crate) you: PlayerId,
    pub(crate) enchanted_player: Option<PlayerId>,
}

impl From<PlayerId> for PlayerView {
    fn from(you: PlayerId) -> Self {
        Self {
            you,
            enchanted_player: None,
        }
    }
}

/// CR 109.5, 102.3, 800.4j: whether `player` is in a player expression
/// read without an invocation. Each player also matches a turn without an
/// active player; "you" and "an opponent" need that player.
/// [`AttackDefenderTest::filter_readable`] admits exactly these forms.
pub(crate) fn player_in(expr: &PlayerExpr, player: Option<PlayerId>, view: PlayerView) -> bool {
    let you = view.you;
    match expr {
        PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        } => player.is_some() && player == view.enchanted_player,
        PlayerExpr::EachPlayer => true,
        expr if expr.is_opponents_of_you() => player.is_some_and(|p| p != you),
        PlayerExpr::Is {
            who: Ref::Controller { .. },
        } => player == Some(you),
        _ => false,
    }
}

/// The facts one object exposes to the predicates below. `None` and
/// [`Tri::Unknown`] mean the reader does not know the fact.
pub trait ObjectFacts {
    fn zone(&self) -> Zone;
    fn owner(&self) -> Option<PlayerId>;
    /// CR 903.3: whether the card was designated for this player's deck.
    fn commander_for(&self, _player: Option<PlayerId>) -> Tri {
        Tri::Unknown
    }
    fn controller(&self) -> PlayerId;
    fn phased_out(&self) -> bool;
    fn level_matches(&self, cmp: mtg_contracts::kir::Cmp, level: u8) -> bool;
    fn designated(&self, designation: mtg_contracts::kir::ObjectDesignation) -> Tri;
    fn tapped(&self) -> bool;
    fn is_token(&self) -> bool;
    /// Card types of the object's copiable values (CR 707.2).
    fn copiable(&self) -> Option<Cow<'_, Characteristics>>;
    /// Current card types, before color and power effects apply.
    fn structural(&self) -> Option<Cow<'_, Characteristics>>;
    /// Current card types and colors.
    fn current(&self) -> Option<Cow<'_, Characteristics>>;
    /// Fully derived characteristics, including power and toughness.
    fn derived(&self) -> Option<Cow<'_, Characteristics>>;
    fn has_keyword(&self, keyword: KeywordAbility) -> Tri;
    fn controller_is_live(&self) -> Tri;
    /// CR 506.4: whom the object attacks; `Some(None)` when it is not
    /// attacking, `None` when the reader does not know.
    fn attacked(&self) -> Option<Option<Attacked>>;
    /// CR 506.4: a blocker stays a blocking creature after its attacker leaves.
    fn blocking(&self) -> Tri;
    /// CR 509.1h: an unblocked attacking creature. Only the rules core's
    /// live reader knows it.
    fn unblocked(&self) -> Tri {
        Tri::Unknown
    }
    /// CR 122.1: known battlefield counter balances. None means hidden facts.
    fn counters(&self, _kind: Option<&CounterKind>) -> Option<Quantity> {
        None
    }
    /// CR 301.5a: only the live battlefield reader knows the attachments.
    fn equipped(&self) -> Tri {
        Tri::Unknown
    }
    /// CR 700.9: whether the permanent is modified. Only the rules core's
    /// live reader knows its attachments; views and last-known facts don't.
    fn modified(&self) -> Tri {
        Tri::Unknown
    }
    /// CR 201.2: the object's names; empty when it has none (CR 708.2a).
    /// None means this reader cannot see them.
    fn names(&self) -> Option<Vec<&str>>;
    /// CR 202.3e: the mana value from the copiable values; None when
    /// hidden. Each X is 0 here; a reader that sees a spell on the stack
    /// counts its announced X.
    fn mana_value(&self) -> Option<Quantity> {
        self.copiable().map(|c| c.printed_mana_value())
    }
}

pub(crate) fn counter_balance<'a>(
    kind: Option<&CounterKind>,
    plus_one: &'a Quantity,
    loyalty: &'a Quantity,
    other: impl IntoIterator<Item = (&'a CounterKind, &'a Quantity)>,
) -> Quantity {
    match kind {
        Some(CounterKind::PlusOnePlusOne) => plus_one.clone(),
        Some(CounterKind::Loyalty) => loyalty.clone(),
        Some(kind) => other
            .into_iter()
            .find(|(found, _)| *found == kind)
            .map_or_else(Quantity::zero, |(_, count)| count.clone()),
        None => {
            let mut total = plus_one.clone();
            total.add(loyalty);
            for (_, count) in other {
                total.add(count);
            }
            total
        }
    }
}

/// CR 110.1/702.26b: on the battlefield and phased in.
fn present(object: &impl ObjectFacts) -> bool {
    object.zone() == Zone::Battlefield && !object.phased_out()
}

fn known(
    characteristics: Option<Cow<'_, Characteristics>>,
    test: impl FnOnce(&Characteristics) -> bool,
) -> Tri {
    characteristics.map_or(Tri::Unknown, |c| test(&c).into())
}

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
        || (filter.tapped && !object.tapped())
    {
        return Ok(Tri::No);
    }
    let mut typed = known(object.current(), |c| {
        !matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            && (filter.types.is_empty() || filter.types.iter().any(|kind| c.has_type(*kind)))
            && !filter.non_types.iter().any(|kind| c.has_type(*kind))
            && !c
                .colors
                .iter()
                .any(|color| filter.non_colors.contains(color))
    });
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

/// The players a kernel predicate may name without reading an invocation.
fn controlled_by(object: &impl ObjectFacts, view: PlayerView, player: &PlayerExpr) -> Tri {
    let you = view.you;
    match player {
        PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        } => view
            .enchanted_player
            .map_or(Tri::Unknown, |p| (object.controller() == p).into()),
        PlayerExpr::Is {
            who: Ref::Controller { .. },
        } => (object.controller() == you).into(),
        // CR 102.2-102.3, 800.4a: an opponent who has left controls nothing.
        player if player.is_opponents_of_you() => {
            Tri::from(object.controller() != you).and(object.controller_is_live())
        }
        PlayerExpr::EachPlayer => object.controller_is_live(),
        _ => Tri::Unknown,
    }
}

pub(crate) fn compare(actual: Option<&Quantity>, cmp: Cmp, value: &Amount) -> bool {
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

/// One conjunct of a kernel predicate. Card types and supertypes are the
/// object's current structural ones (CR 205, 613.1d), colors its current
/// colors (CR 613.1e), power, toughness and keywords fully derived
/// (CR 613.1f, 613.4). An operand this reader cannot evaluate is `Unknown`.
pub fn matches_atom(object: &impl ObjectFacts, view: PlayerView, atom: &Atom) -> Tri {
    let you = view.you;
    match atom {
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::AnyType { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic => known(object.structural(), |c| {
            atom.matches_characteristics(c).unwrap()
        }),
        // CR 202.1, 613.2a: the mana cost is a copiable value.
        Atom::ManaCostX {} => known(object.copiable(), |c| {
            atom.matches_characteristics(c).unwrap()
        }),
        Atom::Subtype { .. } | Atom::NotSubtype { .. } => known(object.derived(), |c| {
            atom.matches_characteristics(c).unwrap()
        }),
        Atom::Color { .. } | Atom::NotColor { .. } => known(object.current(), |c| {
            atom.matches_characteristics(c).unwrap()
        }),
        // CR 201.2, 708.2a: one of the object's names is (or none is) the
        // printed name; an object with no name is named nothing.
        Atom::Named { name } => object
            .names()
            .map_or(Tri::Unknown, |names| names.contains(&name.as_str()).into()),
        Atom::NotNamed { name } => object.names().map_or(Tri::Unknown, |names| {
            (!names.contains(&name.as_str())).into()
        }),
        Atom::ControlledBy { player } => controlled_by(object, view, player),
        Atom::CommanderOf { player } if player.is_you() => object.commander_for(Some(you)),
        Atom::CommanderOf {
            player: PlayerExpr::EachPlayer,
        } => object.commander_for(None),
        Atom::CommanderOf { .. } => Tri::Unknown,
        // CR 608.2h: the candidate alone cannot supply a comparison set.
        Atom::SharesValue { .. } => Tri::Unknown,
        Atom::OwnedBy { player } => match (object.owner(), player) {
            (
                Some(owner),
                PlayerExpr::Is {
                    who: Ref::Controller { .. },
                },
            ) => (owner == you).into(),
            (Some(owner), player) if player.is_opponents_of_you() => (owner != you).into(),
            _ => Tri::Unknown,
        },
        Atom::ClassLevel { cmp, level } => object.level_matches(*cmp, *level).into(),
        Atom::Designated { designation } => object.designated(*designation),
        Atom::Tapped => object.tapped().into(),
        Atom::Untapped => (!object.tapped()).into(),
        Atom::Attacking { defender } => {
            attacking_matches(object.attacked(), defender.as_ref(), you)
        }
        Atom::Unblocked => object.unblocked(),
        Atom::Blocking => object.blocking(),
        Atom::Token => object.is_token().into(),
        Atom::NotToken => (!object.is_token()).into(),
        Atom::Keyword { keyword } => object.has_keyword(*keyword),
        Atom::NotKeyword { keyword } => object.has_keyword(*keyword).negate(),
        // CR 208.1: only a creature has power and toughness.
        Atom::Power { cmp, value } => known(object.derived(), |c| {
            c.has_type(CardKind::Creature) && compare(c.power.as_ref(), *cmp, value)
        }),
        Atom::Toughness { cmp, value } => known(object.derived(), |c| {
            c.has_type(CardKind::Creature) && compare(c.toughness.as_ref(), *cmp, value)
        }),
        Atom::ManaValue { cmp, value } => object
            .mana_value()
            .map_or(Tri::Unknown, |v| compare(Some(&v), *cmp, value).into()),
        Atom::Counters {
            counter,
            cmp,
            value,
        } => object
            .counters(counter.as_ref())
            .map_or(Tri::Unknown, |actual| {
                compare_quantities(&actual, *cmp, value).into()
            }),
        Atom::Modified => object.modified(),
        Atom::Equipped => object.equipped(),
        // Identity against an invocation's reference, and the host an
        // attachment names, are the caller's facts.
        Atom::Is { .. }
        | Atom::IsNot { .. }
        | Atom::AttachedTo { .. }
        | Atom::SourceChosenColor {}
        | Atom::SourceChosenCreatureType {}
        | Atom::ChosenValue { .. }
        | Atom::History { .. } => Tri::Unknown,
        Atom::AnyOf { alternatives } => match_alternatives(alternatives, &|atom| {
            Ok::<_, Infallible>(matches_atom(object, view, atom))
        })
        .unwrap_or_else(|never| match never {}),
    }
}

/// CR 608.2h: whether an object satisfies every conjunct of a kernel
/// predicate, relative to `you`. Zone membership is the caller's question.
pub fn matches_pred(object: &impl ObjectFacts, you: PlayerId, pred: &Pred) -> Tri {
    match_pred(pred, &|atom| {
        Ok::<_, Infallible>(matches_atom(object, you.into(), atom))
    })
    .unwrap_or_else(|never| match never {})
}

fn match_pred<E>(pred: &Pred, leaf: &impl Fn(&Atom) -> Result<Tri, E>) -> Result<Tri, E> {
    pred.0.iter().try_fold(Tri::Yes, |all, atom| {
        let matched = match atom {
            Atom::AnyOf { alternatives } => match_alternatives(alternatives, leaf)?,
            _ => leaf(atom)?,
        };
        Ok(all.and(matched))
    })
}

fn match_alternatives<E>(
    alternatives: &[Pred],
    leaf: &impl Fn(&Atom) -> Result<Tri, E>,
) -> Result<Tri, E> {
    alternatives.iter().try_fold(Tri::No, |found, pred| {
        Ok(match (found, match_pred(pred, leaf)?) {
            (Tri::Yes, _) | (_, Tri::Yes) => Tri::Yes,
            (Tri::No, Tri::No) => Tri::No,
            _ => Tri::Unknown,
        })
    })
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
                object.commander_for(Some(you))
            }
        }
        ZoneExpr::Battlefield => matches_battlefield_pred(object, you, pred),
        ZoneExpr::Graveyard { of } if of.is_you() => {
            if object.zone() == (Zone::Graveyard { owner: you }) && !object.is_token() {
                matches_pred(object, you, pred)
            } else {
                Tri::No
            }
        }
        ZoneExpr::Exile => {
            if object.zone() == Zone::Exile && !object.is_token() {
                matches_pred(object, you, pred)
            } else {
                Tri::No
            }
        }
        ZoneExpr::Graveyards => {
            if matches!(object.zone(), Zone::Graveyard { .. }) && !object.is_token() {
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
        if object.zone() != (Zone::Graveyard { owner: you }) || object.is_token() {
            return Tri::No;
        }
        object
            .owner()
            .map_or(Tri::Unknown, |owner| (owner == you).into())
    };
    match domain {
        TargetDomain::GraveyardCard { opponents_only } => match object.zone() {
            Zone::Graveyard { owner }
                if !object.is_token() && (!*opponents_only || owner != you) =>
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
            if matches!(object.zone(), Zone::Graveyard { .. }) && !object.is_token() {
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
    predicate.0.iter().all(|atom| match atom {
        Atom::ControlledBy { player } => player.is_you() && controller == chooser,
        Atom::AnyOf { alternatives } => alternatives.iter().any(|alternative| {
            stack_object_matches_predicate(spell, controller, chooser, alternative)
        }),
        Atom::ManaValue { cmp, value } => {
            spell.is_none_or(|(_, mana_value)| compare(Some(mana_value), *cmp, value))
        }
        _ => spell.is_none_or(|(spell, _)| atom.matches_characteristics(spell).unwrap_or(false)),
    })
}

/// A visible object alone. Facts that need the surrounding view are unknown;
/// use [`in_view`] to supply them.
impl ObjectFacts for VisibleObject {
    fn counters(&self, kind: Option<&CounterKind>) -> Option<Quantity> {
        (self.zone == Zone::Battlefield).then(|| {
            counter_balance(
                kind,
                &self.plus_one_counters,
                &self.loyalty_counters,
                self.counters
                    .iter()
                    .map(|stack| (&stack.kind, &stack.count)),
            )
        })
    }

    fn zone(&self) -> Zone {
        self.zone
    }
    fn owner(&self) -> Option<PlayerId> {
        Some(self.owner)
    }
    fn controller(&self) -> PlayerId {
        self.controller
    }
    fn phased_out(&self) -> bool {
        self.phased_out
    }
    fn level_matches(&self, cmp: mtg_contracts::kir::Cmp, level: u8) -> bool {
        self.designations.level_matches(cmp, level)
    }
    fn designated(&self, designation: mtg_contracts::kir::ObjectDesignation) -> Tri {
        self.designations.has(designation).into()
    }
    fn tapped(&self) -> bool {
        self.tapped
    }
    fn is_token(&self) -> bool {
        self.token.is_some()
    }
    fn names(&self) -> Option<Vec<&str>> {
        self.names
            .as_ref()
            .map(|names| names.iter().map(String::as_str).collect())
    }
    // A permitted view publishes a derived record. The copiable facts queried
    // from it are the mana value and the types of cards off the battlefield.
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics.as_ref().map(Cow::Borrowed)
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics.as_ref().map(Cow::Borrowed)
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics.as_ref().map(Cow::Borrowed)
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics.as_ref().map(Cow::Borrowed)
    }
    // Publication lists all keywords on phased-in creatures and the three
    // protection/targetability keywords on other visible permanents.
    fn has_keyword(&self, keyword: KeywordAbility) -> Tri {
        if self.keywords.contains(&keyword) {
            return Tri::Yes;
        }
        let published = present(self)
            && self.characteristics.as_ref().is_some_and(|c| {
                c.has_type(CardKind::Creature)
                    || matches!(
                        keyword,
                        KeywordAbility::Hexproof
                            | KeywordAbility::Indestructible
                            | KeywordAbility::Shroud
                    )
            });
        if published { Tri::No } else { Tri::Unknown }
    }
    fn controller_is_live(&self) -> Tri {
        Tri::Unknown
    }
    fn attacked(&self) -> Option<Option<Attacked>> {
        None
    }
    fn blocking(&self) -> Tri {
        Tri::Unknown
    }
}

/// A visible object together with the public facts of its permitted view.
pub struct InView<'a> {
    view: &'a PermittedView,
    object: &'a VisibleObject,
    tapped: bool,
}

pub fn in_view<'a>(view: &'a PermittedView, object: &'a VisibleObject) -> InView<'a> {
    InView {
        view,
        object,
        tapped: object.tapped,
    }
}

impl InView<'_> {
    /// Evaluate a predicate after a simulated tap in a payment plan.
    pub fn after_tap(mut self) -> Self {
        self.tapped = true;
        self
    }
}

impl ObjectFacts for InView<'_> {
    fn level_matches(&self, cmp: mtg_contracts::kir::Cmp, level: u8) -> bool {
        self.object.level_matches(cmp, level)
    }
    fn designated(&self, designation: mtg_contracts::kir::ObjectDesignation) -> Tri {
        self.object.designated(designation)
    }
    fn counters(&self, kind: Option<&CounterKind>) -> Option<Quantity> {
        self.object.counters(kind)
    }

    fn zone(&self) -> Zone {
        self.object.zone()
    }
    fn owner(&self) -> Option<PlayerId> {
        self.object.owner()
    }
    fn controller(&self) -> PlayerId {
        self.object.controller
    }
    fn phased_out(&self) -> bool {
        self.object.phased_out
    }
    fn tapped(&self) -> bool {
        self.tapped
    }
    fn is_token(&self) -> bool {
        self.object.is_token()
    }
    fn names(&self) -> Option<Vec<&str>> {
        self.object.names()
    }
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        self.object.copiable()
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        self.object.structural()
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        self.object.current()
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        self.object.derived()
    }
    fn has_keyword(&self, keyword: KeywordAbility) -> Tri {
        self.object.has_keyword(keyword)
    }
    fn controller_is_live(&self) -> Tri {
        self.view
            .players
            .iter()
            .find(|player| player.player == self.object.controller)
            .map_or(Tri::Unknown, |player| {
                (player.status == PlayerStatus::Live).into()
            })
    }
    fn attacked(&self) -> Option<Option<Attacked>> {
        Some(
            self.view
                .combat
                .iter()
                .find(|attack| attack.attacker == self.object.handle)
                .map(|attack| match attack {
                    attack if attack.defender_removed => Attacked::Nothing,
                    attack if attack.planeswalker.is_some() => {
                        Attacked::Planeswalker(attack.defender)
                    }
                    attack => Attacked::Player(attack.defender),
                }),
        )
    }
    // Attacker links prove their blockers. A blocker whose attacker has left
    // combat is still blocking, and the view does not show that.
    fn blocking(&self) -> Tri {
        if self
            .view
            .combat
            .iter()
            .any(|attack| attack.blockers.contains(&self.object.handle))
        {
            Tri::Yes
        } else {
            Tri::Unknown
        }
    }
}
