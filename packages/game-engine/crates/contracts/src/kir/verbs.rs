//! Verbs and their operands: one game action each.
use super::*;
use crate::{ManaProduction, ManaUnitRule};

mod changes;
mod continuous;
mod counters;
mod movement;
mod rules;
mod tokens;

pub use changes::{
    Change, ChangeOp, ColorsValue, CopyChange, GrantedAbility, Layer, SubtypeFamily, SubtypesValue,
    Supertype,
};
pub use continuous::{CombatScope, Until};
pub use counters::{
    CounterKind, CounterPart, CounterPick, EntryCounter, PlayerCounterKind, PlayerCounters,
    SplitHalf, plain_counter_name,
};
pub use movement::{
    AttackEntry, ClearedStatus, Destination, EntryFace, FaceDownEntry, FaceDownListing, FaceTurn,
    LibraryOrder, LibraryPartitionDestination, LibraryPlace,
};
pub use rules::{
    EventChange, InstallableRule, MoveCause, NamedTurn, ReplacedEvent, ReplacedKind, Replacement,
    ReplacementUses, WaitTimes, Waits,
};
pub use tokens::{TokenPart, TokenSpec};

// ---------------------------------------------------------------------------
// Verb operands
// ---------------------------------------------------------------------------

/// Who or what damage is dealt to (CR 120.1-120.3).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "to", rename_all = "snake_case", deny_unknown_fields)]
pub enum DamageTo {
    /// CR 506.4c, 608.2h: the player or planeswalker this object is attacking.
    Attacked {
        attacker: Ref,
    },
    /// One object, player or any-target occurrence.
    Ref {
        who: Ref,
    },
    Players {
        players: PlayerExpr,
    },
    Objects {
        set: SetExpr,
    },
}

/// CR 115.3, 120.2: one damage clause. Each listed recipient part is dealt
/// `amount` once; parts are of different kinds (one any-target `Ref`, one
/// player expression, one object set), so a recipient in two parts is still
/// dealt the clause's damage once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DamageHit {
    pub to: Vec<DamageTo>,
    pub amount: Amount,
}

/// One game action. A verb acts on every member of its operands as one
/// simultaneous event unless its rule says otherwise (CR 608.2c, 101.4).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "verb", rename_all = "snake_case", deny_unknown_fields)]
pub enum Verb {
    /// CR 707.10: put copies of the named spell or ability on the stack
    /// without casting or activating them.
    CopyStackObject {
        what: Ref,
        copier: PlayerExpr,
        count: Amount,
        may_retarget: bool,
        /// CR 707.9, 707.10: what each copy of a spell has instead.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<CopyChange>,
    },
    /// CR 115.7a/d: change the announced targets of a spell or ability on
    /// the stack.
    RetargetStackObject {
        what: Ref,
        mode: RetargetMode,
    },
    ReturnFromLinkedExile,
    /// CR 121.1-121.2.
    Draw {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 119.3.
    GainLife {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 119.3.
    LoseLife {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 119.5: `player`'s life total becomes `amount`: they gain or lose
    /// the difference.
    SetLife {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 701.12a, 701.12g: `player`'s life total and `object`'s `stat`
    /// become each other's previous value, or nothing happens.
    ExchangeLife {
        player: PlayerExpr,
        object: Ref,
        stat: Stat,
    },
    /// CR 104.2b, 104.3e: an effect states that `player` wins or loses the
    /// game. A player who can't win or can't lose doesn't (CR 101.2).
    GameResult {
        player: PlayerExpr,
        result: PlayerResult,
    },
    /// CR 114.1-4: `player` gets an emblem with these abilities, which
    /// function in the command zone. Card and permanent filters cannot
    /// match it (CR 114.5).
    CreateEmblem {
        player: PlayerExpr,
        triggered: Vec<crate::TriggeredAbility>,
        statics: Vec<crate::StaticAbility>,
    },
    /// CR 500.8: `phases`, in order, directly after the current phase.
    /// "After this main phase" is a [`Cond::CurrentPhase`] around it.
    AddPhases {
        phases: Vec<PhaseKind>,
    },
    /// CR 500.7: each of these players takes `count` extra turns after this
    /// one. The turn added last is taken first.
    AddTurns {
        player: PlayerExpr,
        count: u32,
    },
    /// CR 106.4: each of these players loses all unspent mana.
    LoseMana {
        player: PlayerExpr,
    },
    /// CR 614.10: each of these players skips `what` as it would next begin
    /// for them. One that begins first uses nothing up (CR 614.10a).
    Skip {
        player: PlayerExpr,
        what: TurnPart,
        times: SkipTimes,
        during: SkipDuring,
    },
    /// CR 725.1: every object on the stack is exiled, this one included, and
    /// the turn goes straight to its cleanup step once the instructions after
    /// this one are done.
    EndTurn {},
    /// CR 701.49. A named dungeon constrains only the initial entry.
    Venture {
        player: PlayerExpr,
        into: Option<crate::dungeons::DungeonName>,
    },
    /// CR 732.1: it becomes day or night for the whole game.
    SetDayNight {
        to: DayNight,
    },
    Fight {
        first: Ref,
        second: Ref,
    },
    /// CR 120.2, 120.4: `source` deals each hit's damage at once; a
    /// recipient named by several hits is dealt their sum as one event.
    Damage {
        source: Ref,
        hits: Vec<DamageHit>,
        /// CR 615.12: "The damage can't be prevented."
        #[serde(default, skip_serializing_if = "is_false")]
        unpreventable: bool,
    },
    /// CR 701.8.
    Destroy {
        what: SetExpr,
        /// CR 701.19c.
        #[serde(default, skip_serializing_if = "is_false")]
        regeneration_forbidden: bool,
    },
    /// CR 400.3, 400.7: a zone change.
    Move {
        what: SetExpr,
        to: Destination,
    },
    /// CR 701.26a.
    Tap {
        what: SetExpr,
    },
    /// CR 701.26b.
    Untap {
        what: SetExpr,
    },
    /// CR 702.26b, d, g, h: the permanents phase out as one simultaneous
    /// event, so an attachment whose host is in the set phases out
    /// indirectly with it.
    PhaseOut {
        what: SetExpr,
    },
    /// CR 701.12a-b, 611.2a: the two permanents of `what` each come under
    /// the control of the other's controller, with one timestamp and no end.
    /// Nothing happens unless both are there under different controllers.
    ExchangeControl {
        what: SetExpr,
    },
    /// CR 120.6, 506.4: the permanents lose a status that is no
    /// characteristic.
    ClearStatus {
        what: SetExpr,
        status: ClearedStatus,
    },
    /// CR 122.
    GiveCounters {
        player: PlayerExpr,
        counter: PlayerCounterKind,
        amount: Amount,
    },
    /// CR 122.1, 729.1: remove up to `amount` counters from the player, who
    /// loses no more than they have. Only a rule's own trigger does this; no
    /// card's program is admitted with it.
    RemovePlayerCounters {
        player: PlayerExpr,
        counter: PlayerCounterKind,
        amount: Amount,
    },
    /// CR 122.6, 608.2c: each part puts its counters on each object it
    /// names. The parts are one simultaneous placement; an object two parts
    /// name gets both, one event per object carrying every kind.
    PutCounters {
        parts: Vec<CounterPart>,
    },
    /// CR 701.34a: each permanent in `on` and each player `players`
    /// denotes gets `amount` more counters of each kind already there.
    /// Without players the amount is CountersOn { object, None }, which here
    /// alone reads each kind on its own: the recipient's to double them (CR
    /// 701.10e), or another object's, as it last was, to put its counters
    /// on each of `on` (CR 122.8).
    AddExistingCounters {
        on: SetExpr,
        #[serde(skip_serializing_if = "Option::is_none")]
        players: Option<PlayerExpr>,
        amount: Amount,
    },
    /// CR 701.15, 701.37, 717.2a, 726.2: what permanents or a player become.
    Mark {
        on: MarkHolder,
        name: MarkName,
        change: MarkChange,
    },
    /// CR 702.170c, 702.185b: an exiled card gets this designation, and with
    /// it the permission it stands for.
    MarkExiled {
        on: SetExpr,
        designation: crate::ExileDesignation,
    },
    /// CR 122.5, 608.2f: remove from `from` and place on each of `to` in
    /// one action; `amount` is fixed or each recipient's divided share.
    TransferCounters {
        from: Ref,
        to: SetExpr,
        counter: CounterPick,
        amount: Amount,
    },
    /// CR 122.1, 609.3: remove `amount` counters of the kind, or of each
    /// kind, from each object, or as many as it has; no `amount` is all of
    /// them. Over several objects it is one simultaneous event (CR 608.2f).
    /// A total across kinds is a division among them ([`Divided::Kinds`]).
    RemoveCounters {
        from: SetExpr,
        counter: CounterPick,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        amount: Option<Amount>,
    },
    /// CR 111.1, 701.7a: one simultaneous creation, in printed order.
    CreateTokens {
        controller: PlayerExpr,
        parts: Vec<TokenPart>,
        /// CR 111.1, 614.1c: the tokens enter tapped.
        #[serde(default, skip_serializing_if = "is_false")]
        tapped: bool,
        /// CR 508.4: the tokens enter attacking.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attacking: Option<AttackEntry>,
        /// CR 122.6, 614.1c: each token enters with these counters.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counters: Vec<EntryCounter>,
        /// CR 303.4i: the permanent an Aura token is created attached to; it
        /// isn't created if it can't enchant exactly that.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attached: Option<SetExpr>,
    },
    /// CR 701.17.
    Mill {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 401.2, 406.3: exile the top cards of the player's library face up.
    /// The moved cards are the step's public result (CR 400.7). With
    /// `until`, cards are exiled one at a time until `amount` exiled cards
    /// match it or the library is empty; each card is tested as it is in
    /// exile (CR 701.57a, 702.85a). `linked` cards are "exiled with" the
    /// ability's source (CR 607.2a).
    ExileLibraryTop {
        player: PlayerExpr,
        amount: Amount,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<Pred>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        linked: bool,
    },
    /// CR 406.3: `who` may look at the exiled cards of `what` that are face
    /// down for as long as each stays exiled, whatever becomes of the words
    /// that allowed it.
    LetLook {
        what: SetExpr,
        who: PlayerExpr,
    },
    /// CR 611.2a-c, 400.7: leave to play cards for a time. Flashback fixes
    /// its recipients as the effect begins.
    Permit {
        permit: Permit,
        until: Until,
    },
    /// CR 707.12: the controller creates `count` copies of each card in
    /// `what` in the zone that card is in. The step result is the copies,
    /// which a later `Play` of this instruction may cast; an uncast copy
    /// ceases to exist at the next check (CR 704.5e).
    CopyCard {
        what: SetExpr,
        count: Amount,
    },
    /// CR 608.2g, 601.2a-i, 305.2a-b: the permit is used while this
    /// instruction resolves, one card at a time. A cast spell becomes the
    /// topmost object and no player receives priority.
    Play {
        permit: Permit,
    },
    /// CR 701.9.
    Discard {
        player: PlayerExpr,
        /// Omitting the count discards the entire hand without a choice.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        amount: Option<Amount>,
        /// CR 107.1c, 608.2d: at most `amount`, or without one any number.
        #[serde(default, skip_serializing_if = "is_false")]
        up_to: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        random: bool,
        /// CR 701.9a-b, 609.3: the cards to discard, with no count and no
        /// choice: `player` discards those members still in their own hand,
        /// in one event (another player may have chosen them).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        what: Option<SetExpr>,
    },
    /// CR 701.21: each denoted player chooses and sacrifices. Omitting the
    /// count sacrifices every qualifying permanent each denoted player
    /// controls, without a choice, in one event (CR 701.21a: "sacrifices
    /// all ... they control").
    Sacrifice {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<Amount>,
        /// CR 107.1c, 608.2d: at most `count`, or without one any number.
        #[serde(default, skip_serializing_if = "is_false")]
        up_to: bool,
        what: SetExpr,
    },
    /// CR 106.4.
    AddMana {
        player: PlayerExpr,
        production: ManaProduction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spend_restriction: Option<ManaUnitRule>,
        /// CR 106.4, 500.5, 514.2: "Until end of turn, you don't lose this
        /// mana as steps and phases end."
        #[serde(default, skip_serializing_if = "crate::ManaUntil::is_step")]
        until: crate::ManaUntil,
    },
    /// CR 701.6a: a countered spell goes to its owner's graveyard, or `to`
    /// instead if it is `only`.
    Counter {
        what: Ref,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<Destination>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        only: Option<Pred>,
    },
    /// CR 305.2, 514.2, 613.11: increase the controller's land-play allowance this turn.
    AdditionalLandPlays {
        player: PlayerExpr,
        amount: Amount,
    },
    /// CR 701.3: each member that can be attached to `to` moves there, all
    /// together; the others don't move (CR 701.3b).
    Attach {
        what: SetExpr,
        to: Ref,
    },
    /// CR 611.2a-c, 613.1, 613.7b: one resolving continuous effect. Its
    /// changes apply, each in its own layer, to the set captured as the verb
    /// is performed, for the stated duration.
    Continuous(Lasting<Fixed>),
    /// CR 508.1c-d, 509.1b, 611.2c: combat rules that last `until`. A named
    /// scope is one object (`One`) or every legal member of a variable
    /// occurrence (`Targets{[0]}`), one stored effect per member (CR 608.2b).
    SetCombatRules {
        affects: CombatScope<SetExpr>,
        rules: Vec<CombatRule>,
        until: Until,
    },
    /// CR 614.1, 615.1, 611.2a: a resolving replacement effect.
    InstallReplacement {
        replacement: Replacement,
        until: Until,
    },
    /// CR 611.2a-c: a resolving rule that lasts `until`.
    InstallRule {
        rule: InstallableRule,
        until: Until,
    },
    /// CR 701.27a, 708.2: every member turns over together; one that can't is
    /// skipped.
    ChangeFace {
        what: SetExpr,
        #[serde(default, skip_serializing_if = "FaceTurn::is_other")]
        to: FaceTurn,
    },
    /// CR 701.22a, 701.25a: privately partition a library prefix. Order
    /// the unchosen cards on top and send the chosen cards to `destination`.
    PartitionLibraryTop {
        player: PlayerExpr,
        amount: Amount,
        destination: LibraryPartitionDestination,
    },
    /// CR 701.24. CR 701.24b: a card found and put back afterwards is no
    /// part of it.
    Shuffle {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        except: Option<SetExpr>,
    },
}

/// The checker module that describes a verb: its operands, audit, nesting
/// limits, capabilities and step result (`kir::check`'s `VerbDesc`). A new
/// verb names its family here and is described in that family's module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VerbFamily {
    Player,
    Play,
    Stack,
    Damage,
    Destroy,
    MoveZone,
    Status,
    Counters,
    Tokens,
    Library,
    Mana,
    Modify,
}

/// How many occurrences a skip takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SkipTimes {
    Next { count: u32 },
    All,
}

/// Which occurrences a skip waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkipDuring {
    Any,
    ThisTurn,
    /// The player's next turn that begins.
    NextTurn,
}

impl TurnPart {
    /// Whether an effect can skip this so. A turn is in no other turn, every
    /// one of something needs an end, and only a static skips extra turns.
    pub fn skipped_by_effect(self, times: SkipTimes, during: SkipDuring) -> bool {
        match (self, times) {
            (Self::ExtraTurn, _)
            | (_, SkipTimes::Next { count: 0 })
            | (Self::Turn, SkipTimes::All) => false,
            (Self::Turn, _) => during == SkipDuring::Any,
            (_, SkipTimes::All) => during != SkipDuring::Any,
            _ => true,
        }
    }
}

impl Verb {
    /// CR 701.24a: `player` shuffles their whole library.
    pub const fn shuffle(player: PlayerExpr) -> Self {
        Self::Shuffle {
            player,
            except: None,
        }
    }

    /// CR 607.2a: whether the exiled cards are linked to the source.
    pub fn exiles_linked(&self) -> bool {
        self.linked_exile_face_down().is_some()
    }

    /// CR 406.3, 607.2a: [`Self::exiles_linked`], face down.
    pub fn exiles_linked_face_down(&self) -> bool {
        self.linked_exile_face_down() == Some(true)
    }

    /// CR 607.2a, 610.3: whether the cards this exiles are kept for its
    /// source, which must then be an object.
    pub(crate) fn exiles_for_source(&self) -> bool {
        self.linked_exile_face_down().is_some()
            || matches!(
                self,
                Self::Move {
                    to: Destination::ExileUntilSourceLeaves,
                    ..
                }
            )
    }

    fn linked_exile_face_down(&self) -> Option<bool> {
        match self {
            Self::Move {
                to: Destination::ExileLinkedToSource { face_down },
                ..
            } => Some(*face_down),
            Self::ExileLibraryTop { linked: true, .. } => Some(false),
            _ => None,
        }
    }

    /// CR 108.3, 111.2: the owners of the objects bound to `var` create
    /// tokens.
    pub(crate) fn creates_for_owners_of(&self, var: u32) -> bool {
        matches!(self, Self::CreateTokens {
            controller: PlayerExpr::OwnerOf { object: Ref::BoundVar { id } },
            ..
        } if *id == var)
    }

    /// CR 111.1, 111.4: the controller creates tokens whose counts and
    /// characteristics are all printed, reading no binding.
    pub fn fixed_token_recipe(&self) -> bool {
        let fixed =
            |amount: &Option<Amount>| amount.as_ref().is_none_or(|a| a.as_fixed().is_some());
        matches!(self, Self::CreateTokens { controller, parts, attached: None, .. }
        if controller.is_you()
            && parts.iter().all(|part| {
                // CR 107.3b: an announced X is one number for every pass.
                (part.count.as_fixed().is_some()
                    || part.count == Amount::Var { of: Ref::AnnouncedX })
                    && matches!(&part.token, TokenSpec::Recipe(recipe)
                        if fixed(&recipe.power) && fixed(&recipe.toughness))
            }))
    }

    /// CR 120.2: one damage clause naming one recipient part.
    pub fn damage(source: Ref, to: DamageTo, amount: Amount) -> Self {
        Self::Damage {
            source,
            hits: vec![DamageHit {
                to: vec![to],
                amount,
            }],
            unpreventable: false,
        }
    }

    /// One counter clause (CR 122.6).
    pub fn put_counters(on: SetExpr, counter: CounterKind, amount: Amount) -> Self {
        Self::PutCounters {
            parts: vec![CounterPart {
                on,
                counter,
                amount,
            }],
        }
    }

    /// The one clause of a single-part placement.
    pub fn sole_counter_part(&self) -> Option<&CounterPart> {
        match self {
            Self::PutCounters { parts } => match parts.as_slice() {
                [part] => Some(part),
                _ => None,
            },
            _ => None,
        }
    }

    /// CR 701.15a, 701.37a: each of `on` gets the mark.
    pub fn give_mark(on: SetExpr, name: MarkName) -> Self {
        Self::Mark {
            on: MarkHolder::Objects(on),
            name,
            change: MarkChange::Give,
        }
    }

    /// CR 608.2c: the one set of permanents a step acts on without moving
    /// them, which a later step of the same resolution can call "those".
    /// Announced damage recipients can be players (CR 115.4), so only a
    /// board set or its snapshot answers for a damage step.
    pub fn acted_set_mut(&mut self) -> Option<&mut SetExpr> {
        match self {
            Self::PutCounters { parts } => match parts.as_mut_slice() {
                [part] => Some(&mut part.on),
                _ => None,
            },
            Self::Tap { what } | Self::Untap { what } => Some(what),
            Self::Mark {
                on: MarkHolder::Objects(on),
                ..
            } => Some(on),
            Self::Damage { hits, .. } => match hits.as_mut_slice() {
                [DamageHit { to, .. }] => match to.as_mut_slice() {
                    [
                        DamageTo::Objects {
                            set: set @ (SetExpr::Matching { .. } | SetExpr::Pool { .. }),
                        },
                    ] => Some(set),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    }

    /// [`Self::acted_set_mut`], read.
    pub fn acted_set(&self) -> Option<&SetExpr> {
        match self {
            Self::PutCounters { parts } => match parts.as_slice() {
                [part] => Some(&part.on),
                _ => None,
            },
            Self::Tap { what } | Self::Untap { what } => Some(what),
            Self::Mark {
                on: MarkHolder::Objects(on),
                ..
            } => Some(on),
            Self::Damage { hits, .. } => match hits.as_slice() {
                [DamageHit { to, .. }] => match to.as_slice() {
                    [
                        DamageTo::Objects {
                            set: set @ (SetExpr::Matching { .. } | SetExpr::Pool { .. }),
                        },
                    ] => Some(set),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    }

    pub fn continuous(what: SetExpr, until: Until, changes: Vec<Change>) -> Self {
        Self::Continuous(Lasting {
            hold: Fixed { what, until },
            changes,
        })
    }

    /// A signed P/T change, a P/T switch or a keyword grant, alone, for an
    /// admitted duration (CR 611.2a-c, 613.1f, 613.4c-d, 514.2).
    pub fn temporary_modification(&self) -> Option<(&SetExpr, &Change)> {
        match self {
            Self::Continuous(Lasting {
                hold: Fixed { what, .. },
                changes,
            }) => match changes.as_slice() {
                [change]
                    if change.grants_unquoted()
                        || matches!(
                            change,
                            Change::PowerToughness { .. }
                                | Change::MultiplyPowerToughness { .. }
                                | Change::SwitchPowerToughness
                        ) =>
                {
                    Some((what, change))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// CR 608.2b, 611.2c: a resolving continuous effect whose changes read
    /// no announced target, so it changes every object of its set alike.
    /// Returns that set.
    pub fn uniform_continuous(&self) -> Option<&SetExpr> {
        let Self::Continuous(Lasting {
            hold: Fixed { what, until },
            changes,
        }) = self
        else {
            return None;
        };
        // The changes alone, on a set that names no target.
        let changes_only = Node::Do(Self::Continuous(Lasting {
            hold: Fixed {
                what: SetExpr::source(),
                until: until.clone(),
            },
            changes: changes.clone(),
        }));
        target_slots(&changes_only).is_empty().then_some(what)
    }

    /// CR 601.2d: the group whose picks this damage or placement gives their
    /// shares.
    pub fn divided_slot(&self) -> Option<u32> {
        match self {
            Self::Damage { hits, .. } => hits.iter().find_map(|hit| hit.amount.divided_share()),
            Self::PutCounters { parts } => {
                parts.iter().find_map(|part| part.amount.divided_share())
            }
            _ => None,
        }
    }

    /// CR 115.3, 608.2b: the verb acts once on every pick of the target
    /// groups it names, as one set.
    pub fn batches_targets(&self) -> bool {
        let whole = |what: &SetExpr| matches!(what, SetExpr::Targets { .. });
        // CR 608.2b, 611.2c: one continuous effect on every legal member
        // ("they each get +2/+2", "become the color of your choice").
        if let Some(what) = self.uniform_continuous() {
            return whole(what);
        }
        match self {
            Self::Tap { what }
            | Self::Untap { what }
            | Self::PhaseOut { what }
            | Self::ChangeFace { what, .. }
            | Self::ExchangeControl { what }
            | Self::ClearStatus { what, .. }
            | Self::Destroy { what, .. }
            | Self::Move {
                what,
                to:
                    Destination::Exile { .. }
                    | Destination::ExileLinkedToSource { .. }
                    | Destination::ExileUntilSourceLeaves
                    | Destination::OwnerHand
                    | Destination::Library { .. }
                    | Destination::Battlefield { .. },
            }
            // CR 608.2g: the legal members are cast one at a time.
            => whole(what),
            Self::Play { permit } => permit.uses.is_none() && whole(&permit.cards),
            Self::AddExistingCounters {
                on,
                players: None,
                amount,
            } => amount.kinds_held_by().is_some() && whole(on),
            // CR 502.3, 608.2b, 611.2c: one rule per legal member.
            Self::InstallRule {
                rule:
                    InstallableRule::UntapSkip {
                        affects: target, ..
                    },
                ..
            }
            | Self::SetCombatRules {
                affects: CombatScope::Target { target },
                ..
            } => whole(target),
            // CR 120.3, 608.2b: one damage event dealing the amount to each
            // legal member of the whole group.
            Self::Damage { source, hits, .. } if matches!(hits.as_slice(), [DamageHit { to, .. }]
                if matches!(to.as_slice(), [DamageTo::Objects { set }] if whole(set))) =>
            {
                let reads = Node::Do(Self::damage(
                    *source,
                    DamageTo::Ref { who: Ref::Source },
                    hits[0].amount.clone(),
                ));
                target_slots(&reads).is_empty()
            }
            // CR 120.3, 608.2f: one damage event, each hit dealing the shared
            // amount to a group's sole pick; an illegal one's hit has no
            // recipient. One hit is the one-target form its own slot rules
            // decide.
            Self::Damage {
                source: Ref::Source,
                hits,
                ..
            } if hits.len() >= 2 => {
                let reads = Node::Do(Self::damage(
                    Ref::Source,
                    DamageTo::Ref { who: Ref::Source },
                    hits[0].amount.clone(),
                ));
                target_slots(&reads).is_empty()
                    && hits.iter().all(|hit| {
                        hit.amount == hits[0].amount
                            && matches!(
                                hit.to.as_slice(),
                                [DamageTo::Ref {
                                    who: Ref::Target { .. },
                                }]
                            )
                    })
            }
            // CR 603.2c, 608.2f: one placement event on every legal member,
            // of one number or of each one's announced share (CR 601.2d).
            Self::PutCounters { parts } => match parts.as_slice() {
                [part] if whole(&part.on) => {
                    let amount = Node::Do(Self::PutCounters {
                        parts: vec![CounterPart {
                            on: SetExpr::source(),
                            ..part.clone()
                        }],
                    });
                    target_slots(&amount).is_empty()
                }
                _ => false,
            },
            _ => false,
        }
    }

    pub(crate) fn family(&self) -> VerbFamily {
        use VerbFamily as F;
        match self {
            Self::Draw { .. }
            | Self::GainLife { .. }
            | Self::LoseLife { .. }
            | Self::SetLife { .. }
            | Self::ExchangeLife { .. }
            | Self::GameResult { .. }
            | Self::CreateEmblem { .. }
            | Self::AddPhases { .. }
            | Self::AddTurns { .. }
            | Self::LoseMana { .. }
            | Self::Skip { .. }
            | Self::EndTurn {}
            | Self::Venture { .. }
            | Self::SetDayNight { .. }
            | Self::Discard { .. } => F::Player,
            Self::LetLook { .. }
            | Self::Permit { .. }
            | Self::Play { .. }
            | Self::AdditionalLandPlays { .. } => F::Play,
            Self::CopyStackObject { .. }
            | Self::RetargetStackObject { .. }
            | Self::Counter { .. } => F::Stack,
            Self::Damage { .. } | Self::Fight { .. } => F::Damage,
            Self::Destroy { .. } | Self::Sacrifice { .. } => F::Destroy,
            Self::Move { .. } | Self::ReturnFromLinkedExile => F::MoveZone,
            Self::Tap { .. }
            | Self::Untap { .. }
            | Self::PhaseOut { .. }
            | Self::ClearStatus { .. }
            | Self::ChangeFace { .. } => F::Status,
            Self::Mark { on, .. } => match on {
                MarkHolder::Objects(_) => F::Counters,
                MarkHolder::Player(_) => F::Player,
            },
            Self::GiveCounters { .. }
            | Self::RemovePlayerCounters { .. }
            | Self::PutCounters { .. }
            | Self::AddExistingCounters { .. }
            | Self::MarkExiled { .. }
            | Self::TransferCounters { .. }
            | Self::RemoveCounters { .. } => F::Counters,
            Self::CreateTokens { .. } | Self::CopyCard { .. } => F::Tokens,
            Self::Mill { .. }
            | Self::ExileLibraryTop { .. }
            | Self::Shuffle { .. }
            | Self::PartitionLibraryTop { .. } => F::Library,
            Self::AddMana { .. } => F::Mana,
            Self::Continuous(_)
            | Self::SetCombatRules { .. }
            | Self::InstallReplacement { .. }
            | Self::InstallRule { .. }
            | Self::ExchangeControl { .. }
            | Self::Attach { .. } => F::Modify,
        }
    }
}

/// Who a [`Verb::Mark`] changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MarkHolder {
    Objects(SetExpr),
    /// CR 726.1: a player has it independently of any card.
    Player(PlayerExpr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MarkChange {
    Give,
    /// CR 701.60a: it has it no more.
    Take,
    /// CR 709.5f: this half, if it is locked.
    Unlock(super::SplitHalf),
    /// CR 709.5g: this half, if it is unlocked.
    Lock(super::SplitHalf),
    /// CR 717.2a: its number becomes this one.
    Set(u8),
    /// CR 702.179c: its number goes up by this, from nothing if it has none.
    Raise(u8),
}

/// What [`Verb::GameResult`] does to its player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerResult {
    /// CR 104.2b: the game ends at once with this winner (CR 104.1).
    Wins,
    /// CR 104.3e, 104.5: the player leaves the game (CR 800.4a).
    Loses,
}

/// CR 732.1: the designation the whole game has; none until one is set.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DayNight {
    Day,
    Night,
}

/// A phase kind [`Verb::AddPhases`] adds or [`Cond::CurrentPhase`] reads.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PhaseKind {
    /// CR 501.1: an added one has its untap, upkeep and draw steps.
    Beginning,
    /// CR 505.1a: either main phase; an added one is a postcombat main phase.
    Main,
    Combat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RetargetMode {
    ChooseNew,
    ChangeAll,
}
