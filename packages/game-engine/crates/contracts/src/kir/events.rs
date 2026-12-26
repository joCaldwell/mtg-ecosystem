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
//! - `check`: what a description may say, and how its branches agree.
//! - `rank`: which of its kind it must be.
//! - `reads`: what an event supplies to the text it triggers.
use super::*;
use crate::BeginningStep;

mod check;
mod rank;
mod reads;

pub(super) use check::check_created_event;
pub use check::{check_event, check_trigger_cause};
pub use rank::Rank;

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
    /// Those of the one player who does it.
    Actor,
    Recipient,
    Source,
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

/// CR 606.1, 702: which activated abilities an effect means, by their cost or
/// by the keyword they come with ("a boast ability").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum AbilitySort {
    /// CR 605.1a.
    NotMana,
    Loyalty,
    Keyword(crate::KeywordAbility),
}

/// Why an act happened: whose spell or ability made it, or during what.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "cause", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventCause {
    /// A spell or ability of a player among these made the player do it.
    Controlled { by: PlayerExpr },
    /// CR 115.1: what targets it, and what the text asks of a spell.
    Targeting {
        kind: TargetingKind,
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        spell: Pred,
    },
    /// CR 702.110b: it was part of this permanent's keyword action. That
    /// permanent is matched immediately before the event.
    During { act: EventAct, by: Pred },
}

/// CR 122.7, 508.3e, 700.14: how much an act must come to.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "much", rename_all = "snake_case", deny_unknown_fields)]
pub enum Much {
    Is {
        cmp: Cmp,
        count: u32,
    },
    /// The total comes to this many or, being removed, falls below it.
    Reaches {
        count: u32,
    },
}

impl Much {
    pub fn at_least(count: u32) -> Self {
        Self::Is {
            cmp: Cmp::AtLeast,
            count,
        }
    }
}

/// CR 508: what is asked of a whole declaration of attackers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AttackDetail {
    /// CR 506.5: the only creature declared or, with a tested defender, the
    /// only one attacking that player (CR 506.6).
    #[serde(skip_serializing_if = "is_false")]
    pub alone: bool,
    /// CR 702.149a: together with a creature of greater power, both as they
    /// were before the declaration.
    #[serde(skip_serializing_if = "is_false")]
    pub outranked: bool,
    /// CR 508.3a: an attacker required beside those counted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub including: Option<Pred>,
    /// Counted apart for each exact attacked destination.
    #[serde(skip_serializing_if = "is_false")]
    pub per_defender: bool,
    /// CR 509.1h: only those no blocker was declared for count, once the
    /// attacked player has declared blockers.
    #[serde(skip_serializing_if = "is_false")]
    pub unblocked: bool,
}

/// How a coin landed for its flipper, or what the day turned to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Turned {
    Won,
    Lost,
    Day,
    Night,
}

impl From<DayNight> for Turned {
    fn from(to: DayNight) -> Self {
        match to {
            DayNight::Day => Self::Day,
            DayNight::Night => Self::Night,
        }
    }
}

/// What an act's plain fields don't say of it.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "detail", rename_all = "snake_case", deny_unknown_fields)]
pub enum Detail {
    Attack(AttackDetail),
    Tap {
        /// CR 106.12a: a type its mana must include, whatever the amount.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        produced: Option<ProducedType>,
        /// CR 106.3, 605.1b: or any other activated mana ability of the
        /// object adds that mana, tapped or not.
        #[serde(default, skip_serializing_if = "is_false")]
        any_ability: bool,
        /// CR 602.2b, 702.122b: it paid for this ability of `other`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paid: Option<KeywordAbility>,
    },
    Damage {
        #[serde(default, skip_serializing_if = "DamageKindFilter::is_all")]
        kind: DamageKindFilter,
        #[serde(default, skip_serializing_if = "DamageDealer::is_permanent")]
        dealer: DamageDealer,
    },
    /// CR 122.7: a kind, or any. Each counter is an occurrence, or all that
    /// change on one holder at once are one.
    Counter {
        which: CounterPick,
        #[serde(default, skip_serializing_if = "is_false")]
        each: bool,
    },
    Mark {
        name: MarkName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is: Option<MarkIs>,
    },
    /// CR 702.29a: a discard that paid the card's own cycling cost, or the
    /// sort of ability activated.
    Ability {
        sort: AbilitySort,
    },
    Step {
        step: BeginningStep,
    },
    Turned {
        to: Turned,
    },
    /// CR 607.2a: the ability at this place on the card.
    Link {
        ability: u32,
    },
}

/// The second party of an act.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Party {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thing: Option<Pred>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerExpr>,
    /// CR 508.3: the player or planeswalker attacked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attacked: Option<AttackDefenderTest>,
}

impl Party {
    fn is_nobody(&self) -> bool {
        *self == Self::default()
    }
}

/// One event a triggered ability triggers on (CR 603.2): an act and what must
/// be true of it. [`EventAct::row`] says which fields the act has.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Happening {
    pub act: EventAct,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<PlayerExpr>,
    /// The thing it happens to; an absent one is any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<Pred>,
    #[serde(default, skip_serializing_if = "Party::is_nobody")]
    pub other: Party,
    /// CR 601.2a: "your" zones are read against the ability's controller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<HistoryZone>,
    /// CR 601.2a: "from anywhere other than". Never beside `from`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_from: Option<HistoryZone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<HistoryZone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<EventCause>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub much: Option<Much>,
    /// CR 603.2, 603.10: "during your turn", "while you're the monarch": read
    /// once, right after it, never as the ability resolves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Box<Cond>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<Rank>,
    /// CR 603.2c: "one or more" of them are one occurrence. Alternatives that
    /// say the same are one group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub together: Option<EventGroupBy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Detail>,
}

/// What an ordinary triggered ability triggers on (CR 603.2).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventPattern {
    Happens(Happening),
    /// CR 603.2c: one ability observes either alternative. A committed
    /// occurrence that matches both still triggers the ability once.
    AnyOf {
        first: Box<EventPattern>,
        second: Box<EventPattern>,
    },
    /// CR 106.6, 603.7: the delayed trigger a mana ability created for each
    /// unit, "when that mana is spent to cast [spell]". Only spending a unit
    /// whose rule names this ability raises it (see
    /// [`crate::ManaSpendEffect::Trigger`]). The spell is matched on the stack.
    ManaSpent {
        spell: Pred,
    },
}

impl From<Happening> for EventPattern {
    fn from(one: Happening) -> Self {
        Self::Happens(one)
    }
}

impl EventAct {
    /// A bare description of this act.
    pub fn happens(self) -> Happening {
        Happening {
            act: self,
            who: None,
            what: None,
            other: Party::default(),
            from: None,
            not_from: None,
            to: None,
            by: None,
            much: None,
            when: None,
            rank: None,
            together: None,
            detail: None,
        }
    }
    /// It happens to a thing that is `what`.
    pub fn of(self, what: Pred) -> Happening {
        self.happens().what(what)
    }
    /// A player among `who` does it.
    pub fn by(self, who: PlayerExpr) -> Happening {
        self.happens().who(who)
    }
    /// It happens to the source itself (CR 201.5).
    pub fn of_source(self) -> EventPattern {
        self.of(Pred::source()).into()
    }
}

static ANYTHING: Pred = Pred(vec![]);
static ANY_ATTACK: AttackDetail = AttackDetail {
    alone: false,
    outranked: false,
    including: None,
    per_defender: false,
    unblocked: false,
};

#[allow(clippy::return_self_not_must_use)]
impl Happening {
    pub fn who(self, who: PlayerExpr) -> Self {
        Self {
            who: Some(who),
            ..self
        }
    }
    /// An empty description says nothing where the act needs none.
    pub fn what(self, what: Pred) -> Self {
        let said = !what.is_empty() || self.act.row().what == Said::Must;
        Self {
            what: said.then_some(what),
            ..self
        }
    }
    pub fn other(mut self, thing: Pred) -> Self {
        let said = !thing.is_empty() || self.act != EventAct::Activates;
        self.other.thing = said.then_some(thing);
        self
    }
    pub fn to_player(mut self, player: PlayerExpr) -> Self {
        self.other.player = Some(player);
        self
    }
    pub fn attacking(mut self, attacked: Option<AttackDefenderTest>) -> Self {
        self.other.attacked = attacked;
        self
    }
    pub fn from(self, from: Option<HistoryZone>) -> Self {
        Self { from, ..self }
    }
    pub fn not_from(self, not_from: Option<HistoryZone>) -> Self {
        Self { not_from, ..self }
    }
    pub fn to(self, to: HistoryZone) -> Self {
        Self {
            to: Some(to),
            ..self
        }
    }
    pub fn because(self, by: EventCause) -> Self {
        Self {
            by: Some(by),
            ..self
        }
    }
    pub fn much(self, much: Much) -> Self {
        Self {
            much: Some(much),
            ..self
        }
    }
    pub fn when(self, when: Cond) -> Self {
        Self {
            when: Some(Box::new(when)),
            ..self
        }
    }
    pub fn detail(self, detail: Detail) -> Self {
        Self {
            detail: Some(detail),
            ..self
        }
    }
    pub fn damage(self, kind: DamageKindFilter, dealer: DamageDealer) -> Self {
        let plain = kind.is_all() && dealer.is_permanent();
        Self {
            detail: (!plain).then_some(Detail::Damage { kind, dealer }),
            ..self
        }
    }
    pub fn together(self, by: EventGroupBy) -> Self {
        Self {
            together: Some(by),
            ..self
        }
    }
}

impl Happening {
    /// What must be true of the thing it happens to.
    pub fn thing(&self) -> &Pred {
        self.what.as_ref().unwrap_or(&ANYTHING)
    }

    /// Whether it is this act of the source itself.
    pub fn is_own(&self, act: EventAct) -> bool {
        self.act == act && *self.thing() == Pred::source()
    }

    pub fn attack(&self) -> &AttackDetail {
        match &self.detail {
            Some(Detail::Attack(detail)) => detail,
            _ => &ANY_ATTACK,
        }
    }

    pub fn damage_kind(&self) -> DamageKindFilter {
        match self.detail {
            Some(Detail::Damage { kind, .. }) => kind,
            _ => DamageKindFilter::All,
        }
    }

    pub fn dealer(&self) -> DamageDealer {
        match self.detail {
            Some(Detail::Damage { dealer, .. }) => dealer,
            _ => DamageDealer::Permanent,
        }
    }

    /// CR 122: the kind of counter, and whether each one is an occurrence.
    pub fn counters(&self) -> Option<(&CounterPick, bool)> {
        match &self.detail {
            Some(Detail::Counter { which, each }) => Some((which, *each)),
            _ => None,
        }
    }

    pub fn step(&self) -> Option<BeginningStep> {
        match self.detail {
            Some(Detail::Step { step }) => Some(step),
            _ => None,
        }
    }

    /// CR 106.12a: the type the mana must have, and whether any mana ability
    /// of the thing makes it, not only one it is tapped for.
    pub fn production(&self) -> (Option<&ProducedType>, bool) {
        match &self.detail {
            Some(Detail::Tap {
                produced,
                any_ability,
                ..
            }) => (produced.as_ref(), *any_ability),
            _ => (None, false),
        }
    }

    pub fn reaches(&self) -> Option<u32> {
        match self.much {
            Some(Much::Reaches { count }) => Some(count),
            _ => None,
        }
    }

    /// CR 702.29a: a card discarded to pay its own cycling cost.
    pub fn cycled(&self) -> bool {
        self.act == EventAct::Discards && self.detail.is_some()
    }

    /// CR 102.1, 500.1: "during your turn", "during an opponent's turn".
    pub fn turn_of(who: PlayerExpr) -> Cond {
        Cond::Among {
            player: PlayerExpr::active(),
            players: who,
        }
    }

    /// Whose turn it must be, where the matcher can tell: yours or an
    /// opponent's.
    pub fn in_turn_of(&self) -> Option<&PlayerExpr> {
        match self.when.as_deref() {
            Some(Cond::Among { player, players }) if *player == PlayerExpr::active() => {
                let plain =
                    players.is_you() || *players == PlayerExpr::opponents(Context::Triggered);
                plain.then_some(players)
            }
            _ => None,
        }
    }

    /// Every description of a thing it holds.
    fn preds(&self) -> impl Iterator<Item = &Pred> {
        let cause = match &self.by {
            Some(EventCause::Targeting { spell, .. }) => Some(spell),
            Some(EventCause::During { by, .. }) => Some(by),
            _ => None,
        };
        let including = self.attack().including.as_ref();
        [
            self.what.as_ref(),
            self.other.thing.as_ref(),
            cause,
            including,
        ]
        .into_iter()
        .flatten()
    }

    fn each_pred(&mut self, f: &mut impl FnMut(&mut Pred)) {
        let cause = match &mut self.by {
            Some(EventCause::Targeting { spell, .. }) => Some(spell),
            Some(EventCause::During { by, .. }) => Some(by),
            _ => None,
        };
        let including = match &mut self.detail {
            Some(Detail::Attack(detail)) => detail.including.as_mut(),
            _ => None,
        };
        [
            self.what.as_mut(),
            self.other.thing.as_mut(),
            cause,
            including,
        ]
        .into_iter()
        .flatten()
        .for_each(f);
    }

    /// Every player it names outside those descriptions.
    fn players(&self) -> impl Iterator<Item = &PlayerExpr> {
        let cause = match &self.by {
            Some(EventCause::Controlled { by }) => Some(by),
            _ => None,
        };
        let attacked = self.other.attacked.iter().flat_map(|test| {
            let player = match &test.player {
                Some(AttackPlayerTest::Player { who }) => Some(who),
                _ => None,
            };
            player.into_iter().chain(&test.planeswalker_controller)
        });
        (self.who.iter().chain(&self.other.player))
            .chain(cause)
            .chain(attacked)
    }

    /// CR 113.6k, 702.29c: "when you discard (or cycle) this card" and "when
    /// this is put into a graveyard from anywhere", which trigger from the
    /// graveyard the card was put into.
    fn puts_source_card(&self) -> bool {
        self.is_own(EventAct::PutIntoGraveyard)
            || self.is_own(EventAct::Discards) && self.who.as_ref().is_some_and(PlayerExpr::is_you)
    }

    /// CR 601.2i: "when you cast this spell", from the stack.
    fn casts_source(&self) -> bool {
        self.is_own(EventAct::Casts) && self.who.as_ref().is_some_and(PlayerExpr::is_you)
    }

    /// The answer whose color its mana has.
    fn chosen_mana(&self) -> Option<Ref> {
        match self.detail {
            Some(Detail::Tap {
                produced: Some(ProducedType::Chosen { of }),
                ..
            }) => Some(of),
            _ => None,
        }
    }

    /// CR 508.1m: the whole declaration, without partitioning or filtering
    /// the attackers by controller or destination.
    fn is_whole_declaration(&self) -> bool {
        let attack = self.attack();
        self.act == EventAct::DeclaresAttack
            && self.other.attacked.is_none()
            && !attack.per_defender
            && !attack.unblocked
            // CR 508.1a: every attacker is a creature its player controls.
            && self.thing().0.iter().all(|atom| match atom {
                Atom::Type {
                    kind: CardKind::Creature,
                } => true,
                Atom::ControlledBy { player } => {
                    player.is_you() || self.who.as_ref() == Some(player)
                }
                _ => false,
            })
    }
}

impl EventPattern {
    /// The one act it describes.
    pub fn happening(&self) -> Option<&Happening> {
        match self {
            Self::Happens(one) => Some(one),
            _ => None,
        }
    }

    pub fn is(&self, act: EventAct) -> bool {
        self.happening().is_some_and(|one| one.act == act)
    }

    /// Whether it is this act of the source itself, alone.
    pub fn is_own(&self, act: EventAct) -> bool {
        self.happening().is_some_and(|one| one.is_own(act))
    }

    /// The leaves, in printed order.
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

    /// The acts among its leaves.
    pub fn happenings(&self) -> impl Iterator<Item = &Happening> {
        self.alternatives().filter_map(Self::happening)
    }

    /// Whether every leaf is an act that is so.
    pub fn all(&self, test: impl Fn(&Happening) -> bool) -> bool {
        self.alternatives()
            .all(|leaf| leaf.happening().is_some_and(&test))
    }

    pub fn any(&self, test: impl Fn(&Happening) -> bool) -> bool {
        self.happenings().any(test)
    }

    pub fn each_happening(&mut self, f: &mut impl FnMut(&mut Happening)) {
        match self {
            Self::Happens(one) => f(one),
            Self::AnyOf { first, second } => {
                first.each_happening(f);
                second.each_happening(f);
            }
            Self::ManaSpent { .. } => {}
        }
    }

    /// CR 603.2c: the group its leaves make, "one or more" of them.
    pub fn together(&self) -> Option<EventGroupBy> {
        let by = self.happenings().next()?.together?;
        self.all(|one| one.together == Some(by)).then_some(by)
    }

    /// CR 607.2d: the pattern with the answers its source keeps read in:
    /// qualities of its objects ([`Pred::with_kept`]) and a color of mana
    /// ([`ProducedType::Chosen`]).
    pub fn with_kept(&self, kept: &impl Fn(u32) -> Option<PickedValue>) -> Self {
        let mut linked = self.clone();
        if let Self::ManaSpent { spell } = &mut linked {
            *spell = spell.with_kept(kept);
        }
        linked.each_happening(&mut |one| {
            one.each_pred(&mut |p| *p = p.with_kept(kept));
            if let Some(color) = one
                .chosen_mana()
                .and_then(|of| kept(of.answer_link()?)?.color())
                && let Some(Detail::Tap { produced, .. }) = &mut one.detail
            {
                *produced = Some(ProducedType::Is { color });
            }
        });
        linked
    }

    /// CR 607.2d: whether every alternative is a tap for mana of the color
    /// the source chose, so that color is the triggering mana's.
    pub fn produces_chosen(&self) -> Option<Ref> {
        let first = self.happenings().next()?.chosen_mana()?;
        self.all(|one| one.chosen_mana() == Some(first))
            .then_some(first)
    }

    /// The answer whose color this one event's mana has.
    pub(crate) fn names_chosen_mana(&self) -> Option<Ref> {
        self.happening()?.chosen_mana()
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
        let filter = |p: &Pred| {
            p.has(&|a| {
                matches!(a, Atom::ControlledBy { player }
                    | Atom::OwnedBy { player }
                    | Atom::CommanderOf { player } if named(player))
            })
        };
        self.alternatives().any(|leaf| match leaf {
            Self::ManaSpent { spell } => filter(spell),
            leaf => leaf
                .happening()
                .is_some_and(|one| one.players().any(named) || one.preds().any(filter)),
        })
    }

    /// CR 107.3e: every alternative is a cast of a spell whose mana cost
    /// contains `{X}`, so the cast it names announced an X.
    pub fn casts_x_spell(&self) -> bool {
        self.all(|one| one.act == EventAct::Casts && one.thing().0.contains(&Atom::ManaCostX {}))
    }

    /// CR 603.6e, 603.10a: the source's host dies or leaves the battlefield.
    pub fn host_departs(&self) -> bool {
        self.happening().is_some_and(|one| {
            matches!(
                one.act,
                EventAct::Dies | EventAct::Leaves | EventAct::LeavesWithoutDying
            ) && one.thing().is_ref(Ref::AttachedTo)
        })
    }

    /// CR 601.2i: "when you cast this spell", from the stack.
    pub fn casts_source(&self) -> bool {
        self.all(Happening::casts_source)
    }

    /// CR 113.6k: [`Happening::puts_source_card`], whichever happened.
    pub fn puts_source_card(&self) -> bool {
        self.all(Happening::puts_source_card)
    }

    /// CR 106.12a, 605.1b: observes an ability's own tap when it produces mana.
    pub fn taps_for_mana(&self) -> bool {
        self.is(EventAct::TapsForMana)
    }

    /// CR 601.2i: an alternative, or a "one or more" group, of spells cast.
    pub fn observes_cast(&self) -> bool {
        self.any(|one| one.act == EventAct::Casts)
    }

    /// CR 508.1m: every alternative is the whole declaration.
    pub(super) fn is_whole_declaration(&self) -> bool {
        self.all(Happening::is_whole_declaration)
    }

    /// CR 122.7: the source's `kind` counters come to `count`, or `removed`,
    /// fall below it.
    pub fn own_counters_reach(kind: CounterKind, count: u32, removed: bool) -> Self {
        let act = if removed {
            EventAct::CountersRemoved
        } else {
            EventAct::CountersPut
        };
        (act.of(Pred::source()))
            .much(Much::Reaches { count })
            .detail(Detail::Counter {
                which: CounterPick::Named(kind),
                each: false,
            })
            .into()
    }

    /// "At the beginning of your upkeep" (CR 503.1a).
    pub fn your_upkeep() -> Self {
        Self::step(BeginningStep::Upkeep, PlayerExpr::you(Context::Triggered))
    }

    /// CR 500.1: a step begins in the turn of a player among `active`.
    pub fn step(step: BeginningStep, active: PlayerExpr) -> Self {
        (EventAct::StepBegins.by(active))
            .detail(Detail::Step { step })
            .into()
    }

    /// CR 603.11: the source's own static at this place on the card.
    pub fn static_applied(ability: u32) -> Self {
        (EventAct::StaticApplied.happens())
            .detail(Detail::Link { ability })
            .into()
    }

    /// The static whose application it watches.
    pub fn applied_static(&self) -> Option<u32> {
        match self.happening()?.detail {
            Some(Detail::Link { ability }) => Some(ability),
            _ => None,
        }
    }

    /// CR 603.6a: this permanent's own entry, whoever's turn it is.
    pub fn enters_itself(&self) -> bool {
        self.happening().is_some_and(|one| {
            one.is_own(EventAct::Enters) && one.from.is_none() && one.together.is_none()
        })
    }

    pub fn enters(&self) -> bool {
        self.is(EventAct::Enters) || self.is(EventAct::IsCreated)
    }

    /// "When this permanent enters" (CR 603.6a, 201.5).
    pub fn self_enters() -> Self {
        EventAct::Enters.of_source()
    }
    /// "Whenever another creature enters" (CR 603.6a, 201.5).
    pub fn other_creature_enters() -> Self {
        let mut other = Pred::creatures();
        other.0.push(Atom::IsNot {
            object: Ref::Source,
        });
        EventAct::Enters.of(other).into()
    }
    /// "Whenever a land you control enters" (CR 603.6a, 109.5).
    pub fn controlled_land_enters() -> Self {
        (EventAct::Enters.of(Pred::lands_you_control(Context::Triggered))).into()
    }
    /// "When this creature dies" (CR 700.4): this object is put into a
    /// graveyard from the battlefield. CR 700.7: "this [something]" names
    /// that object even when it no longer has the named quality, so the
    /// event reads the source's identity, not its card type.
    pub fn self_dies() -> Self {
        EventAct::Dies.of_source()
    }
    /// CR 400.7d, 603.10a, 607.2i: this permanent's own entry or death, at
    /// which its ability reads whether an option of its spell was paid.
    pub(super) fn reads_own_payment(&self) -> bool {
        self.enters_itself() || self.is_own(EventAct::Dies)
    }
    /// "Whenever a creature an opponent controls dies" (CR 700.4, 102.3).
    pub fn opponent_creature_dies() -> Self {
        let mut theirs = Pred::creatures();
        theirs.0.push(Atom::ControlledBy {
            player: PlayerExpr::opponents(Context::Triggered),
        });
        EventAct::Dies.of(theirs).into()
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
