//! The one table of what can happen: its name, who does it, what it happens
//! to and how each is seen (CR 603.2, 603.10). A new act is one row of
//! [`EventAct::row`].
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// Something that happens in a game. Each is one occurrence for each thing or
/// player its row names (CR 603.2c).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum EventAct {
    /// CR 122.1, 122.6-7: counters are put on a permanent, also as it enters.
    CountersPut,
    CountersRemoved,
    /// CR 603.6a: a permanent enters the battlefield.
    Enters,
    /// CR 111.1-2, 701.7a: a token is created. A permanent-spell copy becomes
    /// one without being created (CR 111.13).
    IsCreated,
    /// CR 700.4: a permanent is put into a graveyard from the battlefield. A
    /// merged permanent dies once (CR 731.3c).
    Dies,
    /// CR 603.6c: a permanent moves from the battlefield to another zone.
    Leaves,
    LeavesWithoutDying,
    /// CR 603.10a: a card leaves a graveyard.
    LeavesGraveyard,
    /// CR 603.6c: a card is put into a graveyard from anywhere.
    PutIntoGraveyard,
    /// CR 406.3: what is put into exile is asked only whose card it is.
    PutIntoExile,
    Sacrifices,
    /// CR 701.9a, 603.10: a card is matched where it was put.
    Discards,
    /// CR 701.17a, c: a card is matched where it was put.
    Mills,
    /// CR 116.2a, 305.4: matched on the permanent the land became.
    Plays,
    /// CR 121.1-2: a player draws one card.
    Draws,
    /// CR 119.9: each source's gain is its own.
    GainsLife,
    /// CR 119.2-3: the combat damage dealt to a player at once is one loss.
    LosesLife,
    /// CR 701.25a.
    Surveils,
    Explores,
    Connives,
    /// CR 701.54d: completed even if no selection was possible.
    Tempts,
    /// CR 701.49 and 309.7.
    Ventures,
    CompletesDungeon,
    /// CR 701.62a-b: completed even if no card could be manifested.
    ManifestsDread,
    /// CR 701.43a: done as a cost (701.43c-d), never by an instruction.
    Exerts,
    /// CR 701.4a: a permanent chosen as a cost. A revealed card is a reveal.
    Beholds,
    /// CR 701.22a, d.
    Scries,
    /// CR 701.24a, e: a player's own library, of any size.
    Shuffles,
    /// CR 701.23a: a player's own library, with or without a find.
    Searches,
    /// CR 701.34a: completed even if nothing was chosen.
    Proliferates,
    /// CR 700.13: a spell or ability targeted something of an opponent's.
    CommitsCrime,
    /// CR 701.30d.
    WinsClash,
    /// CR 702.110b: a creature with exploit, as its controller sacrifices a
    /// creature. The event is the sacrifice ([`EventCause::During`]).
    Exploits,
    /// CR 705.2: only the flipper wins or loses a called flip.
    FlipsCoin,
    /// CR 603.11, 607.2a: the object's own static ability was applied to it:
    /// madness's replacement exiled it (CR 702.35a) or miracle's static
    /// revealed it as it was drawn (CR 702.94a).
    StaticApplied,
    /// CR 701.26a, 603.2e: entering tapped is no change.
    BecomesTapped,
    BecomesUntapped,
    /// CR 106.12: matched as the mana is produced, after the tap.
    TapsForMana,
    /// CR 708.8.
    TurnedFaceUp,
    /// CR 701.27f, 712.7: it turned its other printed face up.
    Transforms,
    /// CR 702.140d: a mutating creature spell merged with it.
    Mutates,
    /// CR 701.37b, 709.5h, 717.2a, 726.1: a permanent or a player gains a mark
    /// it didn't have. `who` is the player who gains it, or who gives it to a
    /// permanent.
    GainsMark,
    /// CR 701.3a: an Aura or Equipment becomes attached, as it enters or later.
    Attached,
    /// CR 701.3d, 603.10c: it becomes unattached, also by either's leaving.
    Unattached,
    /// CR 732.1a: the game's first designation is no change.
    DayNightChanges,
    /// CR 503.1a, 505.1, 513.1: each player also matches a turn whose active
    /// player has left the game (CR 800.4j).
    StepBegins,
    /// CR 508.3a: matched on its facts just before the declaration.
    Attacks,
    /// CR 508.3b, d-e: one declaration, or its part for each defender.
    DeclaresAttack,
    /// CR 509.1h, 509.3g.
    AttacksUnblocked,
    /// CR 509.3a: once per declaration, however many attackers it blocks.
    Blocks,
    /// CR 509.3b, d, f: one declared pair, of the blocker and of the attacker.
    BlocksCreature,
    /// CR 509.3c.
    BecomesBlocked,
    BecomesBlockedByCreature,
    /// CR 120.3: a permanent, once however many sources deal it damage.
    IsDealtDamage,
    /// CR 120.1, 113.7a: the source as it is, or as it last was. With no
    /// recipient all those of one source count.
    DealsDamage,
    /// CR 615.5, 615.13: once per effect, however much it prevents.
    DamagePrevented,
    /// CR 614.6: an effect replaced a permanent's destruction.
    Spared,
    /// CR 601.2i: matched on the stack, with its targets.
    Casts,
    /// CR 707.10: a copy isn't cast; each one is an occurrence.
    Copies,
    /// CR 602.2, 605.1a: a mana ability too, unless the sort says otherwise.
    /// Its source, `other`, is matched as the activation was announced
    /// (CR 602.2b).
    Activates,
    /// CR 115.1, 601.2c: a permanent, or a player when `other` names one;
    /// `who` controls what targets it.
    BecomesTarget,
    /// CR 700.14.
    Expends,
    /// CR 614.6: what only a replacement watches: it would happen.
    Moves,
    IsDestroyed,
    ProducesMana,
}

/// Whether a description may, must or can't say something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    No,
    May,
    Must,
}

impl Said {
    pub(super) fn admits(self, said: bool) -> bool {
        match self {
            Self::No => !said,
            Self::May => true,
            Self::Must => said,
        }
    }
}

/// CR 603.10: the appearance of a thing its filter is tested on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Right after the event, the ordinary reading (CR 603.10).
    After,
    /// Immediately before it, though the ability must exist after it.
    Before,
    /// CR 603.10a: before it, as is the ability that watches.
    Back,
}

/// What a filter may ask of the thing an act happens to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Asks(u16);

impl Asks {
    pub(super) const PERMANENT: Self = Self(1);
    /// CR 509.1h, 510.2: a creature in combat, or damage.
    pub(super) const FIGHTING: Self = Self(1 << 1);
    /// CR 506.4, 603.10a: its part in a combat already declared is frozen.
    pub(super) const FOUGHT: Self = Self(1 << 2);
    /// CR 701.9a, 109.1: a card in a public zone, with its printed
    /// characteristics and mana value alone; "another" names the source.
    pub(super) const PRINTED: Self = Self(1 << 3);
    /// CR 111.1, 404.1: of one that moved, also whose it is and whether it
    /// was a token.
    pub(super) const MOVED: Self = Self(1 << 4);
    /// CR 903.3: the commander designation of the physical card.
    pub(super) const COMMANDER: Self = Self(1 << 5);
    /// CR 400.3: a graveyard destination identifies the card's owner.
    pub(super) const OWNER: Self = Self(1 << 6);
    /// CR 111.2: a created token's owner is the player who created it.
    pub(super) const CREATOR: Self = Self(1 << 7);
    /// CR 108.3, 601.2c: who owns a cast spell and what it targets.
    pub(super) const CAST: Self = Self(1 << 8);
    /// CR 106.12a, 607.2a: the names of the cards linked to the observer,
    /// compared with the mana's frozen producer.
    pub(super) const PRODUCER: Self = Self(1 << 9);
    /// CR 110.5d, 508.1f: whether it is tapped isn't told.
    pub(super) const NO_TAP: Self = Self(1 << 10);
    pub(super) const NO_MARK: Self = Self(1 << 11);
    /// CR 106.6: the types of a set, captured as the mana was spent.
    pub(super) const SPENT_ON: Self = Self(1 << 12);
    /// CR 406.3: only whose it is and whether it is a token.
    pub(super) const HIDDEN: Self = Self(1 << 13);

    pub(super) const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    pub(super) const fn has(self, one: Self) -> bool {
        self.0 & one.0 != 0
    }
    pub(super) const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

/// Which extra a description may carry ([`Detail`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Carries {
    Nothing,
    Attack,
    Tap,
    Damage,
    Counter,
    Mark,
    Ability,
    Step,
    Turned,
    Link,
}

/// What the rules say of one [`EventAct`].
#[derive(Clone, Copy, Debug)]
pub struct ActRow {
    /// Its name in refusals.
    pub key: &'static str,
    /// Whether some trigger can watch it.
    pub watched: bool,
    /// The player who does it, whom text calls the actor.
    pub who: Said,
    /// Whether text can name that player; else a description only tests it.
    pub names_who: bool,
    /// The thing it happens to.
    pub what: Said,
    /// Whether text can name that thing.
    pub names_what: bool,
    pub seen: Seen,
    /// CR 110.1: whether that thing is then a permanent on the battlefield.
    pub stands: bool,
    pub(super) asks: Asks,
    /// The other thing: the host, the creature on the other side of a block,
    /// the damaged permanent, the source of an ability.
    pub(super) other: Said,
    /// The other player: the damaged one, the target.
    pub(super) other_player: Said,
    /// CR 508.5: it has a defending player, and may test what is attacked.
    pub(super) defended: bool,
    /// CR 603.2, 608.2h: it has a number, "that much" or "that many".
    pub(super) counts: bool,
    pub(super) from: Said,
    pub(super) to: Said,
    /// CR 400.7e, 603.6c: the move names its card's public zone.
    pub(super) successor: bool,
    /// CR 603.2c: the "one or more" readings it allows.
    pub(super) together: &'static [EventGroupBy],
    pub in_combat: bool,
    pub(super) carries: Carries,
    /// The table log's words for it, after who did it or what it happened to.
    /// None where the moves, counters or another line already tell it.
    pub told: Option<&'static str>,
}

const BY_EVENT: &[EventGroupBy] = &[EventGroupBy::Event];
const BY_ACTOR: &[EventGroupBy] = &[EventGroupBy::Event, EventGroupBy::Actor];
const BY_ANY: &[EventGroupBy] = &[
    EventGroupBy::Event,
    EventGroupBy::Recipient,
    EventGroupBy::Source,
];

impl ActRow {
    /// Something nobody does to nothing.
    const fn new(key: &'static str) -> Self {
        Self {
            key,
            watched: true,
            who: Said::No,
            names_who: false,
            what: Said::No,
            names_what: false,
            seen: Seen::After,
            stands: false,
            asks: Asks(0),
            other: Said::No,
            other_player: Said::No,
            defended: false,
            counts: false,
            from: Said::No,
            to: Said::No,
            successor: false,
            together: &[],
            in_combat: false,
            carries: Carries::Nothing,
            told: None,
        }
    }
    /// It happens to a permanent.
    const fn of(key: &'static str) -> Self {
        Self {
            what: Said::Must,
            names_what: true,
            stands: true,
            ..Self::new(key)
        }
    }
    /// A player does it.
    const fn by(key: &'static str) -> Self {
        Self {
            who: Said::Must,
            names_who: true,
            ..Self::new(key)
        }
    }
    /// CR 603.10a: a permanent stops being one.
    const fn gone(key: &'static str) -> Self {
        Self {
            seen: Seen::Back,
            stands: false,
            asks: Asks::PERMANENT.and(Asks::FOUGHT),
            ..Self::of(key)
        }
    }
    /// A card a player does something with, which text finds elsewhere.
    const fn card(key: &'static str, asks: Asks) -> Self {
        Self {
            what: Said::May,
            asks,
            ..Self::by(key)
        }
    }
    /// A card moves.
    const fn moved(key: &'static str, asks: Asks) -> Self {
        Self {
            what: Said::May,
            asks: Asks::MOVED.and(asks),
            from: Said::May,
            together: BY_EVENT,
            ..Self::new(key)
        }
    }
    /// A creature in combat.
    const fn fights(key: &'static str, asks: Asks) -> Self {
        Self {
            asks: Asks::NO_TAP.and(asks),
            in_combat: true,
            seen: Seen::Before,
            ..Self::of(key)
        }
    }
    /// A player puts a spell on the stack.
    const fn spell(key: &'static str, asks: Asks) -> Self {
        Self {
            who: Said::Must,
            names_who: true,
            stands: false,
            asks: Asks::NO_TAP.and(Asks::NO_MARK).and(asks),
            ..Self::of(key)
        }
    }
    const fn told(self, words: &'static str) -> Self {
        Self {
            told: Some(words),
            ..self
        }
    }
    const fn unwatched(self) -> Self {
        Self {
            watched: false,
            ..self
        }
    }
}

impl EventAct {
    pub const fn row(self) -> ActRow {
        type Row = ActRow;
        const PERMANENT: Asks = Asks::PERMANENT;
        const NONE: Asks = Asks(0);
        match self {
            Self::CountersPut => Row {
                who: Said::May,
                counts: true,
                together: BY_EVENT,
                carries: Carries::Counter,
                ..Row::of("counters_put")
            },
            Self::CountersRemoved => Row {
                counts: true,
                together: BY_EVENT,
                carries: Carries::Counter,
                ..Row::of("counters_removed")
            },
            Self::Enters => Row {
                asks: PERMANENT.and(Asks::COMMANDER),
                from: Said::May,
                successor: true,
                together: BY_EVENT,
                ..Row::of("enters")
            },
            Self::IsCreated => Row {
                asks: PERMANENT.and(Asks::COMMANDER).and(Asks::CREATOR),
                successor: true,
                together: BY_EVENT,
                ..Row::of("is_created")
            },
            Self::Dies => Row {
                asks: PERMANENT.and(Asks::FOUGHT).and(Asks::OWNER),
                successor: true,
                together: BY_EVENT,
                ..Row::gone("dies")
            },
            Self::Leaves => Row {
                to: Said::May,
                together: BY_EVENT,
                ..Row::gone("leaves")
            },
            Self::LeavesWithoutDying => Row {
                together: BY_EVENT,
                ..Row::gone("leaves_without_dying")
            },
            Self::LeavesGraveyard => Row {
                seen: Seen::Back,
                from: Said::Must,
                ..Row::moved("leaves_graveyard", Asks::PRINTED)
            },
            Self::PutIntoGraveyard => Row {
                to: Said::Must,
                successor: true,
                ..Row::moved("put_into_graveyard", Asks::PRINTED)
            },
            Self::PutIntoExile => Row::moved(
                "put_into_exile",
                Asks::PRINTED.and(Asks::OWNER).and(Asks::HIDDEN),
            ),
            Self::Sacrifices => Row {
                who: Said::Must,
                names_who: true,
                ..Row::gone("sacrifices")
            },
            Self::Discards => Row {
                successor: true,
                together: BY_EVENT,
                carries: Carries::Ability,
                ..Row::card("discards", Asks::PRINTED)
            },
            Self::Mills => Row {
                counts: true,
                together: BY_ACTOR,
                ..Row::card("mills", Asks::PRINTED).told(" milled")
            },
            Self::Plays => Row {
                from: Said::May,
                ..Row::card("plays", NONE)
            },
            Self::Draws => Row::by("draws"),
            Self::GainsLife => Row {
                counts: true,
                ..Row::by("gains_life")
            },
            Self::LosesLife => Row {
                counts: true,
                together: BY_EVENT,
                ..Row::by("loses_life")
            },
            Self::Surveils => Row::by("surveils").told(" surveiled"),
            Self::Explores => Row::of("explores").told(" explored"),
            Self::Connives => Row::of("connives").told(" connived"),
            Self::Tempts => Row::by("tempts").told(" got tempted by the Ring"),
            Self::Ventures => Row::by("ventures"),
            Self::CompletesDungeon => Row::by("completes_dungeon"),
            Self::ManifestsDread => Row::by("manifests_dread")
                .unwatched()
                .told(" manifested dread"),
            Self::Exerts => Row::of("exerts").told(" exerted"),
            Self::Beholds => Row::of("beholds"),
            // CR 701.22a: the cards the scry looked at.
            Self::Scries => Row {
                counts: true,
                ..Row::by("scries").told(" scried")
            },
            Self::Shuffles => Row::by("shuffles"),
            Self::Searches => Row::by("searches"),
            Self::Proliferates => Row::by("proliferates").told(" proliferated"),
            Self::CommitsCrime => Row::by("commits_crime"),
            Self::WinsClash => Row::by("wins_clash").told(" won the clash"),
            Self::Exploits => Row::of("exploits").unwatched(),
            Self::FlipsCoin => Row {
                carries: Carries::Turned,
                ..Row::by("flips_coin")
            },
            Self::StaticApplied => Row {
                carries: Carries::Link,
                ..Row::new("static_applied")
            },
            Self::BecomesTapped => Row {
                asks: PERMANENT.and(Asks::FOUGHT),
                other: Said::May,
                carries: Carries::Tap,
                together: BY_EVENT,
                ..Row::of("becomes_tapped")
            },
            Self::BecomesUntapped => Row {
                asks: PERMANENT.and(Asks::FOUGHT),
                ..Row::of("becomes_untapped")
            },
            Self::TapsForMana => Row {
                who: Said::Must,
                names_who: true,
                asks: PERMANENT.and(Asks::FOUGHT).and(Asks::PRODUCER),
                carries: Carries::Tap,
                ..Row::of("taps_for_mana")
            },
            Self::TurnedFaceUp => Row::of("turned_face_up"),
            Self::Transforms => Row::of("transforms"),
            Self::Mutates => Row::of("mutates"),
            Self::GainsMark => Row {
                who: Said::May,
                names_who: true,
                what: Said::May,
                carries: Carries::Mark,
                ..Row::of("gains_mark")
            },
            Self::Attached => Row {
                other: Said::Must,
                ..Row::of("attached")
            },
            Self::Unattached => Row {
                seen: Seen::Back,
                names_what: false,
                other: Said::Must,
                ..Row::of("unattached")
            },
            Self::DayNightChanges => Row {
                carries: Carries::Turned,
                ..Row::new("day_night_changes")
            },
            Self::StepBegins => Row {
                who: Said::Must,
                carries: Carries::Step,
                ..Row::new("step_begins")
            },
            Self::Attacks => Row {
                names_who: true,
                defended: true,
                carries: Carries::Attack,
                ..Row::fights("attacks", PERMANENT.and(Asks::COMMANDER))
            },
            Self::DeclaresAttack => Row {
                who: Said::Must,
                names_who: true,
                names_what: false,
                seen: Seen::After,
                defended: true,
                counts: true,
                carries: Carries::Attack,
                ..Row::fights("declares_attack", PERMANENT.and(Asks::COMMANDER))
            },
            Self::AttacksUnblocked => Row {
                asks: NONE,
                seen: Seen::After,
                defended: true,
                ..Row::fights("attacks_unblocked", NONE)
            },
            Self::Blocks => Row {
                other: Said::May,
                ..Row::fights("blocks", PERMANENT.and(Asks::NO_MARK))
            },
            Self::BlocksCreature => Row {
                other: Said::Must,
                ..Row::fights("blocks_creature", NONE)
            },
            Self::BecomesBlocked => Row {
                other: Said::May,
                defended: true,
                ..Row::fights(
                    "becomes_blocked",
                    Asks::FIGHTING.and(Asks::FOUGHT).and(Asks::NO_MARK),
                )
            },
            Self::BecomesBlockedByCreature => Row {
                other: Said::Must,
                ..Row::fights("becomes_blocked_by_creature", NONE)
            },
            Self::IsDealtDamage => Row {
                asks: Asks::FIGHTING.and(Asks::FOUGHT),
                seen: Seen::Before,
                counts: true,
                carries: Carries::Damage,
                ..Row::of("is_dealt_damage")
            },
            Self::DealsDamage => Row {
                asks: Asks::FIGHTING.and(Asks::FOUGHT),
                other: Said::May,
                other_player: Said::May,
                counts: true,
                together: BY_ANY,
                carries: Carries::Damage,
                ..Row::of("deals_damage")
            },
            Self::DamagePrevented => Row {
                what: Said::May,
                stands: false,
                other: Said::May,
                other_player: Said::May,
                counts: true,
                ..Row::of("damage_prevented")
            },
            // Only the body of the effect that replaced it reads it.
            Self::Spared => Row::of("spared").unwatched(),
            Self::Casts => Row {
                from: Said::May,
                ..Row::spell("casts", Asks::CAST.and(Asks::COMMANDER))
            },
            Self::Copies => Row::spell("copies", NONE),
            Self::Activates => Row {
                other: Said::May,
                from: Said::May,
                carries: Carries::Ability,
                ..Row::by("activates")
            },
            Self::BecomesTarget => Row {
                who: Said::Must,
                names_who: true,
                what: Said::May,
                other_player: Said::May,
                ..Row::of("becomes_target")
            },
            Self::Expends => Row::by("expends"),
            Self::Moves => Row::new("moves").unwatched(),
            Self::IsDestroyed => Row::of("is_destroyed").unwatched(),
            Self::ProducesMana => Row::by("produces_mana").unwatched(),
        }
    }

    /// CR 700.13, 701.1: a completed keyword action, or a crime, which the
    /// turn's history keeps under its own name.
    pub fn is_action(self) -> bool {
        (Self::Surveils..=Self::Exploits).contains(&self)
    }

    /// Of those, one done to one permanent, which its event names.
    pub fn has_participant(self) -> bool {
        self.is_action() && self.row().what != Said::No
    }

    /// CR 701.54a: the action itself chooses an object, when one can be.
    pub fn chooses_object(self) -> bool {
        self == Self::Tempts
    }

    /// Its record needs no evidence of the instruction that did it.
    pub fn stands_alone(self) -> bool {
        matches!(
            self,
            Self::Ventures
                | Self::CompletesDungeon
                | Self::Surveils
                | Self::Scries
                | Self::Shuffles
                | Self::Searches
                | Self::Proliferates
                | Self::CommitsCrime
        )
    }

    /// CR 603.10a, c: it is checked in the state immediately before it, as
    /// are the abilities it triggers.
    pub fn looks_back(self) -> bool {
        self.row().seen == Seen::Back
    }

    /// CR 601.2, 707.10: it puts a spell onto the stack.
    pub fn of_spell(self) -> bool {
        matches!(self, Self::Casts | Self::Copies)
    }
}
