//! Public permitted-view [`ObjectFacts`] implementations for [`VisibleObject`] and [`InView`].

use std::borrow::Cow;

use super::facts::{ObjectFacts, present};
use super::{Attacked, Tri};
use crate::{PermittedView, PlayerId, PlayerStatus, VisibleObject, Zone};
use mtg_contracts::kir::{Cmp, CounterKind, ObjectDesignation};
use mtg_contracts::{CardKind, Characteristics, KeywordAbility, Quantity};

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
        if self.keywords.iter().any(|k| k.name.counts_as(keyword)) {
            return Tri::Yes;
        }
        let facts = keyword.facts();
        let published = (facts.whole || facts.given)
            && present(self)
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
    fn blocked(&self) -> Tri {
        let mut attacks = self.view.combat.iter();
        attacks
            .any(|attack| attack.blocked && attack.attacker == self.object.handle)
            .into()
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
