use super::*;

/// CR 608.2a–b, 701.6a–b. Removed includes spells returned without being countered.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "result", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleStackOutcome {
    Resolved,
    Countered {
        by: StackHandle,
    },
    Fizzled,
    Removed,
    /// CR 603.3d, 734.1: placement failed or the announcement was reversed.
    Withdrawn,
}

/// CR 614.1a, 616.1: the replacements that sent a move elsewhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleMoveReplacement {
    pub proposed: Zone,
    pub by: Vec<VisibleMoveReason>,
}

/// CR 122.1h finality, 903.9b commander; any other
/// effect names its source only when this viewer can see it.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "reason", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleMoveReason {
    Finality,
    Commander,
    Effect {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
    },
}

/// One declared attacker and what it attacks (CR 508.1b).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleAttack {
    pub attacker: ObjectHandle,
    pub defender: PlayerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planeswalker: Option<ObjectHandle>,
}

/// One declared blocker and one attacker it blocks (CR 509.1a).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleBlock {
    pub blocker: ObjectHandle,
    pub attacker: ObjectHandle,
}

/// The keyword action a [`VisibleTableEvent::KeywordAction`] completed
/// (CR 701.1).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "keyword", rename_all = "snake_case", deny_unknown_fields)]
pub enum TableKeywordAction {
    /// CR 701.17a-b: `count` cards actually left the library, which is fewer
    /// than instructed when the library ran out.
    Mill {
        count: u32,
    },
    Surveil,
    /// CR 701.22a, 701.22d: the public count of cards the scry looked at,
    /// fewer than instructed when the library ran out. Never the cards.
    Scry {
        looked: u32,
    },
    Explore,
    Connive,
    Tempt,
    ManifestDread,
    Exert,
    WinClash,
}

impl TableKeywordAction {
    /// None for an action the log tells by what it did: a scry and a shuffle
    /// have their own lines.
    pub fn of(action: mtg_contracts::kir::KeywordAction) -> Option<Self> {
        use mtg_contracts::kir::KeywordAction as Kir;
        Some(match action {
            Kir::Surveil => Self::Surveil,
            Kir::Explore => Self::Explore,
            Kir::Connive => Self::Connive,
            Kir::Tempt => Self::Tempt,
            Kir::ManifestDread => Self::ManifestDread,
            Kir::Exert => Self::Exert,
            Kir::WinClash => Self::WinClash,
            Kir::Scry
            | Kir::Shuffle
            | Kir::Search
            | Kir::Proliferate
            | Kir::CommitCrime
            | Kir::Behold
            | Kir::Venture
            | Kir::CompleteDungeon
            | Kir::Exploit => return None,
        })
    }
}

/// What kept a permanent on the battlefield when it would have been
/// destroyed: regeneration (CR 701.19a-b), a shield counter (122.1c),
/// indestructible (702.12b), or another effect (614.6, 702.89a), whose source
/// is named when this seat has a handle for it.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleDestructionBy {
    Regenerated,
    ShieldCounter,
    Indestructible,
    Effect {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
    },
}

/// How a permanent changed face in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VisibleFaceChange {
    /// CR 708.8: turned face up.
    TurnedFaceUp,
    /// CR 708.2a: turned face down.
    TurnedFaceDown,
    /// CR 701.27a: shows its other printed face.
    Transformed,
}

/// CR 700.3: each seat sees the size, only seats shown the pool see oracle ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisiblePile {
    pub count: u32,
    pub cards: Vec<String>,
}

/// What settled the results after a [`VisibleTableEvent::Batch`]. A cause whose
/// stack object has no handle for this seat is `other`.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleBatchCause {
    /// CR 608.2: an instruction or the completion of the resolving `stack`
    /// object, costs paid as it resolves included, mana abilities used to
    /// pay them too (CR 605.3a).
    Resolution { stack: StackHandle },
    /// CR 601.2h, 602.2b: a cost of the spell or ability `stack`.
    Cost { stack: StackHandle },
    /// CR 508-510: combat damage, or a declaration and its costs.
    Combat,
    /// CR 704.3, 903.9a: state-based actions and a commander's return.
    StateBased,
    /// CR 502, 504.1, 505.4, 514: a turn-based action or the turn moving on.
    Turn,
    /// No cause given; never "caused by what came before". Land plays,
    /// casting reversals and mana abilities read so, unless they pay for a
    /// resolving object's cost (then `resolution`).
    Other,
}

/// CR 106.4: one color or colorless in a [`VisibleTableEvent::ManaAdded`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleAddedMana {
    pub color: Color,
    pub amount: Quantity,
}

/// CR 508.1h-j, 509.1d-f: what a declaration cost and its player paid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VisibleDeclarationCost {
    pub mana: ManaCost,
    #[serde(default, skip_serializing_if = "is_zero_quantity")]
    pub life: Quantity,
}

/// CR 401.4: an end of a library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LibraryEnd {
    Top,
    Bottom,
}

/// What a [`VisibleTableEvent::ScheduleChanged`] gave its player.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleScheduleChange {
    /// CR 500.7.
    ExtraTurns { count: u32 },
    /// CR 500.8: in the order they come, in the current turn.
    ExtraPhases {
        phases: Vec<mtg_contracts::kir::PhaseKind>,
    },
    /// CR 614.10.
    Skip {
        what: mtg_contracts::kir::TurnPart,
        times: mtg_contracts::kir::SkipTimes,
        during: mtg_contracts::kir::SkipDuring,
    },
}

/// Cosmetic events local to one viewer's delta, in rules order.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VisibleTableEvent {
    /// The cause of the results after it, until the next `batch` or the end of
    /// this delivery's events; the same cause may repeat. `pushed`,
    /// `resolving`, `optional_answered`, `schedule_changed`, `departed`, `revealed`,
    /// `piles_separated`, `pile_chosen`, `kept_tapped`, `turn_began` and `skipped` stand on their own: a
    /// `batch` says nothing about them and they do not end it. Sent only before a result this seat
    /// sees, or when a continuous effect begins.
    Batch {
        cause: VisibleBatchCause,
    },
    /// CR 500.1, 502.1: `player`'s turn `number` began, in `round` (the
    /// view's `turn.number` and `turn.round`). It comes before everything that happens in that turn. Like every
    /// event it is absent from resume reads.
    TurnBegan {
        player: PlayerId,
        number: u64,
        round: u64,
        /// CR 500.7: an effect added this turn.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        extra: bool,
    },
    /// CR 614.10: `player` skipped this turn or step. It comes before the turn
    /// or step the game went on to. `source` is the permanent that made them,
    /// named as in `damage_dealt`; an effect that had resolved has none.
    Skipped {
        player: PlayerId,
        what: mtg_contracts::kir::TurnPart,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oracle_id: Option<String>,
    },
    /// CR 500.7, 500.8, 614.10: a resolving effect gave `player` extra turns
    /// or phases, or something to skip. Whether an extra turn is itself
    /// skipped is decided only as it would begin (CR 614.10).
    ScheduleChanged {
        player: PlayerId,
        change: VisibleScheduleChange,
    },
    /// CR 309.4, 701.49: the marker entered this room.
    Ventured {
        player: PlayerId,
        destination: mtg_contracts::dungeons::Dungeon,
    },
    /// CR 309.7, 704.5t: the dungeon left the command zone.
    CompletedDungeon {
        player: PlayerId,
        dungeon: mtg_contracts::dungeons::DungeonName,
    },
    /// CR 732.1: it became day or night, from the other one or from neither.
    DayNightChanged {
        to: mtg_contracts::kir::DayNight,
    },
    /// CR 602.2a, 603.3: the viewer's stack identity at announcement.
    /// Targets and costs may still be undecided.
    Pushed {
        handle: StackHandle,
        controller: PlayerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spell: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ability: Option<Box<VisibleAbility>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        triggered: Option<Box<VisibleTriggered>>,
        /// CR 603.2: as the stack row's `event_reads`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        event_reads: Vec<TriggerEventRead>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        copy: bool,
    },
    Resolving {
        handle: StackHandle,
        passed: Vec<PlayerId>,
    },
    /// CR 608.2d: a player answered an optional effect or payment during resolution.
    /// A draw count above zero is a yes. Skipped players raise no event.
    /// Only the chooser receives an answer under a private look (CR 402.3, 701.20e).
    OptionalAnswered {
        /// Public words of the chosen instruction, when safe to name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<String>,
        player: PlayerId,
        accepted: bool,
        /// The number the player chose: a payment's X, how many cards to draw
        /// or how much to divide. `answer` says it too.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        number: Option<Quantity>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<StackHandle>,
    },
    Departed {
        handle: StackHandle,
        outcome: VisibleStackOutcome,
        destination: Option<Zone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        successor: Option<ObjectHandle>,
    },
    /// CR 101.2, 701.6a: the spell or ability `by` would have countered
    /// `handle`, which can't be countered and stays.
    CounterFailed {
        handle: StackHandle,
        by: StackHandle,
    },
    /// `oracle_id` names the card only when it was shown to this viewer as it
    /// moved, or by the search that found it (CR 701.20a, 701.20e, 708.9). Into a library it names only a
    /// permanent that was face down, to every seat (CR 708.9), and several at
    /// once come in no library order (CR 401.4). The move may then have
    /// neither handle. `position` is the end a card put into a library went
    /// to, and `depth` its place from the top (2 or more) when it was put at
    /// neither end (CR 401.7); cards that went in together share it, in no
    /// order. Both are absent unless proven: never after a shuffle of that
    /// library in the same batch, nor when a replacement sent it there.
    /// `actor` is as in `library_placed`.
    Moved {
        from: Zone,
        to: Zone,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        successor: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oracle_id: Option<String>,
        /// CR 701.21a: the permanent was sacrificed, also when a
        /// replacement sent it somewhere other than its owner's graveyard.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        sacrificed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replaced: Option<VisibleMoveReplacement>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<LibraryEnd>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        depth: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actor: Option<PlayerId>,
    },
    /// CR 401.4: `count` cards already in `owner`'s library were put on its
    /// `end`. `cards` names, by oracle id, only those this seat was already
    /// shown: sorted, or with `ordered` in the order they went in, top first.
    /// Only the owner who chose that order gets it. `actor` is another player
    /// who put them there; absent when it was the owner or isn't known.
    LibraryPlaced {
        owner: PlayerId,
        end: LibraryEnd,
        count: u32,
        cards: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        ordered: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actor: Option<PlayerId>,
    },
    /// CR 701.24a: `player` shuffled their library during play.
    Shuffled {
        player: PlayerId,
    },
    /// CR 701.26a-b: permanents one event tapped or untapped, in this seat's
    /// handle order. The untap step, an attack's own taps (508.1f) and a
    /// mana ability's own {T} send none.
    TapChanged {
        objects: Vec<ObjectHandle>,
        tapped: bool,
    },
    /// CR 502.3: permanents `player` chose not to untap in their untap step,
    /// in this seat's handle order. What a limit leaves tapped sends none.
    KeptTapped {
        player: PlayerId,
        objects: Vec<ObjectHandle>,
    },
    TokenCreated {
        creator: PlayerId,
        object: ObjectHandle,
        /// Its name as it was created, for a token gone before any view
        /// shows it; absent when it had none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// CR 723.3c: the controller of a prepared permanent creates its copy in exile.
    PrepareCopyCreated {
        creator: PlayerId,
        object: ObjectHandle,
        source: ObjectHandle,
    },
    /// CR 701.3a, 303.4f: `object` became attached to `to`, also as it entered
    /// the battlefield (after its `moved` or `departed`). Handles only.
    /// One that stops being attached sends none.
    Attached {
        object: ObjectHandle,
        to: PlayerTargetEntity,
    },
    /// CR 701.15a, 701.37a, 709.5e, 726.1: what a permanent or a player
    /// became, or with `lost` is no more. `player` did it, who can be neither
    /// its controller nor its holder.
    Marked {
        player: PlayerId,
        holder: PlayerTargetEntity,
        mark: Mark,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        lost: bool,
    },
    /// CR 702.170c: a card in exile became plotted.
    Plotted {
        player: PlayerId,
        object: ObjectHandle,
    },
    CountersChanged {
        holder: PlayerTargetEntity,
        counter: String,
        previous: Quantity,
        current: Quantity,
    },
    /// CR 120.4b, 120.8: one hit of damage actually dealt, after replacement
    /// and prevention, before the results it is processed into (120.4c).
    /// `source` is absent for a source in a hidden zone or without a handle
    /// for this seat; `oracle_id` names its card only beside `source`, and
    /// never a face-down one (CR 708.2).
    DamageDealt {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oracle_id: Option<String>,
        controller: PlayerId,
        recipient: PlayerTargetEntity,
        amount: Quantity,
        combat: bool,
    },
    /// CR 615.1a, 120.8: one hit a prevention applied to, partly or fully,
    /// with the summed amount prevented and the recipient it applied to.
    /// The source and recipient are named as in `damage_dealt`.
    DamagePrevented {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oracle_id: Option<String>,
        controller: PlayerId,
        recipient: PlayerTargetEntity,
        amount: Quantity,
        combat: bool,
    },
    /// CR 701.8, 614.8: a permanent that would have been destroyed stayed
    /// on the battlefield. Damage an indestructible creature outlives (CR
    /// 704.5g-h) sends one, after the last hit of that damage. Handle only: a
    /// face-down one stays unnamed.
    DestructionReplaced {
        object: ObjectHandle,
        by: VisibleDestructionBy,
    },
    /// CR 110.2, 613.1b: one change of a permanent's controller, in the
    /// batch that caused it. Handle only: a face-down one stays unnamed.
    ControlChanged {
        object: ObjectHandle,
        previous: PlayerId,
        controller: PlayerId,
    },
    /// CR 708.8, 701.27a: a permanent turned face up or transformed, before
    /// anything put on it as it did (CR 702.37b). Handle only: the view names
    /// the face it shows now.
    FaceChanged {
        object: ObjectHandle,
        change: VisibleFaceChange,
    },
    /// CR 702.26b, 702.26g: permanents that phased out together in place,
    /// attachments included. Handles only: a face-down one stays unnamed.
    PhasedOut {
        objects: Vec<ObjectHandle>,
    },
    /// CR 702.26c, 502.1: permanents that phased in together, in their
    /// controller's untap step.
    PhasedIn {
        objects: Vec<ObjectHandle>,
    },
    /// CR 707.2: a resolved effect made `object` a copy of the printed card
    /// `copied_oracle_id` names. None for face-down or recipe-token values, or
    /// when `object` is face down to this seat. Entering as a copy (CR 707.5)
    /// is the move's own and sends none.
    BecameCopy {
        object: ObjectHandle,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copied_oracle_id: Option<String>,
    },
    Drawn {
        player: PlayerId,
        count: Quantity,
    },
    LifeChanged {
        player: PlayerId,
        previous: Quantity,
        current: Quantity,
        /// CR 119.5, 701.12a: an effect set or exchanged the total, and
        /// `current` is what it set.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        set: bool,
    },
    /// CR 605.1b, 605.4a, 608.2: a triggered mana ability, or a spell or ability
    /// resolving from the stack, added `mana` to `player`'s pool. `controller`
    /// controls that ability or spell. An activated mana ability's own mana
    /// sends none. The source is named as in `damage_dealt`, and not at all
    /// once it has left. A cast taken back sends no opposite event.
    ManaAdded {
        player: PlayerId,
        controller: PlayerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oracle_id: Option<String>,
        /// Each color once, in the order W, U, B, R, G, C.
        mana: Vec<VisibleAddedMana>,
    },
    /// CR 508.1: the attack declaration, in declaration order, before any
    /// trigger it causes. Creatures put onto the battlefield attacking never
    /// "attacked" (CR 508.4) and appear in none. `combat` in the view stays
    /// the authority; this event only places and attributes log lines.
    AttackersDeclared {
        attacks: Vec<VisibleAttack>,
        /// Absent when it cost nothing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paid: Option<VisibleDeclarationCost>,
    },
    /// CR 509.1: one block declaration, one row per blocker and attacker it
    /// blocks. Blocks by effect are not declared (CR 509.4) and appear in
    /// none. `combat` in the view stays the authority.
    BlockersDeclared {
        blocks: Vec<VisibleBlock>,
        /// Absent when it cost nothing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paid: Option<VisibleDeclarationCost>,
    },
    /// CR 701.20a, 701.20c, 701.20e, 708.9: `player`'s cards shown from
    /// `from`, named only by oracle id, once per reveal action, again on a
    /// repeat. Every seat gets a reveal; a look at another player's hand or
    /// library reaches the looker alone (`looked`, 701.20e), and every other
    /// seat gets `looked_at` instead. A player's own
    /// private looks emit nothing. Like every event it is absent from resume
    /// reads, from seats whose view did not change, from replayed rows and
    /// from a view too large to carry it, so no reveal is guaranteed here.
    Revealed {
        player: PlayerId,
        from: Zone,
        cards: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
        looked: bool,
    },
    /// CR 402.3, 701.20e: `viewer` looked at cards of `player` in `from`, a
    /// hand or library, which this seat did not see. Never which or how many.
    LookedAt {
        viewer: PlayerId,
        player: PlayerId,
        from: Zone,
    },
    /// CR 701.23a: `player` searched these zones. Never what they saw.
    Searched {
        player: PlayerId,
        zones: Vec<Zone>,
    },
    /// CR 701.17a, 701.50a: `player` completed `action`, after the moves it
    /// made. `objects` are this seat's handles, in its handle order: the
    /// milled cards in whatever public zone they reached (701.17c), the
    /// permanent that explored or connived (possibly only its convoke
    /// receipt handle after departure), or the chosen Ring-bearer. One
    /// without a handle for this seat is dropped, so a mill's `count` can
    /// exceed them. A mill that moved no card is not sent.
    KeywordAction {
        player: PlayerId,
        action: TableKeywordAction,
        objects: Vec<ObjectHandle>,
    },
    /// CR 700.3a,d: selected pile first, then the remainder, each in look order.
    PilesSeparated {
        player: PlayerId,
        piles: Vec<VisiblePile>,
    },
    /// Zero-based index into the separated piles.
    PileChosen {
        player: PlayerId,
        pile: u8,
    },
    /// CR 608.2d: the values and players chosen as an effect resolved, by who
    /// chose; one entry for each when one player chose several. `secretly`:
    /// chosen in secret, and shown to everyone now. A choice made as a
    /// permanent enters is on the permanent instead.
    ChoicesMade {
        secretly: bool,
        choices: Vec<RevealedChoice>,
    },
    /// CR 104.2b: an effect made `player` win. Its source is named as in
    /// `damage_dealt`. Winning as the last player left sends none.
    GameWon {
        player: PlayerId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<ObjectHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oracle_id: Option<String>,
    },
    /// CR 800.4a, 104.5: `player` left the game, and the objects they owned
    /// outside the stack left with it. One per departing player, after the
    /// life or poison change that caused it and before their stack objects
    /// leave. `objects` are this seat's handles, in its handle order: never a
    /// library card, a hand card only if this seat saw it, a face-down card
    /// by handle alone (708.9). `permanents` counts those on the battlefield,
    /// phased-out ones included (702.26k).
    PlayerLeft {
        player: PlayerId,
        objects: Vec<ObjectHandle>,
        permanents: u32,
    },
}

/// One answer everyone knows, and the player it is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevealedChoice {
    pub player: PlayerId,
    pub answer: VisibleAnswer,
}
