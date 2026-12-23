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
use super::*;
use crate::BeginningStep;

/// CR 602.2b, 702.122b: the ability whose cost a tap paid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TapPayment {
    pub keyword: crate::ActivationKeyword,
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
    /// CR 607.2d: the color the source chose as it entered, read in by
    /// [`EventPattern::with_source_choice`].
    SourceChosen {},
}

impl ProducedType {
    /// Whether one of the `produced` types is this one. An unread chosen
    /// color is no type, so it matches none.
    pub fn among(self, mut produced: impl Iterator<Item = Color>) -> bool {
        match self {
            Self::Is { color } => produced.any(|mana| mana == color),
            Self::SourceChosen {} => false,
        }
    }
}

/// CR 115.1: the kind of stack object that announced a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
        let readable = |who: &PlayerExpr| {
            *who == PlayerExpr::EachPlayer || who.is_you() || who.is_opponents_of_you()
        };
        matches!(&self.player, Some(AttackPlayerTest::Player { who }) if readable(who))
            && self.planeswalker_controller.as_ref().is_none_or(readable)
    }

    /// CR 506.4, 613.1b: a planeswalker destination depends on another
    /// permanent's presence and control. Keep unknown tests conservative.
    pub fn filter_reads_board(&self) -> bool {
        self.planeswalker_controller.is_some() || !self.filter_readable()
    }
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

/// A completed keyword action (CR 701.1).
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
    /// CR 701.62a-b: completed even if no card could be manifested.
    ManifestDread,
    /// CR 701.43a: done as a cost (701.43c-d), never by an instruction.
    Exert,
}

impl KeywordAction {
    /// CR 701.54a: the action itself chooses an object, when one can be.
    pub fn chooses_object(self) -> bool {
        self == Self::Tempt
    }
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
    Designated(ObjectDesignation),
    /// CR 717.2a: the source became this level.
    ClassLevel(u8),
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

/// One event an ordinary triggered ability triggers on (CR 603.2).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventPattern {
    /// CR 122.1, 122.6–7: one actual change crosses a specified count on a
    /// permanent, including counters the permanent was given as it entered.
    CounterThreshold {
        object: Pred,
        counter: CounterKind,
        threshold: u32,
        increasing: bool,
    },
    /// CR 122.6, 603.2c: placement on a permanent, including on entry.
    /// A placement supplies one occurrence, or one per counter placed.
    CountersPlaced {
        object: Pred,
        /// None groups all kinds placed on the same holder in one occurrence.
        counter: Option<CounterKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placer: Option<PlayerExpr>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        per_counter: bool,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payment: Option<TapPayment>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        untapped: bool,
    },
    /// CR 701.27f, 702.37e, 708.8: a permanent is turned face up, turns
    /// over or gets a status. It is matched on what it is right after.
    BecomesStatus { object: Pred, status: ObjectStatus },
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
    },
    /// CR 506.5, 508.3a: a creature is the only creature declared as an
    /// attacker in its declaration. Matched like [`Self::Attacks`].
    AttacksAlone { attacker: Pred },
    /// CR 702.149a: a creature is declared as an attacker together with at
    /// least one other creature of greater power, both read as they were
    /// before the declaration.
    AttacksWithGreaterPower { attacker: Pred },
    /// CR 509.1h, 509.3g: no blockers were declared for this attacker.
    AttacksUnblocked { attacker: Pred },
    /// CR 601.2i: a player casts a spell. The spell is matched on its frozen
    /// characteristics on the stack.
    Cast {
        caster: PlayerExpr,
        spell: Pred,
        /// CR 115.1, 601.2c: "a spell that targets this [permanent]": the
        /// source is among the permanents the spell targets as it becomes
        /// cast.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        targets_source: bool,
        /// CR 115.1, 601.2c: "a spell that targets a [filtered permanent]":
        /// some permanent the spell targets as it becomes cast matches.
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        target: Pred,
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
    },
    /// CR 106.6, 603.7: the delayed trigger a mana ability created for each
    /// unit, "when that mana is spent to cast [spell]". Only spending a unit
    /// whose rule names this ability raises it (see
    /// [`crate::ManaSpendEffect::Trigger`]); no other event matches. The spell
    /// is matched on its frozen characteristics on the stack, as for
    /// [`Self::Cast`].
    ManaSpent { spell: Pred },
    /// CR 115.1, 601.2c, 602.2b, 603.3d: a stack object targets a permanent.
    BecomesTarget {
        object: Pred,
        by: PlayerExpr,
        kind: TargetingKind,
    },
    /// CR 121.1–2: a player successfully draws one card.
    Draws { player: PlayerExpr },
    /// CR 119.9, 120.3f: a source causes a player to gain a positive amount
    /// of life; each source's gain is its own event.
    GainsLife { player: PlayerExpr },
    /// CR 701.21a: a player sacrifices a permanent, matched on the
    /// battlefield immediately before the event (CR 603.10a).
    Sacrifices { player: PlayerExpr, object: Pred },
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
    /// event (CR 702.29d).
    Discards {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        card: Pred,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cycled: bool,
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
    /// (CR 108.2, 400.3). A graveyard is the origin or destination.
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
    Blocks { blocker: Pred },
    /// CR 509.3c: an unblocked attacking creature becomes blocked by the
    /// declared blockers, matched as it was before the declaration.
    BecomesBlocked { attacker: Pred },
    /// CR 509.3b, 509.3d, 509.3f: a declared attacker/blocker pair.
    /// Both creatures are read as they were declared. The subject selects
    /// the side whose blocking event is being observed.
    BlockingPair {
        subject: BlockingSubject,
        attacker: Pred,
        blocker: Pred,
    },
    /// CR 120.3, 603.2c: a permanent is dealt positive damage, once per
    /// simultaneous damage event however many sources dealt it. `combat`
    /// restricts it to combat damage.
    IsDealtDamage { object: Pred, combat: bool },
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
    /// `combat` restricts it to combat damage. The source is matched on
    /// its battlefield appearance as the damage is dealt.
    DealsDamage {
        source: Pred,
        combat: bool,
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
    /// CR 607.2d: the pattern with its source's linked choice read in: a
    /// chosen type ([`Pred::with_source_choice`]) or a chosen color
    /// ([`ProducedType::SourceChosen`]).
    pub fn with_source_choice(&self, chosen: Option<&ChosenValue>) -> Self {
        let mut linked = self.clone();
        linked.each_pred(&mut |p| *p = p.with_source_choice(chosen));
        if let Some(ChosenValue::Colors { colors }) = chosen
            && let [color] = colors.as_slice()
        {
            linked.bind_produced(*color);
        }
        linked
    }

    fn bind_produced(&mut self, color: Color) {
        match self {
            Self::BecomesTapped {
                produced: Some(produced @ ProducedType::SourceChosen {}),
                ..
            } => *produced = ProducedType::Is { color },
            Self::Grouped { pattern, .. } => pattern.bind_produced(color),
            Self::AnyOf { first, second } => {
                first.bind_produced(color);
                second.bind_produced(color);
            }
            _ => {}
        }
    }

    /// CR 607.2d: whether every alternative is a tap for mana of the color
    /// the source chose, so that color is the triggering mana's.
    pub fn produces_source_chosen(&self) -> bool {
        self.alternatives().all(Self::names_source_chosen)
    }

    /// Whether this one event names the color the source chose.
    pub(crate) fn names_source_chosen(&self) -> bool {
        matches!(
            self,
            Self::BecomesTapped {
                produced: Some(ProducedType::SourceChosen {}),
                ..
            }
        )
    }

    fn each_pred(&mut self, f: &mut impl FnMut(&mut Pred)) {
        match self {
            Self::CounterThreshold { object, .. }
            | Self::CountersPlaced { object, .. }
            | Self::Enters { object, .. }
            | Self::Dies { object }
            | Self::BecomesTapped { object, .. }
            | Self::KeywordAction {
                subject: ActionSubject::Object(object),
                ..
            }
            | Self::BecomesStatus { object, .. }
            | Self::Attacks {
                attacker: object, ..
            }
            | Self::AttacksAlone { attacker: object }
            | Self::AttacksWithGreaterPower { attacker: object }
            | Self::AttacksUnblocked { attacker: object }
            | Self::Copy { spell: object, .. }
            | Self::ManaSpent { spell: object }
            | Self::BecomesTarget { object, .. }
            | Self::Sacrifices { object, .. }
            | Self::LandPlayed { land: object, .. }
            | Self::Discards { card: object, .. }
            | Self::Mills { card: object, .. }
            | Self::Moves { object, .. }
            | Self::Activates { source: object, .. }
            | Self::LeavesBattlefield { object, .. }
            | Self::Spared { object }
            | Self::Blocks { blocker: object }
            | Self::BecomesBlocked { attacker: object }
            | Self::IsDealtDamage { object, .. } => f(object),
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
            Self::Cast { spell, target, .. } => {
                f(spell);
                f(target);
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
            Self::Grouped { pattern, .. } => pattern.each_pred(f),
            Self::AnyOf { first, second } => {
                first.each_pred(f);
                second.each_pred(f);
            }
            Self::StepBegins { .. }
            | Self::DayNightChanged { .. }
            | Self::Draws { .. }
            | Self::GainsLife { .. }
            | Self::CoinFlip { .. }
            | Self::LinkedStaticApplied { .. }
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
        use EventPattern::*;
        let named = |p: &PlayerExpr| p == who;
        let filter = |p: &Pred| {
            any_atom(p, &|a| {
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
            AnyOf { first, second } => first.names_player(who) || second.names_player(who),
            Grouped { pattern, .. } => pattern.names_player(who),
            CountersPlaced { object, placer, .. } => {
                filter(object) || placer.as_ref().is_some_and(named)
            }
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
            Attacks { attacker, defender } => {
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
            Cast {
                caster,
                spell,
                target,
                ..
            } => named(caster) || filter(spell) || filter(target),
            Copy {
                copier: player,
                spell: object,
            }
            | Activates {
                player,
                source: object,
                ..
            }
            | BecomesTarget {
                by: player, object, ..
            }
            | Sacrifices { player, object }
            | LandPlayed {
                player,
                land: object,
                ..
            }
            | Discards {
                player,
                card: object,
                ..
            }
            | Mills {
                player,
                card: object,
            } => named(player) || filter(object),
            StepBegins { active: player, .. }
            | Draws { player }
            | GainsLife { player }
            | CoinFlip { player, .. }
            | KeywordAction {
                subject: ActionSubject::Player(player),
                ..
            } => named(player),
            BlockingPair {
                attacker, blocker, ..
            } => filter(attacker) || filter(blocker),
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
            CounterThreshold { object, .. }
            | Enters { object, .. }
            | Dies { object }
            | BecomesStatus { object, .. }
            | AttacksAlone { attacker: object }
            | AttacksWithGreaterPower { attacker: object }
            | AttacksUnblocked { attacker: object }
            | ManaSpent { spell: object }
            | KeywordAction {
                subject: ActionSubject::Object(object),
                ..
            }
            | Moves { object, .. }
            | LeavesBattlefield { object, .. }
            | Spared { object }
            | Blocks { blocker: object }
            | BecomesBlocked { attacker: object }
            | IsDealtDamage { object, .. } => filter(object),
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

    /// CR 603.10a: a leaves-the-battlefield or sacrifice event, which the
    /// game checks in the state immediately before it. A "one or more" group
    /// looks back when its members do.
    pub fn looks_back(&self) -> bool {
        self.alternatives().any(|event| match event {
            Self::Grouped { pattern, .. } => pattern.looks_back(),
            Self::Moves { from, .. } => from.is_some_and(HistoryZone::is_graveyard),
            event => matches!(
                event,
                Self::Dies { .. } | Self::Sacrifices { .. } | Self::LeavesBattlefield { .. }
            ),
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

    pub fn casts_source(&self) -> bool {
        match self {
            Self::AnyOf { first, second } => first.casts_source() && second.casts_source(),
            event => {
                matches!(event, Self::Cast { caster, spell, targets_source: false, target, .. }
                if *caster == PlayerExpr::you(Context::Triggered)
                    && *spell == Pred::source() && target.is_empty())
            }
        }
    }

    /// CR 702.29c: "when you discard (or cycle) this card", which triggers
    /// from the graveyard the card was put into.
    pub fn discards_source(&self) -> bool {
        match self {
            Self::AnyOf { first, second } => first.discards_source() && second.discards_source(),
            event => matches!(event, Self::Discards { player, card, .. }
                if *card == Pred::source() && player.is_you()),
        }
    }

    /// CR 506.1: the event happens only during a combat phase. A step never
    /// ends with an object on the stack (CR 500.2), so an ability this event
    /// triggers also resolves in that combat phase.
    pub fn only_in_combat(&self) -> bool {
        match self {
            // CR 508.1, 509.1, 510.1: declarations and combat damage.
            Self::Attacks { .. }
            | Self::AttackDeclaration { .. }
            | Self::AttacksAlone { .. }
            | Self::AttacksWithGreaterPower { .. }
            | Self::AttacksUnblocked { .. }
            | Self::Blocks { .. }
            | Self::BecomesBlocked { .. }
            | Self::BlockingPair { .. } => true,
            Self::IsDealtDamage { combat, .. } | Self::DealsDamage { combat, .. } => *combat,
            Self::StepBegins { step, .. } => step.in_combat(),
            Self::Grouped { pattern, .. } => pattern.only_in_combat(),
            Self::AnyOf { first, second } => first.only_in_combat() && second.only_in_combat(),
            Self::CounterThreshold { .. }
            | Self::CountersPlaced { .. }
            | Self::Enters { .. }
            | Self::Dies { .. }
            | Self::BecomesTapped { .. }
            | Self::BecomesStatus { .. }
            | Self::Cast { .. }
            | Self::Copy { .. }
            | Self::Activates { .. }
            | Self::ManaSpent { .. }
            | Self::BecomesTarget { .. }
            | Self::Draws { .. }
            | Self::GainsLife { .. }
            | Self::Sacrifices { .. }
            | Self::Discards { .. }
            | Self::Mills { .. }
            | Self::CoinFlip { .. }
            | Self::LinkedStaticApplied { .. }
            | Self::KeywordAction { .. }
            | Self::LandPlayed { .. }
            | Self::Moves { .. }
            | Self::DamagePrevented { .. }
            | Self::LeavesBattlefield { .. }
            | Self::DayNightChanged { .. }
            | Self::Spared { .. } => false,
        }
    }

    /// The source must be in the zone from which this event's ability functions.
    /// An ability has one functioning zone, so all its alternatives agree.
    pub fn functioning_zone(&self) -> Option<crate::FunctioningZone> {
        use crate::FunctioningZone;
        match self {
            Self::AnyOf { first, second } => first
                .functioning_zone()
                .filter(|zone| second.functioning_zone() == Some(*zone)),
            event if event.casts_source() => Some(FunctioningZone::Stack),
            event if event.discards_source() => Some(FunctioningZone::Graveyard),
            _ => Some(FunctioningZone::Battlefield),
        }
    }

    pub fn reporting_key(&self) -> &'static str {
        match self {
            Self::CounterThreshold { .. } => "counter_threshold",
            Self::CountersPlaced { .. } => "counters_placed",
            Self::Enters { .. } => "enters",
            Self::Dies { .. } => "dies",
            Self::BecomesTapped {
                activator: Some(_), ..
            } => "taps_for_mana",
            Self::BecomesTapped { untapped: true, .. } => "becomes_untapped",
            Self::BecomesTapped { .. } => "becomes_tapped",
            Self::BecomesStatus { .. } => "becomes_status",
            Self::Attacks { .. } => "attacks",
            Self::AttackDeclaration { .. } => "attack_declaration",
            Self::AttacksAlone { .. } => "attacks_alone",
            Self::AttacksWithGreaterPower { .. } => "attacks_with_greater_power",
            Self::AttacksUnblocked { .. } => "attacks_unblocked",
            Self::Cast { .. } => "cast",
            Self::Copy { .. } => "copy",
            Self::Activates { .. } => "activates",
            Self::ManaSpent { .. } => "mana_spent",
            Self::BecomesTarget { .. } => "becomes_target",
            Self::Draws { .. } => "draws",
            Self::GainsLife { .. } => "gains_life",
            Self::Sacrifices { .. } => "sacrifices",
            Self::Discards { .. } => "discards",
            Self::Mills { .. } => "mills",
            Self::CoinFlip { .. } => "coin_flip",
            Self::LinkedStaticApplied { .. } => "linked_static_applied",
            Self::KeywordAction { .. } => "keyword_action",
            Self::LandPlayed { .. } => "land_played",
            Self::Moves { .. } => "moves",
            Self::LeavesBattlefield { .. } => "leaves_battlefield",
            Self::Blocks { .. } => "blocks",
            Self::BecomesBlocked { .. } => "becomes_blocked",
            Self::BlockingPair { .. } => "blocking_pair",
            Self::IsDealtDamage { .. } => "is_dealt_damage",
            Self::DamagePrevented { .. } => "damage_prevented",
            Self::Spared { .. } => "spared",
            Self::StepBegins { .. } => "step_begins",
            Self::DayNightChanged { .. } => "day_night_changed",
            Self::DealsDamage { .. } => "deals_damage",
            Self::Grouped { .. } => "grouped",
            Self::AnyOf { .. } => "any_of",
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

    /// CR 603.2, 603.10: a printed "while" is read in the state immediately
    /// after its event. A look-back event ([`Self::looks_back`], CR 603.10a)
    /// would read it before the event, and a copy event as the copy is put
    /// on the stack (CR 707.10); neither has a gate reader. A spell's own
    /// cast reads it as that spell becomes cast (CR 601.2i); another spell's
    /// cast has no gate reader.
    pub fn supports_trigger_gate(&self) -> bool {
        !self.looks_back()
            && (!self.observes_cast() || self.casts_source())
            && !self
                .alternatives()
                .any(|event| matches!(event, Self::Copy { .. } | Self::Activates { .. }))
    }

    /// CR 601.2i: an alternative, or a "one or more" group, of spells cast.
    pub fn observes_cast(&self) -> bool {
        self.alternatives().any(|event| match event {
            Self::Grouped { pattern, .. } => pattern.observes_cast(),
            event => matches!(event, Self::Cast { .. }),
        })
    }

    /// CR 603.2: the filter matching a particular object role in one leaf.
    /// A zone-change successor is proved by the move, not a second filter.
    pub fn object_role_predicate(&self, role: EventObjectRole) -> Option<&Pred> {
        use EventObjectRole as Role;
        match (self, role) {
            (
                Self::BecomesTapped {
                    payment: Some(TapPayment { source: object, .. }),
                    ..
                },
                Role::AbilitySource,
            )
            | (Self::Enters { object, .. }, Role::Entered)
            | (Self::Dies { object }, Role::Died | Role::LeftBattlefield)
            | (Self::LeavesBattlefield { object, .. }, Role::LeftBattlefield)
            | (Self::Spared { object }, Role::Spared)
            | (Self::Sacrifices { object, .. }, Role::Sacrificed)
            | (
                Self::BecomesStatus {
                    object,
                    status: ObjectStatus::FaceUp,
                },
                Role::TurnedFaceUp,
            )
            | (
                Self::BecomesStatus {
                    object,
                    status: ObjectStatus::Transformed,
                },
                Role::Transformed,
            )
            | (Self::DealsDamage { source: object, .. }, Role::DealtDamage)
            | (
                Self::DamagePrevented {
                    source: Some(object),
                    ..
                },
                Role::DealtDamage,
            )
            | (
                Self::DamagePrevented {
                    permanent_recipient: Some(object),
                    ..
                },
                Role::Damaged,
            )
            | (Self::IsDealtDamage { object, .. }, Role::Damaged)
            | (Self::Cast { spell: object, .. }, Role::CastSpell)
            | (Self::Copy { spell: object, .. }, Role::CastSpell)
            | (Self::ManaSpent { spell: object }, Role::CastSpell)
            | (
                Self::BecomesTapped {
                    object,
                    activator: Some(_),
                    ..
                },
                Role::ManaProducer,
            )
            | (
                Self::Attacks {
                    attacker: object, ..
                }
                | Self::AttacksAlone { attacker: object }
                | Self::AttacksWithGreaterPower { attacker: object }
                | Self::AttacksUnblocked { attacker: object }
                | Self::BecomesBlocked { attacker: object },
                Role::Attacked,
            )
            | (
                Self::BlockingPair {
                    subject: BlockingSubject::Blocker,
                    attacker: object,
                    ..
                },
                Role::CombatCounterpart,
            )
            | (
                Self::BlockingPair {
                    subject: BlockingSubject::Attacker,
                    blocker: object,
                    ..
                },
                Role::CombatCounterpart,
            )
            | (
                Self::DealsDamage {
                    permanent_recipient: Some(object),
                    ..
                },
                Role::Damaged,
            ) => Some(object),
            (
                Self::BecomesTapped {
                    activator: None, ..
                }
                | Self::BecomesTarget { .. }
                | Self::Blocks { .. }
                | Self::KeywordAction { .. }
                | Self::CountersPlaced { .. }
                | Self::CounterThreshold { .. },
                Role::Subject,
            ) => self.object(),
            (Self::BecomesStatus { object, status }, Role::Subject)
                if !matches!(status, ObjectStatus::FaceUp | ObjectStatus::Transformed) =>
            {
                Some(object)
            }
            _ => None,
        }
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

    pub fn supplies_object(&self, role: EventObjectRole) -> bool {
        self.alternatives().all(|event| match event {
            Self::Grouped {
                by: EventGroupBy::Source,
                pattern,
            } if role == EventObjectRole::DealtDamage => pattern.supplies_object(role),
            // CR 400.7e, 603.6c: a move that names its card's public zone.
            _ if role == EventObjectRole::ZoneChangeSuccessor => match event {
                Self::Enters { .. }
                | Self::Dies { .. }
                | Self::Discards { .. }
                | Self::LeavesBattlefield {
                    to: Some(HistoryZone::Exile),
                    ..
                } => true,
                Self::Moves { to: Some(to), .. } => to.is_graveyard(),
                _ => false,
            },
            _ => event.object_role_predicate(role).is_some(),
        })
    }

    /// CR 110.1, 120.2, 510.1a: a live permanent action requires a
    /// battlefield appearance. A damage dealer can also be a spell unless
    /// the event observes combat or identifies the observer's attached
    /// permanent. A characteristic filter alone does not prove a zone.
    pub fn supplies_battlefield_object(&self, role: EventObjectRole) -> bool {
        use EventObjectRole as Role;
        self.supplies_object(role)
            && self.alternatives().all(|event| match (event, role) {
                (Self::Grouped { pattern, .. }, Role::DealtDamage) => {
                    pattern.supplies_battlefield_object(role)
                }
                (Self::DealsDamage { combat, source, .. }, Role::DealtDamage) => {
                    *combat
                        || source.0.contains(&Atom::Is {
                            object: Ref::AttachedTo,
                        })
                }
                (
                    _,
                    Role::Entered
                    | Role::Damaged
                    | Role::Attacked
                    | Role::CombatCounterpart
                    | Role::ManaProducer
                    | Role::AbilitySource
                    | Role::TurnedFaceUp
                    | Role::Transformed
                    | Role::Spared
                    | Role::Subject,
                ) => true,
                _ => false,
            })
    }

    /// CR 110.1, 603.2c: each leaf of a real group supplies a battlefield
    /// appearance in this role.
    pub(super) fn supplies_battlefield_members(&self, role: EventObjectRole) -> bool {
        self.alternatives().all(|event| match event {
            Self::Grouped { pattern, .. } => pattern.supplies_battlefield_object(role),
            Self::AttackDeclaration { .. } => {
                role == EventObjectRole::Attacked && event.is_whole_declaration()
            }
            _ => false,
        })
    }

    /// CR 508.1m: every alternative is the whole declaration, without
    /// partitioning or filtering the attackers by controller or destination.
    pub(super) fn is_whole_declaration(&self) -> bool {
        self.alternatives().all(|event| {
            matches!(event, Self::AttackDeclaration {
                attackers,
                defender: None,
                per_defender: false,
                ..
            } if matches!(
                attackers.0.as_slice(),
                [] | [Atom::Type {
                    kind: CardKind::Creature
                }]
            ))
        })
    }

    /// CR 603.2, 608.2h: whether every alternative supplies the named player.
    pub fn supplies_player(&self, role: EventPlayerRole) -> bool {
        self.supplies_player_at(role, false)
    }

    pub(super) fn supplies_condition_player(&self, role: EventPlayerRole) -> bool {
        self.supplies_player_at(role, true)
    }

    fn supplies_player_at(&self, role: EventPlayerRole, at_match: bool) -> bool {
        use EventPlayerRole as Role;
        self.alternatives().all(|event| match role {
            Role::ActivePlayer => matches!(event, Self::StepBegins { .. }),
            Role::ControllerOfEventObject if at_match => matches!(event, Self::Enters { .. }),
            _ if at_match && !matches!(role, Role::AttackingPlayer | Role::DefendingPlayer) => {
                false
            }
            Role::Caster => matches!(
                event,
                Self::Cast { .. } | Self::Copy { .. } | Self::LandPlayed { .. }
            ),
            Role::ActivatingPlayer => {
                event.taps_for_mana() || matches!(event, Self::Activates { .. })
            }
            Role::DamagedPlayer => matches!(
                event,
                Self::DealsDamage {
                    recipient: Some(_),
                    ..
                } | Self::DamagePrevented {
                    recipient: Some(_),
                    ..
                } | Self::Grouped {
                    by: EventGroupBy::Recipient,
                    ..
                }
            ),
            Role::DrawingPlayer => matches!(event, Self::Draws { .. }),
            Role::GainingPlayer => matches!(event, Self::GainsLife { .. }),
            Role::TargetingPlayer => matches!(event, Self::BecomesTarget { .. }),
            Role::ActingPlayer => matches!(
                event,
                Self::Discards { .. }
                    | Self::Mills { .. }
                    | Self::Sacrifices { .. }
                    | Self::CoinFlip { .. }
                    | Self::KeywordAction {
                        subject: ActionSubject::Player(_),
                        ..
                    }
            ),
            Role::DefendingPlayer => matches!(
                event,
                Self::Attacks { .. }
                    | Self::AttacksUnblocked { .. }
                    | Self::BecomesBlocked { .. }
                    | Self::AttackDeclaration {
                        per_defender: true,
                        defender: Some(AttackDefenderTest {
                            player: Some(_),
                            planeswalker_controller: None
                        }),
                        ..
                    }
            ),
            Role::AttackingPlayer => {
                matches!(event, Self::Attacks { .. } | Self::AttackDeclaration { .. })
            }
            Role::AttackingOpponent => matches!(
                event,
                Self::AttackDeclaration {
                    defender: Some(AttackDefenderTest {
                        player: Some(AttackPlayerTest::Player {
                            who: PlayerExpr::Is {
                                who: Ref::AttachedPlayer
                            }
                        }),
                        planeswalker_controller: None,
                    }),
                    per_defender: true,
                    ..
                }
            ),
            // The frozen controller names the trigger's subject as used by
            // its printed relation. Body possessives use ControllerOf.
            Role::ControllerOfEventObject => matches!(
                event,
                Self::Enters { .. }
                    | Self::BecomesTapped { .. }
                    | Self::Dies { .. }
                    | Self::LeavesBattlefield { .. }
                    | Self::Sacrifices { .. }
                    | Self::DealsDamage { .. }
                    | Self::IsDealtDamage { .. }
                    | Self::Cast { .. }
                    | Self::Copy { .. }
                    | Self::Attacks { .. }
                    | Self::AttacksAlone { .. }
                    | Self::AttacksWithGreaterPower { .. }
                    | Self::AttacksUnblocked { .. }
                    | Self::BecomesBlocked { .. }
                    | Self::Blocks { .. }
                    | Self::BecomesTarget { .. }
                    | Self::BecomesStatus { .. }
                    | Self::CountersPlaced { .. }
                    | Self::CounterThreshold { .. }
                    | Self::KeywordAction {
                        subject: ActionSubject::Object(_),
                        ..
                    }
                    | Self::BlockingPair {
                        subject: BlockingSubject::Attacker,
                        ..
                    }
            ),
        })
    }

    /// CR 603.2, 608.2h: whether every alternative records a scalar quantity.
    pub fn supplies_amount(&self, role: EventAmountRole) -> bool {
        match role {
            EventAmountRole::Occurrence => self.alternatives().all(|event| {
                matches!(
                    event,
                    Self::DealsDamage { .. }
                        | Self::Grouped {
                            by: EventGroupBy::Source,
                            ..
                        }
                        | Self::AttackDeclaration {
                            including: None,
                            ..
                        }
                        | Self::IsDealtDamage { .. }
                        | Self::DamagePrevented { .. }
                        | Self::GainsLife { .. }
                        | Self::CountersPlaced {
                            counter: Some(_),
                            ..
                        }
                ) || event.counts_members()
            }),
        }
    }

    /// CR 603.2c: "one or more" cards or permanents, whose number is "that
    /// many".
    fn counts_members(&self) -> bool {
        matches!(self, Self::Grouped { pattern, by: EventGroupBy::Event }
            if !pattern.alternatives().any(|leaf| matches!(leaf, Self::DealsDamage { .. })))
    }

    pub fn attack_defender(&self) -> Option<&AttackDefenderTest> {
        match self {
            Self::Attacks { defender, .. } | Self::AttackDeclaration { defender, .. } => {
                defender.as_ref()
            }
            _ => None,
        }
    }

    pub fn matches_each_counter_placed(&self) -> bool {
        matches!(
            self,
            Self::CountersPlaced {
                per_counter: true,
                ..
            }
        )
    }

    /// The predicate on the event's object, when the event has one.
    pub fn object(&self) -> Option<&Pred> {
        match self {
            Self::Enters { object, .. }
            | Self::CounterThreshold { object, .. }
            | Self::CountersPlaced { object, .. }
            | Self::Dies { object }
            | Self::BecomesTapped { object, .. }
            | Self::KeywordAction {
                subject: ActionSubject::Object(object),
                ..
            }
            | Self::BecomesStatus { object, .. }
            | Self::BecomesTarget { object, .. }
            | Self::Sacrifices { object, .. }
            | Self::Discards { card: object, .. }
            | Self::Mills { card: object, .. }
            | Self::LandPlayed { land: object, .. }
            | Self::Moves { object, .. }
            | Self::Activates { source: object, .. }
            | Self::LeavesBattlefield { object, .. }
            | Self::Spared { object }
            | Self::IsDealtDamage { object, .. } => Some(object),
            Self::Blocks { blocker }
            | Self::BlockingPair {
                subject: BlockingSubject::Blocker,
                blocker,
                ..
            } => Some(blocker),
            Self::BecomesBlocked { attacker }
            | Self::BlockingPair {
                subject: BlockingSubject::Attacker,
                attacker,
                ..
            } => Some(attacker),
            Self::Attacks { attacker, .. }
            | Self::AttackDeclaration {
                attackers: attacker,
                ..
            }
            | Self::AttacksAlone { attacker }
            | Self::AttacksWithGreaterPower { attacker }
            | Self::AttacksUnblocked { attacker } => Some(attacker),
            Self::Cast { spell, .. } | Self::Copy { spell, .. } | Self::ManaSpent { spell } => {
                Some(spell)
            }
            Self::DealsDamage { source, .. } => Some(source),
            Self::DamagePrevented { source, .. } => source.as_ref(),
            Self::StepBegins { .. }
            | Self::DayNightChanged { .. }
            | Self::Draws { .. }
            | Self::GainsLife { .. }
            | Self::CoinFlip { .. }
            | Self::LinkedStaticApplied { .. }
            | Self::KeywordAction {
                subject: ActionSubject::Player(_),
                ..
            }
            | Self::Grouped { .. }
            | Self::AnyOf { .. } => None,
        }
    }

    /// "At the beginning of your upkeep" (CR 503.1a).
    pub fn your_upkeep() -> Self {
        Self::StepBegins {
            step: crate::BeginningStep::Upkeep,
            active: PlayerExpr::you(Context::Triggered),
        }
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
            Atom::AnyOf { alternatives } => alternatives.iter().all(Self::identity_only),
            _ => false,
        })
    }
    /// True when the predicate reads some characteristic of the object, so
    /// the facts it was matched on are retained as evidence.
    pub fn reads_characteristics(&self) -> bool {
        !self.identity_only()
    }
}

/// The player expressions an event pattern may name: "you", each opponent
/// or each player (CR 109.5, 102.3).
fn event_players(player: &PlayerExpr) -> bool {
    *player == PlayerExpr::opponents(Context::Triggered)
        || matches!(
            player,
            PlayerExpr::Is {
                who: Ref::Controller {
                    role: ControllerRole::AbilityController
                }
            } | PlayerExpr::Is {
                who: Ref::AttachedPlayer
            } | PlayerExpr::EachPlayer
        )
}

/// The atoms an event's object predicate may use. Each one is evaluated on
/// the event's frozen or current object facts without an invocation: card
/// types, supertypes, subtypes, colors, keywords, fixed power, toughness,
/// mana value and counter comparisons, tapped status, tokens, control by an event
/// player expression, a graveyard card's or created token's owner, and
/// identity with the source or its host.
fn event_atom(atom: &Atom, depth: usize, reads: ObjectReads) -> Result<(), KirError> {
    let ok = match atom {
        Atom::FaceUp | Atom::FaceDown => reads.permanent,
        Atom::ClassLevel { .. } => false,
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::ManaCostX {}
        | Atom::Color { .. }
        | Atom::NotColor { .. }
        | Atom::Designated { .. }
        | Atom::Tapped
        | Atom::Untapped
        | Atom::Token
        | Atom::NotToken
        | Atom::Keyword { .. }
        | Atom::NotKeyword { .. } => true,
        Atom::AnyType { kinds } => kinds.len() >= 2,
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => {
            crate::cast_subtype::subtype_spelling(subtype)
        }
        Atom::ControlledBy { player } => event_players(player),
        Atom::OwnedBy { player } => {
            let you = *player == PlayerExpr::you(Context::Triggered);
            (reads.graveyard_owner && (you || *player == PlayerExpr::opponents(Context::Triggered)))
                || (reads.token_owner && you)
        }
        Atom::Power { value, .. }
        | Atom::Toughness { value, .. }
        | Atom::ManaValue { value, .. } => value.as_fixed().is_some(),
        Atom::Counters { counter, value, .. } => counter_test_valid(counter.as_ref(), value),
        Atom::Is { object } | Atom::IsNot { object } => {
            matches!(object, Ref::Source | Ref::AttachedTo)
        }
        Atom::AnyOf { alternatives } => {
            if depth >= 8 || alternatives.is_empty() {
                false
            } else {
                for alternative in alternatives {
                    event_pred(alternative, depth + 1, reads)?;
                }
                true
            }
        }
        Atom::CommanderOf { player } => {
            reads.commander && (*player == PlayerExpr::EachPlayer || player.is_you())
        }
        // CR 607.2d: the source's linked answer, read in before matching.
        Atom::SourceChosenCreatureType {} => reads.linked_type,
        // CR 201.2: an event object's names would be read from last-known
        // information, which no name reader supplies.
        Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::SharesValue { .. }
        | Atom::Attacking { .. }
        | Atom::Unblocked
        | Atom::Blocking
        | Atom::Equipped
        | Atom::Modified
        | Atom::SourceChosenColor {}
        | Atom::ChosenValue { .. }
        | Atom::AttachedTo { .. }
        | Atom::History { .. } => false,
    };
    if ok {
        Ok(())
    } else {
        Err(KirError::Unaudited(format!(
            "event object atom {}",
            serde_json::to_string(atom).unwrap_or_default()
        )))
    }
}

fn type_comparison_set(set: &SetExpr) -> bool {
    let SetExpr::Matching { zone, filter } = set else {
        return false;
    };
    match zone {
        ZoneExpr::Battlefield | ZoneExpr::Graveyards => {
            event_pred(filter, 0, ObjectReads::default()).is_ok()
                && !mentions(filter, Ref::Source)
                && !mentions(filter, Ref::AttachedTo)
        }
        // Across hidden zones, only compare the public commander designation.
        ZoneExpr::Anywhere => matches!(filter.0.as_slice(),
            [Atom::CommanderOf { player }] if *player == PlayerExpr::you(Context::Triggered)),
        _ => false,
    }
}

/// What an event's object predicate may read beyond its own facts.
#[derive(Clone, Copy, Default)]
struct ObjectReads {
    permanent: bool,
    /// CR 903.3: the commander designation of the physical permanent.
    commander: bool,
    /// CR 607.2d: the source's linked creature-type choice.
    linked_type: bool,
    /// CR 400.3: a graveyard destination identifies the card's owner.
    graveyard_owner: bool,
    /// CR 111.2: a created token's owner is the player who created it.
    token_owner: bool,
}

fn event_pred(pred: &Pred, depth: usize, reads: ObjectReads) -> Result<(), KirError> {
    if pred.0.len() > 16 {
        return Err(KirError::Unaudited("event object predicate bound".into()));
    }
    pred.0
        .iter()
        .try_for_each(|atom| event_atom(atom, depth, reads))
}

/// Apply the same host evidence rules to the event object and the
/// ability source whose cost caused the tap (CR 301.5, 303.4, 702.122b).
fn check_event_object(object: &Pred, attachment: bool, reads: ObjectReads) -> Result<(), KirError> {
    event_pred(object, 0, reads)?;
    if !attachment && mentions(object, Ref::AttachedTo) {
        return Err(KirError::Scope(
            "attached-to event object without a host".into(),
        ));
    }
    // A snapshot records no historical host, so recovery can prove
    // that an object was the host but never that it was not.
    if any_atom(object, &|a| {
        matches!(
            a,
            Atom::IsNot {
                object: Ref::AttachedTo
            }
        )
    }) {
        return Err(KirError::Unaudited("event object excludes the host".into()));
    }
    Ok(())
}

/// CR 603.2: admit an event pattern. Its object predicate uses only the
/// atoms [`event_atom`] evaluates and its players are event player
/// expressions. `attachment` states whether the source is an Aura or
/// Equipment, the only sources with a host (CR 301.5, 303.4);
/// `linked_type` whether it has a linked creature-type choice (CR 607.2d).
pub fn check_event(
    pattern: &EventPattern,
    attachment: bool,
    linked_type: bool,
) -> Result<(), KirError> {
    check_event_branches(pattern, (attachment, linked_type), 0, None)?;
    // CR 603.2c, 700.1: a group and a sibling must never claim the same
    // actual member. Entry and damage have distinct event kinds. Graveyard
    // movement can overlap other zone events, so keep it standalone.
    if matches!(pattern, EventPattern::AnyOf { .. }) {
        use EventPattern::*;
        let (mut entry, mut damage) = (None, None);
        let overlap =
            || KirError::Scope("grouped alternatives must share a membership boundary".into());
        for branch in pattern.alternatives() {
            // check_event_branches proves each group's members are homogeneous.
            let (member, grouped) = match branch {
                Grouped { pattern, .. } => (pattern.alternatives().next().unwrap(), true),
                event => (event, false),
            };
            let previous = match member {
                Enters { .. } => &mut entry,
                DealsDamage { .. } | IsDealtDamage { .. } => &mut damage,
                _ if grouped => return Err(overlap()),
                // CR 305.1, 603.6a: playing a land or moving a card out
                // of a graveyard can be the very same entry.
                LandPlayed { .. } | Moves { to: None, .. } => &mut entry,
                _ => continue,
            };
            if previous
                .replace(grouped)
                .is_some_and(|prior| prior || grouped)
            {
                return Err(overlap());
            }
        }
    }
    if pattern.functioning_zone().is_none() {
        return Err(KirError::Scope(
            "event alternatives differ in functioning zone".into(),
        ));
    }
    Ok(())
}

/// CR 603.2d: the event of an additional-triggers static's "If [event]
/// causes": entering, casting or copying, matched as a trigger's event is,
/// with "you" the static's controller. A cause never names the static's
/// source or host: the matcher binds those to the triggering permanent.
/// A look-back cause (CR 603.10a) is not decided here.
pub fn check_additional_trigger_cause(cause: &EventPattern) -> Result<(), KirError> {
    check_event(cause, false, false)?;
    let identity = |pred: &Pred| mentions(pred, Ref::Source) || mentions(pred, Ref::AttachedTo);
    for event in cause.alternatives() {
        let reads_identity = match event {
            EventPattern::Enters { object, .. } => identity(object),
            EventPattern::Cast {
                spell,
                targets_source,
                target,
                ..
            } => *targets_source || !target.is_empty() || identity(spell),
            EventPattern::Copy { spell, .. } => identity(spell),
            _ => {
                return Err(KirError::Unaudited(
                    "additional-triggers cause event".into(),
                ));
            }
        };
        if reads_identity {
            return Err(KirError::Scope(
                "additional-triggers cause names the source".into(),
            ));
        }
    }
    Ok(())
}

fn check_event_branches(
    pattern: &EventPattern,
    source @ (attachment, linked_type): (bool, bool),
    depth: usize,
    group: Option<EventGroupBy>,
) -> Result<(), KirError> {
    match pattern {
        EventPattern::AnyOf { first, second } if depth < 8 => {
            check_event_branches(first, source, depth + 1, group)?;
            return check_event_branches(second, source, depth + 1, group);
        }
        EventPattern::AnyOf { .. } => {
            return Err(KirError::Unaudited("event alternative depth".into()));
        }
        EventPattern::Grouped { pattern, by } => {
            if group.is_some() {
                return Err(KirError::Scope("nested event membership".into()));
            }
            check_event_branches(pattern, source, depth + 1, Some(*by))?;
            let damage = pattern
                .alternatives()
                .all(|leaf| matches!(leaf, EventPattern::DealsDamage { .. }));
            let entry = *by == EventGroupBy::Event
                && pattern
                    .alternatives()
                    .all(|leaf| matches!(leaf, EventPattern::Enters { from: None, .. }));
            // CR 603.2c, 603.10a: one card filter and one observer view.
            // The leaf audit above proves the specified zone is a graveyard.
            let moved = *by == EventGroupBy::Event
                && matches!(pattern.as_ref(), EventPattern::Moves {
                    object, from, not_from: None, to,
                } if from.is_some() != to.is_some() && object.0.contains(&Atom::NotToken));
            // CR 701.9a: one player's discards.
            let discarded = *by == EventGroupBy::Event
                && matches!(pattern.as_ref(), EventPattern::Discards { player, cycled: false, .. }
                    if player.is_you());
            return if damage || entry || moved || discarded {
                Ok(())
            } else {
                Err(KirError::Scope(
                    "event lacks a supported group membership".into(),
                ))
            };
        }
        EventPattern::Enters {
            from: Some(_),
            created: true,
            ..
        } => {
            return Err(KirError::Scope("created entry with an origin zone".into()));
        }
        EventPattern::Enters {
            object,
            from: Some(zone),
            ..
        } => {
            if !zone.is_entry_origin() {
                return Err(KirError::Unaudited("entry origin".into()));
            }
            if mentions(object, Ref::AttachedTo) {
                return Err(KirError::Unaudited(
                    "entry origin on an attachment host".into(),
                ));
            }
        }
        // CR 607.2d: the becomes-target matcher reads no linked answer, so
        // a chosen type there would match nothing.
        EventPattern::BecomesTarget { object, .. } if links_chosen_type(object) => {
            return Err(KirError::Unaudited(
                "linked chosen type in a becomes-target pattern".into(),
            ));
        }
        EventPattern::DealsDamage {
            recipient: Some(_),
            permanent_recipient: Some(_),
            ..
        } => {
            return Err(KirError::Scope(
                "competing damage recipient selectors".into(),
            ));
        }
        // CR 615.13: a trigger reads one effect's prevention of the damage
        // to its players, in an event that shares no member with another.
        EventPattern::DamagePrevented {
            source,
            recipient,
            permanent_recipient,
        } if source.is_some()
            || recipient.is_none()
            || permanent_recipient.is_some()
            || depth > 0 =>
        {
            return Err(KirError::Unaudited("prevented damage event".into()));
        }
        EventPattern::Spared { .. } => {
            return Err(KirError::Unaudited("spared permanent event".into()));
        }
        // CR 601.2a, 305.4: one zone match, or its negation.
        EventPattern::Cast {
            from: Some(_),
            not_from: Some(_),
            ..
        }
        | EventPattern::LandPlayed {
            from: Some(_),
            not_from: Some(_),
            ..
        }
        | EventPattern::Moves {
            from: Some(_),
            not_from: Some(_),
            ..
        } => {
            return Err(KirError::Scope("competing cast-origin zones".into()));
        }
        // CR 400.2, 603.6c: read a public graveyard. Without any origin
        // restriction even a dying token could reach it (CR 111.7).
        EventPattern::Moves {
            object,
            from,
            not_from,
            to,
        } if *from == Some(HistoryZone::Battlefield)
            || not_from.is_some_and(|zone| zone != HistoryZone::Battlefield)
            || (from.is_none() && not_from.is_none() && !object.0.contains(&Atom::NotToken))
            || !from.is_some_and(HistoryZone::is_graveyard)
                && !to.is_some_and(HistoryZone::is_graveyard)
            || to.is_some_and(|to| !to.is_graveyard()) =>
        {
            return Err(KirError::Unaudited("moves zones".into()));
        }
        // CR 603.6c, 700.4: a leave into exile only; a death is `Dies`, and
        // "without dying" names no destination.
        EventPattern::LeavesBattlefield {
            to: Some(to),
            without_dying,
            ..
        } if *to != HistoryZone::Exile || *without_dying => {
            return Err(KirError::Unaudited("leave destination".into()));
        }
        EventPattern::DealsDamage {
            permanent_recipient: Some(_),
            ..
        } if group.is_some() => {
            return Err(KirError::Scope("grouped permanent damage recipient".into()));
        }
        EventPattern::DealsDamage {
            recipient,
            permanent_recipient,
            ..
        } if (recipient.is_none() && permanent_recipient.is_none())
            != (group == Some(EventGroupBy::Source)) =>
        {
            return Err(KirError::Scope(
                "unqualified damage groups by source".into(),
            ));
        }
        EventPattern::CounterThreshold {
            counter, threshold, ..
        } if *threshold == 0 || !counter.admitted() => {
            return Err(KirError::Unaudited("counter threshold".into()));
        }
        // CR 606.4: positive loyalty costs also place counters. Their kind
        // is authorized by the loyalty path, outside ordinary counter verbs.
        EventPattern::CountersPlaced {
            counter: Some(counter),
            ..
        } if !counter.admitted() && *counter != CounterKind::Loyalty => {
            return Err(KirError::Unaudited("counter placement kind".into()));
        }
        EventPattern::CountersPlaced {
            per_counter: true,
            counter: None,
            ..
        }
        | EventPattern::CountersPlaced {
            per_counter: true,
            placer: Some(_),
            ..
        } => {
            return Err(KirError::Scope("per-counter placement by a player".into()));
        }
        event if event.matches_each_counter_placed() && depth > 0 => {
            return Err(KirError::Scope(
                "per-counter placement requires its own event".into(),
            ));
        }
        // Spending a unit names an independent ability slot (CR 106.6).
        event if event.taps_for_mana() && depth > 0 => {
            return Err(KirError::Scope(
                "tap for mana requires its own event".into(),
            ));
        }
        EventPattern::ManaSpent { .. } | EventPattern::LinkedStaticApplied { .. }
            if depth > 0 || group.is_some() =>
        {
            return Err(KirError::Scope(
                "event requires its own ability slot".into(),
            ));
        }
        _ => {}
    }
    if let EventPattern::KeywordAction { subject, action } = pattern
        && (!matches!(
            (subject, action),
            (
                ActionSubject::Player(_),
                KeywordAction::Surveil | KeywordAction::Tempt
            ) | (
                ActionSubject::Object(_),
                KeywordAction::Connive | KeywordAction::Explore | KeywordAction::Exert
            )
        ))
    {
        return Err(KirError::Scope("keyword action subject".into()));
    }
    if (!attachment
        || matches!(
            pattern,
            EventPattern::BecomesTarget { .. } | EventPattern::ManaSpent { .. }
        ))
        && pattern.names_enchanted_player()
    {
        return Err(KirError::Scope(
            "enchanted player without an event host".into(),
        ));
    }
    let players: &[&PlayerExpr] = match pattern {
        EventPattern::Cast { caster, .. } => &[caster],
        EventPattern::Copy { copier, .. } => &[copier],
        EventPattern::BecomesTapped {
            activator: Some(player),
            ..
        } => &[player],
        EventPattern::StepBegins { active, .. } => &[active],
        EventPattern::Draws { player, .. }
        | EventPattern::Activates { player, .. }
        | EventPattern::AttackDeclaration { player, .. }
        | EventPattern::GainsLife { player, .. }
        | EventPattern::Sacrifices { player, .. }
        | EventPattern::Discards { player, .. }
        | EventPattern::Mills { player, .. }
        | EventPattern::CoinFlip { player, .. }
        | EventPattern::KeywordAction {
            subject: ActionSubject::Player(player),
            ..
        }
        | EventPattern::LandPlayed { player, .. } => &[player],
        EventPattern::BecomesTarget { by, .. } => &[by],
        EventPattern::CountersPlaced {
            placer: Some(placer),
            ..
        } => &[placer],
        EventPattern::DealsDamage {
            recipient: Some(recipient),
            ..
        }
        | EventPattern::DamagePrevented {
            recipient: Some(recipient),
            ..
        } => &[recipient],
        _ => &[],
    };
    // Only a step's active player is compared with the host's controller.
    let host_step = attachment
        && matches!(pattern, EventPattern::StepBegins { .. })
        && pattern.names_host_controller();
    if let Some(player) = players.iter().find(|p| !host_step && !event_players(p)) {
        return Err(KirError::Unaudited(format!("event player {player:?}")));
    }
    if let Some(defender) = pattern.attack_defender() {
        if defender.player.is_none() && defender.planeswalker_controller.is_none() {
            return Err(KirError::Unaudited("empty attack defender test".into()));
        }
        if matches!(&defender.player, Some(AttackPlayerTest::Player { who }) if !event_players(who))
            || defender
                .planeswalker_controller
                .as_ref()
                .is_some_and(|who| !event_players(who))
        {
            return Err(KirError::Unaudited("attack defender selector".into()));
        }
    }
    if let EventPattern::AttackDeclaration {
        attackers,
        including,
        cmp,
        count,
        per_defender,
        defender,
        ..
    } = pattern
    {
        if *count == 0 || *cmp == Cmp::AtMost {
            return Err(KirError::Unaudited("attack declaration count".into()));
        }
        // CR 508.3a, 603.2c: the source must attack in this declaration
        // and cannot itself satisfy any part of the count of other attackers.
        if let Some(required) = including
            && (*required != Pred::source()
                || *per_defender
                || defender.is_some()
                || !excludes_source(attackers))
        {
            return Err(KirError::Unaudited("attack declaration inclusion".into()));
        }
        if *per_defender && defender.is_none() {
            return Err(KirError::Unaudited(
                "per-defender declaration without a defender test".into(),
            ));
        }
    }
    // CR 601.2c: a cast spell's targeted permanent is read as the spell
    // becomes cast; "this permanent" is `targets_source`.
    if let EventPattern::Cast { target, .. } = pattern
        && !target.is_empty()
    {
        event_pred(target, 0, ObjectReads::default())?;
        if mentions(target, Ref::Source) || mentions(target, Ref::AttachedTo) {
            return Err(KirError::Unaudited("cast target identity".into()));
        }
    }
    if let EventPattern::DealsDamage {
        permanent_recipient: Some(recipient),
        ..
    } = pattern
    {
        event_pred(
            recipient,
            0,
            ObjectReads {
                commander: attachment,
                ..ObjectReads::default()
            },
        )?;
    }
    // CR 509.3f: the other creature of a blocking pair is read as it was
    // declared; it is never the source or its host, and has no status here.
    if let EventPattern::BlockingPair {
        subject,
        attacker,
        blocker,
    } = pattern
    {
        let other = match subject {
            BlockingSubject::Attacker => blocker,
            BlockingSubject::Blocker => attacker,
        };
        event_pred(other, 0, ObjectReads::default())?;
        if mentions(other, Ref::Source)
            || mentions(other, Ref::AttachedTo)
            || any_atom(other, &|a| {
                matches!(a, Atom::Designated { .. } | Atom::Tapped | Atom::Untapped)
            })
        {
            return Err(KirError::Unaudited("blocking pair creature".into()));
        }
    }
    // CR 106.6, 608.2h: a mana-spent trigger can compare the spell's
    // creature types to a set captured when the mana was spent.
    let compared;
    let object = match pattern {
        EventPattern::ManaSpent { spell } => {
            compared = Pred(
                spell
                    .0
                    .iter()
                    .filter(|atom| {
                        !matches!(atom, Atom::SharesValue { characteristic: SharedCharacteristic::CreatureType, set } if type_comparison_set(set))
                    })
                    .cloned()
                    .collect(),
            );
            Some(&compared)
        }
        // CR 106.12a, 607.2a: only the frozen mana producer can compare
        // names with the cards linked to this observer at match time.
        EventPattern::BecomesTapped {
            object,
            activator: Some(_),
            payment: None,
            untapped: false,
            produced: _,
        } => {
            compared = Pred(
                object
                    .0
                    .iter()
                    .filter(|atom| !atom.shares_linked_name())
                    .cloned()
                    .collect(),
            );
            if object.0.len() > compared.0.len() + 1 {
                return Err(KirError::Unaudited("multiple linked comparisons".into()));
            }
            Some(&compared)
        }
        _ => pattern.object(),
    };
    if let Some(object) = object {
        // CR 903.3: these event appearances prove the physical permanent
        // or cast card whose designation is read. Composite objects are not
        // admitted.
        let commander = matches!(
            pattern,
            EventPattern::Enters { .. }
                | EventPattern::Attacks { .. }
                | EventPattern::ManaSpent { .. }
        );
        check_event_object(
            object,
            attachment,
            ObjectReads {
                permanent: matches!(
                    pattern,
                    EventPattern::Enters { .. }
                        | EventPattern::Dies { .. }
                        | EventPattern::LeavesBattlefield { .. }
                        | EventPattern::Sacrifices { .. }
                        | EventPattern::BecomesTapped { .. }
                        | EventPattern::Attacks { .. }
                        | EventPattern::Blocks { .. }
                ),
                commander,
                linked_type,
                graveyard_owner: matches!(
                    pattern,
                    EventPattern::Dies { .. }
                        | EventPattern::Moves {
                            to: Some(HistoryZone::Graveyard),
                            ..
                        }
                ),
                token_owner: matches!(pattern, EventPattern::Enters { created: true, .. }),
            },
        )?;
        // CR 601.2i: a spell is never this permanent or its host.
        if matches!(
            pattern,
            EventPattern::Cast { .. } | EventPattern::Copy { .. } | EventPattern::ManaSpent { .. }
        ) && !pattern.casts_source()
            && (mentions(object, Ref::Source) || mentions(object, Ref::AttachedTo))
        {
            return Err(KirError::Unaudited("cast event identity".into()));
        }
        // CR 110.5d: a spell has no tapped status. CR 508.1f taps an
        // attacker after the facts an attack event is matched on, so a
        // status read there would not be the declared attacker's.
        if matches!(
            pattern,
            EventPattern::Cast { .. }
                | EventPattern::Copy { .. }
                | EventPattern::ManaSpent { .. }
                | EventPattern::Activates { .. }
                | EventPattern::Attacks { .. }
                | EventPattern::AttackDeclaration { .. }
                | EventPattern::AttacksAlone { .. }
                | EventPattern::AttacksWithGreaterPower { .. }
                | EventPattern::Blocks { .. }
                | EventPattern::BecomesBlocked { .. }
                | EventPattern::BlockingPair { .. }
        ) && any_atom(object, &|a| {
            matches!(a, Atom::Tapped | Atom::Untapped)
                || (matches!(a, Atom::Designated { .. })
                    && !matches!(
                        pattern,
                        EventPattern::Attacks { .. } | EventPattern::BlockingPair { .. }
                    ))
        }) {
            return Err(KirError::Unaudited("event status atom".into()));
        }
        // CR 701.9a, 109.1: a discarded card in a graveyard or exile has
        // printed characteristics only. Moves also check card identity
        // and graveyard ownership. The source is the discarded card only
        // for "when you discard this card",
        // which functions from the graveyard (CR 702.29c); otherwise only
        // "another" names the source.
        if (matches!(pattern, EventPattern::Discards { .. }) && *object != Pred::source()
            || matches!(
                pattern,
                EventPattern::Moves { .. } | EventPattern::Mills { .. }
            ))
            && any_atom(object, &|a| {
                if matches!(pattern, EventPattern::Moves { .. })
                    && matches!(a, Atom::NotToken | Atom::OwnedBy { .. })
                {
                    return false;
                }
                !matches!(
                    a,
                    Atom::Type { .. }
                        | Atom::NotType { .. }
                        | Atom::AnyType { .. }
                        | Atom::Subtype { .. }
                        | Atom::NotSubtype { .. }
                        | Atom::Color { .. }
                        | Atom::NotColor { .. }
                        | Atom::Legendary
                        | Atom::NotLegendary
                        | Atom::Basic
                        | Atom::NotBasic
                        | Atom::ManaCostX {}
                        | Atom::ManaValue { .. }
                        | Atom::AnyOf { .. }
                        | Atom::IsNot {
                            object: Ref::Source
                        }
                )
            })
        {
            // A moved card is never "this card" (only "another" names it).
            return Err(KirError::Unaudited(
                if matches!(
                    pattern,
                    EventPattern::Moves { .. } | EventPattern::Mills { .. }
                ) {
                    "moved card atom"
                } else {
                    "discarded card atom"
                }
                .into(),
            ));
        }
        if let EventPattern::BecomesTapped {
            payment: Some(payment),
            activator,
            untapped,
            ..
        } = pattern
        {
            if *untapped || activator.is_some() || payment.keyword != crate::ActivationKeyword::Crew
            {
                return Err(KirError::Unaudited("tap payment".into()));
            }
            check_event_object(&payment.source, attachment, ObjectReads::default())?;
        }
        // CR 106.12a: only a tap pays a mana ability's cost.
        if matches!(
            pattern,
            EventPattern::BecomesTapped {
                activator: Some(_),
                untapped: true,
                ..
            }
        ) {
            return Err(KirError::Unaudited("untapped mana producer".into()));
        }
        if matches!(
            pattern,
            EventPattern::BecomesTapped {
                activator: None,
                produced: Some(_),
                ..
            }
        ) {
            return Err(KirError::Scope("mana type of a tap for no mana".into()));
        }
        if let EventPattern::BecomesStatus { status, .. } = pattern
            && !status.watched_by_others()
            && (*object != Pred::source()
                || matches!(status, ObjectStatus::ClassLevel(0 | 1))
                || *status == ObjectStatus::Designated(ObjectDesignation::Goaded))
        {
            return Err(KirError::Unaudited("source status transition".into()));
        }
    }
    Ok(())
}

/// True when some atom, at any depth of alternatives, satisfies `test`.
pub(super) fn any_atom(pred: &Pred, test: &impl Fn(&Atom) -> bool) -> bool {
    pred.0.iter().any(|atom| {
        test(atom)
            || matches!(atom, Atom::AnyOf { alternatives }
                if alternatives.iter().any(|p| any_atom(p, test)))
    })
}

fn links_chosen_type(pred: &Pred) -> bool {
    pred.0.iter().any(|atom| match atom {
        Atom::SourceChosenCreatureType {} => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(links_chosen_type),
        _ => false,
    })
}

fn mentions(pred: &Pred, object: Ref) -> bool {
    any_atom(
        pred,
        &|atom| matches!(atom, Atom::Is { object: o } | Atom::IsNot { object: o } if *o == object),
    )
}
