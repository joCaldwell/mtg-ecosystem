//! Trigger events: what an ordinary triggered ability looks for (CR 603.2),
//! and the intervening "if" it checks twice (CR 603.4).
//!
//! An event names its object or actor with the operand algebra the rest of
//! the kernel uses. An object operand is a [`Pred`] the event's object must
//! satisfy, relative to the ability's controller ("you", CR 109.5) and its
//! source: [`Atom::Is`] and [`Atom::IsNot`] compare the event's object with
//! [`Ref::Source`] (CR 201.5) or [`Ref::AttachedTo`] (CR 301.5, 303.4). A
//! player operand names "you", each opponent, each player or the enchanted
//! player (CR 303.4m).
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `check`: `check_event`, `check_trigger_cause`, shared atom checks, and branch orchestration.
//! - `check_zones`: zone-change, cast, land-play, discard, and mill event admission.
//! - `check_combat`: attacker, defender, and blocking-pair event admission.
//! - `check_damage`: damage, prevention, and spared-permanent event admission.
//! - `facts`: what each event supplies, one arm per event.
//! - `check_actions`: counter, targeting, tap, status, mana-spent, and keyword-action event admission.
use super::*;
use crate::BeginningStep;

mod check;
mod check_actions;
mod check_combat;
mod check_damage;
mod check_zones;
mod facts;

pub(super) use check::check_created_event;
pub use check::{check_event, check_trigger_cause};

/// CR 602.2b, 702.122b: the ability whose cost a tap paid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TapPayment {
    pub keyword: KeywordAbility,
    pub source: Pred,
}

/// CR 106.12a: the type of mana a tap for mana must have produced.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProducedType {
    Is {
        color: Color,
    },
    /// CR 607.2d: the color the source keeps as the answer `of`, read in by
    /// [`EventPattern::with_kept`].
    Chosen {
        of: Ref,
    },
}

impl ProducedType {
    /// Whether one of the `produced` types is this one. An unread chosen
    /// color is no type, so it matches none.
    pub fn among(self, mut produced: impl Iterator<Item = Color>) -> bool {
        match self {
            Self::Is { color } => produced.any(|mana| mana == color),
            Self::Chosen { .. } => false,
        }
    }
}

/// CR 115.1: the kind of stack object that announced a target.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TargetingKind {
    Spell,
    Ability,
    SpellOrAbility,
}

impl TargetingKind {
    pub fn matches(self, is_spell: bool) -> bool {
        match self {
            Self::Spell => is_spell,
            Self::Ability => !is_spell,
            Self::SpellOrAbility => true,
        }
    }
}

/// CR 603.2c, 700.1: which matching members make one occurrence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventGroupBy {
    Event,
    Recipient,
    Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlockingSubject {
    Attacker,
    Blocker,
}

/// CR 508.1b, 508.3a–e: the player or planeswalker that was actually
/// attacked. The two branches are alternatives, each specific to its kind
/// of destination. The planeswalker's controller is read at the event.
#[derive(
    Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct AttackDefenderTest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<AttackPlayerTest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planeswalker_controller: Option<PlayerExpr>,
}

impl AttackDefenderTest {
    /// CR 506.2, 508.1b: an object filter can compare a destination
    /// with "you", your opponents or any player using the combat record.
    pub fn filter_readable(&self) -> bool {
        let readable =
            |who: &PlayerExpr| super::described::everyone(who) || who.answer_link().is_some();
        matches!(&self.player, Some(AttackPlayerTest::Player { who }) if readable(who))
            && self.planeswalker_controller.as_ref().is_none_or(readable)
    }

    /// CR 607.2d: whether it compares a destination with a chosen player.
    pub(in crate::kir) fn reads_chosen(&self) -> bool {
        let chosen = |who: &PlayerExpr| who.answer_link().is_some();
        matches!(&self.player, Some(AttackPlayerTest::Player { who }) if chosen(who))
            || self.planeswalker_controller.as_ref().is_some_and(chosen)
    }

    /// CR 506.4, 613.1b: a planeswalker destination depends on another
    /// permanent's presence and control. Keep unknown tests conservative.
    pub fn filter_reads_board(&self) -> bool {
        self.planeswalker_controller.is_some() || !self.filter_readable()
    }
}

/// CR 509.3e: at least this many creatures of a kind that one creature
/// blocks, or that it becomes blocked by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpposingCreatures {
    pub creature: Pred,
    pub at_least: u32,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "test", rename_all = "snake_case", deny_unknown_fields)]
pub enum AttackPlayerTest {
    Player {
        who: PlayerExpr,
    },
    /// CR 702.105a: most life among all players still in the game, including ties.
    MostLife,
}

/// A completed action the rules name: a keyword action (CR 701.1), or a
/// crime (CR 700.13).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum KeywordAction {
    /// CR 701.25a.
    Surveil,
    Explore,
    Connive,
    /// CR 701.54d: completed even if no selection was possible.
    Tempt,
    /// CR 701.49 and 309.7.
    Venture,
    CompleteDungeon,
    /// CR 701.62a-b: completed even if no card could be manifested.
    ManifestDread,
    /// CR 701.43a: done as a cost (701.43c-d), never by an instruction.
    Exert,
    /// CR 701.4a: a permanent chosen as a cost. A revealed card is a reveal.
    Behold,
    /// CR 701.22a, d.
    Scry,
    /// CR 701.24a, e: a player's own library, of any size.
    Shuffle,
    /// CR 701.23a: a player's own library, with or without a find.
    Search,
    /// CR 701.34a: completed even if nothing was chosen.
    Proliferate,
    /// CR 700.13: a spell or ability targeted something of an opponent's.
    CommitCrime,
    /// CR 701.30d.
    WinClash,
    /// CR 702.110b: a creature with exploit, as its controller sacrifices
    /// a creature. Only [`ActionBy`] watches it: the event is the sacrifice.
    Exploit,
}

impl KeywordAction {
    /// CR 701.54a: the action itself chooses an object, when one can be.
    pub fn chooses_object(self) -> bool {
        self == Self::Tempt
    }

    /// Done to one permanent, which its event names.
    pub fn has_participant(self) -> bool {
        matches!(
            self,
            Self::Explore | Self::Connive | Self::Exert | Self::Behold | Self::Exploit
        )
    }

    /// Its record needs no evidence of the instruction that did it.
    pub fn stands_alone(self) -> bool {
        matches!(
            self,
            Self::Venture
                | Self::CompleteDungeon
                | Self::Surveil
                | Self::Scry
                | Self::Shuffle
                | Self::Search
                | Self::Proliferate
                | Self::CommitCrime
        )
    }
}

/// The permanent whose keyword action an event was part of. It is matched on
/// the battlefield immediately before the event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActionBy {
    pub action: KeywordAction,
    pub by: Pred,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionSubject {
    Player(PlayerExpr),
    Object(Pred),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ObjectStatus {
    FaceUp,
    /// CR 701.27f, 712.7: it turned its other printed face up.
    Transformed,
    /// CR 702.140d: a mutating creature spell merged with the source.
    Mutated,
}

impl ObjectStatus {
    /// CR 701.27f, 708.8: any permanent can watch another turn over or face
    /// up; the collector observes every other status only on its source.
    pub fn watched_by_others(self) -> bool {
        matches!(self, Self::FaceUp | Self::Transformed)
    }
}

/// CR 606.1, 702: which activated abilities an effect means, by their cost or
/// by the keyword they come with ("a boast ability").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum AbilitySort {
    Loyalty,
    Keyword(crate::KeywordAbility),
}

/// CR 122.7, 603.2c: how often one change of a holder's counters triggers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CounterOccurrence {
    /// "One or more".
    #[default]
    Together,
    /// "A counter": once for each.
    Each,
    /// As the count comes to this many, or, being removed, falls below it.
    Reaching(u32),
}

impl CounterOccurrence {
    fn is_together(&self) -> bool {
        *self == Self::Together
    }
}

/// One event an ordinary triggered ability triggers on (CR 603.2).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventPattern {
    /// CR 122.1, 122.6-7, 603.2c: counters are put on a permanent, also as
    /// it enters, or removed from one.
    CountersChanged {
        object: Pred,
        /// Any kind: all that change on one holder at once are one occurrence.
        counter: CounterPick,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        removed: bool,
        /// Who puts them there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<PlayerExpr>,
        #[serde(default, skip_serializing_if = "CounterOccurrence::is_together")]
        occurs: CounterOccurrence,
    },
    /// CR 603.6a: a permanent enters the battlefield. Its object is matched
    /// on the battlefield the event results in.
    Enters {
        object: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<HistoryZone>,
        /// CR 111.1-2, 701.7a: only a token's creation. A resolving
        /// permanent-spell copy becomes a token without being created
        /// (CR 111.13).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        created: bool,
    },
    /// CR 700.4, 603.10a: a permanent is put into a graveyard from the
    /// battlefield. Its object is matched on the battlefield immediately
    /// before the event, including a source that dies at the same time.
    Dies { object: Pred },
    /// CR 701.26a-b: a permanent actually changes from untapped to tapped,
    /// or, when `untapped`, from tapped to untapped. Entering the
    /// battlefield in either status is no change (CR 603.2e).
    BecomesTapped {
        object: Pred,
        /// CR 106.12, 106.12a: qualify the tap by the mana it produced
        /// as its own ability's cost. Match at production, after the tap.
        /// Never set together with `untapped`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        activator: Option<PlayerExpr>,
        /// CR 106.12a: a type that mana must include, whatever the amount.
        /// Set only with `activator`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        produced: Option<ProducedType>,
        /// CR 106.3, 605.1b: or any other activated mana ability of the
        /// object adds that mana, tapped or not. Set only with `activator`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        any_ability: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payment: Option<TapPayment>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        untapped: bool,
    },
    /// CR 701.27f, 702.37e, 708.8: a permanent is turned face up, turns
    /// over or gets a status. It is matched on what it is right after.
    BecomesStatus { object: Pred, status: ObjectStatus },
    /// CR 701.37b, 709.5h, 717.2a, 726.1: a permanent or a player gains a
    /// mark it didn't have, given by a player in `by`. A permanent is matched
    /// on what it is right after.
    MarkGained {
        subject: ActionSubject,
        name: MarkName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is: Option<MarkIs>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<PlayerExpr>,
    },
    /// CR 508.3a: a creature is declared as an attacker. It is matched on its
    /// facts immediately before the declaration.
    Attacks {
        attacker: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        defender: Option<AttackDefenderTest>,
    },
    /// CR 508.3b, d–e: count qualifying attackers in one declaration, or
    /// count them separately for each exact attacked destination.
    AttackDeclaration {
        player: PlayerExpr,
        attackers: Pred,
        /// CR 508.3a, 603.2c: an attacker required in addition to the counted attackers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        including: Option<Pred>,
        cmp: Cmp,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        defender: Option<AttackDefenderTest>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        per_defender: bool,
        /// CR 509.1h: only those no blocker was declared for count, once the
        /// attacked player has declared blockers.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unblocked: bool,
    },
    /// CR 506.5, 508.3a: a creature is the only creature declared as an
    /// attacker in its declaration. Matched like [`Self::Attacks`]. With a
    /// defender, the only one attacking that player (CR 506.6).
    AttacksAlone {
        attacker: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        defender: Option<AttackDefenderTest>,
    },
    /// CR 702.149a: a creature is declared as an attacker together with at
    /// least one other creature of greater power, both read as they were
    /// before the declaration.
    AttacksWithGreaterPower { attacker: Pred },
    /// CR 509.1h, 509.3g: no blockers were declared for this attacker.
    AttacksUnblocked {
        attacker: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        defender: Option<AttackDefenderTest>,
    },
    /// CR 601.2i: a player casts a spell. The spell is matched on its frozen
    /// characteristics on the stack and on its targets as it becomes cast.
    Cast {
        caster: PlayerExpr,
        spell: Pred,
        /// CR 601.2a: the zone the spell was cast from matches, "your"
        /// zones read against the ability's controller. (D) At most one of
        /// `from` and `not_from` is set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<HistoryZone>,
        /// CR 601.2a: "from anywhere other than": the zone doesn't match.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        not_from: Option<HistoryZone>,
    },
    /// CR 707.10: a player puts a copy of a spell onto the stack. A copy isn't
    /// cast, so no [`Self::Cast`] matches it; each copy is one occurrence
    /// (CR 603.2c). The copy is matched on its characteristics on the stack,
    /// as for [`Self::Cast`], and supplies the same roles: the copy as
    /// `CastSpell` and its controller as `Caster`.
    Copy { copier: PlayerExpr, spell: Pred },
    /// CR 602.2, 605.1a: a player activates an ability that isn't a mana
    /// ability; each activation is one occurrence (CR 603.2c). (D) The
    /// source is matched on its facts as the activation was announced, or
    /// last known once a cost moved it (CR 602.2b, 608.2h); `from` is the
    /// zone the ability was activated from, and `None` matches every zone.
    Activates {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        source: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<HistoryZone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort: Option<AbilitySort>,
    },
    /// CR 106.6, 603.7: the delayed trigger a mana ability created for each
    /// unit, "when that mana is spent to cast [spell]". Only spending a unit
    /// whose rule names this ability raises it (see
    /// [`crate::ManaSpendEffect::Trigger`]); no other event matches. The spell
    /// is matched on its frozen characteristics on the stack, as for
    /// [`Self::Cast`].
    ManaSpent { spell: Pred },
    /// CR 115.1, 601.2c, 602.2b, 603.3d: a stack object targets a permanent,
    /// or with `player` a player, and `object` is then empty. `spell` is
    /// what the text asks of a targeting spell.
    BecomesTarget {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<PlayerExpr>,
        object: Pred,
        by: PlayerExpr,
        kind: TargetingKind,
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        spell: Pred,
    },
    /// CR 701.3a, d: an Aura or Equipment becomes attached to a permanent,
    /// as it enters or later, or with `detached` unattached from one, also by
    /// either's leaving. The second looks back (CR 603.10c).
    AttachmentChanges {
        attachment: Pred,
        host: Pred,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        detached: bool,
    },
    /// CR 700.14: paying for a spell brings the mana the player spent on
    /// spells this turn from less than `amount` to at least that much.
    Expends { player: PlayerExpr, amount: u32 },
    /// CR 121.1–2: a player successfully draws one card.
    Draws { player: PlayerExpr },
    /// CR 119.9, 120.3f: a source causes a player to gain a positive amount
    /// of life; each source's gain is its own event.
    GainsLife { player: PlayerExpr },
    /// CR 119.2-3, 120.3a: a player loses a positive amount of life; the
    /// combat damage dealt to one player at once is one loss.
    LosesLife { player: PlayerExpr },
    /// CR 701.21a: a player sacrifices a permanent, matched on the
    /// battlefield immediately before the event (CR 603.10a).
    Sacrifices {
        player: PlayerExpr,
        object: Pred,
        /// CR 702.110b: only as that permanent performs that action.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        during: Option<Box<ActionBy>>,
    },
    /// CR 116.2a, 305.4: a player plays a land; a land put onto the
    /// battlefield by an effect isn't played. `land` is matched on the
    /// permanent the land became (CR 603.6a); `from` and `not_from` read the
    /// zone it was played from, "your" zones against the ability's
    /// controller. (D) At most one of `from` and `not_from` is set.
    LandPlayed {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        land: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<HistoryZone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        not_from: Option<HistoryZone>,
    },
    /// CR 701.9a: a player discards a card. `card` is matched on the
    /// discarded card in the zone it was put into (CR 603.10); with `cycled`
    /// only a card discarded to pay its own cycling or typecycling cost
    /// matches (CR 702.29a, 702.29f). "Cycles or discards" is one discard
    /// event (CR 702.29d). `cause` is who controls the spell or ability
    /// that made the player discard.
    Discards {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        card: Pred,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cycled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause: Option<PlayerExpr>,
    },
    /// CR 701.17a, 603.2c: a player mills one or more cards; each player's
    /// mill action is one occurrence, and one that moved no card is none.
    /// It matches when any milled card matches `card`, read where it was
    /// put (CR 701.17c). (D) "Mills a card" per card has no lowering.
    Mills {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        card: Pred,
    },
    /// CR 705.2: only the flipper wins or loses a called flip.
    CoinFlip { player: PlayerExpr, won: bool },
    /// CR 603.11, 607.2a: this object's own static ability `ability` was
    /// applied to it, the event its linked triggered ability names:
    /// madness's discard replacement exiled it (CR 702.35a) or miracle's
    /// static revealed it as it was drawn (CR 702.94a).
    LinkedStaticApplied { ability: u32 },
    /// CR 701.25c-d: a player completes a keyword action, once the process
    /// completes even if some or all of it was impossible. An instruction
    /// of 0 is no event.
    KeywordAction {
        subject: ActionSubject,
        action: KeywordAction,
    },
    /// CR 603.2c, 603.6c, 603.10a: one occurrence per card. A card
    /// leaving a graveyard is matched there before the move. A card put
    /// into a graveyard "from anywhere" is matched there after the move
    /// (CR 400.7e), even when it came from the battlefield.
    /// (D) Match printed characteristics, card identity and ownership
    /// (CR 108.2, 400.3). A graveyard is the origin or destination, or
    /// exile the destination: a card put into exile, face down too, shows
    /// nothing a text could ask (CR 406.3). A hand or library is only an
    /// origin.
    /// [`Self::Dies`] and [`Self::LeavesBattlefield`] own explicit
    /// battlefield origins.
    /// Without an origin, `not_from` may exclude the battlefield. With
    /// neither restriction, `object` must exclude tokens (CR 111.6–7).
    Moves {
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        object: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<HistoryZone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        not_from: Option<HistoryZone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<HistoryZone>,
    },
    /// CR 603.6c, 603.10a: a permanent moves from the battlefield to another
    /// zone, matched on the battlefield immediately before the move.
    LeavesBattlefield {
        object: Pred,
        /// "Leaves the battlefield without dying": not put into a graveyard
        /// from the battlefield (CR 700.4).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        without_dying: bool,

        /// CR 603.6c: "is put into [zone] from the battlefield": the zone
        /// the permanent's card moved to; none is any zone. A face-down
        /// exile still fires the trigger, but the exiled card is a new
        /// hidden object, so the effect finds no successor and does
        /// nothing (CR 400.7e, 406.3a; as for a milled face-down card).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<HistoryZone>,
    },
    /// CR 509.3a: a creature is declared as a blocker, once per declaration
    /// however many attackers it blocks; matched as it was before.
    Blocks {
        blocker: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attackers: Option<OpposingCreatures>,
    },
    /// CR 509.3c: an unblocked attacking creature becomes blocked by the
    /// declared blockers, matched as it was before the declaration.
    BecomesBlocked {
        attacker: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blockers: Option<OpposingCreatures>,
    },
    /// CR 509.3b, 509.3d, 509.3f: a declared attacker/blocker pair.
    /// Both creatures are read as they were declared. The subject selects
    /// the side whose blocking event is being observed.
    BlockingPair {
        subject: BlockingSubject,
        attacker: Pred,
        blocker: Pred,
    },
    /// CR 120.3, 603.2c: a permanent is dealt positive damage, once per
    /// simultaneous damage event however many sources dealt it.
    IsDealtDamage {
        object: Pred,
        #[serde(default, skip_serializing_if = "DamageKindFilter::is_all")]
        kind: DamageKindFilter,
    },
    /// CR 615.5, 615.13: a prevention effect prevents some or all of one or
    /// more simultaneous damage events, once per effect however many it
    /// prevents. As with [`Self::DealsDamage`], the damage would be dealt to
    /// a player in `recipient` or a permanent in `permanent_recipient`;
    /// `source` is present when one source would deal it all.
    DamagePrevented {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<Pred>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recipient: Option<PlayerExpr>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permanent_recipient: Option<Pred>,
    },
    /// CR 614.6, 701.8a: a permanent stays where it is, since an effect
    /// replaced its destruction. Only that effect's body reads it.
    Spared { object: Pred },
    /// CR 503.1a, 504.1, 505.1, 513.1: a step begins in the turn of a player
    /// in `active`. Each player also matches a turn whose active player has
    /// left the game (CR 800.4j).
    StepBegins {
        step: BeginningStep,
        active: PlayerExpr,
    },
    /// CR 732.1a: night becomes day, or day becomes night. The game's first
    /// designation is neither.
    DayNightChanged { to: DayNight },
    /// CR 120.1, 120.3, 510.2: an object deals positive damage to a player
    /// in `recipient` or a permanent in `permanent_recipient`. With neither
    /// selector it counts all recipients in a source group.
    /// The source is matched as it is when the damage is dealt, or as it
    /// last existed (CR 113.7a, 608.2h).
    DealsDamage {
        source: Pred,
        #[serde(default, skip_serializing_if = "DamageDealer::is_permanent")]
        dealer: DamageDealer,
        #[serde(default, skip_serializing_if = "DamageKindFilter::is_all")]
        kind: DamageKindFilter,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recipient: Option<PlayerExpr>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permanent_recipient: Option<Pred>,
    },
    /// CR 603.2c: one or more qualifying actual members form one event.
    Grouped {
        pattern: Box<EventPattern>,
        by: EventGroupBy,
    },
    /// CR 603.2c: one ability observes either alternative. A committed
    /// occurrence that matches both still triggers the ability once.
    AnyOf {
        first: Box<EventPattern>,
        second: Box<EventPattern>,
    },
}

impl EventPattern {
    /// CR 607.2d: the pattern with the answers its source keeps read in:
    /// qualities of its objects ([`Pred::with_kept`]) and a color of mana
    /// ([`ProducedType::Chosen`]).
    pub fn with_kept(&self, kept: &impl Fn(u32) -> Option<PickedValue>) -> Self {
        let mut linked = self.clone();
        linked.each_pred(&mut |p| *p = p.with_kept(kept));
        linked.bind_produced(kept);
        linked
    }

    fn bind_produced(&mut self, kept: &impl Fn(u32) -> Option<PickedValue>) {
        match self {
            Self::BecomesTapped {
                produced: Some(produced),
                ..
            } => {
                if let ProducedType::Chosen { of } = produced
                    && let Some(color) =
                        (of.answer_link().and_then(kept)).and_then(|value| value.color())
                {
                    *produced = ProducedType::Is { color };
                }
            }
            Self::Grouped { pattern, .. } => pattern.bind_produced(kept),
            Self::AnyOf { first, second } => {
                first.bind_produced(kept);
                second.bind_produced(kept);
            }
            _ => {}
        }
    }

    /// CR 607.2d: whether every alternative is a tap for mana of the color
    /// the source chose, so that color is the triggering mana's.
    pub fn produces_chosen(&self) -> Option<Ref> {
        let mut named = self.alternatives().map(Self::names_chosen_mana);
        let first = named.next()??;
        named.all(|other| other == Some(first)).then_some(first)
    }

    /// The answer whose color this one event's mana has.
    pub(crate) fn names_chosen_mana(&self) -> Option<Ref> {
        match self {
            Self::BecomesTapped {
                produced: Some(ProducedType::Chosen { of }),
                ..
            } => Some(*of),
            _ => None,
        }
    }

    fn each_pred(&mut self, f: &mut impl FnMut(&mut Pred)) {
        match self {
            Self::CountersChanged { object, .. }
            | Self::Enters { object, .. }
            | Self::Dies { object }
            | Self::BecomesTapped { object, .. }
            | Self::KeywordAction {
                subject: ActionSubject::Object(object),
                ..
            }
            | Self::BecomesStatus { object, .. }
            | Self::MarkGained {
                subject: ActionSubject::Object(object),
                ..
            }
            | Self::Attacks {
                attacker: object, ..
            }
            | Self::AttacksAlone {
                attacker: object, ..
            }
            | Self::AttacksWithGreaterPower { attacker: object }
            | Self::AttacksUnblocked {
                attacker: object, ..
            }
            | Self::Copy { spell: object, .. }
            | Self::ManaSpent { spell: object }
            | Self::LandPlayed { land: object, .. }
            | Self::Discards { card: object, .. }
            | Self::Mills { card: object, .. }
            | Self::Moves { object, .. }
            | Self::Activates { source: object, .. }
            | Self::LeavesBattlefield { object, .. }
            | Self::Spared { object }
            | Self::IsDealtDamage { object, .. } => f(object),
            Self::Blocks {
                blocker: object,
                attackers: others,
            }
            | Self::BecomesBlocked {
                attacker: object,
                blockers: others,
            } => {
                f(object);
                if let Some(others) = others {
                    f(&mut others.creature);
                }
            }
            Self::AttackDeclaration {
                attackers,
                including,
                ..
            } => {
                f(attackers);
                if let Some(required) = including {
                    f(required);
                }
            }
            Self::Cast { spell, .. } => f(spell),
            Self::Sacrifices { object, during, .. } => {
                f(object);
                if let Some(during) = during {
                    f(&mut during.by);
                }
            }
            Self::BlockingPair {
                attacker, blocker, ..
            } => {
                f(attacker);
                f(blocker);
            }
            Self::DealsDamage {
                source,
                permanent_recipient,
                ..
            } => {
                f(source);
                permanent_recipient.iter_mut().for_each(f);
            }
            Self::DamagePrevented {
                source,
                permanent_recipient,
                ..
            } => source.iter_mut().chain(permanent_recipient).for_each(f),
            Self::BecomesTarget { object, spell, .. } => [object, spell].into_iter().for_each(f),
            Self::AttachmentChanges {
                attachment, host, ..
            } => [attachment, host].into_iter().for_each(f),
            Self::Grouped { pattern, .. } => pattern.each_pred(f),
            Self::AnyOf { first, second } => {
                first.each_pred(f);
                second.each_pred(f);
            }
            Self::StepBegins { .. }
            | Self::DayNightChanged { .. }
            | Self::Draws { .. }
            | Self::GainsLife { .. }
            | Self::LosesLife { .. }
            | Self::Expends { .. }
            | Self::CoinFlip { .. }
            | Self::LinkedStaticApplied { .. }
            | Self::MarkGained {
                subject: ActionSubject::Player(_),
                ..
            }
            | Self::KeywordAction {
                subject: ActionSubject::Player(_),
                ..
            } => {}
        }
    }

    /// CR 303.4m: whether matching this event needs the Aura's player host.
    pub fn names_enchanted_player(&self) -> bool {
        self.names_player(&PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        })
    }

    /// CR 301.5, 303.4: whether matching this event needs the controller of
    /// the permanent the source is attached to.
    pub fn names_host_controller(&self) -> bool {
        self.names_player(&PlayerExpr::ControllerOf {
            object: Ref::AttachedTo,
        })
    }

    fn names_player(&self, who: &PlayerExpr) -> bool {
        self.players_any(&|player| player == who)
    }

    /// Whether `named` holds for a player this event names.
    pub(in crate::kir) fn players_any(&self, named: &impl Fn(&PlayerExpr) -> bool) -> bool {
        use EventPattern::*;
        let filter = |p: &Pred| {
            p.has(&|a| {
                matches!(a, Atom::ControlledBy { player }
                    | Atom::OwnedBy { player }
                    | Atom::CommanderOf { player } if named(player))
            })
        };
        let destination = |d: &AttackDefenderTest| {
            matches!(&d.player, Some(AttackPlayerTest::Player { who }) if named(who))
                || d.planeswalker_controller.as_ref().is_some_and(named)
        };
        match self {
            AnyOf { first, second } => first.players_any(named) || second.players_any(named),
            Grouped { pattern, .. } => pattern.players_any(named),
            CountersChanged { object, by, .. } => filter(object) || by.as_ref().is_some_and(named),
            BecomesTapped {
                object,
                activator,
                payment,
                ..
            } => {
                filter(object)
                    || activator.as_ref().is_some_and(named)
                    || payment.as_ref().is_some_and(|p| filter(&p.source))
            }
            Attacks { attacker, defender }
            | AttacksAlone { attacker, defender }
            | AttacksUnblocked { attacker, defender } => {
                filter(attacker) || defender.as_ref().is_some_and(destination)
            }
            AttackDeclaration {
                player,
                attackers,
                including,
                defender,
                ..
            } => {
                named(player)
                    || filter(attackers)
                    || including.as_ref().is_some_and(filter)
                    || defender.as_ref().is_some_and(destination)
            }
            MarkGained { subject, by, .. } => {
                by.as_ref().is_some_and(named)
                    || match subject {
                        ActionSubject::Player(player) => named(player),
                        ActionSubject::Object(object) => filter(object),
                    }
            }
            Cast { caster, spell, .. } => named(caster) || filter(spell),
            Copy {
                copier: player,
                spell: object,
            }
            | Activates {
                player,
                source: object,
                ..
            }
            | Sacrifices { player, object, .. }
            | LandPlayed {
                player,
                land: object,
                ..
            }
            | Mills {
                player,
                card: object,
            } => named(player) || filter(object),
            Discards {
                player,
                card,
                cause,
                ..
            } => named(player) || cause.as_ref().is_some_and(named) || filter(card),
            BecomesTarget {
                player,
                object,
                by,
                spell,
                ..
            } => player.iter().any(named) || named(by) || filter(object) || filter(spell),
            StepBegins { active: player, .. }
            | Expends { player, .. }
            | Draws { player }
            | GainsLife { player }
            | LosesLife { player }
            | CoinFlip { player, .. }
            | KeywordAction {
                subject: ActionSubject::Player(player),
                ..
            } => named(player),
            BlockingPair {
                attacker, blocker, ..
            } => filter(attacker) || filter(blocker),
            AttachmentChanges {
                attachment, host, ..
            } => filter(attachment) || filter(host),
            DealsDamage {
                source,
                recipient,
                permanent_recipient,
                ..
            } => {
                filter(source)
                    || recipient.as_ref().is_some_and(named)
                    || permanent_recipient.as_ref().is_some_and(filter)
            }
            DamagePrevented {
                source,
                recipient,
                permanent_recipient,
            } => {
                recipient.as_ref().is_some_and(named)
                    || source.iter().chain(permanent_recipient).any(filter)
            }
            Enters { object, .. }
            | Dies { object }
            | BecomesStatus { object, .. }
            | AttacksWithGreaterPower { attacker: object }
            | ManaSpent { spell: object }
            | KeywordAction {
                subject: ActionSubject::Object(object),
                ..
            }
            | Moves { object, .. }
            | LeavesBattlefield { object, .. }
            | Spared { object }
            | IsDealtDamage { object, .. } => filter(object),
            Blocks {
                blocker: object,
                attackers: others,
            }
            | BecomesBlocked {
                attacker: object,
                blockers: others,
            } => filter(object) || others.as_ref().is_some_and(|o| filter(&o.creature)),
            LinkedStaticApplied { .. } | DayNightChanged { .. } => false,
        }
    }

    pub fn alternatives(&self) -> impl Iterator<Item = &Self> {
        let mut next = Some(self);
        let mut remaining = Vec::new();
        std::iter::from_fn(move || {
            let mut pattern = next.take().or_else(|| remaining.pop())?;
            while let Self::AnyOf { first, second } = pattern {
                remaining.push(second.as_ref());
                pattern = first;
            }
            Some(pattern)
        })
    }

    /// CR 107.3e: every alternative is a cast of a spell whose mana cost
    /// contains `{X}`, so the cast it names announced an X.
    pub fn casts_x_spell(&self) -> bool {
        self.alternatives().all(|event| {
            matches!(event, Self::Cast { spell, .. } if spell.0.contains(&Atom::ManaCostX {}))
        })
    }

    /// CR 603.6e, 603.10a: the source's host dies or leaves the battlefield.
    pub fn host_departs(&self) -> bool {
        matches!(self, Self::Dies { object } | Self::LeavesBattlefield { object, .. }
            if object.0.contains(&Atom::Is { object: Ref::AttachedTo }))
    }

    /// CR 601.2i: "when you cast this spell", from the stack.
    pub fn casts_source(&self) -> bool {
        self.alternatives().all(|event| {
            matches!(event, Self::Cast { caster, spell, .. }
                if caster.is_you() && *spell == Pred::source())
        })
    }

    /// CR 113.6k, 702.29c: "when you discard (or cycle) this card" and "when
    /// this is put into a graveyard from anywhere", which trigger from the
    /// graveyard the card was put into.
    pub fn puts_source_card(&self) -> bool {
        match self {
            Self::AnyOf { first, second } => first.puts_source_card() && second.puts_source_card(),
            Self::Discards { player, card, .. } => *card == Pred::source() && player.is_you(),
            Self::Moves { object, to, .. } => *object == Pred::source() && to.is_some(),
            _ => false,
        }
    }

    /// CR 106.12a, 605.1b: observes an ability's own tap when it produces mana.
    pub fn taps_for_mana(&self) -> bool {
        matches!(
            self,
            Self::BecomesTapped {
                activator: Some(_),
                ..
            }
        )
    }

    /// CR 601.2i: an alternative, or a "one or more" group, of spells cast.
    pub fn observes_cast(&self) -> bool {
        self.alternatives().any(|event| match event {
            Self::Grouped { pattern, .. } => pattern.observes_cast(),
            event => matches!(event, Self::Cast { .. }),
        })
    }

    /// CR 603.2c: each alternative must supply the exact role read by
    /// the body. A source-keyed damage group has one dealer.
    /// CR 701.54d: the role is bound only when the action actually chose
    /// an object; a condition reads it absent as unsatisfied.
    pub fn may_supply_object(&self, role: EventObjectRole) -> bool {
        role == EventObjectRole::Chosen
            && self.alternatives().all(|event| {
                matches!(event, Self::KeywordAction { action, .. } if action.chooses_object())
            })
    }

    /// CR 110.1, 400.7e, 603.2c: each leaf of a real group supplies a
    /// battlefield appearance in this role, or the cards its members became.
    pub fn supplies_members(&self, role: EventObjectRole) -> bool {
        self.alternatives().all(|event| match event {
            Self::Grouped { pattern, .. } => {
                pattern.supplies_battlefield_object(role)
                    || role == EventObjectRole::ZoneChangeSuccessor && pattern.supplies_object(role)
            }
            Self::AttackDeclaration { .. } => role == EventObjectRole::Attacked,
            _ => false,
        })
    }

    /// CR 508.1m: every alternative is the whole declaration, without
    /// partitioning or filtering the attackers by controller or destination.
    pub(super) fn is_whole_declaration(&self) -> bool {
        self.alternatives().all(|event| {
            let Self::AttackDeclaration {
                player,
                attackers,
                defender: None,
                per_defender: false,
                unblocked: false,
                ..
            } = event
            else {
                return false;
            };
            // CR 508.1a: every attacker is a creature its player controls.
            attackers.0.iter().all(|atom| match atom {
                Atom::Type {
                    kind: CardKind::Creature,
                } => true,
                Atom::ControlledBy { player: theirs } => theirs.is_you() || theirs == player,
                _ => false,
            })
        })
    }

    pub fn attack_defender(&self) -> Option<&AttackDefenderTest> {
        match self {
            Self::Attacks { defender, .. }
            | Self::AttacksAlone { defender, .. }
            | Self::AttacksUnblocked { defender, .. }
            | Self::AttackDeclaration { defender, .. } => defender.as_ref(),
            _ => None,
        }
    }

    /// CR 122.7: the source's `kind` counters come to `count`, or `removed`,
    /// fall below it.
    pub fn own_counters_reach(kind: CounterKind, count: u32, removed: bool) -> Self {
        Self::CountersChanged {
            object: Pred::source(),
            counter: CounterPick::Named(kind),
            removed,
            by: None,
            occurs: CounterOccurrence::Reaching(count),
        }
    }

    pub fn matches_each_counter_placed(&self) -> bool {
        matches!(
            self,
            Self::CountersChanged {
                occurs: CounterOccurrence::Each,
                ..
            }
        )
    }

    /// Visits the predicate on the event's object in each alternative.
    pub fn each_subject(&mut self, f: &mut impl FnMut(&mut Pred)) {
        match self {
            Self::Grouped { pattern, .. } => pattern.each_subject(f),
            Self::AnyOf { first, second } => {
                first.each_subject(f);
                second.each_subject(f);
            }
            Self::BlockingPair {
                subject: BlockingSubject::Blocker,
                blocker,
                ..
            } => f(blocker),
            _ => {
                let Some(subject) = self.object().cloned() else {
                    return;
                };
                // Beside another party's, the event's own object is first.
                let mut found = false;
                self.each_pred(&mut |pred| {
                    if !found && *pred == subject {
                        found = true;
                        f(pred);
                    }
                });
            }
        }
    }
    /// "At the beginning of your upkeep" (CR 503.1a).
    pub fn your_upkeep() -> Self {
        Self::StepBegins {
            step: crate::BeginningStep::Upkeep,
            active: PlayerExpr::you(Context::Triggered),
        }
    }
    pub fn enters(&self) -> bool {
        matches!(self, Self::Enters { .. })
    }

    /// "When this permanent enters" (CR 603.6a, 201.5).
    pub fn self_enters() -> Self {
        Self::Enters {
            from: None,
            created: false,
            object: Pred::source(),
        }
    }
    /// "Whenever another creature enters" (CR 603.6a, 201.5).
    pub fn other_creature_enters() -> Self {
        Self::Enters {
            from: None,
            created: false,
            object: Pred(vec![
                Atom::Type {
                    kind: CardKind::Creature,
                },
                Atom::IsNot {
                    object: Ref::Source,
                },
            ]),
        }
    }
    /// "Whenever a land you control enters" (CR 603.6a, 109.5).
    pub fn controlled_land_enters() -> Self {
        Self::Enters {
            from: None,
            created: false,
            object: Pred::lands_you_control(Context::Triggered),
        }
    }
    /// "When this creature dies" (CR 700.4): this object is put into a
    /// graveyard from the battlefield. CR 700.7: "this [something]" names
    /// that object even when it no longer has the named quality, so the
    /// event reads the source's identity, not its card type.
    pub fn self_dies() -> Self {
        Self::Dies {
            object: Pred::source(),
        }
    }
    /// CR 400.7d, 603.10a, 607.2i: this permanent's own entry or death, at
    /// which its ability reads whether an option of its spell was paid.
    pub(super) fn reads_own_payment(&self) -> bool {
        *self == Self::self_enters() || *self == Self::self_dies()
    }
    /// "Whenever a creature an opponent controls dies" (CR 700.4, 102.3).
    pub fn opponent_creature_dies() -> Self {
        Self::Dies {
            object: Pred(vec![
                Atom::Type {
                    kind: CardKind::Creature,
                },
                Atom::ControlledBy {
                    player: PlayerExpr::opponents(Context::Triggered),
                },
            ]),
        }
    }
}

impl Pred {
    /// CR 702.62b: suspended: with suspend and a time counter (read of an
    /// exiled card).
    pub fn suspended() -> Self {
        Self(vec![
            Atom::Keyword {
                keyword: crate::KeywordAbility::Suspend,
            },
            Atom::Counters {
                counter: Some(CounterKind::Time),
                cmp: Cmp::AtLeast,
                value: Quantity::from(1),
            },
        ])
    }
    /// The source itself (CR 201.5).
    pub fn source() -> Self {
        Self(vec![Atom::Is {
            object: Ref::Source,
        }])
    }
    /// True when some conjunct, outside alternatives, names `object`
    /// with [`Atom::Is`].
    pub fn is_ref(&self, object: Ref) -> bool {
        self.0.contains(&Atom::Is { object })
    }
    /// True when an atom, in any alternative, compares the event's object
    /// with a reference instead of reading a characteristic.
    fn identity_only(&self) -> bool {
        self.0.iter().all(|atom| match atom {
            Atom::Is { .. } | Atom::IsNot { .. } => true,
            Atom::AnyOf { .. } | Atom::Not { .. } => atom.parts().iter().all(Self::identity_only),
            _ => false,
        })
    }
    /// True when the predicate reads some characteristic of the object, so
    /// the facts it was matched on are retained as evidence.
    pub fn reads_characteristics(&self) -> bool {
        !self.identity_only()
    }
}
