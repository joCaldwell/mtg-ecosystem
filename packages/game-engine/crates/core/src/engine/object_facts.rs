//! The rules core's private `ObjectFacts` reader over derived state. It is not
//! exported: a policy can obtain these facts only from a permitted view.
use super::*;
use crate::query::{ObjectFacts, Tri};
use std::borrow::Cow;

pub struct DerivedObject<'a> {
    game: &'a RulesTxn,
    object: &'a Object,
    proposed_face: Option<&'a Definition>,
}

impl RulesTxn {
    #[inline]
    pub(crate) fn object_facts<'a>(&'a self, object: &'a Object) -> DerivedObject<'a> {
        object_facts(self, object)
    }

    #[inline]
    pub(super) fn proposed_face_facts<'a>(
        &'a self,
        object: &'a Object,
        face: &'a Definition,
    ) -> DerivedObject<'a> {
        proposed_face_facts(self, object, face)
    }
}

fn object_facts<'a>(txn: &'a RulesTxn, object: &'a Object) -> DerivedObject<'a> {
    DerivedObject {
        game: txn,
        object,
        proposed_face: None,
    }
}
fn proposed_face_facts<'a>(
    txn: &'a RulesTxn,
    object: &'a Object,
    face: &'a Definition,
) -> DerivedObject<'a> {
    DerivedObject {
        game: txn,
        object,
        proposed_face: Some(face),
    }
}

impl DerivedObject<'_> {
    /// CR 611.3a: whether the layer reader reads this object: no proposed
    /// face, and this incarnation is the live one (a departed split spell
    /// keeps its copiable values).
    /// CR 406.3: a card exiled face down has no characteristics; its facts
    /// are unknown, so no filter matches it.
    fn exiled_face_down(&self) -> bool {
        self.proposed_face.is_none() && self.object.exiled_face_down.is_some()
    }

    fn layered(&self) -> bool {
        self.proposed_face.is_none()
            && (self.object.zone == Zone::Battlefield
                || self
                    .game
                    .current(self.object.id)
                    .is_ok_and(|live| live.id == self.object.id && live.zone == self.object.zone))
    }
}

impl ObjectFacts for DerivedObject<'_> {
    /// CR 202.3e: a spell on the stack counts its own announced X.
    fn mana_value(&self) -> Option<Quantity> {
        let c = self.copiable()?;
        Some(self.game.mana_value_of(self.object.id, &c))
    }
    fn counters(&self, kind: Option<&mtg_contracts::kir::CounterKind>) -> Option<Quantity> {
        // CR 122.1, 702.62a: counters on permanents and on exiled cards.
        self.object.holds_counters().then(|| {
            crate::query::counter_balance(
                kind,
                &self.object.plus_one_counters,
                &self.object.loyalty_counters,
                self.object
                    .counters
                    .iter()
                    .map(|stack| (&stack.kind, &stack.count)),
            )
        })
    }

    fn equipped(&self) -> Tri {
        if self.proposed_face.is_some() {
            return Tri::Unknown;
        }
        self.game
            .is_equipped(self.object)
            .map_or(Tri::Unknown, Tri::from)
    }

    fn modified(&self) -> Tri {
        if self.proposed_face.is_some() {
            return Tri::Unknown;
        }
        self.game
            .is_modified(self.object, self.object.controller)
            .map_or(Tri::Unknown, Tri::from)
    }

    fn zone(&self) -> Zone {
        self.object.zone
    }
    fn owner(&self) -> Option<PlayerId> {
        let card = self.game.state.rules.cards.get(&self.object.id.card)?;
        Some(card.owner)
    }
    fn commander_for(&self, player: Option<PlayerId>) -> Tri {
        self.game
            .state
            .rules
            .commanders
            .history(self.object.id.card)
            .is_some_and(|history| player.is_none_or(|player| history.owner == player))
            .into()
    }
    fn controller(&self) -> PlayerId {
        self.object.controller
    }
    fn phased_out(&self) -> bool {
        self.object.phased_out.is_some()
    }
    fn level_matches(&self, cmp: mtg_contracts::kir::Cmp, level: u8) -> bool {
        self.object.designations.level_matches(cmp, level)
    }
    fn designated(&self, designation: mtg_contracts::kir::ObjectDesignation) -> Tri {
        self.game
            .object_designations(self.object)
            .map_or(Tri::Unknown, |d| d.has(designation).into())
    }
    fn tapped(&self) -> bool {
        self.object.tapped
    }
    fn is_token(&self) -> bool {
        self.game
            .state
            .rules
            .tokens
            .contains_key(&self.object.id.card)
    }
    // CR 201.2: a proposed face is the spell's face on the stack.
    fn names(&self) -> Option<Vec<&str>> {
        if let Some(face) = self.proposed_face {
            return Some(Vec::from_iter(
                Some(face.name.as_str()).filter(|name| !name.is_empty()),
            ));
        }
        self.game.object_names(self.object).ok()
    }
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        if let Some(face) = self.proposed_face {
            return Some(Cow::Borrowed(&face.characteristics));
        }
        // COR-20: an object that has left has no copiable values; its facts
        // are unknown (`None`), never its printed face.
        if self.exiled_face_down() {
            return None;
        }
        self.game.copiable_characteristics(self.object).ok()
    }
    // CR 611.3a, 613.1d: layer 4 in every zone (`Scope::zone`).
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        if !self.layered() || self.exiled_face_down() {
            return self.copiable();
        }
        self.game.structural_characteristics(self.object.id).ok()
    }
    // The color layer keeps the structural card types (CR 613.1d-e). A
    // spell's colour can be changed (CR 611.2c), and a static reaches cards
    // in other zones (CR 611.3a).
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        if !self.layered() || self.exiled_face_down() {
            return self.copiable();
        }
        self.game.color_layer(self.object.id).ok()
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        if self.proposed_face.is_some() || self.exiled_face_down() {
            return self.copiable();
        }
        self.game
            .characteristics(self.object.id)
            .ok()
            .map(Cow::Owned)
    }
    fn has_keyword(&self, keyword: KeywordAbility) -> Tri {
        if let Some(face) = self.proposed_face {
            return face.keywords.contains(&keyword).into();
        }
        self.game
            .has_keyword(self.object.id, keyword)
            .map_or(Tri::Unknown, Tri::from)
    }
    fn controller_is_live(&self) -> Tri {
        self.game.is_live(self.object.controller).into()
    }
    fn attacked(&self) -> Option<Option<crate::query::Attacked>> {
        Some(
            self.game
                .state
                .rules
                .combat
                .iter()
                .find(|attack| attack.attacker == self.object.id)
                .map(Attacker::attacked),
        )
    }
    fn unblocked(&self) -> Tri {
        self.game
            .unblocked_attacker(|attacker| attacker == self.object.id)
            .into()
    }
    fn blocking(&self) -> Tri {
        self.game
            .state
            .rules
            .blocking_creatures
            .contains(&self.object.id)
            .into()
    }
}
