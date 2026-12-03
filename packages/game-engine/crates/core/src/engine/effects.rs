//! Finite CR 611/613 additive effects and CR 614/615/616 damage processing.
//! Applied replacement prefixes are semantic steps; life/marks remain atomic.
//! Exact46-card tables:12 creatures *4 Artists <=48 death triggers per
//! nonempty-stack episode; <=13 other entries gives <=61, below128. Empty-stack
//! permanent casting and no recursion prevent accumulating episodes. Two Healers
//! tap at most once before cleanup, so two Growths +Disfigure +Fog +two shields
//! give <=6 live resolved effects (reviewed cap16). <=24 positive combat edges.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::engine::layers::types::Layer4;
use mtg_contracts::kir::{
    Allowance, Amount, Atom, Change, Cmp, CombatProhibitionScope, CombatRequirement, Cond,
    HandSizeChange, Layer, Node, PlayAction, PlayZone, PlayerExpr, Pred, Ref, Scope, SetExpr,
    SpellCostChange, StaticRule, StepRole, SubtypeFamily, SubtypeOp, Until, Verb, ZoneExpr,
};
use std::borrow::Cow;

macro_rules! effect_id {
    ($name:ident,$ty:ty) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub $ty);
    };
}
effect_id!(EffectId, u64);
effect_id!(DamageTransactionId, u64);
effect_id!(DamageId, u32);
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
pub enum EffectKey {
    Resolved {
        id: EffectId,
    },
    IntrinsicProtectionFromEverything {
        source: ObjectId,
    },
    IntrinsicProtectionFromColor {
        source: ObjectId,
        color: Color,
    },
    /// CR 615.1, 614.1a: the static damage ability at `ability` of the
    /// battlefield permanent `source`'s static abilities.
    StaticAbility {
        source: ObjectId,
        ability: u32,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageKind {
    Combat,
    Noncombat,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectOrigin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activated_ability: Option<u32>,
    /// CR 113.7a, 712.18: the face whose program created the effect.
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    pub source_face: CardFace,
    pub stack_id: StackId,
    pub source: ObjectId,
    pub controller: PlayerId,
    pub source_handles: Vec<publish::StoredObjectHandle>,
    pub cursor: u32,
    pub source_block: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedEffect {
    pub target_handles: Vec<publish::StoredObjectHandle>,
    pub id: EffectId,
    /// CR 613.7b: the time the effect was created.
    pub timestamp: u64,
    pub origin: EffectOrigin,
    pub duration: EffectDuration,
    pub kind: ResolvedEffectKind,
}
/// CR 611.2a-b, 514.2: how long a resolved effect lasts, read the same way
/// for every kind. `turn` is the turn the effect was created in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectDuration {
    pub until: Until,
    pub turn: u64,
}
impl ResolvedEffect {
    fn extends_beyond_creation_turn(&self) -> bool {
        !matches!(self.duration.until, Until::EndOfTurn | Until::EndOfCombat)
    }

    /// CR 514.2: "until end of turn" effects end in this cleanup step. One
    /// lasting until the end of its controller's next turn ends in the
    /// cleanup step of a later turn that player takes.
    fn survives_cleanup(&self, active: Option<PlayerId>, turn: u64) -> bool {
        match self.duration.until {
            Until::EndOfControllerNextTurn => {
                active != Some(self.origin.controller) || turn <= self.duration.turn
            }
            _ => self.extends_beyond_creation_turn(),
        }
    }

    pub(super) fn additional_land_plays(&self, player: PlayerId, turn: u64) -> Option<&Quantity> {
        match &self.kind {
            ResolvedEffectKind::AdditionalLandPlays { count }
                if self.origin.controller == player && self.duration.turn == turn =>
            {
                Some(count)
            }
            _ => None,
        }
    }
}
impl ResolvedEffectKind {
    /// CR 613.1b: the captured objects and the player a resolved control
    /// change gives them to.
    pub(super) fn control_change(&self) -> Option<(&[ObjectId], PlayerId)> {
        let Self::Continuous {
            targets, changes, ..
        } = self
        else {
            return None;
        };
        changes.iter().find_map(|change| match change {
            ResolvedChange::Controller { player } => Some((targets.as_slice(), *player)),
            _ => None,
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResolvedEffectKind {
    RegenerationShield {
        target: ObjectId,
    },
    /// CR 611.2a-d, 613.1: one resolved continuous effect. Its changes
    /// apply to the incarnations captured as it began, in the KIR verb's
    /// change order, each in its own layer, with every amount read once
    /// (CR 608.2h). `announced_x` is the X the amounts read, kept so state
    /// validation can re-derive them.
    Continuous {
        targets: Vec<ObjectId>,
        changes: Vec<ResolvedChange>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        announced_x: Option<Quantity>,
    },
    CombatProhibition {
        affects: CombatProhibitionScope<ObjectId>,
        restriction: CombatRequirement,
    },
    /// CR 615.1, 615.7: prevent matching damage this turn; `remaining` is
    /// the CR 615.7 shield still left.
    PreventDamage {
        kind: mtg_contracts::kir::DamageKindFilter,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<TargetEntity>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<damage_rules::PreventedSources>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remaining: Option<Quantity>,
    },
    AdditionalLandPlays {
        count: Quantity,
    },
    /// CR 611.2c, 400.7: a named card is incarnation-bound. A
    /// characteristic-defined permission reads the current matching cards.
    PlayPermission {
        #[serde(default, skip_serializing_if = "PlayZone::is_exile")]
        zone: PlayZone,
        objects: Vec<ObjectId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter: Option<Pred>,
        action: PlayAction,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedDamage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_appearance: Option<Box<ObjectBefore>>,
    pub source_handles: Vec<publish::StoredObjectHandle>,
    pub id: DamageId,
    pub source: ObjectBefore,
    pub controller: PlayerId,
    pub recipient: DamageRecipient,
    pub original_amount: Quantity,
    pub amount: Quantity,
    pub applied: Vec<EffectKey>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageApplication {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualification: Option<Box<DamageReplacementQualification>>,
    pub damage: DamageId,
    pub effect: EffectKey,
    pub before: Quantity,
    pub after: Quantity,
    pub prevented: Quantity,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageReplacementQualification {
    pub effect_source: ObjectBefore,
    pub damage_source: ObjectBefore,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActualDamage {
    pub id: DamageId,
    pub source: ObjectBefore,
    pub controller: PlayerId,
    pub recipient: DamageRecipient,
    pub amount: Quantity,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageGroup {
    pub id: DamageTransactionId,
    pub kind: DamageKind,
    pub entries: Vec<PreparedDamage>,
    pub applications: Vec<DamageApplication>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DamageEffectCandidate {
    pub effect: EffectKey,
    pub damage: DamageId,
}

impl DamageRecipient {
    pub(super) fn entity(&self) -> TargetEntity {
        match *self {
            Self::Player { player } => TargetEntity::Player { player },
            Self::Permanent { object } => TargetEntity::Object { object },
        }
    }
}
fn static_compare(left: &Quantity, cmp: Cmp, right: &Quantity) -> bool {
    match cmp {
        Cmp::Exactly => left == right,
        Cmp::AtMost => left <= right,
        Cmp::AtLeast => left >= right,
    }
}

/// A setter's place in the timestamp order: its timestamp and, for a static
/// ability, its source's APNAP rank (`Object::keyword_rank`); `None` for a
/// resolved effect.
type Stamp = (u64, Option<u8>);

/// A static change in timestamp order: its source's timestamp, the source,
/// the change and the member its scope binds (`Scope::member`).
type StaticChange<'a, S> = (u64, S, &'a Change, Option<u32>);

// CR 613.7m: simultaneous objects of different controllers go in APNAP
// order. CR 613.7n puts an entrant's own static effect before a
// simultaneous resolved setter on it. Conflicting same-controller statics
// still require a choice.
fn latest_setter<T: PartialEq>(
    setters: impl Iterator<Item = (Stamp, T)>,
) -> Result<Option<T>, String> {
    let all: Vec<_> = setters.collect();
    let Some(time) = all.iter().map(|((time, _), _)| *time).max() else {
        return Ok(None);
    };
    let mut latest: Vec<(Option<u8>, T)> = all
        .into_iter()
        .filter(|((t, _), _)| *t == time)
        .map(|((_, rank), value)| (rank, value))
        .collect();
    let top = latest.iter().map(|(rank, _)| rank.unwrap_or(u8::MAX)).max();
    latest.retain(|(rank, _)| Some(rank.unwrap_or(u8::MAX)) == top);
    let (_, value) = latest.remove(0);
    if latest.iter().any(|(_, other)| *other != value) {
        return Err("simultaneous continuous setters require timestamp order".into());
    }
    Ok(Some(value))
}

impl RulesTxn {
    /// CR 613.7m: the APNAP rank a static source's timestamp was given.
    fn source_rank(&self, source: ObjectId) -> u8 {
        self.current(source).map_or(0, |o| o.keyword_rank)
    }

    /// CR 611.2c, 400.7: each change of a resolved continuous effect on
    /// `object`, with the effect's timestamp, while `object` is the captured
    /// incarnation on the battlefield.
    pub(super) fn resolved_changes(
        &self,
        object: ObjectId,
    ) -> impl Iterator<Item = (u64, &ResolvedChange)> {
        let present = self
            .current(object)
            .is_ok_and(|o| o.present_on_battlefield());
        self.state
            .rules
            .effects
            .iter()
            .filter_map(move |effect| match &effect.kind {
                ResolvedEffectKind::Continuous {
                    targets, changes, ..
                } if present && targets.contains(&object) => Some((effect.timestamp, changes)),
                _ => None,
            })
            .flat_map(|(time, changes)| changes.iter().map(move |change| (time, change)))
    }

    pub(super) fn static_player(
        &self,
        expr: &PlayerExpr,
        controller: PlayerId,
        player: PlayerId,
    ) -> bool {
        match expr {
            PlayerExpr::EachPlayer => self.is_live(player),
            PlayerExpr::EachOpponent => player != controller && self.is_live(player),
            _ => *expr == PlayerExpr::static_controller() && player == controller,
        }
    }

    fn static_predicate(
        &self,
        filter: &Pred,
        source: &Object,
        target: &Object,
        characteristics: &Characteristics,
        controller: PlayerId,
    ) -> bool {
        filter
            .0
            .iter()
            .all(|atom| self.static_atom(atom, source, target, characteristics, controller))
    }

    fn static_atom(
        &self,
        atom: &Atom,
        source: &Object,
        target: &Object,
        characteristics: &Characteristics,
        controller: PlayerId,
    ) -> bool {
        match atom {
            Atom::Type { kind } => characteristics.has_type(*kind),
            Atom::NotType { kind } => !characteristics.has_type(*kind),
            Atom::AnyType { kinds } => kinds.iter().any(|k| characteristics.has_type(*k)),
            Atom::Subtype { subtype } => characteristics.has_subtype(subtype),
            Atom::NotSubtype { subtype } => !characteristics.has_subtype(subtype),
            Atom::Basic => characteristics.basic,
            Atom::NotBasic => !characteristics.basic,
            Atom::Legendary => characteristics.legendary,
            Atom::NotLegendary => !characteristics.legendary,
            Atom::Color { color } => characteristics.colors.contains(color),
            Atom::NotColor { color } => !characteristics.colors.contains(color),
            Atom::SourceChosenColor {} => matches!(source.entry_selection,
                Some(EntrySelection::Color { color }) if characteristics.colors.contains(&color)),
            // CR 205.3: a source-linked type choice is read through the one
            // membership mapping a resolution choice uses.
            Atom::SourceChosenCreatureType {} => match source.entry_selection {
                Some(EntrySelection::CreatureType { kind }) => self.static_atom(
                    &mtg_contracts::kir::ChosenValue::CreatureType { kind }.atom(),
                    source,
                    target,
                    characteristics,
                    controller,
                ),
                _ => false,
            },
            // A resolution choice is bound before any filter is read; a
            // static reading never sees one.
            Atom::ChosenValue { .. } => false,
            Atom::ControlledBy { player } => {
                self.static_player(player, source.controller, controller)
            }
            Atom::OwnedBy { player } => self
                .state
                .rules
                .cards
                .get(&target.id.card)
                .is_some_and(|card| self.static_player(player, source.controller, card.owner)),
            // CR 903.3: commander designation belongs to the card and no
            // layer changes it.
            Atom::CommanderOf { player } => self
                .state
                .rules
                .commanders
                .history(target.id.card)
                .is_some_and(|history| {
                    self.static_player(player, source.controller, history.owner)
                }),
            Atom::Token => self.state.rules.tokens.contains_key(&target.id.card),
            Atom::NotToken => !self.state.rules.tokens.contains_key(&target.id.card),
            Atom::Tapped => target.tapped,
            Atom::Untapped => !target.tapped,
            Atom::Attacking => self
                .state
                .rules
                .combat
                .iter()
                .any(|attack| attack.attacker == target.id),
            Atom::Blocking => self.state.rules.blocking_creatures.contains(&target.id),
            Atom::ManaValue { cmp, value } => value.as_fixed().is_some_and(|bound| {
                static_compare(&characteristics.printed_mana_value(), *cmp, bound)
            }),
            Atom::Counters {
                counter: Some(kind),
                cmp,
                value,
            } => static_compare(&target.counter_count(kind), *cmp, value),
            Atom::IsNot { object } => *object == Ref::Source && source.id != target.id,
            Atom::AnyOf { alternatives } => alternatives
                .iter()
                .any(|p| self.static_predicate(p, source, target, characteristics, controller)),
            Atom::Power { .. }
            | Atom::Toughness { .. }
            | Atom::Keyword { .. }
            | Atom::NotKeyword { .. }
            | Atom::Is { .. }
            | Atom::History { .. }
            | Atom::SharesCreatureTypeWith { .. }
            | Atom::Counters { counter: None, .. } => false,
        }
    }

    /// CR 509.1b, 613.11: a combat restriction's filter against the current
    /// object at a declaration, after every layer, including its keywords
    /// and power. "You" is the restriction source's controller.
    pub(super) fn declaration_matches(
        &self,
        filter: &Pred,
        source: &Object,
        target: ObjectId,
    ) -> Result<bool, String> {
        let Ok(object) = self.current(target) else {
            return Ok(false);
        };
        if !object.present_on_battlefield() {
            return Ok(false);
        }
        let characteristics = self.characteristics(target)?;
        let keywords = self.current_keywords(target)?;
        Ok(self.declaration_predicate(filter, source, object, &characteristics, &keywords))
    }

    fn declaration_predicate(
        &self,
        filter: &Pred,
        source: &Object,
        target: &Object,
        characteristics: &Characteristics,
        keywords: &[KeywordAbility],
    ) -> bool {
        let stat = |value: &Option<Quantity>, cmp: &Cmp, bound: &Amount| {
            value
                .as_ref()
                .zip(bound.as_fixed())
                .is_some_and(|(value, bound)| static_compare(value, *cmp, bound))
        };
        filter.0.iter().all(|atom| match atom {
            Atom::Power { cmp, value } => stat(&characteristics.power, cmp, value),
            Atom::Toughness { cmp, value } => stat(&characteristics.toughness, cmp, value),
            Atom::Keyword { keyword } => keywords.contains(keyword),
            Atom::NotKeyword { keyword } => !keywords.contains(keyword),
            Atom::AnyOf { alternatives } => alternatives
                .iter()
                .any(|p| self.declaration_predicate(p, source, target, characteristics, keywords)),
            other => self.static_atom(other, source, target, characteristics, target.controller),
        })
    }

    /// The objects a combat restriction affects, read like its filters.
    pub(super) fn declaration_scope(
        &self,
        scope: &Scope,
        source: &Object,
        target: ObjectId,
    ) -> Result<bool, String> {
        match scope {
            Scope::Source => Ok(source.id == target && self.current(target).is_ok()),
            Scope::Matching { filter, .. } => self.declaration_matches(filter, source, target),
            Scope::Attachment { filter, .. } => Ok(source.attached_to
                == Some(AttachmentHost::Object(target))
                && self.declaration_matches(filter, source, target)?),
        }
    }

    /// CR 509.1b, 508.1c: the live block and attack restrictions.
    pub(super) fn static_declaration_rules(
        &self,
    ) -> Result<impl Iterator<Item = (&Object, &StaticRule)>, String> {
        Ok(self
            .live_static_rules(self.battlefield_statics(None)?)?
            .into_iter()
            .filter(|(_, rule)| {
                matches!(
                    rule,
                    StaticRule::Block { .. }
                        | StaticRule::AttackRestriction { .. }
                        | StaticRule::AttackCost { .. }
                )
            }))
    }

    pub(super) fn static_matches(
        &self,
        scope: &Scope,
        source: &Object,
        target: &Object,
        characteristics: &Characteristics,
        controller: PlayerId,
    ) -> bool {
        // CR 614.12: the entrant's own statics can affect the entrant
        // during lookahead; they are not yet in effect for other objects.
        if self
            .prospective_entry
            .as_ref()
            .is_some_and(|entry| entry.entrant == source.id)
            && source.id != target.id
        {
            return false;
        }
        match scope {
            Scope::Source => source.id == target.id,
            Scope::Matching { filter, .. } => {
                self.static_predicate(filter, source, target, characteristics, controller)
            }
            Scope::Attachment { filter, .. } => {
                source.attached_to == Some(AttachmentHost::Object(target.id))
                    && self.static_predicate(filter, source, target, characteristics, controller)
            }
        }
    }

    /// CR 614.12: counts read the prior zone occupancy. In particular the
    /// entrant does not yet add its mana symbols to devotion (THB Release Notes).
    /// https://magic.wizards.com/en/news/feature/theros-beyond-death-release-notes-2020-01-10
    fn objects_for_static_counts(&self) -> impl Iterator<Item = &Object> {
        let entry = self.prospective_entry.as_ref();
        self.state
            .rules
            .objects
            .values()
            .filter(move |object| entry.is_none_or(|entry| entry.entrant != object.id))
            .chain(entry.and_then(|entry| entry.previous.as_ref()))
    }

    /// A failed layer read is an error, never a smaller count.
    /// `types` is the in-progress layer-4 state a layer-4 gate reads (CR
    /// 613.8a); `None` reads each object's layer-4 result.
    pub(super) fn static_count(
        &self,
        source: &Object,
        set: &SetExpr,
        types: Option<&Layer4>,
    ) -> Result<usize, String> {
        Ok(match set {
            SetExpr::One {
                object: Ref::Source,
            } => 1,
            SetExpr::Matching { zone, filter } => {
                let mut count = 0usize;
                for target in self.objects_for_static_counts() {
                    let present = match zone {
                        ZoneExpr::Battlefield => target.present_on_battlefield(),
                        ZoneExpr::Graveyards => matches!(target.zone, Zone::Graveyard { .. }),
                        ZoneExpr::Graveyard { of } => {
                            matches!(target.zone, Zone::Graveyard { owner }
                        if self.static_player(of, source.controller, owner))
                        }
                        // CR 402.3: only the unfiltered hand size is read.
                        ZoneExpr::Hand { of } if filter.0.is_empty() => {
                            if matches!(target.zone, Zone::Hand { owner }
                                if self.static_player(of, source.controller, owner))
                            {
                                count += 1;
                            }
                            continue;
                        }
                        _ => false,
                    };
                    if present
                        && (!matches!(target.zone, Zone::Graveyard { .. })
                            || !self.state.rules.tokens.contains_key(&target.id.card))
                    {
                        let characteristics = match types {
                            Some(state) => Cow::Borrowed(self.layer4_facts(state, target.id)?),
                            None => self.structural_characteristics(target.id)?,
                        };
                        count += usize::from(self.static_predicate(
                            filter,
                            source,
                            target,
                            &characteristics,
                            target.controller,
                        ));
                    }
                }
                count
            }
            _ => 0,
        })
    }

    pub(super) fn static_amount(
        &self,
        source: &Object,
        amount: &Amount,
        types: Option<&Layer4>,
    ) -> Result<Option<Quantity>, String> {
        Ok(match amount {
            Amount::Fixed { value } => Some(value.clone()),
            Amount::History { query } if query.command_zone_casts() => Some(self.read_history(
                query,
                history_query::HistoryContext::for_controller(source.controller),
            )?),
            Amount::Count { set } => Some((self.static_count(source, set, types)? as i64).into()),
            // CR 122.1: counters of one kind on the source; a count of all
            // kinds is rejected at validation (`kir::statics`).
            Amount::CountersOn {
                object: Ref::Source,
                counter: Some(counter),
            } => Some(source.counter_count(counter)),
            // CR 700.5: statics admit only their controller's devotion
            // (`kir::statics`).
            Amount::Devotion { player, colors } => {
                if *player != PlayerExpr::static_controller() {
                    return Ok(None);
                }
                Some(self.devotion(source.controller, colors)?)
            }
            _ => None,
        })
    }

    /// CR 601.2f: a cost change's count, read once as the total cost is
    /// determined: a static count, or the greatest or total power or
    /// toughness among public permanents by their current characteristics.
    /// A negative total counts as zero (CR 107.1b).
    pub(super) fn cost_amount(
        &self,
        source: &Object,
        amount: &Amount,
    ) -> Result<Option<Quantity>, String> {
        use mtg_contracts::kir::Stat;
        let (set, stat, total) = match amount {
            Amount::CountPlayers {
                players: PlayerExpr::EachOpponent,
                such_that: None,
            } => {
                return Ok(Some(Quantity::from(
                    self.opponents(source.controller).len() as i64,
                )));
            }
            Amount::Greatest {
                set,
                stat: stat @ (Stat::Power | Stat::Toughness),
            } => (set, *stat, false),
            Amount::Total {
                set,
                stat: stat @ (Stat::Power | Stat::Toughness),
            } => (set, *stat, true),
            _ => return self.static_amount(source, amount, None),
        };
        let mut result = Quantity::zero();
        for (id, _) in self.characteristic_set(source, set)? {
            let current = self.characteristics(id)?;
            let value = if stat == Stat::Power {
                current.power
            } else {
                current.toughness
            }
            .unwrap_or_else(Quantity::zero);
            if total {
                result.add(&value);
            } else {
                result = result.max(value);
            }
        }
        Ok(Some(result.max(Quantity::zero())))
    }

    /// CR 700.5, 700.5a: the mana symbols of `colors` among the mana costs
    /// of the permanents `player` controls; a hybrid symbol contributes at
    /// most one.
    pub(super) fn devotion(&self, player: PlayerId, colors: &[Color]) -> Result<Quantity, String> {
        let mut count = Quantity::zero();
        for permanent in self
            .objects_for_static_counts()
            .filter(|p| p.present_on_battlefield() && p.controller == player)
        {
            let c = &self.copiable_definition(permanent.id)?.characteristics;
            count.add(&(c.devotion_symbols(colors) as i64).into());
        }
        Ok(count)
    }

    /// CR 614.12: whether an entry condition holds against the battlefield
    /// before `entrant` enters.
    pub(super) fn entry_condition(
        &self,
        entrant: &Object,
        condition: &Cond,
    ) -> Result<bool, String> {
        self.evaluate_condition(&CondCtx::Entry { entrant }, condition)
    }

    /// CR 614.12: the permanents matching a battlefield set before
    /// `entrant` enters; its own card is not yet among them.
    pub(super) fn entry_count(&self, entrant: &Object, set: &SetExpr) -> Result<usize, String> {
        let SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        } = set
        else {
            return Err("entry condition set has no pre-entry reader".into());
        };
        let mut count = 0;
        for target in self
            .battlefield_static_sources(None)
            .filter(|target| target.id.card != entrant.id.card)
        {
            let characteristics = self.structural_characteristics(target.id)?;
            if self.static_predicate(filter, entrant, target, &characteristics, target.controller) {
                count += 1;
            }
        }
        Ok(count)
    }

    /// CR 614.12, 102.3: an entry condition's battlefield count or the
    /// number of the entering controller's opponents.
    pub(super) fn entry_amount(
        &self,
        entrant: &Object,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        let count = |n: usize| {
            i64::try_from(n)
                .map(Quantity::from)
                .map_err(|_| "condition count limit".to_string())
        };
        match amount {
            Amount::Fixed { value } => Ok(value.clone()),
            Amount::Count { set } => count(self.entry_count(entrant, set)?),
            Amount::CountPlayers {
                players: PlayerExpr::EachOpponent,
                such_that: None,
            } => count(
                self.live_players()
                    .into_iter()
                    .filter(|p| *p != entrant.controller)
                    .count(),
            ),
            _ => Err("entry condition amount has no pre-entry reader".into()),
        }
    }

    /// CR 604.1, 611.3a: whether a static ability's condition holds now.
    pub(super) fn static_condition(
        &self,
        source: &Object,
        condition: &Cond,
    ) -> Result<bool, String> {
        self.evaluate_condition(
            &CondCtx::Static {
                source,
                types: None,
            },
            condition,
        )
    }

    /// The battlefield statics that exist after ability removal (CR 305.7,
    /// 613.6, 613.8a); a rule or a layer-7 effect needs its source's
    /// abilities after layer 6.
    pub(super) fn battlefield_statics<'a>(
        &'a self,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<(&'a Object, &'a StaticEffect)>, String> {
        let setters = self.land_type_setters(sources);
        let alive = self.alive_removals(sources)?;
        let screen = setters || !alive.is_empty();
        let mut statics = Vec::new();
        for (source, key, effect) in self.indexed_battlefield_statics(sources) {
            if screen {
                let first = match effect {
                    StaticEffect::Continuous { changes, .. } => {
                        changes.iter().map(Change::layer).min()
                    }
                    _ => None,
                };
                if !self.static_exists(source, key, first, &alive, setters)? {
                    continue;
                }
            }
            statics.push((source, effect));
        }
        Ok(statics)
    }

    pub(super) fn static_abilities_in<'a>(
        &'a self,
        source: &'a Object,
        zone: FunctioningZone,
    ) -> impl Iterator<Item = &'a StaticEffect> + 'a {
        self.copiable_definition(source.id)
            .into_iter()
            .flat_map(move |definition| {
                definition
                    .static_abilities
                    .iter()
                    .filter(move |ability| ability.functioning_zone == zone)
                    .map(|ability| &ability.effect)
            })
    }

    pub(super) fn unpack_static_rule<'a>(
        &self,
        source: &Object,
        effect: &'a StaticEffect,
    ) -> Result<Option<&'a StaticRule>, String> {
        Ok(match effect {
            StaticEffect::Rule { rule, condition }
                if self.condition_holds(source, condition.as_ref())? =>
            {
                Some(rule)
            }
            _ => None,
        })
    }

    /// CR 604.1: a static with no condition, or whose condition holds now.
    pub(super) fn condition_holds(
        &self,
        source: &Object,
        condition: Option<&Cond>,
    ) -> Result<bool, String> {
        condition.map_or(Ok(true), |c| self.static_condition(source, c))
    }

    /// The live rules of `statics`, keeping their order.
    fn live_static_rules<'a>(
        &self,
        statics: impl IntoIterator<Item = (&'a Object, &'a StaticEffect)>,
    ) -> Result<Vec<(&'a Object, &'a StaticRule)>, String> {
        let mut rules = vec![];
        for (source, effect) in statics {
            if let Some(rule) = self.unpack_static_rule(source, effect)? {
                rules.push((source, rule));
            }
        }
        Ok(rules)
    }

    /// The layer's applicable static changes with the object whose static
    /// ability generates each, in timestamp order (CR 613.7a).
    pub(super) fn static_changes_by_source<'a>(
        &'a self,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<StaticChange<'a, ObjectId>>, String> {
        Ok(self
            .static_changes_bound(target, layer, sources)?
            .into_iter()
            .map(|(time, key, change, member)| (time, key.source, change, member))
            .collect())
    }

    /// [`Self::static_changes_by_source`] naming each generating ability.
    pub(super) fn static_changes_keyed<'a>(
        &'a self,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<(u64, ability_layers::StaticKey, &'a Change)>, String> {
        Ok(self
            .static_changes_bound(target, layer, sources)?
            .into_iter()
            .map(|(time, key, change, _)| (time, key, change))
            .collect())
    }

    /// Each matching change with the variable its static binds to the
    /// recipient while the change is read (CR 611.3a, `Scope::member`).
    fn static_changes_bound<'a>(
        &'a self,
        target: ObjectId,
        layer: Layer,
        sources: Option<&'a [CardId]>,
    ) -> Result<Vec<StaticChange<'a, ability_layers::StaticKey>>, String> {
        let Ok(target) = self.current(target) else {
            return Ok(Vec::new());
        };
        if !target.present_on_battlefield() {
            return Ok(Vec::new());
        }
        let setters = self.land_type_setters(sources);
        let alive = if layer >= Layer::Ability {
            self.alive_removals(sources)?
        } else {
            vec![]
        };
        let mut type_layer = None;
        let mut matching = Vec::new();
        for (source, key, effect) in self.indexed_battlefield_statics(sources) {
            let StaticEffect::Continuous {
                affects,
                changes,
                condition,
            } = effect
            else {
                continue;
            };
            if !changes.iter().any(|c| c.layer() == layer) {
                continue;
            }
            // CR 613.6: the first layer fixes membership across the effect.
            let first = changes
                .iter()
                .map(Change::layer)
                .min()
                .expect("checked static changes");
            let member = match first {
                // Layer 2 is derived by `derived_controllers`; KIR admits a
                // control change only as a static's sole change.
                Layer::Control => return Err("layer-2 static change read by layer".into()),
                // CR 613.8: layer 4 orders its effects by dependency.
                Layer::Type => {
                    if type_layer.is_none() {
                        type_layer = Some(self.type_layer(target.id)?);
                    }
                    type_layer
                        .as_ref()
                        .is_some_and(|t| t.applied.contains(&key))
                }
                _ => {
                    let facts = match first {
                        Layer::Color => self.structural_characteristics(target.id),
                        _ => self.color_layer_with_sources(target.id, sources),
                    };
                    self.static_matches(affects, source, target, facts?.as_ref(), target.controller)
                        && self.condition_holds(source, condition.as_ref())?
                        && self.static_exists(source, key, Some(first), &alive, setters)?
                }
            };
            if member {
                matching.extend(changes.iter().filter(|c| c.layer() == layer).map(|change| {
                    (
                        source.keyword_timestamp.unwrap_or(0),
                        key,
                        change,
                        affects.member(),
                    )
                }));
            }
        }
        matching.sort_by_key(|(timestamp, key, _, _)| (*timestamp, self.source_rank(key.source)));
        Ok(matching)
    }

    pub(super) fn combat_statics(
        &self,
        target: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Vec<CombatRequirement>, String> {
        let Ok(target) = self.current(target) else {
            return Ok(vec![]);
        };
        if !target.present_on_battlefield() {
            return Ok(vec![]);
        }
        let mut rules = self
            .live_static_rules(self.battlefield_statics(sources)?)?
            .into_iter()
            .filter_map(|(source, rule)| match rule {
                StaticRule::Combat {
                    affects,
                    requirement,
                } => Some((source, affects, *requirement)),
                _ => None,
            })
            .peekable();
        if rules.peek().is_none() {
            return Ok(vec![]);
        }
        let facts = self.color_layer_with_sources(target.id, sources)?;
        Ok(rules
            .filter_map(|(source, affects, requirement)| {
                self.static_matches(affects, source, target, &facts, target.controller)
                    .then_some(requirement)
            })
            .collect())
    }

    pub(super) fn static_land_allowance(
        &self,
        player: PlayerId,
        total: &mut Quantity,
    ) -> Result<bool, String> {
        for (source, effect) in self.battlefield_statics(None)? {
            if let Some(StaticRule::AdditionalLandPlays {
                player: who,
                allowance,
            }) = self.unpack_static_rule(source, effect)?
                && self.static_player(who, source.controller, player)
            {
                match allowance {
                    Allowance::Unlimited => return Ok(true),
                    Allowance::Additional { count } => total.add(count),
                }
            }
        }
        Ok(false)
    }

    pub(super) fn static_hand_size(&self, player: PlayerId) -> Result<Option<Quantity>, String> {
        let mut changes: Vec<_> = self
            .live_static_rules(self.battlefield_statics(None)?)?
            .into_iter()
            .filter_map(|(source, rule)| {
                let StaticRule::MaximumHandSize {
                    player: who,
                    change,
                } = rule
                else {
                    return None;
                };
                self.static_player(who, source.controller, player)
                    .then_some((
                        (source.keyword_timestamp.unwrap_or(0), source.keyword_rank),
                        change,
                    ))
            })
            .collect();
        changes.sort_by_key(|(timestamp, _)| *timestamp);
        let mut size = Some(Quantity::from(7));
        for group in changes.chunk_by(|a, b| a.0 == b.0) {
            if let Some((_, set)) = group
                .iter()
                .find(|(_, change)| matches!(change, HandSizeChange::Set { .. }))
                && group.iter().any(|(_, other)| set != other)
            {
                return Err("simultaneous hand-size setters require timestamp order".into());
            }
        }
        for (_, change) in changes {
            match change {
                HandSizeChange::Unlimited => size = None,
                HandSizeChange::Set { size: new } => size = Some(new.clone()),
                HandSizeChange::Adjust { delta } => {
                    if let Some(size) = &mut size {
                        size.add(delta);
                    }
                }
            }
        }
        Ok(size.map(|size| size.max(Quantity::zero())))
    }

    fn spell_static_rules<'a>(
        &'a self,
        target: &'a Object,
    ) -> Result<impl Iterator<Item = (&'a Object, &'a StaticRule)> + 'a, String> {
        Ok(self
            .live_static_rules(
                self.battlefield_statics(None)?.into_iter().chain(
                    self.static_abilities_in(target, FunctioningZone::Stack)
                        .map(move |e| (target, e)),
                ),
            )?
            .into_iter())
    }

    /// CR 702.61a–c: a completed spell restricts actions anywhere on the
    /// stack, even when a triggered ability is above it.
    pub(super) fn stack_restricts_actions(&self) -> bool {
        self.state.rules.stack.iter().any(|entry| {
            entry.kind.is_spell()
                && self.stack_entry_complete(entry)
                && entry
                    .source
                    .and_then(|source| self.current(source).ok())
                    .is_some_and(|source| {
                        self.static_abilities_in(source, FunctioningZone::Stack)
                            .any(|effect| {
                                matches!(
                                    effect,
                                    StaticEffect::Rule {
                                        rule: StaticRule::RestrictStackActions,
                                        condition: None,
                                    }
                                )
                            })
                    })
        })
    }

    pub(super) fn has_uncounterable_static(
        &self,
        target: ObjectId,
        caster: PlayerId,
    ) -> Result<bool, String> {
        let object = self.current(target)?;
        let characteristics = &self.copiable_definition(target)?.characteristics;
        Ok(self.spell_static_rules(object)?.any(|(source, rule)| {
            matches!(rule, StaticRule::CantBeCountered { affects }
                if self.static_matches(affects, source, object, characteristics, caster))
        }))
    }

    pub(super) fn static_cost_changes(
        &self,
        proposed: ObjectId,
        caster: PlayerId,
    ) -> Result<Vec<SpellCostChange>, String> {
        let object = self
            .state
            .rules
            .objects
            .get(&proposed.card)
            .ok_or("missing spell object")?;
        let object = Object {
            entry_selection: None,
            id: proposed,
            controller: caster,
            ..object.clone()
        };
        let characteristics = &self.copiable_definition(proposed)?.characteristics;
        let mut changes = Vec::new();
        for (source, rule) in self.spell_static_rules(&object)? {
            let StaticRule::SpellCost {
                affects,
                caster: who,
                change,
                multiplier,
            } = rule
            else {
                continue;
            };
            if self.static_player(who, source.controller, caster)
                && self.static_matches(affects, source, &object, characteristics, caster)
            {
                let mut change = change.clone();
                if let Some(amount) = multiplier {
                    let multiplier = self
                        .cost_amount(source, amount)?
                        .ok_or("invalid static cost multiplier")?;
                    let (SpellCostChange::Increase { mana } | SpellCostChange::Reduce { mana }) =
                        &mut change;
                    mana.generic.multiply(&multiplier);
                }
                changes.push(change);
            }
        }
        Ok(changes)
    }

    pub(super) fn has_flash_permission(
        &self,
        object: &Object,
        face: CardFace,
        face_down: bool,
        caster: PlayerId,
    ) -> Result<bool, String> {
        let object = Object {
            entry_selection: None,
            id: ObjectId { face, ..object.id },
            face_down,
            ..object.clone()
        };
        // CR 708.4: a face-down cast reads the face-down spell's values.
        let characteristics = if face_down {
            &face_down::face_down_definition().characteristics
        } else {
            &self.copiable_definition(object.id)?.characteristics
        };
        Ok(self.spell_static_rules(&object)?.any(|(source, rule)| {
            matches!(rule, StaticRule::CastAsThoughFlash { affects, caster: who }
                if self.static_player(who, source.controller, caster)
                    && self.static_matches(affects, source, &object, characteristics, caster))
        }))
    }
}

impl RulesTxn {
    /// Layer 4 (CR 613.1d). A printed characteristic-defining ability
    /// (changeling, CR 702.73a) is already in the copiable values and
    /// applies first (CR 613.3); resolved animations and admitted static
    /// type changes then apply in timestamp order (CR 613.7), so a later
    /// creature-subtype replacement removes every creature type and a later
    /// "is every creature type" restores them.
    pub(super) fn structural_characteristics(
        &self,
        object: ObjectId,
    ) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
        Ok(self.type_layer(object)?.facts)
    }

    pub(crate) fn color_layer(
        &self,
        object: ObjectId,
    ) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
        self.color_layer_with_sources(object, None)
    }

    fn color_layer_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<std::borrow::Cow<'_, Characteristics>, String> {
        let mut facts = self.structural_characteristics(object)?;
        let statics = self.static_changes_by_source(object, Layer::Color, sources)?;
        let colors = statics
            .into_iter()
            .filter_map(|(time, source, change, _)| match change {
                Change::SetColors { colors } => {
                    Some(((time, Some(self.source_rank(source))), colors))
                }
                _ => None,
            });
        let resolved = self
            .resolved_changes(object)
            .filter_map(|(time, change)| match change {
                ResolvedChange::SetColors { colors } => Some(((time, None), colors)),
                _ => None,
            });
        // CR 613.8a: static color scopes cannot read colors, and a
        // resolved setter always affects its captured objects.
        if let Some(colors) = latest_setter(colors.chain(resolved))? {
            facts.to_mut().colors.clone_from(colors);
        }
        Ok(facts)
    }

    /// CR 604.3, 613.4a, 208.2a: layer 7a. The object's own
    /// characteristic-defining power and toughness apply in every zone and
    /// are read each time the value is looked at. Counts read only layers
    /// 1-6 of other objects (`kir::statics`), so no CDA reads another's
    /// layer-7 result.
    pub(super) fn characteristic_power_toughness(
        &self,
        object: ObjectId,
        c: &mut Characteristics,
    ) -> Result<(), String> {
        let Ok(source) = self.current(object) else {
            return Ok(());
        };
        let mut lost = None;
        for effect in self.static_abilities_in(source, FunctioningZone::Any) {
            let StaticEffect::DefinePowerToughness { power, toughness } = effect else {
                continue;
            };
            // CR 613.1f, 613.4a: a CDA removed in layer 6 no longer defines
            // the stat, which keeps its printed value (`*` is 0, CR 208.2a).
            if lost.is_none() {
                lost = Some(self.printed_abilities_lost(object)?);
            }
            if lost == Some(true) {
                return Ok(());
            }
            for (amount, stat) in [(power, &mut c.power), (toughness, &mut c.toughness)] {
                if let (Some(amount), Some(stat)) = (amount, stat.as_mut()) {
                    *stat = self.characteristic_amount(source, amount, None)?;
                }
            }
        }
        Ok(())
    }

    /// `recipient` is the object a static's member is bound to while its
    /// change applies (CR 611.3a), with that member's variable.
    fn characteristic_amount(
        &self,
        source: &Object,
        amount: &Amount,
        recipient: Option<(u32, ObjectId)>,
    ) -> Result<Quantity, String> {
        Ok(match amount {
            Amount::Fixed { value } => value.clone(),
            // CR 202.3, 707.2, 708.2: mana value is a copiable value, read
            // from the recipient's copiable values (its face-down values
            // while face down; for a split card, both halves'). No KIR
            // change is a layer-1 copy effect (`Change::layer`), so no copy
            // effect changes it.
            Amount::StatOf {
                object: Ref::BoundVar { id },
                stat: mtg_contracts::kir::Stat::ManaValue,
            } => {
                let (_, object) = recipient
                    .filter(|(member, _)| member == id)
                    .ok_or("static member read without its recipient")?;
                self.copiable_characteristics(self.current(object)?)?
                    .printed_mana_value()
            }
            Amount::History { query } if query.command_zone_casts() => self.read_history(
                query,
                history_query::HistoryContext::for_controller(source.controller),
            )?,
            Amount::Count { set } => {
                let count = self.characteristic_set(source, set)?.len();
                Quantity::from(i64::try_from(count).map_err(|_| "CDA count exceeds object limit")?)
            }
            Amount::Times { factor, of } => {
                let mut value = self.characteristic_amount(source, of, recipient)?;
                value.multiply(factor);
                value
            }
            Amount::Sum { terms } => {
                let mut sum = Quantity::zero();
                for term in terms {
                    sum.add(&self.characteristic_amount(source, term, recipient)?);
                }
                sum
            }
            // CR 202.3: zero when no permanent matches (CR 208.2a).
            Amount::Greatest {
                set,
                stat: mtg_contracts::kir::Stat::ManaValue,
            } => self
                .characteristic_set(source, set)?
                .into_iter()
                .map(|(_, c)| c.printed_mana_value())
                .fold(Quantity::zero(), Quantity::max),
            Amount::Devotion { player, colors } if *player == PlayerExpr::static_controller() => {
                self.devotion(source.controller, colors)?
            }
            Amount::Distinct {
                set,
                characteristic,
            } => {
                use mtg_contracts::kir::DistinctCharacteristic as D;
                let mut seen = BTreeSet::new();
                // CR 205.2a: card types are counted over every represented
                // type (`CardKind::CARD_TYPES`, exhaustive by construction).
                let mut types = [false; CardKind::CARD_TYPES.len()];
                for (_, c) in self.characteristic_set(source, set)? {
                    match characteristic {
                        D::CardType => {
                            for kind in
                                std::iter::once(c.kind).chain(c.additional_types.iter().copied())
                            {
                                types[kind.card_type_index()] = true;
                            }
                        }
                        // CR 205.3i: the five basic land types.
                        D::BasicLandType => seen.extend(
                            c.subtypes
                                .iter()
                                .filter(|s| {
                                    matches!(
                                        s.as_str(),
                                        "Plains" | "Island" | "Swamp" | "Mountain" | "Forest"
                                    )
                                })
                                .cloned(),
                        ),
                        // CR 105.1: colorless is not a color.
                        D::Color => seen.extend(
                            c.colors
                                .iter()
                                .filter(|color| **color != Color::C)
                                .map(|color| format!("{color:?}")),
                        ),
                    }
                }
                let card_types = types.iter().filter(|counted| **counted).count();
                Quantity::from((seen.len() + card_types) as i64)
            }
            _ => return Err("characteristic-defining amount has no evaluation".into()),
        })
    }

    /// The objects a characteristic-defining count reads, with their
    /// layer 1-5 characteristics. Tokens cease to exist in graveyards
    /// (CR 111.7); phased-out permanents are treated as though they don't
    /// exist (CR 702.26b).
    pub(super) fn characteristic_set(
        &self,
        source: &Object,
        set: &SetExpr,
    ) -> Result<Vec<(ObjectId, Characteristics)>, String> {
        let SetExpr::Matching { zone, filter } = set else {
            return Err("characteristic-defining set has no evaluation".into());
        };
        let mut members = Vec::new();
        for target in self.objects_for_static_counts() {
            let present = match (zone, target.zone) {
                (ZoneExpr::Battlefield, _) => target.present_on_battlefield(),
                (ZoneExpr::Graveyards, Zone::Graveyard { .. }) => true,
                (ZoneExpr::Graveyard { of }, Zone::Graveyard { owner })
                | (ZoneExpr::Hand { of }, Zone::Hand { owner }) => {
                    self.static_player(of, source.controller, owner)
                }
                _ => false,
            };
            if !present
                || (target.zone != Zone::Battlefield
                    && self.state.rules.tokens.contains_key(&target.id.card))
            {
                continue;
            }
            let characteristics = self.color_layer(target.id)?;
            if self.static_predicate(filter, source, target, &characteristics, target.controller) {
                members.push((target.id, characteristics.into_owned()));
            }
        }
        Ok(members)
    }

    #[cfg(feature = "testkit")]
    pub(crate) fn derived_characteristics(
        &self,
        object: ObjectId,
    ) -> Result<Characteristics, String> {
        self.derived_characteristics_with_sources(object, None)
    }

    pub(super) fn derived_characteristics_with_sources(
        &self,
        object: ObjectId,
        sources: Option<&[CardId]>,
    ) -> Result<Characteristics, String> {
        let mut c = self.color_layer_with_sources(object, sources)?.into_owned();
        // CR 208.3, 301.7a–b: outside the battlefield, retain printed
        // stats. On the battlefield, layer 4 determines their availability.
        if self.current(object)?.zone == Zone::Battlefield && !c.has_type(CardKind::Creature) {
            c.power = None;
            c.toughness = None;
        }
        self.characteristic_power_toughness(object, &mut c)?;
        if c.has_type(CardKind::Creature) {
            let statics =
                self.static_changes_by_source(object, Layer::PowerToughnessSet, sources)?;
            // CR 613.4b: a setter can leave either characteristic alone.
            // A setter is fixed or reads its recipient's mana value (CR
            // 611.3a), so none reads a layer-7 result (CR 613.8a).
            let base = |power_stat| -> Result<Option<Quantity>, String> {
                let mut setters = Vec::new();
                for (time, source, change, member) in &statics {
                    let Change::SetPowerToughness { power, toughness } = change else {
                        continue;
                    };
                    let Some(amount) = (if power_stat { power } else { toughness }) else {
                        continue;
                    };
                    let value = match amount.as_fixed() {
                        Some(value) => value.clone(),
                        None => self.characteristic_amount(
                            self.current(*source)?,
                            amount,
                            member.map(|member| (member, object)),
                        )?,
                    };
                    setters.push(((*time, Some(self.source_rank(*source))), value));
                }
                let resolved = self.resolved_changes(object).filter_map(|(time, change)| {
                    let ResolvedChange::SetPowerToughness { power, toughness } = change else {
                        return None;
                    };
                    Some((
                        (time, None),
                        if power_stat { power } else { toughness }.as_ref()?.clone(),
                    ))
                });
                latest_setter(setters.into_iter().chain(resolved))
            };
            if let Some(power) = base(true)? {
                c.power = Some(power);
            }
            if let Some(toughness) = base(false)? {
                c.toughness = Some(toughness);
            }
        }
        // CR 122.1a / 613.4c: counters and additive effects share layer 7c.
        if let Ok(o) = self.current(object) {
            let minus = o.counter_count(&mtg_contracts::kir::CounterKind::MinusOneMinusOne);
            if let Some(p) = c.power.as_mut() {
                p.add(&o.plus_one_counters);
                p.subtract(&minus);
            }
            if let Some(t) = c.toughness.as_mut() {
                t.add(&o.plus_one_counters);
                t.subtract(&minus);
            }
        }
        // CR 208.3, 613.4c: a static P/T modification applies to an object
        // only while it is a creature. A creature that stops being one but
        // keeps its abilities (a type change without CR 305.7's ability loss)
        // still generates the change, which then applies to nothing.
        let modifications = if c.has_type(CardKind::Creature) {
            self.static_changes_by_source(object, Layer::PowerToughnessModify, sources)?
        } else {
            Vec::new()
        };
        for (_, source, change, member) in modifications {
            if let Change::PowerToughness { power, toughness } = change {
                // CR 608.2h, 611.3a, 613.4c: a counted modification ("+1/+1
                // for each ...") is recounted whenever the stat is read. Its
                // count reads only layers 1-5 of the counted objects
                // (`kir::statics`), so it never reads a layer-7 result.
                let source = self.current(source)?;
                let delta = |amount: &Amount| match amount.as_fixed() {
                    Some(value) => Ok(value.clone()),
                    None => self.characteristic_amount(
                        source,
                        amount,
                        member.map(|member| (member, object)),
                    ),
                };
                c.power.as_mut().ok_or("static power")?.add(&delta(power)?);
                c.toughness
                    .as_mut()
                    .ok_or("static toughness")?
                    .add(&delta(toughness)?);
            }
        }
        for e in &self.state.rules.effects {
            // CR 611.2c, 613.4c: a resolved modification applies to its
            // captured incarnation while that object is a creature.
            let ResolvedEffectKind::Continuous {
                targets, changes, ..
            } = &e.kind
            else {
                continue;
            };
            if !targets.contains(&object) || !c.has_type(CardKind::Creature) {
                continue;
            }
            for change in changes {
                if let ResolvedChange::PowerToughness { power, toughness } = change {
                    c.power.as_mut().ok_or("modified power")?.add(power);
                    c.toughness
                        .as_mut()
                        .ok_or("modified toughness")?
                        .add(toughness);
                }
            }
        }
        Ok(c)
    }
    /// A resolved effect row and whether it is pending (CR 611.2b).
    fn effect_row(&self, id: EffectId) -> Option<(&ResolvedEffect, bool)> {
        let rules = &self.state.rules;
        let started = rules.effects.iter().find(|e| e.id == id);
        started.map(|e| (e, false)).or_else(|| {
            let pending = rules.pending_effects.iter().find(|e| e.id == id);
            pending.map(|e| (e, true))
        })
    }
    /// Every resolved effect a player can see, including one pending
    /// during the resolution that created it (CR 611.2b). Rules readers use
    /// `live_effect_keys`, which never holds a pending effect.
    pub(crate) fn published_effect_keys(&self) -> Vec<EffectKey> {
        let rules = &self.state.rules;
        let mut ids: Vec<_> = rules
            .effects
            .iter()
            .chain(&rules.pending_effects)
            .map(|e| e.id)
            .collect();
        ids.sort();
        ids.into_iter()
            .map(|id| EffectKey::Resolved { id })
            .collect()
    }
    pub(crate) fn live_effect_keys(&self) -> Vec<EffectKey> {
        self.state
            .rules
            .effects
            .iter()
            .map(|e| EffectKey::Resolved { id: e.id })
            .collect()
    }
    /// CR 603.10: the exact incarnation the resolving trigger's event bound.
    pub(super) fn event_object_target(&self, frame: &Resolving) -> Result<ObjectId, String> {
        self.entry(frame.stack_id)?
            .kind
            .event_binding()?
            .object
            .as_ref()
            .map(|facts| facts.object)
            .ok_or_else(|| "missing event object binding".into())
    }

    fn instruction_replacement(
        &self,
        frame: &Resolving,
        rule: &mtg_contracts::kir::ReplacementRule,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        use mtg_contracts::kir::ReplacementRule;
        match rule {
            ReplacementRule::Damage { prevention } => self.prevention_kind(frame, prevention),
            ReplacementRule::Destruction { what } => Ok(self
                .regeneration_target(frame, what)?
                .map(|target| ResolvedEffectKind::RegenerationShield { target })),
            ReplacementRule::Move { .. } => Err("resolving move replacement is unsupported".into()),
        }
    }

    pub(super) fn install_replacement(
        &mut self,
        frame: Resolving,
        rule: &mtg_contracts::kir::ReplacementRule,
        until: &Until,
        source_block: u32,
    ) -> Result<(), String> {
        match self.instruction_replacement(&frame, rule)? {
            Some(kind) => self.commit_resolved_effect(frame, kind, until, source_block),
            None => self.finish_instruction(frame, InstructionOutcome::Effect { actual: None }),
        }
    }

    pub(super) fn commit_resolved_effect(
        &mut self,
        frame: Resolving,
        kind: ResolvedEffectKind,
        until: &Until,
        block: u32,
    ) -> Result<(), String> {
        let actual = self.create_resolved_effect(&frame, kind, until, block)?;
        self.finish_instruction(
            frame,
            InstructionOutcome::Effect {
                actual: Some(actual),
            },
        )
    }

    pub(in crate::engine) fn create_resolved_effect(
        &mut self,
        frame: &Resolving,
        kind: ResolvedEffectKind,
        until: &Until,
        block: u32,
    ) -> Result<EventFacts, String> {
        let handles = match &self.entry(frame.stack_id)?.kind {
            StackKind::Activated { source_handles, .. }
            | StackKind::Triggered { source_handles, .. } => source_handles.clone(),
            StackKind::Spell => self.entry(frame.stack_id)?.effect_source_handles.clone(),
        };
        let target_handles = match &kind {
            ResolvedEffectKind::Continuous { targets, .. }
            | ResolvedEffectKind::PlayPermission {
                objects: targets, ..
            } => {
                let capacity = self.event_group_limit();
                if targets.len() > capacity {
                    return Err(self.capacity_error(RuleFault::EventGroupCapacityExceeded {
                        capacity,
                        requested: targets.len(),
                    }));
                }
                let mut handles = Vec::new();
                for target in targets {
                    handles.extend(self.capture_trigger_source_handles(*target)?);
                }
                handles
            }
            ResolvedEffectKind::RegenerationShield { target }
            | ResolvedEffectKind::CombatProhibition {
                affects: CombatProhibitionScope::Target { target },
                ..
            } => self.capture_trigger_source_handles(*target)?,
            kind @ ResolvedEffectKind::PreventDamage { .. } => {
                match Self::prevention_object(kind) {
                    Some(object) => self.capture_trigger_source_handles(object)?,
                    None => vec![],
                }
            }

            _ => vec![],
        };
        let effect = ResolvedEffect {
            target_handles,
            id: EffectId(self.state.rules.next_effect_id),
            timestamp: self.state.rules.timestamps.next(),
            origin: EffectOrigin {
                activated_ability: self.entry(frame.stack_id)?.kind.activated_index(),
                source_face: self.entry(frame.stack_id)?.program_face(),
                stack_id: frame.stack_id,
                source: self.entry(frame.stack_id)?.source_id()?,
                controller: self.entry(frame.stack_id)?.controller,
                source_handles: handles,
                cursor: frame.cursor,
                source_block: block,
            },
            duration: EffectDuration {
                until: until.clone(),
                turn: self.state.rules.turn.number,
            },
            kind,
        };
        self.commit(
            ProposedEvent::CreateEffect {
                effect: Box::new(effect),
            },
            self.instruction_cause(frame, block)?,
        )
    }

    // CR 608.2b / 611.2c: creation rechecks current control; the captured
    // effect subsequently follows only the exact incarnation, never control.

    pub(super) fn validate_combat_player_members<'a>(
        members: impl Iterator<Item = (ObjectId, &'a DamageRecipient)>,
    ) -> Result<(), String> {
        let mut pairs = BTreeSet::new();
        for (source, recipient) in members {
            if let DamageRecipient::Player { player } = recipient
                && !pairs.insert((source, *player))
            {
                return Err("duplicate combat source/player occurrence".into());
            }
        }
        Ok(())
    }
    pub(crate) fn prepare_combat_damage(
        &mut self,
        damage: Vec<DamageOccurrence>,
    ) -> Result<(), String> {
        // Keep the existing typed capacity fault ahead of semantic validation,
        // including oversized vectors that also contain duplicate player edges.
        if damage.len() > self.damage_limit() {
            return Err(self.capacity_error(RuleFault::DamageCapacityExceeded {
                capacity: self.damage_limit(),
                requested: damage.len(),
            }));
        }
        // CR 510.1b-c/510.2/603.2c: one player edge per source incarnation
        // in this combat damage step. Arbitrary vector splitting must not mint
        // extra occurrences. First/double strike use separate transactions.
        // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
        Self::validate_combat_player_members(damage.iter().map(|d| (d.source, &d.recipient)))?;
        let sources = damage.iter().map(|d| d.source).collect::<BTreeSet<_>>();
        let mut toughness_sources = BTreeSet::new();
        for source in sources {
            if self.assigns_with_toughness(source)? {
                toughness_sources.insert(source);
            }
        }
        let entries = damage
            .into_iter()
            .enumerate()
            .map(|(i, d)| {
                Ok(PreparedDamage {
                    source_appearance: None,
                    source_handles: self.capture_trigger_source_handles(d.source)?,
                    id: DamageId(i as u32),
                    source: self.object_before(d.source)?,
                    controller: d.controller,
                    recipient: d.recipient,
                    original_amount: d.amount.clone(),
                    amount: d.amount,
                    applied: vec![],
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.rules_mut().damage_choices.clear();
        self.rules_mut().defender_damage_choices.clear();
        self.propose_damage(
            DamageKind::Combat,
            entries,
            BatchCause::Combat,
            BatchCompletion::Combat { toughness_sources },
        )
    }
    pub(super) fn recipient_chooser(
        &self,
        recipient: &DamageRecipient,
    ) -> Result<Option<PlayerId>, String> {
        Ok(match recipient {
            DamageRecipient::Player { player } => self.is_live(*player).then_some(*player),
            DamageRecipient::Permanent { object } => self
                .is_permanent_damage_recipient(*object)?
                .then(|| self.current(*object).ok().map(|o| o.controller))
                .flatten(),
        })
    }
    /// CR 608.2h/609.7c/702.2e/702.15b-c: damage-time properties use the
    /// exact source's current public-zone appearance or its LKI when it has
    /// left or phased out (702.26b). Assignment facts preserve quantities and legality.
    pub(super) fn damage_source_appearance(
        &self,
        damage: &PreparedDamage,
    ) -> Result<ObjectBefore, String> {
        let appearance = if let Ok(current) = self.current_source_facts(damage.source.object)
            && current.zone == damage.source.zone
        {
            current
        } else {
            damage
                .source_appearance
                .as_deref()
                .unwrap_or(&damage.source)
                .clone()
        };
        if appearance.controller.0 >= 4 {
            return Err("invalid damage-time source controller".into());
        }
        Ok(appearance)
    }
    // CR 800.4m: if the controller left, the effect ends at the boundary
    // where their seat would have taken a turn.
    // Seat distance assumes turns pass only in seat order (`next_turn_state`
    // via `next_live`). Extra turns (CR 500.7) would end every player's
    // effect here; supporting them must first track, per controller, whether
    // their next turn has begun.
    pub(super) fn expire_characteristics_at_turn_start(
        &mut self,
        previous: PlayerId,
        next: PlayerId,
    ) {
        let seats = self.state.rules.players.len() as u8;
        let distance = |p: PlayerId| (p.0 + seats - previous.0 + seats - 1) % seats;
        let boundary = distance(next);
        self.rules_mut().effects.retain(|effect| {
            effect.duration.until != Until::ControllerNextTurn
                || distance(effect.origin.controller) > boundary
        });
    }

    /// CR 611.2b: end each started "as long as" effect whose bound is false
    /// and start each pending one whose bound holds. Every bound is read from
    /// the same state, after an event batch and outside layer application,
    /// before any effect is removed or started, so one ending cannot reorder
    /// another. An ended effect is removed and never starts again. Whether
    /// anything ended or started.
    pub(super) fn end_durations(&mut self) -> Result<bool, String> {
        let holds = |effect: &ResolvedEffect| -> Result<Option<bool>, String> {
            let Until::AsLongAs { cond } = &effect.duration.until else {
                return Ok(None);
            };
            let ctx = CondCtx::Effect {
                source: effect.origin.source,
                controller: effect.origin.controller,
            };
            self.evaluate_condition(&ctx, cond).map(Some)
        };
        let mut ended = BTreeSet::new();
        for effect in self.state.rules.effects.iter() {
            if holds(effect)? == Some(false) {
                ended.insert(effect.id);
            }
        }
        let mut started = BTreeSet::new();
        for effect in &self.state.rules.pending_effects {
            match holds(effect)? {
                Some(true) => {
                    started.insert(effect.id);
                }
                Some(false) => {}
                None => return Err("pending effect without a bound".into()),
            }
        }
        if ended.is_empty() && started.is_empty() {
            return Ok(false);
        }
        let rules = self.rules_mut();
        rules.effects.retain(|effect| !ended.contains(&effect.id));
        let (starting, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut rules.pending_effects)
            .into_iter()
            .partition(|effect| started.contains(&effect.id));
        rules.pending_effects = waiting;
        for effect in starting {
            // Effects stay in creation order (CR 613.7).
            let at = rules.effects.partition_point(|e| e.id < effect.id);
            rules.effects.insert(at, effect);
        }
        Ok(true)
    }
    // CR 702.16e,h/616.1: the existing each-color grant is represented
    // by one candidate for matching prepared damage. Printed named-color
    // protection uses separate identities and consumed damage-time facts.
    /// CR 702.16e, 616.1: a resolved grant of protection from each color
    /// to the damaged permanent, from a colored source.
    fn grant_prevents_damage(kind: &ResolvedEffectKind, damage: &PreparedDamage) -> bool {
        let ResolvedEffectKind::Continuous {
            targets, changes, ..
        } = kind
        else {
            return false;
        };
        matches!(damage.recipient, DamageRecipient::Permanent { object } if targets.contains(&object))
            && changes.iter().any(|change| {
                matches!(change, ResolvedChange::AddKeywords { keywords }
                    if keywords.contains(&KeywordAbility::ProtectionFromEachColor))
            })
            && Self::has_color(&damage.source.characteristics)
    }

    // CR 702.16e,g and 616.1: separate printed qualities have separate
    // candidate identities even when a multicolored source matches both.
    fn intrinsic_protection_keys(
        &self,
        recipient: &DamageRecipient,
    ) -> Result<Vec<EffectKey>, String> {
        let DamageRecipient::Permanent { object } = *recipient else {
            return Ok(vec![]);
        };
        if !self
            .current(object)
            .is_ok_and(|o| o.present_on_battlefield())
        {
            return Ok(vec![]);
        }
        let mut keys: Vec<_> = self
            .effective_protection_colors(object)?
            .map(|color| EffectKey::IntrinsicProtectionFromColor {
                source: object,
                color,
            })
            .collect();
        if self.printed_protection_from_everything(object)? {
            keys.push(EffectKey::IntrinsicProtectionFromEverything { source: object });
        }
        Ok(keys)
    }

    pub(super) fn damage_application(
        &self,
        tx: &DamageGroup,
        pair: &DamageEffectCandidate,
    ) -> Result<DamageApplication, String> {
        let d = tx
            .entries
            .iter()
            .find(|d| d.id == pair.damage)
            .ok_or("unknown original damage occurrence")?;
        if d.amount <= Quantity::zero()
            || d.applied.contains(&pair.effect)
            || self.recipient_chooser(&d.recipient)?.is_none()
        {
            return Err("damage effect no longer applicable".into());
        }
        let mut qualification = None;
        let (after, prevented) = match &pair.effect {
            EffectKey::IntrinsicProtectionFromEverything { source } => {
                if d.recipient != (DamageRecipient::Permanent { object: *source })
                    || !self
                        .current(*source)
                        .is_ok_and(|o| o.present_on_battlefield())
                    || !self.printed_protection_from_everything(*source)?
                {
                    return Err("wrong intrinsic protection source".into());
                }
                (Quantity::zero(), d.amount.clone())
            }
            EffectKey::IntrinsicProtectionFromColor { source, color } => {
                if d.recipient != (DamageRecipient::Permanent { object: *source })
                    || !self
                        .current(*source)
                        .is_ok_and(|o| o.present_on_battlefield())
                    || !self
                        .effective_protection_colors(*source)?
                        .any(|printed| printed == *color)
                {
                    return Err("wrong fixed-color protection source".into());
                }
                let damage_source = self.damage_source_appearance(d)?;
                if !damage_source.characteristics.colors.contains(color) {
                    return Err("damage source outside fixed-color protection".into());
                }
                qualification = Some(Box::new(DamageReplacementQualification {
                    effect_source: self.object_before(*source)?,
                    damage_source,
                }));
                (Quantity::zero(), d.amount.clone())
            }
            EffectKey::Resolved { id } => {
                let effect = self
                    .state
                    .rules
                    .effects
                    .iter()
                    .find(|e| e.id == *id)
                    .ok_or("missing resolved effect")?;
                match &effect.kind {
                    kind if Self::grant_prevents_damage(kind, d) => {
                        (Quantity::zero(), d.amount.clone())
                    }
                    ResolvedEffectKind::PreventDamage { .. } => {
                        self.resolved_prevention_application(tx, d, effect)?
                    }

                    _ => return Err("resolved effect not applicable".into()),
                }
            }
            EffectKey::StaticAbility { source, ability } => {
                qualification = Some(Box::new(DamageReplacementQualification {
                    effect_source: self.object_before(*source)?,
                    damage_source: self.damage_source_appearance(d)?,
                }));
                self.static_damage_application(tx.kind, d, *source, *ability)?
            }
        };
        // CR 615.12: no prevention effect, protection included, prevents
        // damage that can't be prevented; replacements still apply.
        if prevented > Quantity::zero() && self.damage_unpreventable(tx.kind, d)? {
            return Err("damage can't be prevented".into());
        }
        Ok(DamageApplication {
            qualification,
            damage: d.id,
            effect: pair.effect.clone(),
            before: d.amount.clone(),
            after,
            prevented,
        })
    }
    pub(super) fn damage_offer(
        &self,
        tx: &DamageGroup,
    ) -> Result<Option<(PlayerId, TargetEntity, Vec<DamageEffectCandidate>)>, String> {
        let mut order = self.state.rules.original_seating.clone();
        let anchor = order
            .iter()
            .position(|p| *p == self.state.rules.turn_owner)
            .ok_or("missing APNAP anchor")?;
        order.rotate_left(anchor);
        let mut recipients: Vec<_> = vec![];
        for d in &tx.entries {
            if let Some(p) = self.recipient_chooser(&d.recipient)? {
                recipients.push((p, d.recipient));
            }
        }
        recipients.sort_by_key(|(p, r)| {
            (
                order.iter().position(|q| q == p).unwrap_or(4),
                match r {
                    DamageRecipient::Player { player } => (0, u32::from(player.0), 0),
                    DamageRecipient::Permanent { object } => (1, object.card.0, object.incarnation),
                },
            )
        });
        recipients.dedup();
        let mut keys = self.live_effect_keys();
        keys.extend(self.static_damage_keys()?);
        for (player, recipient) in recipients {
            let intrinsic = self.intrinsic_protection_keys(&recipient)?;
            let pairs = tx
                .entries
                .iter()
                .filter(|d| d.recipient == recipient)
                .flat_map(|d| {
                    keys.iter()
                        .chain(intrinsic.iter())
                        .map(move |k| DamageEffectCandidate {
                            effect: k.clone(),
                            damage: d.id,
                        })
                })
                .filter(|p| self.damage_application(tx, p).is_ok())
                .collect::<Vec<_>>();
            if !pairs.is_empty() {
                return Ok(Some((player, recipient.entity(), pairs)));
            }
        }
        Ok(None)
    }
    /// One effect applies without a choice, except that a CR 615.7 shield
    /// offered for several simultaneous events lets the recipient choose
    /// which damage it prevents.
    pub(super) fn automatic_damage_pair(&self, pairs: &[DamageEffectCandidate]) -> bool {
        let Some(first) = pairs.first() else {
            return false;
        };
        let shield = match first.effect {
            EffectKey::Resolved { id } => self.state.rules.effects.iter().any(|e| {
                e.id == id
                    && matches!(
                        e.kind,
                        ResolvedEffectKind::PreventDamage {
                            remaining: Some(_),
                            ..
                        }
                    )
            }),
            _ => false,
        };
        pairs.iter().all(|pair| pair.effect == first.effect) && (pairs.len() == 1 || !shield)
    }

    fn reserve_effect_slot(&mut self) -> Result<(), String> {
        let requested = self.state.rules.effects.len() + 1;
        let capacity = self.effect_limit();
        if requested > capacity {
            return Err(self.capacity_error(RuleFault::EffectCapacityExceeded {
                capacity,
                requested,
            }));
        }
        Ok(())
    }
    pub(super) fn apply_effect_event(
        &mut self,
        event: &ProposedEvent,
        common: Option<&Self>,
    ) -> Result<EventFacts, String> {
        match event {
            ProposedEvent::CreateEffect { effect } => {
                self.reserve_effect_slot()?;
                let timestamp = common.unwrap_or(self).state.rules.timestamps.next();
                if effect.id != EffectId(self.state.rules.next_effect_id)
                    || effect.timestamp != timestamp
                    || effect.duration.turn != self.state.rules.turn.number
                    || effect.origin.controller.0 >= 4
                    || effect.origin.source_handles.len() != 4
                {
                    return Err("invalid effect creation identity".into());
                }
                // A play permission may follow an earlier step of its own
                // kernel instruction, and a control change may be one
                // member of a `ForEach`; each is created from the node at
                // the task's address.
                let (frame, nested, member) = match (&self.state.rules.frame, &effect.kind) {
                    (Frame::Resolve { frame }, _) => (frame, None, None),
                    (Frame::Kernel { task }, ResolvedEffectKind::PlayPermission { .. }) => {
                        (self.kernel_root()?, Some(self.node_at(task)?), None)
                    }
                    (Frame::Kernel { task }, ResolvedEffectKind::Continuous { .. }) => (
                        self.kernel_root()?,
                        Some(self.node_at(task)?),
                        Some(task.as_ref()),
                    ),
                    _ => return Err("effect outside resolving instruction".into()),
                };
                let entry = self.entry(frame.stack_id)?;
                if entry.kind.activated_index() != effect.origin.activated_ability
                    || entry.source_id()? != effect.origin.source
                    || entry.program_face() != effect.origin.source_face
                    || frame.stack_id != effect.origin.stack_id
                    || entry.controller != effect.origin.controller
                    || frame.cursor != effect.origin.cursor
                {
                    return Err("unbound continuous effect".into());
                }
                let instruction = self
                    .program_for(entry)?
                    .instructions
                    .get(frame.cursor as usize)
                    .ok_or("effect instruction absent")?;
                let nested = nested.map(|(node, source_block)| Instruction::Kernel {
                    node: node.clone(),
                    source_block,
                });
                let instruction = nested.as_ref().unwrap_or(instruction);
                if effect.duration.until != instruction_until(instruction) {
                    return Err("invalid continuous effect facts".into());
                }
                let valid = match (instruction, &effect.kind) {
                    (
                        Instruction::Kernel {
                            node: Node::Do(verb),
                            source_block,
                        },
                        kind @ ResolvedEffectKind::Continuous { .. },
                    ) if let Some(task) = member => {
                        *source_block == effect.origin.source_block
                            && self.nested_continuous_kind(task, verb)?.as_ref() == Some(kind)
                    }
                    (
                        kernel!(InstallReplacement { rule, until: Until::EndOfTurn } @ source_block),
                        kind @ (ResolvedEffectKind::RegenerationShield { .. }
                        | ResolvedEffectKind::PreventDamage { .. }),
                    ) => {
                        *source_block == effect.origin.source_block
                            && self.instruction_replacement(frame, rule)?.as_ref() == Some(kind)
                    }
                    (
                        Instruction::Kernel {
                            node: Node::Do(verb),
                            source_block,
                        },
                        kind @ ResolvedEffectKind::Continuous { .. },
                    ) => {
                        *source_block == effect.origin.source_block
                            && self.continuous_kind(frame, verb)?.as_ref() == Some(kind)
                    }
                    (
                        kernel!(GrantPlay { what, action, until } @ source_block),
                        ResolvedEffectKind::PlayPermission {
                            zone,
                            objects,
                            filter,
                            action: granted,
                        },
                    ) => {
                        self.is_live(effect.origin.controller)
                            && *source_block == effect.origin.source_block
                            && action == granted
                            && *until == effect.duration.until
                            && self.valid_play_scope(
                                what,
                                effect.origin.controller,
                                *zone,
                                objects,
                                filter.as_ref(),
                                true,
                            )
                    }
                    (
                        kernel!(AdditionalLandPlays { amount, .. } @ source_block),
                        ResolvedEffectKind::AdditionalLandPlays { count },
                    ) => {
                        self.is_live(effect.origin.controller)
                            && *source_block == effect.origin.source_block
                            && amount.as_fixed() == Some(count)
                            && *count > Quantity::zero()
                    }
                    (
                        kernel!(RestrictCombat { affects, restriction, .. } @ source_block),
                        kind @ ResolvedEffectKind::CombatProhibition { .. },
                    ) => {
                        *source_block == effect.origin.source_block
                            && self
                                .combat_prohibition_kind(frame, affects, *restriction)?
                                .as_ref()
                                == Some(kind)
                    }
                    _ => false,
                };
                let valid_handles = match &self.entry(frame.stack_id)?.kind {
                    StackKind::Activated { source_handles, .. }
                    | StackKind::Triggered { source_handles, .. } => {
                        *source_handles == effect.origin.source_handles
                    }
                    StackKind::Spell => {
                        self.entry(frame.stack_id)?.effect_source_handles
                            == effect.origin.source_handles
                    }
                };
                let valid_target_handles = match &effect.kind {
                    ResolvedEffectKind::Continuous { targets, .. }
                    | ResolvedEffectKind::PlayPermission {
                        objects: targets, ..
                    } => {
                        targets.len() <= self.event_group_limit()
                            && effect.target_handles.len() == targets.len() * 4
                            && targets.iter().enumerate().all(|(i, o)| {
                                (0..4).all(|v| {
                                    self.object_handle_id(PlayerId(v), *o)
                                        == Ok(&effect.target_handles[i * 4 + v as usize])
                                })
                            })
                    }
                    ResolvedEffectKind::RegenerationShield { target }
                    | ResolvedEffectKind::CombatProhibition {
                        affects: CombatProhibitionScope::Target { target },
                        ..
                    } => {
                        effect.target_handles.len() == 4
                            && (0..4).all(|v| {
                                self.object_handle_id(PlayerId(v), *target)
                                    == Ok(&effect.target_handles[v as usize])
                            })
                    }
                    kind @ ResolvedEffectKind::PreventDamage { .. } => {
                        match Self::prevention_object(kind) {
                            Some(target) => {
                                effect.target_handles.len() == 4
                                    && (0..4).all(|v| {
                                        self.object_handle_id(PlayerId(v), target)
                                            == Ok(&effect.target_handles[v as usize])
                                    })
                            }
                            None => effect.target_handles.is_empty(),
                        }
                    }

                    _ => effect.target_handles.is_empty(),
                };
                if !valid || !valid_handles || !valid_target_handles {
                    return Err("invalid continuous effect facts".into());
                }
                self.rules_mut().next_effect_id = self
                    .state
                    .rules
                    .next_effect_id
                    .checked_add(1)
                    .ok_or("effect identity limit")?;
                self.allocate_timestamp(common)?;
                // CR 611.2b: an "as long as" effect waits until the end of
                // this batch reads its bound (`end_durations`).
                if let Until::AsLongAs { .. } = effect.duration.until {
                    self.rules_mut().pending_effects.push(*effect.clone());
                } else {
                    self.rules_mut().effects.push(*effect.clone());
                }
                Ok(EventFacts {
                    effect: Some(effect.clone()),
                    ..Default::default()
                })
            }
            ProposedEvent::CleanupEffects => {
                let (active, turn) = (self.active_player(), self.state.rules.turn.number);
                let expired = self
                    .state
                    .rules
                    .effects
                    .iter()
                    .filter(|e| !e.survives_cleanup(active, turn))
                    .map(|e| e.id)
                    .collect();
                self.rules_mut()
                    .effects
                    .retain(|e| e.survives_cleanup(active, turn));
                let previous = self
                    .rules_mut()
                    .objects
                    .values_mut()
                    .filter_map(|o| o.clear_damage(true).map(|amount| (o.id, amount)))
                    .collect();
                Ok(EventFacts {
                    expired_effects: expired,
                    cleared_damage: previous,
                    ..Default::default()
                })
            }
            _ => Err("not an effects event".into()),
        }
    }
    pub(super) fn write_damage(&mut self, tx: &DamageGroup) -> Result<EventFacts, String> {
        let mut actual = vec![];
        let mut source_appearances = BTreeMap::new();
        let mut cancelled = vec![];
        let mut totals: BTreeMap<(u8, u32), Quantity> = BTreeMap::new();
        let mut commanders: BTreeMap<(CardId, PlayerId), Quantity> = BTreeMap::new();
        for d in &tx.entries {
            if d.amount.is_negative() || d.original_amount <= Quantity::zero() {
                return Err("invalid final damage quantity".into());
            }
            if self.recipient_chooser(&d.recipient)?.is_none() {
                cancelled.push(d.id);
                continue;
            }
            if d.amount == Quantity::zero() {
                continue;
            }
            let key = match d.recipient {
                DamageRecipient::Player { player } => {
                    if tx.kind == DamageKind::Combat
                        && self
                            .state
                            .rules
                            .commanders
                            .history(d.source.object.card)
                            .is_some()
                    {
                        commanders
                            .entry((d.source.object.card, player))
                            .or_default()
                            .add(&d.amount)
                    }
                    (0, u32::from(player.0))
                }
                DamageRecipient::Permanent { object } => (1, object.card.0),
            };
            totals.entry(key).or_default().add(&d.amount);
            source_appearances.insert(d.id, self.damage_source_appearance(d)?);
            actual.push(ActualDamage {
                id: d.id,
                source: d.source.clone(),
                controller: d.controller,
                recipient: d.recipient,
                amount: d.amount.clone(),
            });
        }
        // The entire group was validated above, before any recipient/history write.
        let gain_prior = self.fork();
        let mut results = vec![];
        for ((kind, id), amount) in totals {
            if kind == 0 {
                let player = PlayerId(id as u8);
                let (previous, current) =
                    self.rules_mut().players[player.0 as usize].lose_life(&amount);
                results.push(DamageResult {
                    recipient: DamageRecipient::Player { player },
                    previous,
                    current,
                });
            } else {
                let object = self
                    .state
                    .rules
                    .objects
                    .get(&CardId(id))
                    .ok_or("missing final damage object")?
                    .id;
                if let Some(result) = self.apply_permanent_damage(object, &amount)? {
                    results.push(result);
                }
            }
        }
        // Freeze the balances for the native trace. Publication writes the
        // commander ledger from the same positive combat damage members.
        let mut commander_damage = vec![];
        for ((commander, recipient), amount) in commanders {
            let previous = self
                .state
                .rules
                .commanders
                .history(commander)
                .and_then(|h| h.combat_damage.get(&recipient))
                .cloned()
                .unwrap_or_default();
            let mut current = previous.clone();
            current.add(&amount);
            commander_damage.push(CommanderDamageResult {
                commander,
                recipient,
                amount,
                previous,
                current,
            });
        }
        let life_gains = self.damage_keywords(&actual, &source_appearances, &gain_prior)?;
        self.consume_prevention_shields(tx)?;
        Ok(EventFacts {
            damage: Some(DamageSettlement {
                transaction: tx.id,
                hits: actual,
                results,
                commander_damage,
                cancelled,
                life_gains,
            }),
            ..Default::default()
        })
    }
    pub(crate) fn validate_effect_state(&self) -> Result<(), String> {
        let rules = &self.state.rules;
        if rules.effects.len() + rules.pending_effects.len() > self.effect_limit() {
            return Err("effect capacity".into());
        }
        self.validate_durations()?;
        // Members of one simultaneous occurrence share a rules timestamp.
        // Effect IDs still order the records and are unique within the cohort.
        if !self
            .state
            .rules
            .effects
            .windows(2)
            .all(|rows| rows[0].id < rows[1].id && rows[0].timestamp <= rows[1].timestamp)
        {
            return Err("effect creation order invariant".into());
        }
        for e in rules.effects.iter().chain(&rules.pending_effects) {
            if !self.state.rules.timestamps.contains(e.timestamp)
                || e.id.0 >= self.state.rules.next_effect_id
                || e.origin.controller.0 >= 4
                || if e.extends_beyond_creation_turn() {
                    e.duration.turn == 0 || e.duration.turn > self.state.rules.turn.number
                } else {
                    e.duration.turn != self.state.rules.turn.number
                }
                || e.origin.source_handles.len() != 4
                || !self.state.rules.cards.contains_key(&e.origin.source.card)
            {
                return Err("effect state identity invariant".into());
            }
            if e.origin.stack_id.0 >= self.state.rules.next_stack_id
                // CR 712.18: only a transforming card's program can come
                // from a face other than the one its incarnation has.
                || (e.origin.source_face != e.origin.source.face
                    && !self.definition(e.origin.source.card)?.transforms())
            {
                return Err("effect origin stack identity invariant".into());
            }

            let programs = self.origin_programs(&e.origin)?;
            let instructions = programs
                .iter()
                .filter_map(|p| p.instructions.get(e.origin.cursor as usize));
            let mut bound = false;
            for instruction in instructions {
                bound |= match (instruction, &e.kind) {
                    (
                        kernel!(InstallReplacement { rule: mtg_contracts::kir::ReplacementRule::Destruction { what }, until: Until::EndOfTurn } @ source_block),
                        ResolvedEffectKind::RegenerationShield { target },
                    ) => {
                        *source_block == e.origin.source_block
                            && e.duration.until == Until::EndOfTurn
                            && self
                                .current(*target)
                                .is_ok_and(|o| o.zone == Zone::Battlefield)
                            && e.target_handles.len() == 4
                            && (0..4).all(|viewer| {
                                self.object_handle_id(PlayerId(viewer), *target).is_ok_and(
                                    |handle| *handle == e.target_handles[viewer as usize],
                                )
                            })
                            && match what {
                                SetExpr::One {
                                    object: Ref::Source,
                                } => *target == e.origin.source,
                                // CR 301.5f, 608.2h: the source's host, or its
                                // last known host, at resolution.
                                SetExpr::One {
                                    object: Ref::Target { .. } | Ref::AttachedTo,
                                } => true,
                                _ => false,
                            }
                    }
                    (
                        kernel!(Continuous { what, changes, until } @ source_block),
                        ResolvedEffectKind::Continuous {
                            targets,
                            changes: saved,
                            announced_x,
                        },
                    ) => {
                        *source_block == e.origin.source_block
                            && *until == e.duration.until
                            && self.valid_resolved_changes(e, changes, saved, announced_x.as_ref())
                            && if changes
                                .iter()
                                .any(|c| matches!(c, Change::PowerToughness { .. }))
                            {
                                self.valid_modify_capture(e, what, targets)
                            } else {
                                self.valid_continuous_capture(e, what, targets)
                            }
                            && (!changes
                                .iter()
                                .any(|c| matches!(c, Change::Controller { .. }))
                                || targets.iter().any(|&object| {
                                    self.current(object)
                                        .is_ok_and(|o| o.zone == Zone::Battlefield)
                                }))
                    }
                    // CR 608.2c: one member of a per-player control change
                    // ("each player gains control of all creatures they
                    // own") gives that live player the cards they own.
                    (
                        Instruction::Kernel {
                            node:
                                Node::ForEach {
                                    var,
                                    over: mtg_contracts::kir::Domain::Players { .. },
                                    body,
                                },
                            source_block,
                        },
                        ResolvedEffectKind::Continuous {
                            targets,
                            changes: saved,
                            announced_x: None,
                        },
                    ) => {
                        let duration = &e.duration.until;
                        let owner = PlayerExpr::Is {
                            who: Ref::BoundVar { id: *var },
                        };
                        matches!(&**body, Node::Do(Verb::Continuous {
                                what: what @ SetExpr::Matching { filter, .. },
                                changes,
                                until,
                            }) if until == duration
                                && matches!(changes.as_slice(), [Change::Controller { player }] if *player == owner)
                                && filter.0.contains(&Atom::OwnedBy { player: owner.clone() })
                                && self.valid_continuous_capture(e, what, targets))
                            && *source_block == e.origin.source_block
                            && matches!(saved.as_slice(), [ResolvedChange::Controller { player: recipient }]
                            if self.is_live(*recipient)
                                && targets.iter().all(|object| {
                                    self.state
                                        .rules
                                        .cards
                                        .get(&object.card)
                                        .is_some_and(|card| card.owner == *recipient)
                                }))
                            && targets.iter().any(|&object| {
                                self.current(object)
                                    .is_ok_and(|o| o.zone == Zone::Battlefield)
                            })
                    }
                    // CR 400.7: a permitted card that has since left exile is
                    // a new object; the record stays and no longer applies.
                    (
                        Instruction::Kernel { node, source_block },
                        ResolvedEffectKind::PlayPermission {
                            zone,
                            objects,
                            filter,
                            action: granted,
                        },
                    ) => {
                        *source_block == e.origin.source_block
                            && local_node(node, &|node| {
                                matches!(node, Node::Do(Verb::GrantPlay { what, action, until })
                                    if action == granted && *until == e.duration.until
                                        && self.valid_play_scope(what, e.origin.controller, *zone, objects, filter.as_ref(), false))
                            })
                            && objects.len() <= self.event_group_limit()
                            && objects.windows(2).all(|pair| pair[0] < pair[1])
                    }
                    (
                        kernel!(AdditionalLandPlays { amount, .. } @ source_block),
                        ResolvedEffectKind::AdditionalLandPlays { count },
                    ) => {
                        *source_block == e.origin.source_block
                            && e.duration.until == Until::EndOfTurn
                            && amount.as_fixed() == Some(count)
                            && *count > Quantity::zero()
                            && e.target_handles.is_empty()
                    }
                    // CR 400.7, 611.2c: a step inside an evaluated program
                    // on the exact successors a bound pool names, or on the
                    // battlefield set a sequence's first member captures,
                    // or on that set read by a later member (CR 608.2c).
                    (
                        Instruction::Kernel { node, source_block },
                        ResolvedEffectKind::Continuous {
                            targets,
                            changes: saved,
                            announced_x: None,
                        },
                    ) if node.verb().is_none() => {
                        *source_block == e.origin.source_block
                            && local_node(node, &|node| {
                                matches!(node, Node::Do(Verb::Continuous {
                                    what: what @ (SetExpr::Pool { pool: Ref::BoundVar { .. } }
                                        | SetExpr::Matching { zone: ZoneExpr::Battlefield, .. }
                                        | SetExpr::Pool { pool: Ref::StepResult { step: 0, role: StepRole::Objects } }),
                                    changes,
                                    until,
                                }) if *until == e.duration.until
                                    && self.valid_resolved_changes(e, changes, saved, None)
                                    && if changes
                                        .iter()
                                        .any(|c| matches!(c, Change::PowerToughness { .. }))
                                    {
                                        self.valid_modify_capture(e, what, targets)
                                    } else {
                                        self.valid_continuous_capture(e, what, targets)
                                    })
                            })
                    }
                    (
                        kernel!(InstallReplacement { rule: mtg_contracts::kir::ReplacementRule::Damage { prevention }, until: Until::EndOfTurn } @ source_block),
                        kind @ ResolvedEffectKind::PreventDamage {
                            kind: saved_kind,
                            to,
                            by,
                            remaining,
                        },
                    ) => {
                        use mtg_contracts::kir::{PreventionShield, PreventionSources};
                        let known =
                            |object: &ObjectId| self.state.rules.cards.contains_key(&object.card);
                        *source_block == e.origin.source_block
                            && e.duration.until == Until::EndOfTurn
                            && *saved_kind == prevention.kind
                            && to.is_some() == prevention.to.is_some()
                            && match to {
                                Some(TargetEntity::Player { player }) => player.0 < 4,
                                Some(TargetEntity::Object { object }) => known(object),
                                None => true,
                            }
                            && match (&prevention.by, by) {
                                (None, None) => true,
                                (
                                    Some(PreventionSources::One { .. }),
                                    Some(damage_rules::PreventedSources::One { object }),
                                ) => known(object),
                                (
                                    Some(PreventionSources::Matching { filter }),
                                    Some(damage_rules::PreventedSources::Matching {
                                        filter: saved,
                                    }),
                                ) => filter == saved,
                                _ => false,
                            }
                            && match (&prevention.shield, remaining) {
                                (PreventionShield::All, None) => true,
                                (PreventionShield::Next { amount }, Some(left)) => {
                                    *left > Quantity::zero() && left <= amount
                                }
                                _ => false,
                            }
                            && e.target_handles.len()
                                == if Self::prevention_object(kind).is_some() {
                                    4
                                } else {
                                    0
                                }
                    }
                    (
                        kernel!(RestrictCombat { affects, restriction, .. } @ source_block),
                        ResolvedEffectKind::CombatProhibition {
                            affects: saved_scope,
                            restriction: saved_restriction,
                        },
                    ) => {
                        use CombatProhibitionScope as S;
                        *source_block == e.origin.source_block
                            && e.duration.until == Until::EndOfTurn
                            && restriction == saved_restriction
                            && match (affects, saved_scope) {
                                (
                                    S::Target {
                                        target: Ref::Target { .. } | Ref::AttachedTo,
                                    },
                                    S::Target { target },
                                ) => {
                                    e.target_handles.len() == 4
                                        && self.state.rules.cards.contains_key(&target.card)
                                }
                                // CR 611.2c: the ability's own source.
                                (
                                    S::Target {
                                        target: Ref::Source,
                                    },
                                    S::Target { target },
                                ) => {
                                    *target == e.origin.source
                                        && e.target_handles.len() == 4
                                        && self.state.rules.cards.contains_key(&target.card)
                                }
                                (S::Creatures {}, S::Creatures {})
                                | (S::CreaturesWithoutFlying {}, S::CreaturesWithoutFlying {}) => {
                                    e.target_handles.is_empty()
                                }
                                _ => false,
                            }
                    }
                    _ => false,
                };
            }
            if !bound {
                return Err("effect definition/provenance invariant".into());
            }
        }

        Ok(())
    }

    /// CR 611.2b: a started "as long as" effect's bound holds, since the end
    /// pass runs after every event batch. A pending one exists only during
    /// the resolution that created it, with its bound false, and every
    /// effect ID is unique across both lists.
    fn validate_durations(&self) -> Result<(), String> {
        let rules = &self.state.rules;
        let holds = |effect: &ResolvedEffect| match &effect.duration.until {
            Until::AsLongAs { cond } => self
                .evaluate_condition(
                    &CondCtx::Effect {
                        source: effect.origin.source,
                        controller: effect.origin.controller,
                    },
                    cond,
                )
                .map(Some),
            _ => Ok(None),
        };
        for effect in &rules.effects {
            if holds(effect)? == Some(false) {
                return Err("ended duration invariant".into());
            }
        }
        if rules.pending_effects.is_empty() {
            return Ok(());
        }
        // CR 611.2b: a pending effect waits only inside the resolution that
        // created it; `finish_spell` discards any whose bound never held.
        let resolving = |id| rules.frame.holds(&rules.frames, id);
        let mut ids: BTreeSet<_> = rules.effects.iter().map(|effect| effect.id).collect();
        if !rules
            .pending_effects
            .windows(2)
            .all(|rows| rows[0].id < rows[1].id)
        {
            return Err("pending effect order invariant".into());
        }
        for effect in &rules.pending_effects {
            if !resolving(effect.origin.stack_id)
                || holds(effect)? != Some(false)
                || !ids.insert(effect.id)
            {
                return Err("pending duration invariant".into());
            }
        }
        Ok(())
    }

    /// CR 608.2h, 611.2c-d: each saved change is its KIR change with every
    /// amount read once. A fixed or X amount is re-derived exactly; a count
    /// keeps its sign, and replay authenticates its value.
    fn valid_resolved_changes(
        &self,
        effect: &ResolvedEffect,
        changes: &[Change],
        saved: &[ResolvedChange],
        announced_x: Option<&Quantity>,
    ) -> bool {
        // The value `amount` reads with `x` as the announced X, when it
        // reads nothing else.
        fn derived(amount: &Amount, x: Option<&Quantity>) -> Option<Quantity> {
            match amount {
                Amount::Fixed { value } => Some(value.clone()),
                Amount::Var {
                    of: Ref::AnnouncedX,
                } => x.cloned(),
                Amount::Times { factor, of } => {
                    let mut value = derived(of, x)?;
                    value.multiply(factor);
                    Some(value)
                }
                _ => None,
            }
        }
        let delta = |amount: &Amount, value: &Quantity| match derived(amount, announced_x) {
            Some(expected) => expected == *value,
            None => {
                if amount.sign_split().0 {
                    *value <= Quantity::zero()
                } else {
                    !value.is_negative()
                }
            }
        };
        let base = |amount: &Option<Amount>, value: &Option<Quantity>| match (amount, value) {
            (None, None) => true,
            (Some(amount), Some(value)) => match derived(amount, announced_x) {
                Some(expected) => expected == *value,
                None => !value.is_negative(),
            },
            _ => false,
        };
        changes.len() == saved.len()
            && changes.iter().any(Self::reads_announced_x)
                == announced_x.is_some_and(|x| !x.is_negative())
            && changes
                .iter()
                .zip(saved)
                .all(|(change, saved)| match (change, saved) {
                    (
                        Change::PowerToughness { power, toughness },
                        ResolvedChange::PowerToughness {
                            power: p,
                            toughness: t,
                        },
                    ) => delta(power, p) && delta(toughness, t),
                    (
                        Change::SetPowerToughness { power, toughness },
                        ResolvedChange::SetPowerToughness {
                            power: p,
                            toughness: t,
                        },
                    ) => base(power, p) && base(toughness, t) && (power != toughness || p == t),
                    (
                        Change::Controller { player },
                        ResolvedChange::Controller { player: recipient },
                    ) => {
                        self.is_live(*recipient)
                            && match player {
                                PlayerExpr::Is {
                                    who: Ref::Controller { .. },
                                } => *recipient == effect.origin.controller,
                                PlayerExpr::Is {
                                    who: Ref::Target { .. },
                                } => true,
                                _ => false,
                            }
                    }
                    (change, saved) => {
                        Self::fixed_resolved_change(change).is_ok_and(|c| c.as_ref() == Some(saved))
                    }
                })
    }

    /// Structural validation for a captured set. Replay authenticates the
    /// exact membership at resolution (CR 611.2c).
    fn valid_set_effect_targets(
        &self,
        effect: &ResolvedEffect,
        targets: &[ObjectId],
        admissible: impl Fn(&Characteristics) -> bool,
    ) -> bool {
        effect.target_handles.len() == targets.len() * 4
            && targets.len() <= self.event_group_limit()
            && targets.iter().collect::<BTreeSet<_>>().len() == targets.len()
            && targets.iter().all(|object| {
                self.state.rules.cards.contains_key(&object.card)
                    && self
                        .copiable_definition(object)
                        .is_ok_and(|definition| admissible(&definition.characteristics))
            })
    }

    /// CR 608.2c, 611.2c: a later sequence member's effect over the set
    /// the sequence's first member captured. That member's effect came
    /// first from the same resolution and instruction, lasts as long and
    /// holds every target: a member between them may have removed some
    /// objects, never added one.
    fn captured_by_sibling(&self, effect: &ResolvedEffect, targets: &[ObjectId]) -> bool {
        let rules = &self.state.rules;
        rules.effects.iter().chain(&rules.pending_effects).any(|producer| {
            producer.id < effect.id
                && producer.origin.stack_id == effect.origin.stack_id
                && producer.origin.cursor == effect.origin.cursor
                && producer.origin.source_block == effect.origin.source_block
                && producer.duration.until == effect.duration.until
                && matches!(&producer.kind, ResolvedEffectKind::Continuous { targets: captured, .. }
                    if targets.iter().all(|target| captured.contains(target)))
        })
    }

    // CR 110.4: a permanent capture admits printed permanent types only.
    fn valid_permanent_capture(&self, effect: &ResolvedEffect, targets: &[ObjectId]) -> bool {
        self.valid_set_effect_targets(effect, targets, |printed| {
            matches!(
                printed.kind,
                CardKind::Creature
                    | CardKind::Artifact
                    | CardKind::Enchantment
                    | CardKind::Land
                    | CardKind::Planeswalker
            )
        })
    }

    fn valid_modify_capture(
        &self,
        effect: &ResolvedEffect,
        what: &SetExpr,
        targets: &[ObjectId],
    ) -> bool {
        self.valid_continuous_capture(effect, what, targets)
            // CR 608.2b, 611.2c: the checker admits creature targets and
            // matching creature sets for these modifications. The source,
            // the event object and the last-known host can be noncreatures
            // at capture (CR 208.3a, 608.2h, 704.5m). Replay proves the
            // exact recipient and its legality at resolution.
            && (!matches!(
                what,
                SetExpr::One { object: Ref::Target { .. } }
                    | SetExpr::Targets { .. }
                    | SetExpr::Matching { .. }
            ) || targets.iter().all(|object| {
                self.object_creature_possible(*object).unwrap_or(false)
            }))
    }

    fn valid_continuous_capture(
        &self,
        effect: &ResolvedEffect,
        what: &SetExpr,
        targets: &[ObjectId],
    ) -> bool {
        !targets.is_empty()
            && self.valid_permanent_capture(effect, targets)
            && targets.iter().all(|id| {
                self.state.rules.objects.get(&id.card).map_or_else(
                    || {
                        self.state.rules.tokens.contains_key(&id.card)
                            || !self.is_live(self.state.rules.cards[&id.card].owner)
                    },
                    |current| {
                        id.incarnation < current.id.incarnation
                            || (current.id == *id && current.zone == Zone::Battlefield)
                    },
                )
            })
            && match what {
                SetExpr::One {
                    object: Ref::Source,
                } => targets == [effect.origin.source],
                // CR 603.2, 608.2c: the one object a trigger's event
                // names ("whenever a creature attacks, it gets ...").
                SetExpr::One {
                    object: Ref::Target { .. } | Ref::EventObject { .. } | Ref::AttachedTo,
                } => targets.len() == 1,
                // CR 115.3, 608.2b: distinct members of the announced group,
                // at most one per slot.
                SetExpr::Targets { slots } => {
                    targets.len() <= slots.len()
                        && targets
                            .iter()
                            .enumerate()
                            .all(|(i, t)| !targets[..i].contains(t))
                }
                SetExpr::Pool {
                    pool: Ref::BoundVar { .. },
                } => targets.windows(2).all(|pair| pair[0] < pair[1]),
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                } => targets.windows(2).all(|w| w[0].card < w[1].card),
                SetExpr::Pool {
                    pool:
                        Ref::StepResult {
                            step: 0,
                            role: StepRole::Objects,
                        },
                } => {
                    targets.windows(2).all(|pair| pair[0] < pair[1])
                        && self.captured_by_sibling(effect, targets)
                }
                _ => false,
            }
    }
}

impl RulesTxn {
    /// Returns the live keys it published handles for. They depend on rules
    /// state alone, so one publication reuses them for every viewer.
    pub(crate) fn refresh_effect_handles(&mut self) -> Result<Vec<EffectKey>, String> {
        let keys = self.published_effect_keys();
        // A printed keyword is already on the public creature. Only a pending
        // damage occurrence needs a command handle for the affected controller.
        let mut intrinsic: [Vec<EffectKey>; 4] = Default::default();
        if let Ok(tx) = self.pending_damage() {
            let statics = self.static_damage_keys()?;
            for d in &tx.entries {
                let Some(controller) = self.recipient_chooser(&d.recipient)? else {
                    continue;
                };
                if d.amount <= Quantity::zero() {
                    continue;
                }
                let handles = intrinsic
                    .get_mut(controller.0 as usize)
                    .ok_or("invalid protection controller")?;
                for key in self
                    .intrinsic_protection_keys(&d.recipient)?
                    .into_iter()
                    .chain(statics.iter().cloned())
                {
                    let candidate = DamageEffectCandidate {
                        effect: key.clone(),
                        damage: d.id,
                    };
                    if !handles.contains(&key) && self.damage_application(tx, &candidate).is_ok() {
                        handles.push(key);
                    }
                }
            }
        }
        let damages = self
            .pending_damage()
            .ok()
            .map(|tx| tx.entries.iter().map(|d| (tx.id, d.id)).collect::<Vec<_>>())
            .unwrap_or_default();
        for (v, intrinsic) in intrinsic.iter().enumerate() {
            let k = &mut self.state.knowledge.visibility[v];
            k.effect_handles
                .retain(|(key, _)| keys.contains(key) || intrinsic.contains(key));
            k.damage_handles.retain(|(key, _)| damages.contains(key));
            for key in keys.iter().chain(intrinsic) {
                if !k.effect_handles.iter().any(|(id, _)| id == key) {
                    let handle = publish::HandleId::new(
                        v as u8,
                        k.next_effect_handle,
                        k.namespace.as_deref(),
                    );
                    k.next_effect_handle = k
                        .next_effect_handle
                        .checked_add(1)
                        .ok_or("effect handle limit")?;
                    k.effect_handles.push((key.clone(), handle));
                }
            }
            for key in &damages {
                if !k.damage_handles.iter().any(|(id, _)| id == key) {
                    let handle = DamageHandle(k.scoped(format!("v{v}-d{}", k.next_damage_handle)));
                    k.next_damage_handle = k
                        .next_damage_handle
                        .checked_add(1)
                        .ok_or("damage handle limit")?;
                    k.damage_handles.push((*key, handle));
                }
            }
        }
        Ok(keys)
    }
    pub(crate) fn effect_handle(
        &self,
        viewer: PlayerId,
        key: &EffectKey,
    ) -> Result<EffectHandle, String> {
        self.effect_handle_id(viewer, key).map(EffectHandle::from)
    }

    pub(super) fn effect_handle_id(
        &self,
        viewer: PlayerId,
        key: &EffectKey,
    ) -> Result<&publish::HandleId<b'e'>, String> {
        self.state
            .knowledge
            .visibility
            .get(viewer.0 as usize)
            .and_then(|k| {
                k.effect_handles
                    .iter()
                    .find(|(id, _)| id == key)
                    .map(|(_, h)| h)
            })
            .ok_or_else(|| "unknown visible effect".into())
    }
    fn effect_origin_view<O: for<'a> From<&'a publish::StoredObjectHandle>>(
        &self,
        viewer: PlayerId,
        key: &EffectKey,
    ) -> Result<VisibleEffectSource<O>, String> {
        let (source, controller, announced) = match key {
            EffectKey::IntrinsicProtectionFromEverything { source }
            | EffectKey::IntrinsicProtectionFromColor { source, .. }
            | EffectKey::StaticAbility { source, .. } => (
                *source,
                self.current(*source)?.controller,
                self.object_handle_id(viewer, *source).map(O::from)?,
            ),
            EffectKey::Resolved { id } => {
                let (e, _) = self.effect_row(*id).ok_or("missing visible effect")?;
                (
                    e.origin.source,
                    e.origin.controller,
                    e.origin
                        .source_handles
                        .get(viewer.0 as usize)
                        .ok_or("missing effect source reference")?
                        .into(),
                )
            }
        };
        Ok(VisibleEffectSource {
            source: VisibleTarget {
                announced,
                current: self.object_handle_id(viewer, source).map(O::from).ok(),
            },
            oracle_id: if matches!(key, EffectKey::IntrinsicProtectionFromColor { .. }) {
                self.visible_ability_oracle_id(source)?.into()
            } else {
                self.state
                    .rules
                    .cards
                    .get(&source.card)
                    .ok_or("missing physical effect source")?
                    .oracle_id
                    .clone()
            },
            controller,
        })
    }
    pub(crate) fn visible_effect(
        &self,
        viewer: PlayerId,
        key: &EffectKey,
    ) -> Result<VisibleEffect, String> {
        self.project_effect(viewer, key)
    }

    fn project_effect<
        H: for<'a> From<&'a publish::HandleId<b'e'>>,
        O: for<'a> From<&'a publish::StoredObjectHandle>,
    >(
        &self,
        viewer: PlayerId,
        key: &EffectKey,
    ) -> Result<VisibleEffect<H, O>, String> {
        let handle = H::from(self.effect_handle_id(viewer, key)?);
        let origin = self.effect_origin_view(viewer, key)?;
        let EffectKey::Resolved { id } = key else {
            return Err("intrinsic prevention is visible on the damage occurrence".into());
        };
        let (e, pending) = self.effect_row(*id).ok_or("missing effect row")?;
        let duration = {
            let turn = e.duration.turn;
            let player = e.origin.controller;
            match &e.duration.until {
                Until::EndOfTurn => VisibleDuration::EndOfTurn { turn },
                Until::EndOfCombat => VisibleDuration::EndOfCombat { turn },
                Until::ControllerNextTurn => VisibleDuration::UntilTurnOf { player },
                Until::EndOfControllerNextTurn => VisibleDuration::ThroughTurnOf { player },
                Until::AsLongAs { cond } => VisibleDuration::AsLongAs {
                    cond: cond.clone(),
                    pending,
                },
                Until::Indefinite => VisibleDuration::Indefinite {},
            }
        };
        let target_view = |object| -> Result<VisibleTarget<O>, String> {
            Ok(VisibleTarget {
                announced: e
                    .target_handles
                    .get(viewer.0 as usize)
                    .ok_or("missing historical effect target")?
                    .into(),
                current: self.object_handle_id(viewer, object).map(O::from).ok(),
            })
        };
        let set_views = |targets: &[ObjectId]| -> Result<Vec<VisibleTarget<O>>, String> {
            targets
                .iter()
                .enumerate()
                .map(|(i, o)| {
                    Ok(VisibleTarget {
                        announced: e
                            .target_handles
                            .get(i * 4 + viewer.0 as usize)
                            .ok_or("missing set historical handle")?
                            .into(),
                        current: self.object_handle_id(viewer, *o).map(O::from).ok(),
                    })
                })
                .collect()
        };
        Ok(match &e.kind {
            ResolvedEffectKind::Continuous {
                targets, changes, ..
            } => VisibleEffect::Continuous {
                handle,
                origin,
                targets: set_views(targets)?,
                changes: changes.clone(),
                duration,
            },
            ResolvedEffectKind::CombatProhibition {
                affects,
                restriction,
            } => {
                use CombatProhibitionScope as S;
                VisibleEffect::CombatProhibition {
                    handle,
                    origin,
                    affects: match affects {
                        S::Target { target } => S::Target {
                            target: target_view(*target)?,
                        },
                        S::Creatures {} => S::Creatures {},
                        S::CreaturesWithoutFlying {} => S::CreaturesWithoutFlying {},
                    },
                    restriction: *restriction,
                    duration,
                }
            }
            ResolvedEffectKind::RegenerationShield { target } => {
                VisibleEffect::RegenerationShield {
                    handle,
                    origin,
                    target: target_view(*target)?,
                    duration,
                }
            }

            ResolvedEffectKind::PreventDamage {
                kind,
                to,
                by,
                remaining,
            } => VisibleEffect::PreventDamage {
                handle,
                origin,
                kind: *kind,
                to_player: match to {
                    Some(TargetEntity::Player { player }) => Some(*player),
                    _ => None,
                },
                to_object: match to {
                    Some(TargetEntity::Object { object }) => Some(target_view(*object)?),
                    _ => None,
                },
                by_object: match by {
                    Some(damage_rules::PreventedSources::One { object }) => {
                        Some(target_view(*object)?)
                    }
                    _ => None,
                },
                by_filter: match by {
                    Some(damage_rules::PreventedSources::Matching { filter }) => {
                        Some(filter.clone())
                    }
                    _ => None,
                },
                remaining: remaining.clone(),
                duration,
            },
            ResolvedEffectKind::AdditionalLandPlays { count } => {
                VisibleEffect::AdditionalLandPlays {
                    handle,
                    origin,
                    count: count.clone(),
                    duration,
                }
            }
            ResolvedEffectKind::PlayPermission {
                zone,
                objects,
                filter,
                action,
            } => VisibleEffect::PlayPermission {
                handle,
                origin,
                targets: set_views(objects)?,
                zone: *zone,
                filter: filter.clone(),
                action: *action,
                duration,
            },
        })
    }
    #[cfg(feature = "testkit")]
    pub(crate) fn visible_effects(&self, viewer: PlayerId) -> Result<Vec<VisibleEffect>, String> {
        self.visible_effects_from(viewer, &self.published_effect_keys())
    }
    /// `keys` are `published_effect_keys()` of this unchanged rules state.
    pub(super) fn visible_effects_from<
        H: for<'a> From<&'a publish::HandleId<b'e'>>,
        O: for<'a> From<&'a publish::StoredObjectHandle>,
    >(
        &self,
        viewer: PlayerId,
        keys: &[EffectKey],
    ) -> Result<Vec<VisibleEffect<H, O>>, String> {
        keys.iter()
            .map(|key| self.project_effect(viewer, key))
            .collect()
    }
    pub(crate) fn visible_damage_effect_candidate(
        &self,
        viewer: PlayerId,
        pair: &DamageEffectCandidate,
    ) -> Result<VisibleDamageEffectCandidate, String> {
        let tx = self.pending_damage()?;
        let a = self.damage_application(tx, pair)?;
        let d = tx
            .entries
            .iter()
            .find(|d| d.id == pair.damage)
            .ok_or("missing damage occurrence")?;
        let kind = match pair.effect {
            EffectKey::IntrinsicProtectionFromEverything { .. } => {
                DamageEffectKind::ProtectionFromEverything
            }
            EffectKey::IntrinsicProtectionFromColor { .. } => DamageEffectKind::ProtectionFromColor,
            EffectKey::StaticAbility { source, ability } => match self
                .live_damage_rule(source, ability)?
                .ok_or("missing static damage rule")?
                .1
            {
                mtg_contracts::kir::StaticRule::ModifyDamage { .. } => {
                    DamageEffectKind::ModifyDamage
                }
                _ => DamageEffectKind::PreventDamage,
            },
            EffectKey::Resolved { id } => match self
                .state
                .rules
                .effects
                .iter()
                .find(|e| e.id == id)
                .ok_or("missing applicable effect")?
                .kind
            {
                ResolvedEffectKind::Continuous { .. } => DamageEffectKind::ProtectionFromEachColor,
                ResolvedEffectKind::PreventDamage { .. } => DamageEffectKind::PreventDamage,

                _ => return Err("non-damage effect in choice".into()),
            },
        };
        // The grant supplies the durable effect handle. The creature that
        // actually has protection is the source of this prevention ability.
        let origin = if kind == DamageEffectKind::ProtectionFromEachColor {
            let DamageRecipient::Permanent { object } = d.recipient else {
                return Err("protection requires a creature recipient".into());
            };
            let handle = self.handle_for(viewer, object)?;
            VisibleEffectSource {
                source: VisibleTarget {
                    announced: handle.clone(),
                    current: Some(handle),
                },
                // CR 708.5: a face-down creature's identity stays hidden.
                oracle_id: self.visible_ability_oracle_id(object)?.to_owned(),
                controller: self.current(object)?.controller,
            }
        } else {
            self.effect_origin_view(viewer, &pair.effect)?
        };

        let label = match pair.effect {
            EffectKey::IntrinsicProtectionFromColor { color, .. } => {
                fixed_color_protection::color_name(color)
                    .map(|name| format!("Protection from {name}"))
            }
            _ => self
                .effect_decision_context(viewer, &pair.effect)
                .and_then(|c| c.instruction.map(|i| i.text)),
        };
        Ok(VisibleDamageEffectCandidate {
            label,
            effect: self.effect_handle(viewer, &pair.effect)?,
            damage: self
                .state
                .knowledge
                .visibility
                .get(viewer.0 as usize)
                .and_then(|k| {
                    k.damage_handles
                        .iter()
                        .find(|(id, _)| *id == (tx.id, pair.damage))
                        .map(|(_, h)| h.clone())
                })
                .ok_or("missing damage handle")?,
            kind,
            effect_source: origin.source,
            effect_oracle_id: origin.oracle_id,
            effect_controller: origin.controller,
            damage_source: VisibleTarget {
                announced: d
                    .source_handles
                    .get(viewer.0 as usize)
                    .ok_or("missing damage source reference")?
                    .into(),
                current: self.handle_for(viewer, d.source.object).ok(),
            },
            damage_oracle_id: self
                .state
                .rules
                .cards
                .get(&d.source.object.card)
                .ok_or("missing physical damage source")?
                .oracle_id
                .clone(),
            amount_before: a.before.clone(),
            amount_after: a.after,
        })
    }
    pub(crate) fn resolve_damage_effect_pair(
        &self,
        viewer: PlayerId,
        effect: &EffectHandle,
        damage: &DamageHandle,
    ) -> Result<(EffectKey, DamageId), String> {
        let k = self
            .state
            .knowledge
            .visibility
            .get(viewer.0 as usize)
            .ok_or("invalid viewer")?;
        let handle = publish::HandleId::parse(&effect.0);
        let effect = k
            .effect_handles
            .iter()
            .find(|(_, h)| *h == handle)
            .map(|(k, _)| k.clone())
            .ok_or("invalid effect handle")?;
        let tx = self.pending_damage()?;
        let damage = k
            .damage_handles
            .iter()
            .find(|((id, _), h)| *id == tx.id && h == damage)
            .map(|((_, d), _)| *d)
            .ok_or("invalid damage handle")?;
        Ok((effect, damage))
    }
}

impl RulesTxn {
    fn catalog_verbs(&self) -> impl Iterator<Item = &mtg_contracts::kir::Verb> {
        self.prepared.catalog.definitions.iter().flat_map(|d| {
            d.spell_programs()
                .chain(d.activated.iter().flat_map(|ability| ability.programs()))
                .chain(d.triggered.iter().flat_map(|ability| ability.programs()))
                .flat_map(|p| &p.instructions)
                .filter_map(Instruction::verb)
        })
    }

    /// Every change a continuous static ability of the catalog can make.
    fn static_change_vocabulary(&self) -> impl Iterator<Item = &Change> {
        self.prepared
            .catalog
            .definitions
            .iter()
            .flat_map(|d| &d.static_abilities)
            .filter_map(|a| match &a.effect {
                StaticEffect::Continuous { changes, .. } => Some(changes),
                _ => None,
            })
            .flatten()
    }

    /// Every change a resolving continuous effect of the catalog can make.
    fn resolved_change_vocabulary(&self) -> impl Iterator<Item = &Change> {
        self.catalog_verbs()
            .filter_map(|verb| match verb {
                Verb::Continuous { changes, .. } => Some(changes),
                _ => None,
            })
            .flatten()
    }

    /// Every change a static or resolving continuous effect can make.
    fn continuous_change_vocabulary(&self) -> impl Iterator<Item = &Change> {
        self.static_change_vocabulary()
            .chain(self.resolved_change_vocabulary())
    }

    // CR 510.2, 613.1f: the captured keywords include resolved and static
    // grants. A static grant can disappear after capture. Admission bounds
    // the historical vocabulary, and restore replays the actual capture.
    fn historical_granted_keyword(&self, keyword: KeywordAbility) -> bool {
        self.continuous_change_vocabulary().any(|change| {
            matches!(change, Change::AddKeywords { keywords } if keywords.contains(&keyword))
        })
    }

    /// Structural lower bound for witnesses that retain only an identity.
    /// The replay journal authenticates the exact layer-4 history.
    pub(super) fn historical_creature_possible(&self, printed: &Characteristics) -> bool {
        // CR 110.4, 613.1d: only a layer-4 effect makes a noncreature a creature;
        // instants and sorceries never become permanents.
        printed.has_type(CardKind::Creature)
            || (!matches!(printed.kind, CardKind::Instant | CardKind::Sorcery)
                && self.continuous_change_vocabulary().any(|change| {
                    matches!(change, Change::AddTypes { kinds } if kinds.contains(&CardKind::Creature))
                }))
    }

    /// `historical_creature_possible` for one object: also a card with morph,
    /// which may have been a face-down 2/2 creature when the history was
    /// made (CR 708.2a, 708.8). Replay authenticates which it was.
    pub(super) fn object_creature_possible(&self, object: ObjectId) -> Result<bool, String> {
        Ok(
            self.historical_creature_possible(&self.copiable_definition(object)?.characteristics)
                || self.definition(object.card)?.face_down.is_some(),
        )
    }

    /// `validate_characteristic_identity` for captured facts, whose transform
    /// count names the face they were captured with (CR 712.18).
    /// CR 122.1, 608.2h: retained counters feed last-known reads, so they
    /// hold only admitted kinds, exactly as a permanent's own counters do.
    pub(crate) fn validate_fact_counters(fact: &ObjectBefore) -> Result<(), String> {
        if !tokens::counter_kinds_admitted(&fact.counters) {
            return Err("captured counter kind admission".into());
        }
        if fact.plus_one_counters.is_negative()
            || fact.loyalty_counters.is_negative()
            || !tokens::counter_stacks_valid(&fact.counters)
        {
            return Err("captured counter facts".into());
        }
        Ok(())
    }

    pub(crate) fn validate_fact_identity(&self, fact: &ObjectBefore) -> Result<(), String> {
        Self::validate_fact_counters(fact)?;
        self.validate_characteristic_identity(
            fact.object,
            fact.transforms,
            fact.face_down,
            fact.zone,
            &fact.characteristics,
        )
    }

    // Copiable identity is immutable within each incarnation except for the
    // face a transforming permanent has up, which `transforms` records.
    // Independent replay proves the continuous changes present at the
    // capture boundary.
    pub(crate) fn validate_characteristic_identity(
        &self,
        source: ObjectId,
        transforms: u32,
        face_down: bool,
        zone: Zone,
        c: &Characteristics,
    ) -> Result<(), String> {
        let definition = self.definition(source.card)?;
        if transforms > 0 && !definition.transforms() {
            return Err("captured facts transformed a card that does not transform".into());
        }
        // CR 708.2: face-down facts have the face-down copiable values.
        if face_down && (transforms > 0 || definition.face_down.is_none()) {
            return Err("captured face-down facts for a card that cannot be face down".into());
        }
        let face = self.fact_definition(source, transforms, face_down)?;
        let mut base = if definition.layout == FaceLayout::Split && zone != Zone::Stack {
            if source.face != CardFace::Front {
                return Err("captured split half outside the stack".into());
            }
            definition.card_characteristics().into_owned()
        } else {
            face.characteristics.clone()
        };
        // CR 208.3: on the battlefield only a creature has power and toughness;
        // elsewhere an object has its printed values.
        let has_stats =
            c.has_type(CardKind::Creature) || (zone != Zone::Battlefield && base.power.is_some());
        if has_stats != c.power.is_some() || c.power.is_some() != c.toughness.is_some() {
            return Err("modified source has invalid stat shape".into());
        }
        // Replay authenticates which provider existed at the original capture.
        base.power = c.power.clone();
        base.toughness = c.toughness.clone();
        let vocabulary = || self.continuous_change_vocabulary();
        let creature_subtypes_set = || {
            vocabulary().any(|change| {
                matches!(
                    change,
                    Change::Subtypes {
                        op: SubtypeOp::Set,
                        family: SubtypeFamily::Creature,
                        ..
                    }
                )
            })
        };
        // CR 205.1a, 305.7: admitted type replacement can change any card
        // type or subtype to one its vocabulary names; replay proves which.
        fn replaced(change: &Change) -> Option<(&[CardKind], &[String])> {
            match change {
                Change::SetCardTypes { kinds } => Some((kinds.as_slice(), &[])),
                Change::Subtypes {
                    op: SubtypeOp::Set,
                    subtypes,
                    ..
                } => Some((&[], subtypes.as_slice())),
                Change::RemoveCardTypes { .. } => Some((&[], &[])),
                _ => None,
            }
        }
        if vocabulary().any(|change| replaced(change).is_some()) {
            let kinds_ok = std::iter::once(c.kind)
                .chain(c.additional_types.iter().copied())
                .all(|kind| {
                    base.has_type(kind)
                        || vocabulary().any(|change| match change {
                            Change::AddTypes { kinds } => kinds.contains(&kind),
                            other => replaced(other).is_some_and(|(k, _)| k.contains(&kind)),
                        })
                });
            let subtypes_ok = c.subtypes.iter().all(|s| {
                base.subtypes.contains(s)
                    || vocabulary().any(|change| match change {
                        Change::Subtypes {
                            op: SubtypeOp::Add,
                            subtypes,
                            ..
                        } => subtypes.contains(s),
                        other => replaced(other).is_some_and(|(_, names)| names.contains(s)),
                    })
            });
            if !kinds_ok
                || !subtypes_ok
                || c.additional_types.contains(&c.kind)
                || c.additional_types
                    .windows(2)
                    .any(|kinds| kinds[0] >= kinds[1])
            {
                return Err("historical type outside admitted type replacement".into());
            }
            base.kind = c.kind;
            base.additional_types.clone_from(&c.additional_types);
            base.subtypes.clone_from(&c.subtypes);
            base.all_creature_types = c.all_creature_types;
        }
        if (base.additional_types != c.additional_types || base.colors != c.colors)
            && (base.additional_types.iter().any(|kind| !c.has_type(*kind))
                || c.additional_types.contains(&c.kind)
                || c.additional_types.windows(2).any(|kinds| kinds[0] >= kinds[1])
                || c.additional_types.iter().any(|kind| {
                    !base.has_type(*kind)
                        && !vocabulary().any(|change| matches!(change, Change::AddTypes { kinds } if kinds.contains(kind)))
                })
                || (base.colors != c.colors
                    && !vocabulary().any(|change| matches!(change, Change::SetColors { colors } if *colors == c.colors))))
        {
            return Err("historical type or color outside admitted static changes".into());
        }
        if base.subtypes != c.subtypes {
            // CR 205.3d: an object has creature types only while it is a creature.
            if !c.has_type(CardKind::Creature)
                || c.subtypes.iter().any(|s| {
                    !base.subtypes.contains(s)
                        && !vocabulary().any(|change| {
                            matches!(change, Change::Subtypes { family: SubtypeFamily::Creature, subtypes, .. } if subtypes.contains(s))
                        })
                })
                || base.subtypes.iter().any(|s| {
                    !c.subtypes.contains(s)
                        && (!mtg_contracts::kir::is_creature_subtype(s) || !creature_subtypes_set())
                })
            {
                return Err("historical subtype outside admitted animation".into());
            }
            base.subtypes.clone_from(&c.subtypes);
        }
        // CR 613.1d: a layer-4 static can make the object every creature
        // type, and a resolved creature-subtype replacement can remove it.
        if base.all_creature_types != c.all_creature_types {
            let gained = c.all_creature_types
                && vocabulary().any(|change| matches!(change, Change::AllCreatureTypes));
            let lost = !c.all_creature_types && creature_subtypes_set();
            if !gained && !lost {
                return Err("historical creature types outside admitted changes".into());
            }
            base.all_creature_types = c.all_creature_types;
        }
        base.additional_types.clone_from(&c.additional_types);
        base.colors.clone_from(&c.colors);
        if base != *c {
            return Err("modified source changed printed identity".into());
        }
        Ok(())
    }
    // CR 104.3a/800.4a, 510.2, 608.2h: from attachments-v1 an Aura owned by
    // another player can leave with its conceding owner while prepared damage
    // awaits a choice. The frozen characteristics and keywords stay
    // authoritative; departure-invariant facts must still match.
    pub(super) fn frozen_damage_source_matches(
        &self,
        frozen: &ObjectBefore,
        current: ObjectBefore,
    ) -> bool {
        ObjectBefore {
            transforms: frozen.transforms,
            face_down: frozen.face_down,
            characteristics: frozen.characteristics.clone(),
            keywords: frozen.keywords.clone(),
            plus_one_counters: frozen.plus_one_counters.clone(),
            counters: frozen.counters.clone(),
            // Reversible-row facts outside the damage source's consumed identity.
            loyalty_counters: frozen.loyalty_counters.clone(),
            loyalty_used_turn: frozen.loyalty_used_turn,
            attached_to: frozen.attached_to,
            attachment_timestamp: frozen.attachment_timestamp,
            phased_out: frozen.phased_out,
            hideaway: frozen.hideaway.clone(),
            adventure_player: frozen.adventure_player,
            ..current
        } == *frozen
    }
    fn validate_source_appearance(
        &self,
        damage: &PreparedDamage,
        fact: &ObjectBefore,
    ) -> Result<(), String> {
        self.validate_fact_identity(fact)?;
        if fact.controller.0 >= 4
            || fact.default_controller.0 >= 4
            || fact.marked_damage.is_negative()
            || self
                .state
                .rules
                .cards
                .get(&fact.object.card)
                .is_none_or(|c| c.owner != fact.owner)
            || (fact.attack_ready && !damage.source.attack_ready)
            || (fact.controller != damage.source.controller && fact.zone != Zone::Battlefield)
            || (ObjectBefore {
                transforms: fact.transforms,
                face_down: fact.face_down,
                controller: fact.controller,
                // CR 702.30a: a control change restarts control history.
                control_upkeeps: fact.control_upkeeps,
                attack_ready: fact.attack_ready,
                characteristics: fact.characteristics.clone(),
                keywords: fact.keywords.clone(),
                plus_one_counters: fact.plus_one_counters.clone(),
                counters: fact.counters.clone(),
                loyalty_counters: fact.loyalty_counters.clone(),
                loyalty_used_turn: fact.loyalty_used_turn,
                attached_to: fact.attached_to,
                attachment_timestamp: fact.attachment_timestamp,
                phased_out: fact.phased_out,
                hideaway: fact.hideaway.clone(),
                adventure_player: fact.adventure_player,
                ..damage.source.clone()
            }) != *fact
        {
            return Err("invalid replacement source identity/consumed facts".into());
        }
        Ok(())
    }
    pub(super) fn prepared_damage_source_matches(
        &self,
        damage: &PreparedDamage,
        current: ObjectBefore,
    ) -> bool {
        if self.frozen_damage_source_matches(&damage.source, current.clone()) {
            return true;
        }
        // Only the bounded fact refreshed by a typed ControlChanged can
        // justify changed control/readiness. Every other consumed fact remains
        // bound, and coherent historical lies still require input replay.
        damage.source_appearance.as_deref().is_some_and(|latest| {
            self.validate_source_appearance(damage, latest).is_ok()
                && self.frozen_damage_source_matches(latest, current)
        })
    }
    pub(crate) fn validate_damage_group(&self, tx: &DamageGroup) -> Result<(), String> {
        let existing_limit = self
            .damage_limit()
            .saturating_mul(self.effect_limit().saturating_add(2));
        // Static damage abilities are bounded by the unique (event, ability)
        // prefix below; each needs a distinct live battlefield ability.
        let applications = tx
            .applications
            .iter()
            .filter(|a| !matches!(a.effect, EffectKey::StaticAbility { .. }))
            .count();
        if tx.entries.is_empty()
            || tx.entries.len() > self.damage_limit()
            // At most one additional intrinsic source per original occurrence.
            || applications > existing_limit.saturating_add(tx.entries.len())
            || (applications > existing_limit && tx.applications.iter().filter(|a|
                !matches!(a.effect, EffectKey::IntrinsicProtectionFromEverything { .. }
                    | EffectKey::IntrinsicProtectionFromColor { .. }
                    | EffectKey::StaticAbility { .. })
            ).count() > existing_limit)

            || tx.id.0 >= self.state.rules.next_damage_transaction_id
        {
            return Err("damage transaction resource/identity invariant".into());
        }
        if tx.kind == DamageKind::Combat {
            Self::validate_combat_player_members(
                tx.entries.iter().map(|d| (d.source.object, &d.recipient)),
            )?;
        }
        for (i, d) in tx.entries.iter().enumerate() {
            let physical = self
                .state
                .rules
                .cards
                .get(&d.source.object.card)
                .ok_or("missing damage physical source")?;
            if d.id != DamageId(i as u32)
                || d.source.owner != physical.owner
                || d.controller.0 >= 4
                || d.source.controller.0 >= 4
                || d.source.default_controller.0 >= 4
                || d.source_handles.len() != 4
                || d.original_amount <= Quantity::zero()
                || d.amount.is_negative()
            {
                return Err("damage source identity/quantity invariant".into());
            }
            self.validate_fact_identity(&d.source)?;
            if let Some(fact) = &d.source_appearance {
                self.validate_source_appearance(d, fact)?;
            }
            // CR 712.18: the face the damage source had when its facts were
            // captured.
            let source_definition =
                self.fact_definition(d.source.object, d.source.transforms, d.source.face_down)?;
            let expected_keywords = source_definition.keywords.as_slice();
            let battlefield_creature = d.source.zone == Zone::Battlefield
                && d.source.characteristics.has_type(CardKind::Creature);
            // CR 113.10, 305.7: an admitted static or resolved effect can
            // remove printed keywords.
            let removable = d.source.zone == Zone::Battlefield
                && (self.static_change_vocabulary().any(|c| {
                    matches!(
                        c,
                        Change::RemoveAllAbilities { .. }
                            | Change::RemoveKeywords { .. }
                            | Change::ForbidKeywords { .. }
                            | Change::Subtypes {
                                op: SubtypeOp::Set,
                                family: SubtypeFamily::Land,
                                ..
                            }
                    )
                }) || self
                    .resolved_change_vocabulary()
                    .any(|c| matches!(c, Change::RemoveAllAbilities { .. })));
            let keywords_valid = expected_keywords
                .iter()
                .all(|k| removable || d.source.keywords.contains(k))
                && d.source
                    .keywords
                    .iter()
                    .enumerate()
                    .all(|(index, keyword)| {
                        !d.source.keywords[..index].contains(keyword)
                            && (expected_keywords.contains(keyword)
                                || (d.source.zone == Zone::Battlefield
                                    && (self.historical_granted_keyword(*keyword)
                                        // CR 122.1b: a keyword counter it had.
                                        || d.source.counters.iter().any(|stack| {
                                            stack.kind
                                                == mtg_contracts::kir::CounterKind::Keyword {
                                                    keyword: *keyword,
                                                }
                                        })
                                        // CR 702.84a, 702.109a: haste granted at entry.
                                        || (*keyword == KeywordAbility::Haste && d.source.entry_haste))))
                    });
            if !keywords_valid {
                return Err(
                    "damage source keyword LKI outside admitted intrinsic/granted abilities".into(),
                );
            }
            if let Ok(current) = self.current_source_facts(d.source.object)
                && !self.prepared_damage_source_matches(d, current)
            {
                return Err("prepared damage source changed consumed facts".into());
            }
            // CR 510.1a: combat damage is dealt only by attacking and blocking creatures.
            if tx.kind == DamageKind::Combat
                && (!battlefield_creature || d.source.controller != d.controller)
            {
                return Err("invalid assigned combat source".into());
            }
        }
        let mut amounts = tx
            .entries
            .iter()
            .map(|d| (d.id, d.original_amount.clone()))
            .collect::<BTreeMap<_, _>>();
        let mut used: BTreeMap<DamageId, Vec<EffectKey>> = BTreeMap::new();
        let mut shields: BTreeMap<EffectId, Quantity> = BTreeMap::new();
        for a in &tx.applications {
            let d = tx
                .entries
                .iter()
                .find(|d| d.id == a.damage)
                .ok_or("unknown application occurrence")?;
            let before = amounts
                .get_mut(&a.damage)
                .ok_or("missing application amount")?;
            let uses = used.entry(a.damage).or_default();
            if *before != a.before || a.before <= Quantity::zero() || uses.contains(&a.effect) {
                return Err("repeated/out-of-order damage effect prefix".into());
            }
            let (after, prevented) = match &a.effect {
                EffectKey::IntrinsicProtectionFromEverything { source } => {
                    // The recipient may since have departed. The original
                    // occurrence binds its incarnation and retained copiable
                    // identity. Restore replays the accepted inputs.
                    if d.recipient != (DamageRecipient::Permanent { object: *source })
                        || !self.printed_protection_from_everything(*source)?
                        || a.qualification.is_some()
                    {
                        return Err("invalid intrinsic prevention prefix".into());
                    }
                    (Quantity::zero(), a.before.clone())
                }
                EffectKey::IntrinsicProtectionFromColor { source, color } => {
                    let qualification = a
                        .qualification
                        .as_deref()
                        .ok_or("missing consumed fixed-color protection facts")?;
                    let protector = &qualification.effect_source;
                    self.validate_fact_identity(protector)?;
                    self.validate_source_appearance(d, &qualification.damage_source)?;
                    // Replay proves the already-consumed recipient and damage-time
                    // colors even when either object or its color provider left.
                    // CR 702.16e: protection prevents damage to any permanent,
                    // so the protector need not be a creature, matching the
                    // producer (`intrinsic_protection_keys`).
                    if d.recipient != (DamageRecipient::Permanent { object: *source })
                        || protector.object != *source
                        || protector.zone != Zone::Battlefield
                        || protector.controller.0 >= 4
                        || protector.default_controller.0 >= 4
                        || protector.marked_damage.is_negative()
                        || self
                            .state
                            .rules
                            .cards
                            .get(&source.card)
                            .is_none_or(|card| card.owner != protector.owner)
                        || !protector
                            .keywords
                            .iter()
                            .any(|k| k.fixed_protection_color() == Some(*color))
                        || !qualification
                            .damage_source
                            .characteristics
                            .colors
                            .contains(color)
                    {
                        return Err("invalid fixed-color prevention prefix".into());
                    }
                    (Quantity::zero(), a.before.clone())
                }
                EffectKey::Resolved { id } => {
                    if a.qualification.is_some() {
                        return Err(
                            "resolved damage effect cannot carry protection qualification".into(),
                        );
                    }
                    let e = self
                        .state
                        .rules
                        .effects
                        .iter()
                        .find(|e| e.id == *id)
                        .ok_or("missing applied resolved effect")?;
                    match &e.kind {
                        kind if Self::grant_prevents_damage(kind, d) => {
                            (Quantity::zero(), a.before.clone())
                        }
                        ResolvedEffectKind::PreventDamage { remaining, .. } => {
                            // CR 615.7: the shield's value before this
                            // transaction less what earlier members used.
                            let prevented = match remaining {
                                None => a.before.clone(),
                                Some(left) => {
                                    let mut left = left.clone();
                                    left.subtract(&shields.get(id).cloned().unwrap_or_default());
                                    left.min(a.before.clone())
                                }
                            };
                            if prevented <= Quantity::zero() {
                                return Err("overdrawn prevention shield prefix".into());
                            }
                            shields.entry(*id).or_default().add(&prevented);
                            let mut after = a.before.clone();
                            after.subtract(&prevented);
                            (after, prevented)
                        }

                        _ => return Err("applied effect wrong domain".into()),
                    }
                }
                EffectKey::StaticAbility { source, ability } => {
                    // The consumed static source may since have departed;
                    // its consumed facts bind the applied ability.
                    let qualification = a
                        .qualification
                        .as_deref()
                        .ok_or("missing consumed static damage facts")?;
                    let holder = &qualification.effect_source;
                    self.validate_fact_identity(holder)?;
                    self.validate_source_appearance(d, &qualification.damage_source)?;
                    if holder.object != *source || holder.zone != Zone::Battlefield {
                        return Err("invalid static damage prefix".into());
                    }
                    // CR 712.18: the face the holder had up when its
                    // ability applied, even after it departed (CR 800.4a).
                    let definition = self.fact_definition(
                        ObjectId {
                            card: source.card,
                            ..holder.object
                        },
                        holder.transforms,
                        holder.face_down,
                    )?;
                    let Some(StaticEffect::Rule { rule, .. }) = definition
                        .static_abilities
                        .get(*ability as usize)
                        .map(|a| &a.effect)
                    else {
                        return Err("static damage prefix names no rule".into());
                    };
                    Self::static_rule_amounts(rule, &a.before)?
                }
            };
            if a.after != after || a.prevented != prevented {
                return Err("invalid transformed amount prefix".into());
            }
            *before = after;
            uses.push(a.effect.clone());
        }
        for d in &tx.entries {
            if amounts.get(&d.id) != Some(&d.amount)
                || used.get(&d.id).cloned().unwrap_or_default() != d.applied
            {
                return Err("damage ledger/prefix mismatch".into());
            }
        }

        Ok(())
    }
}

/// A node of `node`'s own kernel instruction, at any address a kernel task
/// can reach (not a delayed or reflexive program's).
fn local_node(node: &Node, found: &impl Fn(&Node) -> bool) -> bool {
    found(node)
        || match node {
            Node::Seq(nodes) => nodes.iter().any(|node| local_node(node, found)),
            Node::If {
                then, otherwise, ..
            } => {
                local_node(then, found)
                    || otherwise.as_deref().is_some_and(|n| local_node(n, found))
            }
            Node::ForEach { body, .. }
            | Node::Choose { body, .. }
            | Node::RevealTop { body, .. }
            | Node::Optional { node: body, .. }
            | Node::UnlessPays { node: body, .. }
            | Node::IfPays { node: body, .. } => local_node(body, found),
            _ => false,
        }
}

/// The duration a resolving instruction gives the effect it creates: its
/// verb's own `until`, otherwise this turn (CR 514.2).
fn instruction_until(instruction: &Instruction) -> Until {
    match instruction {
        Instruction::Kernel {
            node:
                Node::Do(
                    Verb::Continuous { until, .. }
                    | Verb::InstallReplacement { until, .. }
                    | Verb::RestrictCombat { until, .. }
                    | Verb::GrantPlay { until, .. },
                ),
            ..
        } => until.clone(),
        _ => Until::EndOfTurn,
    }
}
