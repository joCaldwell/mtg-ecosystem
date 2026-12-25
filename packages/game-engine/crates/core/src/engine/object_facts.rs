//! The rules core's private `ObjectFacts` reader over derived state. It is not
//! exported: a policy can obtain these facts only from a permitted view.
use super::*;
use crate::query::{ObjectFacts, Tri};
use mtg_contracts::kir::Relation;
use std::borrow::Cow;

thread_local! {
    static UNSUPPLIED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// CR 613: a description asked a fact its reader doesn't have. The card check
/// should have refused it; the game goes on, and the answer is no.
pub(in crate::engine) fn unsupplied<T>(answer: T) -> T {
    UNSUPPLIED.with(|count| count.set(count.get() + 1));
    answer
}

/// How often that happened on this thread. Tests and simulated games fail on
/// more than none.
pub fn unsupplied_facts() -> u64 {
    UNSUPPLIED.with(std::cell::Cell::get)
}

pub struct DerivedObject<'a> {
    game: &'a RulesTxn,
    object: &'a Object,
    proposed_face: Option<&'a Definition>,
}

/// CR 609.7a, 608.2h: `ObjectFacts` reader over a frozen [`ObjectBefore`]
/// appearance (damage-time source facts, inspected hidden-zone cards, or
/// last-known zone-change results).
pub(super) struct BeforeFacts<'a> {
    game: &'a RulesTxn,
    fact: &'a ObjectBefore,
    holder: Option<ObjectId>,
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

    #[inline]
    pub(super) fn before_facts<'a>(
        &'a self,
        fact: &'a ObjectBefore,
        holder: Option<ObjectId>,
    ) -> BeforeFacts<'a> {
        before_facts(self, fact, holder)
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
fn before_facts<'a>(
    txn: &'a RulesTxn,
    fact: &'a ObjectBefore,
    holder: Option<ObjectId>,
) -> BeforeFacts<'a> {
    BeforeFacts {
        game: txn,
        fact,
        holder,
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

    /// CR 702.103d: the values of the Aura a proposed spell would be, when it
    /// is read as that one.
    fn as_aura(&self) -> Option<Cow<'_, Characteristics>> {
        let face = self.proposed_face.filter(|_| self.object.bestowed)?;
        (self.game.proposal_types(self.object, &face.characteristics)).ok()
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
    fn did(
        &self,
        query: &mtg_contracts::kir::HistoryQuery,
        you: PlayerId,
        source: Option<ObjectId>,
    ) -> Option<Quantity> {
        let of = (self.object.id, self.object.controller);
        self.game.history_of(of, query, you, source)
    }
    fn unsupplied(&self) {
        unsupplied(());
    }
    /// CR 202.3e: a spell on the stack counts its own announced X.
    fn mana_value(&self) -> Option<Quantity> {
        let c = self.copiable()?;
        Some(self.game.mana_value_of(self.object.id, &c))
    }
    fn counters(&self, kind: Option<&mtg_contracts::kir::CounterKind>) -> Option<Quantity> {
        // CR 122.1, 702.62a: counters on permanents and on exiled cards.
        self.object
            .holds_counters()
            .then(|| self.object.counters_of(kind))
    }

    fn bears(&self, attachment: &str) -> Tri {
        if self.proposed_face.is_some() {
            return Tri::Unknown;
        }
        self.game
            .bears(self.object, attachment)
            .map_or(Tri::Unknown, Tri::from)
    }
    fn on_a(&self, view: crate::query::PlayerView, to: &mtg_contracts::kir::Pred) -> Tri {
        let host = match (self.proposed_face, self.object.attached_to) {
            (None, Some(AttachmentHost::Object(host))) => host,
            _ => return Tri::No,
        };
        self.game.current(host).map_or(Tri::No, |host| {
            crate::query::matches_view(&object_facts(self.game, host), view, to)
        })
    }
    fn transformed(&self) -> Tri {
        self.game.is_transformed(self.object).into()
    }
    fn layout(&self) -> Option<Option<mtg_contracts::FaceLayout>> {
        if self.exiled_face_down() {
            return Some(None);
        }
        Some(self.game.printed_layout(CopiableView::Live(self.object.id)))
    }
    fn base(&self) -> Option<Cow<'_, Characteristics>> {
        if self.proposed_face.is_some() || self.exiled_face_down() {
            return self.as_aura().or_else(|| self.copiable());
        }
        let base = self.game.base_characteristics(self.object.id, None);
        base.ok().map(Cow::Owned)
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
    fn commander_owner(&self) -> Option<Option<PlayerId>> {
        Some(self.game.commander_of(self.object.components()))
    }
    fn controller(&self) -> PlayerId {
        self.object.controller
    }
    fn phased_out(&self) -> bool {
        self.object.phased_out.is_some()
    }
    fn level_matches(&self, cmp: mtg_contracts::kir::Cmp, level: u8) -> Tri {
        self.object.designations.level_matches(cmp, level).into()
    }
    fn designated(&self, designation: mtg_contracts::kir::ObjectDesignation) -> Tri {
        use mtg_contracts::kir::ObjectDesignation::*;
        match designation {
            Monstrous | Prepared | Unlocked { .. } => {
                self.object.designations.has(designation).into()
            }
            RingBearer => self.object.ring_bearer().into(),
            Goaded => self
                .game
                .object_designations(self.object)
                .map_or(Tri::Unknown, |d| d.has(designation).into()),
            Exiled { designation } => {
                ExilePermission::has(self.object.exile_permission, designation).into()
            }
        }
    }
    fn face_down(&self) -> Tri {
        self.object.face_down.is_some().into()
    }
    fn tapped(&self) -> Tri {
        self.object.tapped.into()
    }
    fn is_token(&self) -> Tri {
        self.game.is_token_card(self.object.components()).into()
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
            return self.as_aura().or_else(|| self.copiable());
        }
        self.game.structural_characteristics(self.object.id).ok()
    }
    // The color layer keeps the structural card types (CR 613.1d-e). A
    // spell's colour can be changed (CR 611.2c), and a static reaches cards
    // in other zones (CR 611.3a).
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        if !self.layered() || self.exiled_face_down() {
            return self.as_aura().or_else(|| self.copiable());
        }
        self.game.color_layer(self.object.id).ok()
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        if self.proposed_face.is_some() || self.exiled_face_down() {
            return self.as_aura().or_else(|| self.copiable());
        }
        self.game
            .characteristics(self.object.id)
            .ok()
            .map(Cow::Owned)
    }
    fn has_keyword(&self, keyword: KeywordAbility) -> Tri {
        if let Some(face) = self.proposed_face {
            return face.keywords.has_any(keyword).into();
        }
        self.game
            .current_keywords(self.object.id)
            .map_or(Tri::Unknown, |held| held.has_any(keyword).into())
    }
    fn controller_is_live(&self) -> Tri {
        self.game.is_live(self.object.controller).into()
    }
    fn player_is_live(&self, player: PlayerId) -> Tri {
        self.game.is_live(player).into()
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
    fn blocked(&self) -> Tri {
        let mut attacks = self.game.state.rules.combat.iter();
        attacks
            .any(|attack| attack.blocked && attack.attacker == self.object.id)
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

impl RulesTxn {
    /// CR 701.27h: a double-faced permanent with its back face up, of one
    /// card.
    fn is_transformed(&self, object: &Object) -> bool {
        object.zone == Zone::Battlefield
            && object.merged.is_empty()
            && object.face_down.is_none()
            && object.face() == mtg_contracts::CardFace::Back
            && copiable_identity::definition(self, object.id.card).is_ok_and(Definition::transforms)
    }
    /// CR 707.2, 708.2: how the card whose values `of` has is printed; a
    /// face-down object is of no card.
    pub(super) fn printed_layout(&self, of: CopiableView<'_>) -> Option<mtg_contracts::FaceLayout> {
        let key = self.copiable_values(of).ok()?.key().ok()?;
        self.card_layout(key).ok()
    }
    pub(super) fn was_transformed(&self, fact: &ObjectBefore) -> bool {
        self.is_transformed(&fact.restored_object())
    }

    /// Whether `object` stands so to `other` now.
    pub(super) fn is_related(&self, object: &Object, how: Relation, other: ObjectId) -> bool {
        let rules = &self.state.rules;
        // CR 509.1g-h, 506.4: both are still in combat.
        let blocks = |blocker, attacker| {
            rules.blocking_creatures.contains(&blocker)
                && (rules.combat.iter())
                    .any(|row| row.attacker == attacker && row.blockers.contains(&blocker))
        };
        match how {
            Relation::Attached => object.is_attached_to(other),
            Relation::Blocking => blocks(object.id, other),
            Relation::Blocked => blocks(other, object.id),
        }
    }

    /// CR 608.2b, 608.2h: whether `object` stood so to another that has left
    /// since, by what that one last was; in combat, only while it still is.
    pub(super) fn was_related(&self, object: ObjectId, how: Relation, last: &ObjectBefore) -> bool {
        let rules = &self.state.rules;
        let opposed = || last.combat.opposed.contains(&object);
        match how {
            Relation::Attached => last.bearing.iter().any(|row| row.object == object),
            Relation::Blocking => rules.blocking_creatures.contains(&object) && opposed(),
            Relation::Blocked => rules.combat.iter().any(|row| row.attacker == object) && opposed(),
        }
    }
}

fn same_incarnation(left: ObjectId, right: ObjectId) -> bool {
    left.card == right.card && left.incarnation == right.incarnation
}

impl ObjectFacts for BeforeFacts<'_> {
    fn did(
        &self,
        query: &mtg_contracts::kir::HistoryQuery,
        you: PlayerId,
        source: Option<ObjectId>,
    ) -> Option<Quantity> {
        let of = (self.fact.object, self.fact.controller);
        self.game.history_of(of, query, you, source)
    }
    fn zone(&self) -> Zone {
        self.fact.zone
    }
    fn owner(&self) -> Option<PlayerId> {
        Some(self.fact.owner)
    }
    fn commander_owner(&self) -> Option<Option<PlayerId>> {
        Some(self.game.commander_of(self.fact.components()))
    }
    fn controller(&self) -> PlayerId {
        self.fact.controller
    }
    fn phased_out(&self) -> bool {
        self.fact.phased_out.is_some()
    }
    fn level_matches(&self, cmp: mtg_contracts::kir::Cmp, level: u8) -> Tri {
        self.fact.designations.level_matches(cmp, level).into()
    }
    fn designated(&self, designation: mtg_contracts::kir::ObjectDesignation) -> Tri {
        match designation {
            mtg_contracts::kir::ObjectDesignation::Exiled { designation } => {
                ExilePermission::has(self.fact.exile_permission, designation)
            }
            _ => self.fact.effective_designations.has(designation),
        }
        .into()
    }
    fn face_down(&self) -> Tri {
        self.fact.face_down.is_some().into()
    }
    fn tapped(&self) -> Tri {
        self.fact.tapped.into()
    }
    fn is_token(&self) -> Tri {
        self.game.is_token_card(self.fact.components()).into()
    }
    fn names(&self) -> Option<Vec<&str>> {
        self.game.fact_names(self.fact).ok()
    }
    fn copiable(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.fact.characteristics))
    }
    fn structural(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.fact.characteristics))
    }
    fn current(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.fact.characteristics))
    }
    fn derived(&self) -> Option<Cow<'_, Characteristics>> {
        Some(Cow::Borrowed(&self.fact.characteristics))
    }
    fn has_keyword(&self, keyword: KeywordAbility) -> Tri {
        self.fact.keywords.has_any(keyword).into()
    }
    fn controller_is_live(&self) -> Tri {
        self.game.is_live(self.fact.controller).into()
    }
    fn player_is_live(&self, player: PlayerId) -> Tri {
        self.game.is_live(player).into()
    }
    // CR 506.4, 608.2h: as it was then, whatever combat is like now.
    fn attacked(&self) -> Option<Option<crate::query::Attacked>> {
        Some(self.fact.combat.attacked)
    }
    fn unblocked(&self) -> Tri {
        self.fact.combat.unblocked.into()
    }
    fn blocked(&self) -> Tri {
        self.fact.combat.blocked.into()
    }
    fn blocking(&self) -> Tri {
        self.fact.combat.blocking.into()
    }
    fn bears(&self, attachment: &str) -> Tri {
        self.fact.bore(attachment).into()
    }
    fn modified(&self) -> Tri {
        self.fact.modified().into()
    }
    fn transformed(&self) -> Tri {
        self.game.was_transformed(self.fact).into()
    }
    fn layout(&self) -> Option<Option<mtg_contracts::FaceLayout>> {
        Some(self.game.printed_layout(self.fact.view()))
    }
    fn base(&self) -> Option<Cow<'_, Characteristics>> {
        Some(self.fact.base_characteristics())
    }
    fn unsupplied(&self) {
        unsupplied(());
    }
    fn counters(&self, kind: Option<&mtg_contracts::kir::CounterKind>) -> Option<Quantity> {
        Some(self.fact.counter_balance(kind))
    }
    fn mana_value(&self) -> Option<Quantity> {
        Some(
            self.game
                .mana_value_of(self.fact.object, &self.fact.characteristics),
        )
    }
    fn matches_identity(&self, reference: &mtg_contracts::kir::Ref) -> Tri {
        use mtg_contracts::kir::Ref;
        match reference {
            Ref::Source => self.holder.map_or(Tri::Unknown, |holder| {
                same_incarnation(holder, self.fact.object).into()
            }),
            // CR 301.5, 303.4: the object the rule's holder is attached to.
            Ref::AttachedTo => self
                .holder
                .and_then(|holder| self.game.current(holder).ok())
                .and_then(|holder| holder.attached_to)
                .and_then(AttachmentHost::object)
                .map_or(Tri::Unknown, |host| {
                    same_incarnation(host, self.fact.object).into()
                }),
            _ => Tri::Unknown,
        }
    }
}
