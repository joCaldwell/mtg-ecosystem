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
    Amount, Atom, AttackDefenderTest, AttackPlayerTest, ChosenValue, Cmp, CounterKind,
    CreatureType, ObjectDesignation, PlayerExpr, Pred, Ref, ZoneExpr,
};
use mtg_contracts::{
    CardKind, Characteristics, Color, CreaturePowerFilter, KeywordAbility, PermanentFilter,
    Quantity, TargetDomain,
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
    fn zone(&self) -> Zone {
        Zone::Battlefield
    }
    fn owner(&self) -> Option<PlayerId> {
        None
    }
    /// CR 903.3: the player whose deck designated this card as its commander.
    /// `None` means unknown; `Some(None)` means not a commander.
    fn commander_owner(&self) -> Option<Option<PlayerId>> {
        None
    }
    fn controller(&self) -> PlayerId {
        PlayerId(0)
    }
    fn phased_out(&self) -> bool {
        false
    }
    fn level_matches(&self, _cmp: Cmp, _level: u8) -> Tri {
        Tri::Unknown
    }
    fn designated(&self, _designation: ObjectDesignation) -> Tri {
        Tri::Unknown
    }
    fn face_down(&self) -> Tri {
        Tri::Unknown
    }
    fn tapped(&self) -> Tri {
        Tri::Unknown
    }
    fn is_token(&self) -> Tri {
        Tri::Unknown
    }
    /// Card types of the object's copiable values (CR 707.2).
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        None
    }
    /// Current card types, before color and power effects apply.
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        None
    }
    /// Current card types and colors.
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        None
    }
    /// Fully derived characteristics, including power and toughness.
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        None
    }
    fn has_keyword(&self, _keyword: KeywordAbility) -> Tri {
        Tri::Unknown
    }
    fn controller_is_live(&self) -> Tri {
        Tri::Unknown
    }
    /// CR 102.2–102.3, 800.4a: whether `player` is still in the game.
    fn player_is_live(&self, player: PlayerId) -> Tri {
        if player == self.controller() {
            self.controller_is_live()
        } else {
            Tri::Unknown
        }
    }
    /// CR 506.4: whom the object attacks; `Some(None)` when it is not
    /// attacking, `None` when the reader does not know.
    fn attacked(&self) -> Option<Option<Attacked>> {
        None
    }
    /// CR 506.4: a blocker stays a blocking creature after its attacker leaves.
    fn blocking(&self) -> Tri {
        Tri::Unknown
    }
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
    fn names(&self) -> Option<Vec<&str>> {
        None
    }
    /// CR 202.3e: the mana value from the copiable values; None when
    /// hidden. Each X is 0 here; a reader that sees a spell on the stack
    /// counts its announced X.
    fn mana_value(&self) -> Option<Quantity> {
        self.copiable().map(|c| c.printed_mana_value())
    }
    /// CR 607.2d: the source's linked color choice (`None` = unknown,
    /// `Some(None)` = source chose no color).
    fn source_chosen_color(&self) -> Option<Option<Color>> {
        None
    }
    /// CR 607.2d: the source's linked creature-type choice (`None` = unknown,
    /// `Some(None)` = source chose no creature type).
    fn source_chosen_creature_type(&self) -> Option<Option<CreatureType>> {
        None
    }
    /// CR 201.5, 301.5, 303.4, 400.7: whether this object is `reference`.
    fn matches_identity(&self, _reference: &Ref) -> Tri {
        Tri::Unknown
    }
    /// CR 301.5, 303.4b: whether this object is attached to `host`.
    fn attached_to_ref(&self, _host: &Ref) -> Tri {
        Tri::Unknown
    }
}

/// Fallible overlay over [`ObjectFacts`] for core readers that propagate
/// invariant errors (`RulesTxn` reads and relative stat bounds). Infallible
/// readers enter through [`InfallibleFacts`].
pub(crate) trait TryObjectFacts {
    type Error;
    type Facts: ObjectFacts + ?Sized;

    fn base(&self) -> &Self::Facts;
    fn try_structural(&self) -> Result<Option<Cow<'_, Characteristics>>, Self::Error> {
        Ok(self.base().structural())
    }
    fn try_names(&self) -> Result<Option<Vec<&str>>, Self::Error> {
        Ok(self.base().names())
    }
    fn try_designated(&self, designation: ObjectDesignation) -> Result<Tri, Self::Error> {
        Ok(self.base().designated(designation))
    }
    fn try_modified(&self) -> Result<Tri, Self::Error> {
        Ok(self.base().modified())
    }
    fn try_equipped(&self) -> Result<Tri, Self::Error> {
        Ok(self.base().equipped())
    }
    fn try_mana_value(&self) -> Result<Option<Quantity>, Self::Error> {
        Ok(self.base().mana_value())
    }
    fn try_stat_bound(&self, value: &Amount) -> Result<Option<Quantity>, Self::Error> {
        Ok(value.as_fixed().cloned())
    }
}

struct InfallibleFacts<'a, T: ObjectFacts + ?Sized>(&'a T);

impl<T: ObjectFacts + ?Sized> TryObjectFacts for InfallibleFacts<'_, T> {
    type Error = Infallible;
    type Facts = T;

    fn base(&self) -> &T {
        self.0
    }
}

/// Characteristic-only facts (for token replacement recipes and similar
/// characteristic checks that have no game object yet).
pub(crate) struct CharacteristicsFacts<'a>(pub &'a Characteristics);

impl ObjectFacts for CharacteristicsFacts<'_> {
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(self.0))
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(self.0))
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(self.0))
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
        | Atom::NotBasic => known(object.try_structural()?, |c| {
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

/// A visible object alone. Facts that need the surrounding view are unknown;
/// use [`in_view`] to supply them.
impl ObjectFacts for VisibleObject {
    fn counters(&self, kind: Option<&CounterKind>) -> Option<Quantity> {
        (self.zone == Zone::Battlefield).then(|| match kind {
            Some(kind) => self.counter_count(kind),
            None => {
                let mut total = self.plus_one_counters.clone();
                total.add(&self.loyalty_counters);
                for stack in &self.counters {
                    total.add(&stack.count);
                }
                total
            }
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
    fn level_matches(&self, cmp: Cmp, level: u8) -> Tri {
        self.designations.level_matches(cmp, level).into()
    }
    fn designated(&self, designation: ObjectDesignation) -> Tri {
        self.designations.has(designation).into()
    }
    fn face_down(&self) -> Tri {
        self.face_down.into()
    }
    fn tapped(&self) -> Tri {
        self.tapped.into()
    }
    fn is_token(&self) -> Tri {
        self.token.is_some().into()
    }
    fn names(&self) -> Option<Vec<&str>> {
        self.names
            .as_ref()
            .map(|names| names.iter().map(String::as_str).collect())
    }
    // A permitted view publishes a derived record. The copiable facts queried
    // from it are the mana value and the types of cards off the battlefield.
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics
            .as_ref()
            .map(|c| Cow::Owned(c.to_characteristics()))
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics
            .as_ref()
            .map(|c| Cow::Owned(c.to_characteristics()))
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics
            .as_ref()
            .map(|c| Cow::Owned(c.to_characteristics()))
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        self.characteristics
            .as_ref()
            .map(|c| Cow::Owned(c.to_characteristics()))
    }
    // Publication lists all keywords on phased-in creatures and the three
    // protection/targetability keywords on other visible permanents.
    fn has_keyword(&self, keyword: KeywordAbility) -> Tri {
        let wire = mtg_view::keyword_wire(keyword);
        if self.keywords.contains(&wire) {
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
    fn level_matches(&self, cmp: Cmp, level: u8) -> Tri {
        self.object.level_matches(cmp, level)
    }
    fn designated(&self, designation: ObjectDesignation) -> Tri {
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
    fn tapped(&self) -> Tri {
        self.tapped.into()
    }
    fn face_down(&self) -> Tri {
        self.object.face_down.into()
    }
    fn is_token(&self) -> Tri {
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
        self.player_is_live(self.object.controller)
    }
    fn player_is_live(&self, player: PlayerId) -> Tri {
        self.view
            .players
            .iter()
            .find(|row| row.player == player)
            .map_or(Tri::Unknown, |row| {
                (row.status == PlayerStatus::Live).into()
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

/// CR 113.7a, 113.10a: the quoted ability `grant` names in the face
/// `definition` it reads: a static's change, or the change of a resolving
/// grant step (`Definition::grant_steps`). It is read from the grant
/// itself, so it exists after the grantor, effect or recipient is gone.
pub fn granted_ability<'a, O, E>(
    definition: &'a mtg_contracts::Definition,
    grant: &mtg_view::GrantedAbilityId<O, E>,
) -> Result<&'a mtg_contracts::kir::GrantedAbility, String> {
    let change = match *grant {
        mtg_view::GrantedAbilityId::Static {
            static_ability,
            change,
            ..
        } => match &definition
            .static_abilities
            .get(static_ability as usize)
            .ok_or("missing granting static")?
            .effect
        {
            mtg_contracts::kir::StaticEffect::Continuous { changes, .. } => {
                changes.get(change as usize)
            }
            _ => None,
        },
        mtg_view::GrantedAbilityId::Effect { step, change, .. } => {
            match definition.grant_steps().get(step as usize) {
                Some((_, mtg_contracts::kir::Verb::Continuous { changes, .. })) => {
                    changes.get(change as usize)
                }
                _ => return Err("missing resolving grant step".into()),
            }
        }
    };
    match change {
        Some(mtg_contracts::kir::Change::GrantAbility { ability }) => Ok(ability),
        _ => Err("grant names no granted ability".into()),
    }
}
