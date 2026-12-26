//! Object-fact reader traits (`ObjectFacts`, `TryObjectFacts`) and small adapters.

use std::borrow::Cow;
use std::convert::Infallible;

use super::{Attacked, Tri};
use crate::{ObjectId, PlayerId, Zone};
use mtg_contracts::kir::{
    AbilityTest, Amount, CounterKind, HistoryQuery, MarkIs, MarkName, PickedValue, Ref, Relation,
    SetExpr, SharedCharacteristic,
};
use mtg_contracts::{Characteristics, KeywordAbility, Quantity};

/// The facts one object exposes to the predicates below. `None` and
/// [`Tri::Unknown`] mean the reader does not know the fact.
pub trait ObjectFacts {
    /// Told each time a fact below is asked that this reader never has.
    fn unsupplied(&self) {}
    fn zone(&self) -> Zone {
        Zone::Battlefield
    }
    fn owner(&self) -> Option<PlayerId> {
        None
    }
    /// CR 903.3: the player whose deck designated this card as its commander.
    /// `None` means unknown; `Some(None)` means not a commander.
    fn commander_owner(&self) -> Option<Option<PlayerId>> {
        self.unsupplied();
        None
    }
    fn controller(&self) -> PlayerId {
        PlayerId(0)
    }
    fn phased_out(&self) -> bool {
        false
    }
    /// CR 701.37b, 709.5c, 717.2d: whether it is that.
    fn marked(&self, _name: MarkName, _is: Option<&MarkIs>) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    fn face_down(&self) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    fn dealt_damage(&self) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    fn tapped(&self) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    fn is_token(&self) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// Card types of the object's copiable values (CR 707.2).
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        self.unsupplied();
        None
    }
    /// Current card types, before color and power effects apply.
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        self.unsupplied();
        None
    }
    /// Current card types and colors.
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        self.unsupplied();
        None
    }
    /// Fully derived characteristics, including power and toughness.
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        self.unsupplied();
        None
    }
    fn has_keyword(&self, _keyword: KeywordAbility) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    fn controller_is_live(&self) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// CR 726.3, 702.131c: whether `player` has it.
    fn player_has(&self, _player: PlayerId, _name: MarkName) -> Tri {
        self.unsupplied();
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
        self.unsupplied();
        None
    }
    /// CR 506.4: a blocker stays a blocking creature after its attacker leaves.
    fn blocking(&self) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// CR 509.1h: an unblocked attacking creature. Only the rules core's
    /// live reader knows it.
    fn unblocked(&self) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// CR 122.1: known battlefield counter balances. None means hidden facts.
    fn counters(&self, _kind: Option<&CounterKind>) -> Option<Quantity> {
        self.unsupplied();
        None
    }
    /// CR 509.1h: a blocked attacking creature.
    fn blocked(&self) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// CR 301.5a, 303.4b: whether something of this subtype is attached.
    /// Only the live battlefield reader knows the attachments.
    fn bears(&self, _attachment: &str) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// CR 701.27h: a double-faced permanent with its back face up.
    fn transformed(&self) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// Whether the card it is, or copies, is printed so; a face-down object
    /// is of no card.
    fn printed_as(&self, _layout: mtg_contracts::FaceLayout) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// CR 208.4b: its characteristics with base power and toughness.
    fn base(&self) -> Option<Cow<'_, Characteristics>> {
        self.unsupplied();
        None
    }
    /// CR 113.1: whether it has such an ability. Only the rules core's live
    /// readers know every ability of an object.
    fn has(&self, _ability: AbilityTest) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// CR 700.9: whether the permanent is modified. Only the rules core's
    /// live reader knows its attachments; views and last-known facts don't.
    fn modified(&self) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// CR 201.2: the object's names; empty when it has none (CR 708.2a).
    /// None means this reader cannot see them.
    /// CR 201.2a, 607.2a: whether it shares a value with what `set` names,
    /// which can be the cards exiled with `source`.
    fn shares(
        &self,
        _what: SharedCharacteristic,
        _set: &SetExpr,
        _source: Option<ObjectId>,
    ) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// CR 400.7, 608.2i: what the record says of this very object, asked by
    /// an ability of `source` that `you` control.
    fn did(
        &self,
        _query: &HistoryQuery,
        _you: PlayerId,
        _source: Option<ObjectId>,
    ) -> Option<Quantity> {
        self.unsupplied();
        None
    }
    fn names(&self) -> Option<Vec<&str>> {
        self.unsupplied();
        None
    }
    /// CR 202.3e: the mana value from the copiable values; None when
    /// hidden. Each X is 0 here; a reader that sees a spell on the stack
    /// counts its announced X.
    fn mana_value(&self) -> Option<Quantity> {
        self.copiable().map(|c| c.printed_mana_value())
    }
    /// CR 607.2d, 608.2c-d: the value the answer `of` names (`None` =
    /// unknown, `Some(None)` = nothing was chosen).
    fn answer(&self, _of: &Ref) -> Option<Option<PickedValue>> {
        self.unsupplied();
        None
    }
    /// CR 201.5, 301.5, 303.4, 400.7: whether this object is `reference`.
    fn matches_identity(&self, _reference: &Ref) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// CR 301.5, 303.4: whether it's attached to a permanent that is `to`.
    fn on_a(&self, _view: super::PlayerView, _to: &mtg_contracts::kir::Pred) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
    /// Whether this object stands so to `other`.
    fn related(&self, _how: Relation, _other: &Ref) -> Tri {
        self.unsupplied();
        Tri::Unknown
    }
}

/// Fallible overlay over [`ObjectFacts`] for core readers that propagate
/// invariant errors (`RulesTxn` reads and relative stat bounds). Infallible
/// readers enter through [`InfallibleFacts`].
pub(crate) trait TryObjectFacts {
    type Error;
    type Facts: ObjectFacts + ?Sized;

    fn facts(&self) -> &Self::Facts;
    fn try_structural(&self) -> Result<Option<Cow<'_, Characteristics>>, Self::Error> {
        Ok(self.facts().structural())
    }
    fn try_names(&self) -> Result<Option<Vec<&str>>, Self::Error> {
        Ok(self.facts().names())
    }
    fn try_marked(&self, name: MarkName, is: Option<&MarkIs>) -> Result<Tri, Self::Error> {
        Ok(self.facts().marked(name, is))
    }
    fn try_modified(&self) -> Result<Tri, Self::Error> {
        Ok(self.facts().modified())
    }
    fn try_has(&self, ability: AbilityTest) -> Result<Tri, Self::Error> {
        Ok(self.facts().has(ability))
    }
    fn try_bears(&self, attachment: &str) -> Result<Tri, Self::Error> {
        Ok(self.facts().bears(attachment))
    }
    fn try_base(&self) -> Result<Option<Cow<'_, Characteristics>>, Self::Error> {
        Ok(self.facts().base())
    }
    fn try_mana_value(&self) -> Result<Option<Quantity>, Self::Error> {
        Ok(self.facts().mana_value())
    }
    /// CR 608.2h: what the turn's history says of this very object. By default
    /// whoever asks answers it first.
    fn try_history(&self, _query: &HistoryQuery) -> Result<Option<Quantity>, Self::Error> {
        self.facts().unsupplied();
        Ok(None)
    }
    fn try_stat_bound(&self, value: &Amount) -> Result<Option<Quantity>, Self::Error> {
        Ok(value.as_fixed().cloned())
    }
}

pub(super) struct InfallibleFacts<'a, T: ObjectFacts + ?Sized>(pub(super) &'a T);

impl<T: ObjectFacts + ?Sized> TryObjectFacts for InfallibleFacts<'_, T> {
    type Error = Infallible;
    type Facts = T;

    fn facts(&self) -> &T {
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
pub(super) fn present(object: &impl ObjectFacts) -> bool {
    object.zone() == Zone::Battlefield && !object.phased_out()
}

pub(super) fn known(
    characteristics: Option<Cow<'_, Characteristics>>,
    test: impl FnOnce(&Characteristics) -> bool,
) -> Tri {
    characteristics.map_or(Tri::Unknown, |c| test(&c).into())
}
