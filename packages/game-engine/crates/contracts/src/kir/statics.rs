//! Live continuous effects and rule changes (CR 604, 611.3, 613).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::BeginningStep;
use std::borrow::Cow;

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum Scope {
    /// The source itself in the zone named by the rule.
    Source,
    Matching {
        filter: Pred,
        /// CR 611.3a, 613.1: the variable bound to each object a static
        /// continuous effect applies to while its changes are read
        /// (`Ref::BoundVar`), as in "its mana value". Only a static
        /// `Continuous` effect's `affects` binds one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        member: Option<u32>,
        /// CR 109.2, 109.2a-b, 611.3a: the zone whose objects a static
        /// continuous effect reaches. Only a `Continuous` effect names a zone
        /// other than the battlefield (`Stack` for "spells", `NotBattlefield`
        /// for "cards that aren't on the battlefield").
        #[serde(
            default = "ZoneExpr::battlefield",
            skip_serializing_if = "ZoneExpr::is_battlefield"
        )]
        zone: ZoneExpr,
    },
}

/// CR 614.1c, 614.12: a public value chosen by the entering controller.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "choose", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryChoiceSpec {
    /// CR 105.1: one of the five colors other than those in `excluding`
    /// ("choose a color other than green").
    Color {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        excluding: Vec<crate::Color>,
    },
    CreatureType,
    Player {
        opponent: bool,
    },
    /// CR 614.12c, 607.2m: one of the printed anchor words. Each word's
    /// linked triggered abilities (indices into the definition's
    /// `triggered`) exist only while it is the permanent's entry choice.
    Anchor {
        options: Vec<AnchorOption>,
    },
}

/// CR 614.12c: one anchor word and the triggered abilities it marks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnchorOption {
    pub word: String,
    pub triggered: Vec<u32>,
}

impl EntryChoiceSpec {
    /// CR 614.12c: the word whose choice keeps triggered ability `index`,
    /// if an anchor word marks it.
    pub fn linked_word(&self, index: u32) -> Option<&str> {
        let Self::Anchor { options } = self else {
            return None;
        };
        options
            .iter()
            .find(|option| option.triggered.contains(&index))
            .map(|option| option.word.as_str())
    }

    /// Whether the entering controller chooses a color (CR 105.1).
    pub fn is_color(&self) -> bool {
        matches!(self, Self::Color { .. })
    }

    /// Whether `color` is a legal answer to a color choice: one of the five
    /// colors (CR 105.1, colorless is not a color) and not excluded.
    pub fn admits_color(&self, color: crate::Color) -> bool {
        matches!(self, Self::Color { excluding } if color != crate::Color::C && !excluding.contains(&color))
    }
}

/// CR 707.9e, 707.9f, 122.6: counters an entry copy enters with when the
/// copy, read without them, has card type `if_type`. They join the
/// entrant's one placement of each kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryCopyCounter {
    pub entry: EntryCounter,
    pub if_type: CardKind,
}

impl EntryCopyCounter {
    /// A fixed positive count of an admitted kind; an additional loyalty
    /// counter joins a planeswalker's printed loyalty (CR 306.5b).
    pub fn valid(&self) -> bool {
        self.entry
            .amount
            .as_fixed()
            .is_some_and(|value| *value >= Quantity::from(1))
            && (self.entry.counter.admitted()
                || (self.entry.counter == CounterKind::Loyalty
                    && self.if_type == CardKind::Planeswalker))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum StaticEffect {
    ChooseOnEntry {
        choice: EntryChoiceSpec,
    },
    /// CR 707.5, 614.1c: as this permanent enters, its controller has it
    /// enter as a copy of a permanent matching `choices` on the battlefield
    /// as it was before the entry; with `optional`, they may decline.
    /// `exceptions` modify the copied values (CR 707.9b). When a copy is
    /// chosen it enters `tapped` and with `counters` (CR 707.9e), and with a
    /// `duration` the copy ends then (CR 611.2a, 514.2); none of these is
    /// copiable.
    EnterAsCopy {
        choices: Pred,
        optional: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<CopyException>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        counters: Vec<EntryCopyCounter>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        tapped: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<crate::Duration>,
    },
    /// CR 614.1d, 614.12: the entrant matching this scope enters tapped.
    /// A self-entry condition reads the common prior battlefield.
    EntersTapped {
        affects: Scope,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Cond>,
    },
    /// CR 614.1c, 723.3a: the source enters with `designation`. Only the
    /// prepared designation is admitted; the mark needs a prepare spell.
    EntersDesignated {
        designation: ObjectDesignation,
    },
    PayLifeOrEnterTapped {
        amount: Quantity,
    },
    /// CR 614.12, 701.20a: the entering controller may reveal one card
    /// matching `filter` from their hand; otherwise it enters tapped.
    RevealOrEnterTapped {
        filter: Pred,
    },
    /// CR 122.6, 614.1c–d, 614.12: the source's own entry or a group
    /// of entrants matched by an existing permanent. One placement per kind.
    EntersWithCounters {
        affects: Scope,
        kind: CounterKind,
        amount: Amount,
        /// CR 400.7d, 614.12: the cast of the incoming permanent spell.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Cond>,
    },
    /// CR 107.3m, 122.6: X comes from the resolving permanent spell.
    EntersWithAnnouncedXCounters {
        kind: CounterKind,
    },
    Continuous {
        affects: Scope,
        changes: Vec<Change>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Cond>,
    },
    Rule {
        rule: StaticRule,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Cond>,
    },
    /// CR 604.3, 613.4a, 208.2a: a characteristic-defining ability that
    /// sets the source's power and/or toughness in layer 7a. It functions
    /// in every zone (`FunctioningZone::Any`) and is read whenever the value
    /// is looked at, never locked in. An absent stat keeps its printed value.
    DefinePowerToughness {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        power: Option<Amount>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        toughness: Option<Amount>,
    },
}

/// CR 609.4a, 702.122a: an alternative reading of this permanent's
/// power only for payment of a labelled total-power tap cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostContribution {
    pub abilities: Vec<crate::ActivationKeyword>,
    pub value: ContributionValue,
}
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum ContributionValue {
    PowerPlus { amount: Quantity },
    Toughness,
}
impl CostContribution {
    pub fn valid(&self) -> bool {
        use crate::ActivationKeyword::{Crew, Saddle};
        matches!(self.abilities.as_slice(), [Crew] | [Crew, Saddle])
            && match &self.value {
                ContributionValue::PowerPlus { amount } => *amount > Quantity::zero(),
                ContributionValue::Toughness => true,
            }
    }
}

/// CR 401.5: who can see a library owner's current top card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LookAudience {
    Holder,
    AllPlayers,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rule", rename_all = "snake_case", deny_unknown_fields)]
pub enum StaticRule {
    CostContribution {
        contribution: CostContribution,
    },
    Combat {
        affects: Scope,
        requirement: CombatRequirement,
    },
    CantBeCountered {
        affects: Scope,
    },
    RestrictStackActions,
    Replacement {
        effect: ReplacementRule,
    },
    SpellCost {
        affects: Scope,
        caster: PlayerExpr,
        change: SpellCostChange,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        multiplier: Option<Amount>,
        /// CR 601.2c, 601.2f: the change applies only when some object
        /// target the spell announced is in this scope.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        targets: Option<Scope>,
    },
    MaximumHandSize {
        player: PlayerExpr,
        change: HandSizeChange,
    },
    AdditionalLandPlays {
        player: PlayerExpr,
        allowance: Allowance,
    },
    /// CR 603.2d: when `cause` causes a triggered ability of a permanent
    /// in `affects` to trigger, that ability triggers `count` additional
    /// times. `cause` is read as a trigger's event is, with "you" this
    /// static's controller.
    AdditionalTriggers {
        affects: Scope,
        cause: EventPattern,
        count: u32,
    },
    /// CR 401.5: look at or reveal the top card of each named player's library.
    LookPermission {
        player: PlayerExpr,
        audience: LookAudience,
    },
    /// CR 702.94a: its owner may reveal this card as they draw it, if it is
    /// the first card they drew this turn. It functions in hand.
    RevealAsDrawn,
    /// CR 406.3, 607.2a: this permanent's controller may look at the cards
    /// exiled face down with it ("You may look at cards exiled with ~";
    /// hideaway's grant, CR 702.75a). A player allowed once keeps looking
    /// while the card stays in exile.
    LinkedExileLook,
    /// CR 113.6m, 611.3: permit playing cards in the stated zone.
    PlayPermission {
        zone: PlayZone,
        affects: Scope,
        action: PlayAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        use_limit: Option<TurnUseLimit>,
        /// CR 118.9, 601.2f-h: what a graveyard cast under it pays.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost: Option<PermissionCost>,
    },
    CastAsThoughFlash {
        affects: Scope,
        caster: PlayerExpr,
    },
    /// CR 509.1b, 613.11: a block restriction on the affected creatures,
    /// read from current characteristics (including keywords and power) of
    /// the affected creature and its counterpart at each declaration.
    Block {
        affects: Scope,
        restriction: BlockRestriction,
    },
    /// CR 508.1b-c: the affected creatures can't attack `defender` or,
    /// when printed, planeswalkers that player controls.
    AttackRestriction {
        #[serde(default, skip_serializing_if = "crate::is_false")]
        planeswalkers: bool,
        affects: Scope,
        defender: PlayerExpr,
    },
    /// CR 508.1c, 509.1b: no more than `maximum` creatures can be declared
    /// attacking or blocking in each player's declaration. With `defender`
    /// (attacks only), it counts only creatures attacking that player, not
    /// that player's planeswalkers (CR 802.3a). CR 802.4b: a block limit
    /// counts one defending player's blockers, each creature once.
    DeclarationLimit {
        declaration: Declaration,
        maximum: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        defender: Option<PlayerExpr>,
    },
    /// CR 508.1h–j, 509.1d–f: lock one cost for each affected creature,
    /// even if it blocks several attackers. Read the multiplier at lock.
    DeclarationCost {
        declaration: CostDeclaration,
        affects: Scope,
        mana: crate::ManaCost,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hybrid_mana: Vec<crate::ColorHybridSymbol>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        multiplier: Option<Amount>,
    },
    /// CR 615.1, 615.10: a static prevention effect applied to each matching
    /// damage event once, under the affected recipient's choice (CR 616.1).
    PreventDamage {
        event: DamageEvent,
        prevent: PreventionAmount,
        /// CR 615.5: what this prevention does after it prevents damage.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<Box<Node>>,
    },
    /// CR 614.9: redirect the whole event to the source or its attached host.
    RedirectDamage {
        event: DamageEvent,
        to: Ref,
    },
    /// CR 614.1a, 120.8: "deals double/that much plus N damage instead" for
    /// each matching nonzero damage event, ordered with prevention under
    /// CR 616.1.
    ModifyDamage {
        event: DamageEvent,
        change: DamageModification,
    },
    /// CR 614.1a, 614.16: "If [an effect] would create one or more tokens
    /// / put one or more counters ..., [it creates/puts] [changed] that many
    /// instead." Each instance applies once to each event (CR 614.5); the
    /// affected player or controller orders several (CR 616.1).
    ModifyQuantity {
        event: QuantityEvent,
        change: crate::QuantityModification,
    },
    /// CR 111.1, 614.1a, 614.16: "If one or more [`tokens`] tokens would be
    /// created under your control, [change] instead." `tokens` admits only
    /// `Type`/`Subtype` atoms, read on the proposed token's copiable values;
    /// empty matches every token. Each instance applies once to each
    /// creation (CR 614.5); the creator orders instances that don't commute
    /// (CR 616.1).
    ModifyTokens {
        origin: ReplacementOrigin,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tokens: Vec<Atom>,
        change: TokenChange,
    },
    /// CR 615.12: matching damage can't be prevented. No admitted
    /// prevention effect has an additional effect, so none applies and no
    /// prevention shield is reduced.
    DamageCantBePrevented {
        event: DamageEvent,
    },
    /// CR 602.5, 101.2: activated abilities of the affected permanents
    /// can't be activated.
    ActivationProhibition(ActivationProhibition<Scope>),
    /// CR 601.2f, 602.2b, 605.1a: activated abilities of the affected
    /// permanents (`abilities` says whether mana abilities are in) cost
    /// `change` less when `activator` activates them. The change joins the
    /// ability's own changes in its cost lock. A `keyword` rule ("equip
    /// abilities you activate") reaches only abilities of that keyword, and
    /// its scope may name no permanent (`Anywhere`, empty filter), reaching
    /// the ability wherever it functions. A `targets` rule ("that target
    /// this creature") applies only when the activation targets an object
    /// in that scope, read as its total locks after targets.
    ActivationCost {
        affects: Scope,
        abilities: ActivationBan,
        activator: PlayerExpr,
        change: SpellCostChange,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyword: Option<crate::ActivationKeyword>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        targets: Option<Scope>,
    },
    /// CR 101.2: the affected players can't take an action.
    PlayerRestriction(PlayerRestriction),
    /// CR 702.11c, 702.18a: the affected players have hexproof or shroud.
    PlayerKeywords {
        player: PlayerExpr,
        keywords: Vec<KeywordAbility>,
    },
    /// CR 113.10, 601.2i: matching spells have a cast-trigger ability.
    SpellAbility(SpellAbilityGrant),
    /// CR 502.3: a rule the untap step reads as the active player
    /// determines which of their permanents untap. Only the untap step reads
    /// it; an untap by an effect or a cost does not.
    UntapStep {
        step: UntapStepRule,
    },
    /// CR 614.10, 500.11: each of these players' turns proceeds past `step`
    /// as though it didn't exist. Read only as a turn would proceed into the
    /// step, so a step that has begun is never skipped.
    SkipStep {
        player: PlayerExpr,
        step: BeginningStep,
    },
}

/// The member variable of [`PlayerExpr::each_other_than`].
const EACH_OTHER_VAR: u32 = 0;

/// CR 502.3: "effects can keep one or more of a player's permanents from
/// untapping". Read once as the step builds its set, from current control
/// and characteristics.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "untap", rename_all = "snake_case", deny_unknown_fields)]
pub enum UntapStepRule {
    /// The affected permanents don't untap during their controller's untap
    /// step. "Your untap step" on the source is that same step.
    Skip { affects: Scope },
    /// The affected permanents also untap during the untap step of each of
    /// `players`, whoever controls them.
    Join { affects: Scope, players: PlayerExpr },
    /// During the untap step of each of `players`, at most `maximum` of
    /// that player's permanents matching `filter` untap; the player picks
    /// which (CR 101.2: the "can't" wins over the normal untap).
    Limit {
        players: PlayerExpr,
        filter: Pred,
        maximum: Quantity,
    },
}

/// CR 101.2: an action a player rule says a player can't take. Each is
/// enforced where the action would happen.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PlayerAction {
    /// CR 119.7: the life gain doesn't happen and isn't an event.
    GainLife,
    /// CR 119.8: no life loss, and no life payment other than 0.
    LoseLife,
    /// CR 104.3: the player doesn't lose the game, except by conceding.
    LoseGame,
    /// CR 104.2b: the player doesn't win the game by an effect. The only
    /// verb that makes a player win, `Verb::GameResult`, reads this rule
    /// where it lands in the core, as its loss arm reads `LoseGame`; a new
    /// win must read it there too. CR 104.2a's last-player win overrides
    /// this rule.
    WinGame,
    /// CR 101.2, 601.3: the player can't begin to cast a spell `spells`
    /// matches, by any permission; an empty filter is every spell. The
    /// filter reads only what [`Pred::matches_characteristics`] reads.
    Cast { spells: Pred },
    /// CR 602.5, 101.2: the player can't begin to activate an activated
    /// ability `abilities` covers (a mana ability is one, CR 605.1a).
    /// `sources: None` describes no source, so it covers every activated
    /// ability the player could begin to activate, in every zone (Abeyance:
    /// "can't activate abilities that aren't mana abilities"). `Some`
    /// describes the source by type with no zone, so it means a permanent
    /// on the battlefield (CR 109.2) whose current characteristics
    /// [`Pred::matches_characteristics`] admits (Grand Abolisher: "abilities of
    /// artifacts, creatures, or enchantments"). Triggered abilities and
    /// special actions are not activated (CR 603.2, 116.1).
    Activate {
        abilities: ActivationBan,
        sources: Option<Pred>,
    },
}

// CR 601.3, 601.3e, 708.4, 109.2: a player rule's filter is read by
// [`Pred::matches_characteristics`]: for a cast, the characteristics of
// the proposal's chosen face (the half, face or Adventure) or its face-down characteristics; for an
// activation, the source permanent's current characteristics as the player
// begins to activate.
//
// (D) The filter reads only values fixed once the face is chosen (CR
// 601.2a), so the cast is offered, begun and refused on one reading and
// no later proposal choice (X, a mode, a cost) changes it. Two cast
// choices would change these values and both are refused today: bestow
// (an Aura enchantment, not a creature, CR 702.103b) and prototype (its
// colour, CR 719.3b). Admitting either, or a characteristic change that
// reaches a spell off the battlefield (CR 601.3e), first moves the read
// after that choice (CR 601.3a, 601.2e). A split spell is its cast half
// (CR 709.3b); a fused split spell's chosen face is the fused definition,
// which has both halves' combined characteristics (CR 702.102b).
impl PlayerAction {
    /// Whether every operand of the action is one its reader reads.
    pub fn admitted(&self) -> bool {
        match self {
            Self::Cast { spells } => spells.characteristics_only(),
            Self::Activate { sources, .. } => {
                sources.as_ref().is_none_or(Pred::characteristics_only)
            }
            Self::GainLife | Self::LoseLife | Self::LoseGame | Self::WinGame => true,
        }
    }
}

/// CR 101.2: "[players] can't [action]." "Life total can't change" is two
/// rules, `GainLife` and `LoseLife` (CR 119.7, 119.8). One payload serves
/// every form of the rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayerRestriction {
    pub player: PlayerExpr,
    pub action: PlayerAction,
}

/// CR 113.10, 601.2i, 611.3a: each spell `caster` casts that matches
/// `spells` (and, when stated, was cast from `from` and is the caster's
/// `nth` such cast this turn) has `ability`, a
/// trigger on its own cast (CR 702.40a, 702.85a). The rule is read as the
/// spell becomes cast, so the trigger is the spell's own and an instance
/// of each grant triggers (CR 702.85c). A copy is never cast (CR 707.10).
///
/// (D) `spells` reads the spell's characteristics as it became cast, and
/// its mana value with the announced X (CR 202.3e), so it admits only
/// [`cast_spell_filter_admitted`] atoms. (D) `nth` counts the turn's
/// casts by zone alone, so it stands only with an empty `spells`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpellAbilityGrant {
    pub caster: PlayerExpr,
    pub spells: Pred,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<HistoryZone>,
    /// "The first spell [caster] casts [from zone] each turn": the spell is
    /// the caster's `nth` cast this turn from `from`, counting every cast
    /// of the turn (CR 611.3a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nth: Option<u32>,
    pub gives: SpellRuleGift,
}

/// Whether a spell filter reads only what a spell's reader reads: the
/// atoms of [`Pred::matches_characteristics`] and a fixed, non-negative
/// mana value, in any alternative. A granted cast trigger and a stack target share it.
pub fn cast_spell_filter_admitted(spells: &Pred) -> bool {
    spells.0.iter().all(|atom| match atom {
        Atom::ManaValue { value, .. } => value.as_fixed().is_some_and(|value| !value.is_negative()),
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(cast_spell_filter_admitted)
        }
        atom => atom.is_characteristic(),
    })
}

impl SpellAbilityGrant {
    /// CR 601.2i, 113.10: a static grant's caster is bound and its grant is
    /// [`Self::grant_admitted`].
    pub fn admitted(&self) -> bool {
        player_is_bound(&self.caster) && self.grant_admitted()
    }

    /// CR 601.2i, 113.10: the filter is read, the zone is one a spell is
    /// cast from, and the gift is a trigger on its holder's own cast with no
    /// condition, limit or window (each would key a use row or gate by a
    /// printed index the grant does not have), or a tap payment (CR 702.51a,
    /// 702.126a). (D) A tap payment is read at payment and before a cast
    /// from characteristics alone ([`Pred::matches_characteristics`]), so
    /// its filter reads no mana value and it has no ordinal. The static and
    /// the installed arm share it; each checks its own caster.
    pub fn grant_admitted(&self) -> bool {
        cast_spell_filter_admitted(&self.spells)
            && cast_zone_admitted(self.from)
            && self
                .nth
                .is_none_or(|nth| (1..=4).contains(&nth) && self.spells.is_empty())
            && match &self.gives {
                SpellRuleGift::Trigger { ability } => cast_trigger_admitted(ability),
                SpellRuleGift::TapPayment { .. } => {
                    self.nth.is_none() && self.spells.0.iter().all(Atom::is_characteristic)
                }
                SpellRuleGift::CantBeCountered => false,
            }
    }
}

/// CR 601.2a: a zone a spell is cast from.
fn cast_zone_admitted(from: Option<HistoryZone>) -> bool {
    !matches!(from, Some(HistoryZone::Any | HistoryZone::Battlefield))
}

/// CR 601.2i, 113.10: a granted ability is exactly a trigger on its
/// holder's own cast with no condition, limit or window (each would key a
/// use row or gate by a printed index the grant does not have). Static
/// grants and installed spell rules share it.
pub fn cast_trigger_admitted(a: &crate::TriggeredAbility) -> bool {
    a.functioning_zone == crate::FunctioningZone::Stack
        && a.chapter.is_none()
        && a.modal.is_none()
        && a.condition.intervening_if().is_none()
        && a.condition.match_if().is_none()
        && !a.condition.once_each_turn()
        && !a.condition.action_once_each_turn()
        && !a.condition.your_turn()
        && *a.condition.pattern()
            == EventPattern::Cast {
                caster: PlayerExpr::you(Context::Triggered),
                spell: Pred::source(),
                targets_source: false,
                target: Pred::default(),
                from: None,
                not_from: None,
            }
        && !granted_program_creates_trigger(&a.program)
        // A quote a resolving step of the trigger grants is read from the
        // face (`Definition::grant_steps`), which this gift is not.
        && !program_grants_ability(&a.program)
}

/// CR 113.10a: whether a program has a resolving step granting a quoted
/// ability.
pub fn program_grants_ability(program: &crate::SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|crate::Instruction::Kernel { node, .. }| {
            node.any_node(&mut |node| {
                matches!(node, Node::Do(super::Verb::Continuous { changes, .. })
                    if changes.iter().any(|c| matches!(c, Change::GrantAbility { .. })))
            })
        })
}

/// CR 113.10, 611.2a, 611.2f: a rule a resolving instruction installs over
/// the spells `caster` casts from `from` that match `spells`. With `next`
/// only the first such spell `caster` puts on the stack after the rule
/// begins takes it (CR 601.2a), and the rule then applies to that spell
/// alone; otherwise every such spell cast while the rule lasts does.
/// "Next" counts from the install, not the turn's casts (`nth`).
///
/// (D) A `next` rule picks its spell by the characteristics it has as it
/// moves to the stack, before X is announced, so its filter reads no mana
/// value. (D) A rule for every spell has no filter until a card needs one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpellRule {
    pub caster: PlayerExpr,
    pub spells: Pred,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<HistoryZone>,
    pub next: bool,
    pub gives: SpellRuleGift,
}

/// What a spell rule gives each spell it applies to.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "gift", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpellRuleGift {
    /// CR 601.2i, 113.7a, 702.85c: a trigger on the spell's own cast; each
    /// rule's instance triggers, and once triggered it needs neither.
    Trigger { ability: crate::TriggeredAbility },
    /// CR 101.2: the spell can't be countered; a counter effect leaves it
    /// on the stack and does the rest it can. (D) Only a `next` rule gives
    /// it until a card needs a lasting one.
    CantBeCountered,
    /// CR 702.51a, 702.126a: the spell has convoke or improvise while it is
    /// on the stack, so tap payers pay its total cost as if printed. (D) An
    /// installed rule gives it only as `next` until a card needs a lasting one.
    TapPayment { keyword: TapKeyword },
}

/// CR 702.51a, 702.126a: a keyword that lets tapped permanents pay a
/// spell's total cost.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TapKeyword {
    Convoke,
    Improvise,
}

impl SpellRule {
    pub fn admitted(&self) -> bool {
        cast_spell_filter_admitted(&self.spells)
            && cast_zone_admitted(self.from)
            && if self.next {
                !reads_mana_value(&self.spells)
            } else {
                self.spells.is_empty()
            }
            && match &self.gives {
                SpellRuleGift::Trigger { ability } => cast_trigger_admitted(ability),
                SpellRuleGift::CantBeCountered | SpellRuleGift::TapPayment { .. } => self.next,
            }
    }
}

fn reads_mana_value(spells: &Pred) -> bool {
    spells.0.iter().any(|atom| match atom {
        Atom::ManaValue { .. } => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(reads_mana_value),
        _ => false,
    })
}

/// CR 602.5, 605.1a: the activated abilities a prohibition or an activation
/// cost change reaches. The wider set orders greater, so several
/// prohibitions combine by `max`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ActivationBan {
    /// "… unless they're mana abilities": every activated ability that is
    /// not a mana ability (CR 605.1a).
    NonMana,
    /// Every activated ability, mana abilities included.
    All,
}

impl ActivationBan {
    /// Whether the set holds an ability of the given kind.
    pub fn covers(self, mana_ability: bool) -> bool {
        self == Self::All || !mana_ability
    }
}

/// CR 602.5, 101.2: "Activated abilities of [objects] can't be activated
/// [unless they're mana abilities]." `affects` is a static's scope; one
/// payload serves every form of the rule. Granted abilities are forbidden
/// alike: CR 101.2a exempts only adding or removing abilities. The rule
/// names permanents (CR 109.2), so it reaches only battlefield objects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivationProhibition<S> {
    pub affects: S,
    pub abilities: ActivationBan,
}

/// CR 614.16: whether a quantity replacement watches only events a resolving
/// spell or ability, or another replacement, produces, or any event
/// including costs and rules actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReplacementOrigin {
    Effect,
    Any,
}

/// CR 122.1: the permanents whose counters a quantity replacement watches,
/// always among those the static's controller controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CounterRecipients {
    Permanents,
    Creatures,
}

/// The event a quantity replacement watches (CR 111.1, 121.2a, 122.6, 614.1a).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum QuantityEvent {
    /// The number of cards the controller is instructed to draw. The hand
    /// limit, when present, is checked before the individual draws.
    DrawCards {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_hand_size: Option<u32>,
    },
    /// CR 121.6, 614.11: one draw, including a child of a replaced draw.
    DrawCard { except_first_in_draw_step: bool },
    /// One draw the controller would attempt when their library is empty.
    DrawFromEmptyLibrary,
    /// CR 119.10: positive life one source would cause the player to gain.
    GainLife { player: PlayerExpr },
    /// Counters put on a controlled permanent: one kind, or any kind when
    /// `counter` is absent. An entering permanent's counters count (CR 122.6).
    PutCounters {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        counter: Option<CounterKind>,
        recipients: CounterRecipients,
        origin: ReplacementOrigin,
    },
    /// Mana produced when the static's controller taps a permanent for mana
    /// (CR 106.12a–b). A resolving mana effect or triggered child has no tap.
    ProduceMana,
}

/// CR 614.1a, 614.6: how a token replacement changes the matching tokens of
/// one creation.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenChange {
    /// "twice/three times that many of those tokens"
    Multiply { factor: Quantity },
    /// "that many [recipe] are created instead": each matching token becomes
    /// one of the recipe, entering as the replaced one would (CR 614.6).
    Substitute { recipe: Box<crate::TokenRecipe> },
    /// "those tokens plus [count] [recipe] are created instead".
    Augment {
        recipe: Box<crate::TokenRecipe>,
        count: TokenAugmentCount,
    },
}

/// The number of tokens a [`TokenChange::Augment`] adds.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "count", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenAugmentCount {
    Fixed {
        amount: Quantity,
    },
    /// "that many": the number of matching tokens.
    ThatMany,
}

/// CR 120.2, 510.2: the damage a damage rule or prevention effect watches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DamageKindFilter {
    All,
    Combat,
    Noncombat,
}

/// CR 609.7a, 615.1, 614.1a: the damage events a static damage rule watches,
/// read when the damage would be dealt. `by` matches the damage source's
/// damage-time facts, `to` the recipient and `involving` either ("dealt to
/// and dealt by"). Absent parts match every source or recipient.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DamageEvent {
    pub kind: DamageKindFilter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<DamageRecipients>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub involving: Option<Scope>,
}

/// CR 120.1: the recipients a damage rule names. A player matches
/// `players`; a creature or planeswalker matches `permanents`.
/// At least one is present.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DamageRecipients {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub players: Option<PlayerExpr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permanents: Option<Scope>,
}

/// CR 615.1, 615.10: how much of one damage event a prevention prevents.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "prevent", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreventionAmount {
    All,
    UpTo { amount: Quantity },
    Half { round_up: bool },
}

/// CR 614.1a: the replaced damage amount.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum DamageModification {
    Multiply { factor: Quantity },
    Add { amount: Quantity },
}

/// CR 615.1, 615.7, 611.2a: a prevention effect a resolving spell or
/// ability creates. `to` names an announced recipient or a player set.
/// `by` names the damage
/// source; absent parts match every recipient or source. `Next` is the
/// CR 615.7 shield for exactly one recipient.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResolvedPrevention {
    pub kind: DamageKindFilter,
    pub shield: PreventionShield,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<DamageTo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<PreventionSources>,
    /// CR 615.5: what this prevention does after it prevents damage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Box<Node>>,
}

/// CR 615.5, 615.12: the closed follow-up a prevention effect performs
/// immediately after it prevents damage in one event, as its controller
/// `you`: gain life, or put counters on one of `on`, each in the amount
/// prevented (`Ref::EventAmount`). Every step reads that amount, so a
/// follow-up of an event in which nothing was prevented does nothing.
pub fn prevention_follow_up_valid(body: &Node, you: &Ref, on: &[Ref]) -> bool {
    let prevented = |amount: &Amount| {
        *amount
            == Amount::Var {
                of: Ref::EventAmount,
            }
    };
    let step = |node: &Node| match node {
        Node::Do(Verb::GainLife {
            player: PlayerExpr::Is { who },
            amount,
        }) => who == you && prevented(amount),
        Node::Do(Verb::PutCounters { parts }) => match parts.as_slice() {
            [
                CounterPart {
                    on: SetExpr::One { object },
                    amount,
                    ..
                },
            ] => on.contains(object) && prevented(amount),
            _ => false,
        },
        _ => false,
    };
    match body {
        Node::Seq(steps) => !steps.is_empty() && steps.iter().all(step),
        node => step(node),
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "shield", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreventionShield {
    /// Prevent all matching damage until the effect expires.
    All,
    /// CR 615.7: prevent the next `amount` damage.
    Next { amount: Quantity },
}

/// CR 609.7a, 611.2c: the sources whose damage a resolved prevention
/// prevents. `One` is an announced object, bound at resolution; `Matching`
/// is read from the damage source when the damage would be dealt, since
/// prevention modifies no characteristics.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "sources", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreventionSources {
    One { object: Ref },
    Matching { filter: Pred },
}

/// CR 609.7a, 120.1: a damage source's damage-time facts carry its
/// characteristics, keywords, counters, controller, owner, tapped and combat
/// status, but no name, and no source of a damage rule chose on entry.
/// Filters read nothing else.
pub fn damage_source_pred_valid(filter: &Pred) -> bool {
    declaration_pred_valid(filter)
        && !super::events::any_atom(filter, &|atom| {
            matches!(
                atom,
                Atom::Named { .. }
                    | Atom::NotNamed { .. }
                    | Atom::SourceChosenColor {}
                    | Atom::SourceChosenCreatureType {}
            )
        })
}

/// CR 120.1: every matching permanent must have a supported damageable type.
pub fn damage_recipient_types_proved(filter: &Pred) -> bool {
    let supported = |kind| matches!(kind, CardKind::Creature | CardKind::Planeswalker);
    filter.0.iter().any(|atom| match atom {
        Atom::Type { kind } => supported(*kind),
        Atom::AnyType { kinds } => !kinds.is_empty() && kinds.iter().copied().all(supported),
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(damage_recipient_types_proved)
        }
        _ => false,
    })
}

fn damage_recipient_scope_valid(event: &DamageEvent) -> bool {
    event
        .to
        .as_ref()
        .and_then(|to| to.permanents.as_ref())
        .is_none_or(|scope| {
            matches!(scope, Scope::Source)
                || scope
                    .filter()
                    .is_some_and(|filter| damage_recipient_types_proved(&filter))
        })
}

fn damage_scope_valid(scope: &Scope, d: &crate::Definition) -> bool {
    host_bound(scope, d) && scope.filter().is_none_or(|p| damage_source_pred_valid(&p))
}

fn damage_event_valid(event: &DamageEvent, d: &crate::Definition) -> bool {
    let recipients = event.to.as_ref().is_none_or(|to| {
        (to.players.is_some() || to.permanents.is_some())
            && to.players.as_ref().is_none_or(player_is_bound)
            && to
                .permanents
                .as_ref()
                .is_none_or(|scope| damage_scope_valid(scope, d))
    });
    let source_scope = |scope: &Option<Scope>| {
        scope
            .as_ref()
            .is_none_or(|scope| damage_scope_valid(scope, d))
    };
    recipients
        && source_scope(&event.by)
        && source_scope(&event.involving)
        && (event.involving.is_none() || (event.by.is_none() && event.to.is_none()))
}

/// CR 508.1b, 509.1a: only an attack names a defending destination.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CostDeclaration {
    Attack { defender: AttackDefenderTest },
    Block,
}

impl CostDeclaration {
    fn valid(&self) -> bool {
        let Self::Attack { defender } = self else {
            return true;
        };
        (defender.player.is_some() || defender.planeswalker_controller.is_some())
            && defender.player.as_ref().is_none_or(|p| {
                matches!(p, AttackPlayerTest::Player { who } if *who == PlayerExpr::static_controller())
            })
            && defender.planeswalker_controller.as_ref().is_none_or(|p| *p == PlayerExpr::static_controller())
    }
}

/// The declaration a `StaticRule::DeclarationLimit` counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Declaration {
    Attack,
    Block,
}

/// CR 509.1b: per-pair and per-attacker block restrictions.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "restriction", rename_all = "snake_case", deny_unknown_fields)]
pub enum BlockRestriction {
    /// The affected attacker can't be blocked by creatures matching
    /// `filter` or, with `only`, except by them.
    Blockers { only: bool, filter: Pred },
    /// The affected creature can't block attackers matching `filter` or,
    /// with `only`, can block only them.
    Attackers { only: bool, filter: Pred },
    /// A nonempty block of the affected attacker uses at most `count`
    /// creatures ("can't be blocked by more than one creature").
    AtMost { count: u32 },
    /// A nonempty block of the affected attacker uses at least `count`
    /// creatures ("can't be blocked except by three or more creatures").
    AtLeast { count: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatRequirement<P = Ref> {
    CantAttack,
    CantBlock,
    CantAttackOrBlock,
    CantBeBlocked,
    AttackEachCombat,
    /// CR 508.1d: only an attack on this player meets the requirement.
    AttackPlayer {
        player: P,
    },
    /// CR 701.15d: a continuous designation supplied by the rule controller.
    Designated(ObjectDesignation),
    AssignCombatDamageWithToughness,
    /// CR 609.4, 510.1b: the controller may assign this attacker's damage as unblocked.
    AssignAsThoughUnblocked,
    AdditionalBlocks(u32),
    UnlimitedBlocks,
    /// CR 609.4, 702.3b: the creature can attack as though it didn't have
    /// defender; it lifts no other restriction.
    AttackAsThoughNoDefender,
}

impl CombatRequirement {
    /// Bind a resolving player's operand. Static rules supply no player.
    pub fn resolve<P>(self, player: Option<P>) -> Option<CombatRequirement<P>> {
        use CombatRequirement as R;
        Some(match self {
            R::AttackPlayer { .. } => R::AttackPlayer { player: player? },
            R::CantAttack => R::CantAttack,
            R::CantBlock => R::CantBlock,
            R::CantAttackOrBlock => R::CantAttackOrBlock,
            R::CantBeBlocked => R::CantBeBlocked,
            R::AttackEachCombat => R::AttackEachCombat,
            R::Designated(d) => R::Designated(d),
            R::AssignCombatDamageWithToughness => R::AssignCombatDamageWithToughness,
            R::AssignAsThoughUnblocked => R::AssignAsThoughUnblocked,
            R::AdditionalBlocks(n) => R::AdditionalBlocks(n),
            R::UnlimitedBlocks => R::UnlimitedBlocks,
            R::AttackAsThoughNoDefender => R::AttackAsThoughNoDefender,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum HandSizeChange {
    Unlimited,
    Set { size: Quantity },
    Adjust { delta: Quantity },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Allowance {
    Unlimited,
    Additional { count: Quantity },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SpellCostChange {
    Increase {
        mana: crate::ManaCost,
    },
    Reduce {
        mana: crate::ManaCost,
        /// CR 601.2f: "This effect can't reduce the mana in that cost to less
        /// than one mana." Generic only; admitted on an activation static.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        floor: bool,
    },
}

impl SpellCostChange {
    /// The mana the change adds or removes.
    pub fn mana_mut(&mut self) -> &mut crate::ManaCost {
        let (Self::Increase { mana } | Self::Reduce { mana, .. }) = self;
        mana
    }

    pub fn mana(&self) -> &crate::ManaCost {
        let (Self::Increase { mana } | Self::Reduce { mana, .. }) = self;
        mana
    }

    fn floored(&self) -> bool {
        matches!(self, Self::Reduce { floor: true, .. })
    }
}

impl StaticEffect {
    pub fn rule(rule: StaticRule) -> Self {
        Self::Rule {
            rule,
            condition: None,
        }
    }

    pub fn continuous(affects: Scope, changes: Vec<Change>) -> Self {
        Self::Continuous {
            affects,
            changes,
            condition: None,
        }
    }
}

impl PlayerExpr {
    /// CR 102.2-102.3: "each other player" than `player`: every player but
    /// them, a teammate included, so it is never read as opponents.
    pub fn each_other_than(player: Self) -> Self {
        Self::Where {
            players: Box::new(Self::EachPlayer),
            var: EACH_OTHER_VAR,
            condition: Box::new(Cond::Not {
                condition: Box::new(Cond::Among {
                    player: Self::Is {
                        who: Ref::BoundVar { id: EACH_OTHER_VAR },
                    },
                    players: player,
                }),
            }),
        }
    }

    /// Whether this is [`Self::each_other_than`] the static's controller.
    pub fn is_each_other_than_you(&self) -> bool {
        *self == Self::each_other_than(Self::static_controller())
    }

    /// CR 109.5: the controller of a live static source.
    pub fn static_controller() -> Self {
        Self::Is {
            who: Ref::Controller {
                role: ControllerRole::StaticController,
            },
        }
    }
}

impl Scope {
    /// The objects matching `filter`, binding no member.
    pub fn matching(filter: Pred) -> Self {
        Self::Matching {
            filter,
            member: None,
            zone: ZoneExpr::Battlefield,
        }
    }

    /// The zone a matching scope reaches; the source's own zone otherwise.
    pub fn zone(&self) -> Option<&ZoneExpr> {
        match self {
            Self::Matching { zone, .. } => Some(zone),
            Self::Source => None,
        }
    }

    /// CR 301.5, 303.4: the object the source is attached to, when it
    /// matches `filter` ("enchanted creature", "equipped creature"). The
    /// host atom comes first; [`Self::attachment`] reads only that spelling.
    pub fn attached(filter: Pred) -> Self {
        let mut atoms = Vec::with_capacity(filter.0.len() + 1);
        atoms.push(Atom::Is {
            object: Ref::AttachedTo,
        });
        atoms.extend(filter.0);
        Self::matching(Pred(atoms))
    }

    /// The rest of an attachment scope's filter ([`Self::attached`]): a
    /// `Matching` scope binding no member whose first atom is the host.
    pub fn attachment(&self) -> Option<&[Atom]> {
        match self {
            Self::Matching {
                filter,
                member: None,
                zone: ZoneExpr::Battlefield,
            } => match filter.0.split_first() {
                Some((
                    Atom::Is {
                        object: Ref::AttachedTo,
                    },
                    rest,
                )) => Some(rest),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether this scope is every object matching its filter: neither the
    /// source nor the object it is attached to.
    pub fn is_set(&self) -> bool {
        matches!(self, Self::Matching { .. }) && self.attachment().is_none()
    }

    /// The facts each member must have: an attachment scope's filter
    /// without its host atom, which the checker reads separately.
    pub fn filter(&self) -> Option<Cow<'_, Pred>> {
        match self {
            Self::Source => None,
            Self::Matching { filter, .. } => Some(match self.attachment() {
                Some(rest) => Cow::Owned(Pred(rest.to_vec())),
                None => Cow::Borrowed(filter),
            }),
        }
    }

    /// The variable this scope binds to each affected object.
    pub fn member(&self) -> Option<u32> {
        match self {
            Self::Matching { member, .. } => *member,
            Self::Source => None,
        }
    }
}

impl DamageEvent {
    fn scopes(&self) -> impl Iterator<Item = &Scope> {
        let recipients = self.to.as_ref().and_then(|to| to.permanents.as_ref());
        [self.by.as_ref(), recipients, self.involving.as_ref()]
            .into_iter()
            .flatten()
    }
}

impl StaticRule {
    /// Every scope the rule names. A rule binds no member (CR 611.3a reads
    /// a member only while a continuous effect's changes apply), so the
    /// checker rejects one here; this match is exhaustive so a new scope
    /// holder can't escape that check.
    fn scopes(&self) -> Vec<&Scope> {
        match self {
            Self::Combat { affects, .. }
            | Self::CantBeCountered { affects }
            | Self::PlayPermission { affects, .. }
            | Self::CastAsThoughFlash { affects, .. }
            | Self::Block { affects, .. }
            | Self::AttackRestriction { affects, .. }
            | Self::DeclarationCost { affects, .. }
            | Self::ActivationProhibition(ActivationProhibition { affects, .. })
            | Self::UntapStep {
                step: UntapStepRule::Skip { affects } | UntapStepRule::Join { affects, .. },
            } => vec![affects],
            Self::UntapStep {
                step: UntapStepRule::Limit { .. },
            }
            | Self::DeclarationLimit { .. } => vec![],
            Self::ActivationCost {
                affects, targets, ..
            }
            | Self::SpellCost {
                affects, targets, ..
            } => std::iter::once(affects).chain(targets).collect(),
            Self::AdditionalTriggers { affects, .. } => vec![affects],
            Self::Replacement { effect } => match effect {
                ReplacementRule::Move { affects, .. }
                | ReplacementRule::Destroyed { affects, .. } => vec![affects],
                ReplacementRule::Damage { .. } | ReplacementRule::Destruction { .. } => vec![],
            },
            Self::PreventDamage { event, .. }
            | Self::RedirectDamage { event, .. }
            | Self::ModifyDamage { event, .. }
            | Self::DamageCantBePrevented { event } => event.scopes().collect(),
            Self::RestrictStackActions
            | Self::CostContribution { .. }
            | Self::MaximumHandSize { .. }
            | Self::LookPermission { .. }
            | Self::RevealAsDrawn
            | Self::LinkedExileLook
            | Self::AdditionalLandPlays { .. }
            | Self::SkipStep { .. }
            | Self::ModifyQuantity { .. }
            | Self::ModifyTokens { .. }
            | Self::PlayerRestriction(_)
            | Self::PlayerKeywords { .. }
            | Self::SpellAbility(_) => vec![],
        }
    }
}

impl StaticEffect {
    /// CR 614.1c–d, 614.12: only replaces the source's own entry. A scope
    /// matching a class of entrants can still apply after the source enters.
    pub fn replaces_only_own_entry(&self) -> bool {
        match self {
            Self::ChooseOnEntry { .. }
            | Self::EnterAsCopy { .. }
            | Self::EntersDesignated { .. }
            | Self::PayLifeOrEnterTapped { .. }
            | Self::RevealOrEnterTapped { .. }
            | Self::EntersWithAnnouncedXCounters { .. } => true,
            Self::EntersTapped { affects, .. } | Self::EntersWithCounters { affects, .. } => {
                matches!(affects, Scope::Source)
            }
            Self::Rule { rule, .. } => matches!(
                rule,
                StaticRule::Replacement {
                    effect: ReplacementRule::Move {
                        affects: Scope::Source,
                        to: ZoneExpr::Battlefield,
                        ..
                    }
                }
            ),
            Self::Continuous { .. } | Self::DefinePowerToughness { .. } => false,
        }
    }

    pub(crate) fn capability(&self, kind: CardKind) -> Capability {
        match self {
            Self::EntersTapped {
                condition: Some(_), ..
            } => Capability::ConditionalEntryTappedV1,
            Self::PayLifeOrEnterTapped { .. } => Capability::EntryLifePaymentV1,
            Self::RevealOrEnterTapped { .. } => Capability::EntryRevealV1,
            Self::EntersTapped {
                condition: None, ..
            } => Capability::EntersTappedV1,
            Self::ChooseOnEntry { .. } => Capability::EntryChoiceV1,
            Self::EnterAsCopy { .. } => Capability::EnterAsCopyV1,
            Self::EntersDesignated { .. } => Capability::PreparationV1,
            Self::EntersWithCounters { .. } | Self::EntersWithAnnouncedXCounters { .. } => {
                Capability::EntryCountersV1
            }
            Self::Rule {
                rule:
                    StaticRule::CantBeCountered {
                        affects: Scope::Source,
                    },
                condition: None,
            } => Capability::SelfSpellProtectionV1,
            Self::Rule {
                rule:
                    StaticRule::PlayPermission {
                        zone: PlayZone::OwnGraveyard,
                        ..
                    },
                ..
            } => Capability::GraveyardPlayPermissionV1,
            Self::Rule {
                rule:
                    StaticRule::LookPermission { .. }
                    | StaticRule::PlayPermission {
                        zone: PlayZone::OwnLibraryTop,
                        ..
                    },
                ..
            } => Capability::LibraryTopPermissionV1,
            Self::Rule {
                rule: StaticRule::LinkedExileLook,
                ..
            } => Capability::LinkedZoneReturnV1,
            Self::Rule {
                rule: StaticRule::RestrictStackActions,
                condition: None,
            } => Capability::StackActionRestrictionV1,
            Self::Rule {
                rule:
                    StaticRule::Combat {
                        affects: Scope::Source,
                        requirement: CombatRequirement::CantBlock,
                    },
                condition: None,
            } if kind == CardKind::Creature => Capability::SacrificeV1,
            Self::Continuous { changes, .. }
                if changes.iter().any(|c| {
                    matches!(
                        c,
                        Change::GrantAbility {
                            ability: GrantedAbility::Activated(_)
                        }
                    )
                }) =>
            {
                Capability::GrantedActivatedAbilitiesV1
            }
            Self::Continuous { changes, .. }
                if changes
                    .iter()
                    .any(|c| matches!(c, Change::GrantAbility { .. })) =>
            {
                Capability::GrantedManaAbilitiesV1
            }
            Self::Continuous {
                affects:
                    Scope::Matching {
                        filter,
                        member: None,
                        zone: ZoneExpr::Battlefield,
                    },
                changes,
                condition: None,
            } if matches!(kind, CardKind::Creature | CardKind::Enchantment)
                && *filter == controlled_creatures() =>
            {
                if matches!(changes.as_slice(), [Change::PowerToughness { power, toughness }]
                    if power == toughness && power.as_fixed().is_some_and(|p| *p > Quantity::zero()))
                {
                    Capability::CreatureAnthemV1
                } else if changes.iter().all(|change| match change {
                    Change::PowerToughness { power, toughness } => [power, toughness]
                        .iter()
                        .all(|n| n.as_fixed().is_some_and(|n| !n.is_negative())),
                    Change::QualityProtection { .. } => true,
                    change if change.grants_keywords() => change
                        .possible_keywords()
                        .iter()
                        .all(|k| *k != KeywordAbility::Indestructible),
                    _ => false,
                }) {
                    Capability::AttachmentsV1
                } else {
                    Capability::ContinuousStaticsV1
                }
            }
            Self::Continuous { .. } => Capability::ContinuousStaticsV1,
            Self::Rule {
                rule: StaticRule::PreventDamage { .. },
                ..
            } => Capability::DamagePreventionV1,
            Self::Rule {
                rule: StaticRule::ModifyDamage { .. } | StaticRule::RedirectDamage { .. },
                ..
            } => Capability::StaticDamageReplacementV1,
            Self::Rule {
                rule: StaticRule::DamageCantBePrevented { .. },
                ..
            } => Capability::UnpreventableDamageV1,
            Self::Rule {
                rule: StaticRule::ActivationProhibition(_),
                ..
            } => Capability::ActivationProhibitionV1,
            Self::Rule {
                rule: StaticRule::PlayerRestriction(_),
                ..
            } => Capability::PlayerRestrictionV1,
            Self::Rule {
                rule: StaticRule::PlayerKeywords { .. },
                ..
            } => Capability::PlayerKeywordsV1,
            Self::Rule {
                rule: StaticRule::ModifyQuantity { .. } | StaticRule::ModifyTokens { .. },
                ..
            } => Capability::QuantityReplacementV1,
            Self::Rule {
                rule:
                    StaticRule::Replacement {
                        effect: ReplacementRule::Destroyed { .. },
                    },
                ..
            } => Capability::StaticDestructionReplacementV1,
            Self::Rule { .. } => Capability::RuleStaticsV1,
            Self::DefinePowerToughness { .. } => Capability::CharacteristicPowerToughnessV1,
        }
    }
}

fn controlled_creatures() -> Pred {
    Pred(vec![
        Atom::Type {
            kind: CardKind::Creature,
        },
        Atom::ControlledBy {
            player: PlayerExpr::static_controller(),
        },
    ])
}

pub(super) fn player_is_bound(player: &PlayerExpr) -> bool {
    *player == PlayerExpr::static_controller()
        || *player == PlayerExpr::opponents_of(PlayerExpr::static_controller())
        || matches!(player, PlayerExpr::EachPlayer)
}

/// CR 614.12: entry tap and counter replacements read prospective
/// permanent types, subtypes, identity and control.
pub fn entry_tap_filter(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Type { .. }
        | Atom::IsNot {
            object: Ref::Source,
        } => true,
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
        Atom::AnyType { kinds } => !kinds.is_empty(),
        Atom::ControlledBy { player } => player_is_bound(player),
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(entry_tap_filter)
        }
        _ => false,
    })
}

/// CR 306.5b, 614.12: printed loyalty additions are reviewed only for
/// entrants required to be planeswalkers on every branch of the filter.
pub fn entry_counter_kind(kind: &CounterKind, affects: &Scope) -> bool {
    fn planeswalkers(filter: &Pred) -> bool {
        filter.0.iter().any(|atom| match atom {
            Atom::Type {
                kind: CardKind::Planeswalker,
            } => true,
            Atom::AnyType { kinds } => kinds.as_slice() == [CardKind::Planeswalker],
            Atom::AnyOf { alternatives } => {
                !alternatives.is_empty() && alternatives.iter().all(planeswalkers)
            }
            _ => false,
        })
    }
    kind.admitted()
        || (*kind == CounterKind::Loyalty
            && matches!(affects, Scope::Matching { filter, .. } if planeswalkers(filter)))
}

/// CR 107.3, 614.12: a defined value reads the common prior battlefield.
/// A multiplier scales a counted set, never another multiplier. CR 105.1,
/// 903.8: a cast history is the colours spent on the entrant's own cast or
/// the controller's commander casts from the command zone.
fn entry_amount(amount: &Amount, costs: &[crate::OptionalCostDeclaration]) -> bool {
    let counted = |a: &Amount| {
        matches!(a, Amount::Count { set: set @ SetExpr::Matching { .. } }
        if condition_set(set) && !graveyard_other(set))
            || matches!(a, Amount::CostPayments { identity } if costs.iter().any(|cost| cost.identity == *identity && cost.repeatable))
            || matches!(a, Amount::History { query }
                if **query == HistoryQuery::colors_spent() || query.command_zone_casts())
    };
    match amount {
        Amount::Fixed { value } => *value > Quantity::zero(),
        Amount::CostPayments { .. } | Amount::Count { .. } | Amount::History { .. } => {
            counted(amount)
        }
        Amount::Times { factor, of } => *factor > Quantity::zero() && counted(of),
        Amount::Greatest { .. } | Amount::Total { .. } => cost_amount(amount),
        _ => false,
    }
}

fn predicate_in_layer(filter: &Pred, layer: Layer) -> bool {
    layered_predicate(filter, layer, None)
}

// Only a scope linked to its source can read that source's entry choice.
fn layered_predicate(filter: &Pred, layer: Layer, source: Option<&crate::Definition>) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::ClassLevel { .. } => false,
        // CR 613.8: do not consult another permanent's controller in layers.
        Atom::Attacking {
            defender: Some(test),
        } if test.filter_reads_board() => false,
        // CR 709.5c: unlocked-door predicates stay refused.
        Atom::Designated {
            designation: ObjectDesignation::Goaded | ObjectDesignation::Unlocked { .. },
        } => false,
        Atom::Type { .. } | Atom::NotType { .. } | Atom::AnyType { .. } => layer > Layer::Type,
        // CR 613.8a-c: resolved animation can change creature subtypes in
        // layer 4. A layer-4 static that reads one needs dependency sorting.
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => {
            !subtype.is_empty() && (layer > Layer::Type || !is_creature_subtype(subtype))
        }
        Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::ManaCostX {}
        | Atom::Designated {
            designation:
                ObjectDesignation::Monstrous
                | ObjectDesignation::Prepared
                | ObjectDesignation::RingBearer,
        }
        | Atom::Tapped
        | Atom::Untapped
        | Atom::Attacking { .. }
        | Atom::Unblocked
        | Atom::Blocking
        | Atom::Token
        | Atom::NotToken => true,
        Atom::Color { .. } | Atom::NotColor { .. } => layer > Layer::Color,
        // CR 613.1a, 613.2: a name changes only in layer 1.
        Atom::Named { .. } | Atom::NotNamed { .. } => layer > Layer::Copy,
        // CR 607.2d, 613.1d–f, 613.8. Each test needs its own layer to have settled.
        Atom::SourceChosenCreatureType {} => {
            layer > Layer::Type && source.is_some_and(|d| entry_choice(d, false))
        }
        Atom::SourceChosenColor {} => {
            layer > Layer::Color && source.is_some_and(|d| entry_choice(d, true))
        }
        // CR 903.3: commander designation belongs to the card; no layer
        // changes it.
        Atom::ControlledBy { player } | Atom::OwnedBy { player } | Atom::CommanderOf { player } => {
            player_is_bound(player)
        }
        Atom::ManaValue { value, .. } => value.as_fixed().is_some(),
        // CR 122.1, 613.1f: an ability-layer or later effect can read the
        // count of a named counter, or of counters of every kind ("with a
        // counter on it"), without inspecting the recipient's abilities.
        Atom::Counters { counter, value, .. } => {
            layer >= Layer::Ability && counter_test_valid(counter.as_ref(), value)
        }
        // CR 700.9, 613.8: counters, and attachments' subtypes and
        // controllers, settle before the ability layer applies.
        Atom::Modified => layer >= Layer::Ability,
        Atom::Equipped => false,
        Atom::IsNot { object } => *object == Ref::Source,
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty()
                && alternatives
                    .iter()
                    .all(|p| layered_predicate(p, layer, source))
        }
        // CR 613.1f-g, 613.4c: a P/T effect reads keywords layer 6 has
        // settled. A layer-6 read would be a same-layer dependency.
        Atom::Keyword { .. } | Atom::NotKeyword { .. } => layer > Layer::Ability,
        Atom::Power { .. }
        | Atom::Toughness { .. }
        | Atom::Is { .. }
        | Atom::SharesValue { .. }
        | Atom::ChosenValue { .. }
        | Atom::AttachedTo { .. }
        | Atom::History { .. } => false,
    })
}

/// CR 400.6, 614.1a: a zone replacement reads the proposed mover's
/// current-zone type and card/token status. No choice or member is read.
fn move_subject(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Type { .. } | Atom::Token | Atom::NotToken => true,
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(move_subject)
        }
        _ => false,
    })
}

pub(super) fn condition_set(set: &SetExpr) -> bool {
    match set {
        SetExpr::Matching { zone, filter } => {
            ((matches!(zone, ZoneExpr::Battlefield | ZoneExpr::Graveyards)
                || matches!(zone, ZoneExpr::Graveyard { of } if *of == PlayerExpr::static_controller()))
                && predicate_in_layer(filter, Layer::Color))
                // CR 402.3: a hand's size is public, its cards are not.
                || matches!(zone, ZoneExpr::Hand { of } if *of == PlayerExpr::static_controller())
                    && filter.0.is_empty()
        }
        SetExpr::One { object } => *object == Ref::Source,
        SetExpr::Pool { .. }
        | SetExpr::Targets { .. }
        | SetExpr::Result { .. }
        | SetExpr::LiveResult { .. }
        | SetExpr::Captured {}
        | SetExpr::LinkedExile {}
        | SetExpr::TappedFor { .. }
        | SetExpr::EventMembers { .. }
        | SetExpr::Revealed { .. }
        | SetExpr::Union { .. } => false,
    }
}

/// CR 400.7, 614.12: an entrant counted from a graveyard is still its
/// former card there, a different object from the prospective permanent, so
/// "other" cannot exclude it. No printed entry count says "other ... card in
/// a graveyard"; such a count is rejected rather than counting the entrant.
fn graveyard_other(set: &SetExpr) -> bool {
    matches!(
        set,
        SetExpr::Matching { zone: ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. }, filter }
            if filter.0.iter().any(|atom| matches!(atom, Atom::IsNot { .. }))
    )
}

pub(super) fn condition_amount(amount: &Amount) -> bool {
    match amount {
        Amount::Fixed { .. } => true,
        Amount::History { query } => query.static_read(),
        // CR 122.1: counters of one kind on the source are public. A count of
        // all kinds is rejected first by `counts_all_counter_kinds`.
        Amount::CountersOn {
            object: Ref::Source,
            counter,
        } => counter.as_ref().is_some_and(|c| *c != CounterKind::Loyalty),
        Amount::Count { set } => condition_set(set),
        // CR 119.1: the static controller's current life total is public.
        Amount::LifeOf { player } => *player == PlayerExpr::static_controller(),
        Amount::Devotion { player, colors } => {
            *player == PlayerExpr::static_controller()
                && !colors.is_empty()
                && colors.iter().all(|c| *c != Color::C)
        }
        // CR 205.2a, 404.2: the card types among the cards in the static
        // controller's public graveyard.
        Amount::Distinct {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { of },
                    filter,
                },
            characteristic: DistinctCharacteristic::CardType,
        } => *of == PlayerExpr::static_controller() && filter.0.is_empty(),
        _ => false,
    }
}

/// CR 604.3, 613.4a: a characteristic-defining count reads layers 1-6 of
/// public objects: their types, subtypes, supertypes, colors, control,
/// ownership and status, never power, toughness or abilities (which would
/// make one CDA depend on another's layer-7 result, CR 613.8).
fn cda_pred(filter: &Pred, battlefield: bool) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::ClassLevel { .. } => false,
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::ManaCostX {}
        // CR 201.2, 613.1a: names are layer-1 values; no CDA changes one.
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::Color { .. }
        | Atom::NotColor { .. } => true,
        Atom::AnyType { kinds } => !kinds.is_empty(),
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
        Atom::ControlledBy { player } => battlefield && player_is_bound(player),
        Atom::OwnedBy { player } => player_is_bound(player),
        Atom::Designated {designation:ObjectDesignation::Goaded | ObjectDesignation::Unlocked { .. }}=>false,
        Atom::Designated {designation:ObjectDesignation::Monstrous | ObjectDesignation::Prepared | ObjectDesignation::RingBearer} | Atom::Tapped | Atom::Untapped | Atom::Token | Atom::NotToken => battlefield,
        Atom::ManaValue { value, .. } => value.as_fixed().is_some(),
        Atom::IsNot { object } => *object == Ref::Source,
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(|p| cda_pred(p, battlefield))
        }
        Atom::Attacking { .. } | Atom::Unblocked
        | Atom::Blocking
        | Atom::Power { .. }
        | Atom::Toughness { .. }
        | Atom::Keyword { .. }
        | Atom::NotKeyword { .. }
        | Atom::Is { .. }
        | Atom::Counters { .. }
        | Atom::Equipped | Atom::Modified
        | Atom::SourceChosenColor {}
        | Atom::SourceChosenCreatureType {}
        | Atom::ChosenValue { .. }
        | Atom::CommanderOf { .. }
        | Atom::SharesValue { .. }
        | Atom::AttachedTo { .. }
        | Atom::History { .. } => false,
    })
}

/// CR 400.2, 404.2: battlefield permanents, graveyard cards and (unfiltered,
/// since a hand's size is public but its cards are not) hand sizes.
fn cda_set(set: &SetExpr) -> bool {
    let SetExpr::Matching { zone, filter } = set else {
        return false;
    };
    match zone {
        ZoneExpr::Battlefield => cda_pred(filter, true),
        ZoneExpr::Graveyards => cda_pred(filter, false),
        ZoneExpr::Graveyard { of } => player_is_bound(of) && cda_pred(filter, false),
        ZoneExpr::Hand { of } => player_is_bound(of) && filter.0.is_empty(),
        ZoneExpr::Anywhere
        | ZoneExpr::Library { .. }
        | ZoneExpr::Exile
        | ZoneExpr::Stack
        | ZoneExpr::NotBattlefield => false,
    }
}

/// CR 301.5, 303.4: a battlefield count whose filter names one top-level
/// attachment host, the source or what the source is attached to ("each
/// Aura attached to it"), without that atom; `None` for any other set.
/// Attachment is public battlefield state, not a characteristic, so the
/// host adds no layer read to the count.
fn attachment_count(set: &SetExpr) -> Option<SetExpr> {
    let SetExpr::Matching {
        zone: ZoneExpr::Battlefield,
        filter,
    } = set
    else {
        return None;
    };
    let host = |atom: &Atom| {
        matches!(
            atom,
            Atom::AttachedTo {
                host: Ref::Source | Ref::AttachedTo
            }
        )
    };
    (filter.0.iter().filter(|atom| host(atom)).count() == 1).then(|| {
        SetExpr::battlefield(Pred(
            filter
                .0
                .iter()
                .filter(|atom| !host(atom))
                .cloned()
                .collect(),
        ))
    })
}

/// The CR 208.2a values a characteristic-defining ability can define:
/// nonnegative fixed terms, counts, multiples and sums of those, the
/// greatest mana value among permanents or graveyard cards, devotion (CR 700.5) and the number
/// of distinct card types, basic land types or colors among a set.
#[doc(hidden)]
pub fn cda_amount(amount: &Amount) -> bool {
    match amount {
        Amount::Fixed { value } => !value.is_negative(),
        Amount::Count { set } => {
            attachment_count(set).map_or_else(|| cda_set(set), |s| cda_set(&s))
        }
        Amount::Times { factor, of } => *factor > Quantity::zero() && cda_amount(of),
        Amount::Sum { terms } => terms.len() >= 2 && terms.iter().all(cda_amount),
        greatest @ Amount::Greatest { .. }
            if let Some((set @ SetExpr::Matching { zone, .. }, Stat::ManaValue)) =
                greatest.greatest_stat() =>
        {
            !zone.hidden() && cda_set(set)
        }
        Amount::Devotion { player, colors } => {
            *player == PlayerExpr::static_controller()
                && !colors.is_empty()
                && colors.iter().all(|c| *c != Color::C)
        }
        Amount::Distinct {
            set,
            characteristic:
                DistinctCharacteristic::CardType
                | DistinctCharacteristic::BasicLandType
                | DistinctCharacteristic::Color,
        } => matches!(set, SetExpr::Matching { zone, .. } if !zone.hidden()) && cda_set(set),
        Amount::CountPlayers { .. }
        | Amount::SpellTargets { .. }
        | Amount::History { .. }
        | Amount::Var { .. }
        | Amount::StatOf { .. }
        | Amount::SignedStatOf { .. }
        | Amount::CountersOn { .. }
        | Amount::Total { .. }
        | Amount::CostPayments { .. }
        | Amount::Distinct {
            characteristic: DistinctCharacteristic::Power,
            ..
        }
        | Amount::Greatest { .. }
        | Amount::Least { .. }
        | Amount::LifeOf { .. }
        | Amount::CommanderIdentityColors { .. }
        | Amount::PlayerCounters { .. }
        | Amount::BlockersOf { .. }
        | Amount::Difference { .. }
        | Amount::Half { .. }
        | Amount::UpkeepsInControl { .. }
        | Amount::Votes { .. }
        | Amount::Share { .. } => false,
    }
}

// CR 613.4c: scaling by a positive constant preserves the underlying read
// and its binding. A nonpositive factor remains unsupported.
fn pt_operand(mut amount: &Amount) -> &Amount {
    while let Amount::Times { factor, of } = amount
        && *factor > Quantity::zero()
    {
        amount = of;
    }
    amount
}

#[doc(hidden)]
pub fn pt_modifier_amount(amount: &Amount) -> bool {
    match pt_operand(amount) {
        Amount::History { query } => query.static_read(),
        source @ Amount::CountersOn { .. } => condition_amount(source),
        Amount::CountPlayers { players } => players.is_opponents_of_you(),
        other => cda_amount(other),
    }
}

/// CR 601.2f: a cost change's count is read once, as the total cost is
/// determined, outside the layer system; besides the static counts it may
/// read the greatest or total power or toughness of public battlefield
/// permanents by their current characteristics.
pub(crate) fn cost_amount(amount: &Amount) -> bool {
    match amount {
        Amount::Distinct {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
            characteristic: DistinctCharacteristic::Color,
        } => predicate_in_layer(filter, Layer::Color),
        Amount::CountPlayers { players } => players.is_opponents_of_you(),
        greatest @ Amount::Greatest { .. }
            if let Some((
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
                Stat::Power | Stat::Toughness,
            )) = greatest.greatest_stat() =>
        {
            predicate_in_layer(filter, Layer::Color)
        }
        Amount::Total {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
            stat: Stat::Power | Stat::Toughness,
        } => predicate_in_layer(filter, Layer::Color),
        Amount::LifeOf { .. } => false,
        other => condition_amount(other),
    }
}

/// CR 601.2f, 602.2b: an ability's own cost change reads its multiplier and
/// condition from its source as a static ability does; a counted change
/// repeats every symbol it names.
pub fn activation_cost_change_supported(change: &crate::ActivationCostChange) -> bool {
    let mana = change.change.mana();
    !change.change.floored()
        && !mana.generic.is_negative()
        && (mana.generic > Quantity::zero() || !mana.colored.is_empty())
        && !mana.colored.contains(&Color::C)
        && change
            .multiplier
            .as_ref()
            .is_none_or(|m| cost_amount(m) && !m.as_fixed().is_some_and(Quantity::is_negative))
        && change.condition.as_ref().is_none_or(condition_supported)
        // CR 601.2c, 602.2b: only a reduction waits on the ability's own
        // targets. CR 605.1a: a mana ability is a `ManaAbility`, which has no
        // cost changes, so a mana ability never carries one.
        && change.targets.as_ref().is_none_or(|t| {
            change.condition.is_none()
                && matches!(change.change, SpellCostChange::Reduce { .. })
                && chosen_permanents(t)
        })
}

/// CR 115.1, 601.2c: a cost change's chosen-target scope names permanents.
fn chosen_permanents(scope: &Scope) -> bool {
    matches!(scope, Scope::Matching { member: None, zone, filter }
        if zone.is_battlefield() && declaration_pred_valid(filter))
}

/// CR 122.1: a cost change's multiplier or a static condition that counts
/// counters of all kinds on its source is rejected with its own reason until
/// that count is reviewed; one named kind is read as before.
pub(crate) fn counts_all_counter_kinds(
    multiplier: Option<&Amount>,
    condition: Option<&Cond>,
) -> bool {
    fn amount(a: &Amount) -> bool {
        matches!(a, Amount::CountersOn { counter: None, .. })
    }
    fn cond(c: &Cond) -> bool {
        match c {
            Cond::Compare { left, right, .. } => amount(left) || amount(right),
            Cond::Not { condition } => cond(condition),
            Cond::All { conditions } => conditions.iter().any(cond),
            _ => false,
        }
    }
    multiplier.is_some_and(amount) || condition.is_some_and(cond)
}

fn condition_supported(condition: &Cond) -> bool {
    check_cond(CondSite::Static, condition).is_ok()
}

/// CR 614.12: a battlefield count the pre-entry reader answers before any
/// color-changing effect applies to the entrant.
pub(super) fn entry_pred(filter: &Pred) -> bool {
    predicate_in_layer(filter, Layer::Color)
}

/// CR 509.1b, 601.2f, 613.11: a static rule read at an action (a
/// declaration, a cast, an activation) reads the object as it is then, so
/// its filters may test keywords, fixed power, toughness or mana value,
/// names, counters and the source's choice. They bind no other object than
/// the source.
pub(crate) fn declaration_pred_valid(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::ClassLevel { .. } => false,
        atom if atom.unreadable_attack() => false,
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
        | Atom::Attacking { .. }
        | Atom::Unblocked
        | Atom::Blocking
        | Atom::Token
        | Atom::NotToken
        | Atom::Keyword { .. }
        | Atom::NotKeyword { .. }
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::SourceChosenColor {}
        | Atom::SourceChosenCreatureType {} => true,
        Atom::AnyType { kinds } => !kinds.is_empty(),
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
        // CR 903.3: commander designation belongs to the card.
        Atom::ControlledBy { player } | Atom::OwnedBy { player } | Atom::CommanderOf { player } => {
            player_is_bound(player)
        }
        Atom::Power { value, .. }
        | Atom::Toughness { value, .. }
        | Atom::ManaValue { value, .. } => value.as_fixed().is_some(),
        // CR 122.1: the count of a named counter kind, or of every counter.
        Atom::Counters { counter, value, .. } => counter_test_valid(counter.as_ref(), value),
        Atom::IsNot { object } => *object == Ref::Source,
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(declaration_pred_valid)
        }
        Atom::Is { .. }
        | Atom::Equipped
        | Atom::Modified
        | Atom::ChosenValue { .. }
        | Atom::SharesValue { .. }
        | Atom::AttachedTo { .. }
        | Atom::History { .. } => false,
    })
}

/// A rule read at an action: its host is bound and its filter is admitted
/// with the source's choice linked (CR 614.12).
fn action_scope_valid(scope: &Scope, d: &crate::Definition) -> bool {
    host_bound(scope, d)
        && scope
            .filter()
            .is_none_or(|p| declaration_pred_valid(&p) && choice_predicate_linked(&p, d))
}

mod scopes;
pub(super) use scopes::enchants_player;
use scopes::{declaration_scope_valid, host_bound, scope_valid};

/// CR 613.6, 613.8: a static whose first layer is 4 may read card types in
/// its scope. The layer-4 resolver re-tests every static's recipients after
/// each other effect applies and orders by dependency; the set fixed there
/// is the one its later layers use.
fn layer4_scope(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| {
        matches!(
            atom,
            Atom::Type { .. } | Atom::NotType { .. } | Atom::AnyType { .. }
        ) || predicate_in_layer(&Pred(vec![atom.clone()]), Layer::Type)
    })
}

fn choice_predicate_linked(pred: &Pred, definition: &crate::Definition) -> bool {
    pred.0.iter().all(|atom| {
        let color = match atom {
            Atom::SourceChosenColor {} => true,
            Atom::SourceChosenCreatureType {} => false,
            Atom::AnyOf { alternatives } => {
                return alternatives
                    .iter()
                    .all(|p| choice_predicate_linked(p, definition));
            }
            _ => return true,
        };
        entry_choice(definition, color)
    })
}

/// Whether `definition` chooses a color (`color`) or a creature type as it
/// enters (CR 614.12).
pub(crate) fn entry_choice(definition: &crate::Definition, color: bool) -> bool {
    definition
        .static_abilities
        .iter()
        .any(|ability| match &ability.effect {
            StaticEffect::ChooseOnEntry { choice } => {
                if color {
                    choice.is_color()
                } else {
                    *choice == EntryChoiceSpec::CreatureType
                }
            }
            _ => false,
        })
}

// CR 613.8: only the Creature term can depend on a layer-4 change.
// The interpreter settles that term against resolving animation first.
fn only_stable_creature_filter(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| {
        matches!(
            atom,
            Atom::Type {
                kind: CardKind::Creature
            }
        ) || (predicate_in_layer(&Pred(vec![atom.clone()]), Layer::Type)
            && !matches!(
                atom,
                Atom::Subtype { .. } | Atom::NotSubtype { .. } | Atom::AnyOf { .. }
            ))
    })
}

/// CR 205.1a, 305.7: a layer-4 change that replaces or removes types.
fn type_replacement(change: &Change) -> bool {
    matches!(
        change,
        Change::SetCardTypes { .. }
            | Change::RemoveCardTypes { .. }
            | Change::Subtypes {
                op: ChangeOp::Set,
                ..
            }
    )
}

/// CR 113.10, 613.1f: a layer-6 change that removes or forbids abilities.
fn ability_removal(change: &Change) -> bool {
    matches!(
        change,
        Change::RemoveAllAbilities { .. }
            | Change::RemoveKeywords { .. }
            | Change::ForbidKeywords { .. }
    )
}

fn distinct<T: PartialEq>(items: &[T]) -> bool {
    !items.is_empty()
        && items
            .iter()
            .enumerate()
            .all(|(i, item)| !items[..i].contains(item))
}

/// CR 205.1a: the permanent card types an effect can set, in canonical
/// order. Instants and sorceries keep their type and are not admitted.
fn replacement_kinds(kinds: &[CardKind]) -> bool {
    distinct(kinds)
        && kinds.windows(2).all(|k| k[0] < k[1])
        && kinds.iter().all(|k| {
            matches!(
                k,
                CardKind::Land | CardKind::Creature | CardKind::Artifact | CardKind::Enchantment
            )
        })
}

/// CR 113.10b: removable keywords. Flash never functions on the battlefield
/// and printed protection from everything is read from the card.
fn removable_keywords(keywords: &[KeywordAbility]) -> bool {
    distinct(keywords)
        && keywords.iter().all(|k| {
            !matches!(
                k,
                KeywordAbility::Flash
                    | KeywordAbility::ProtectionFromEverything
                    | KeywordAbility::Decayed
                    | KeywordAbility::Flanking
            )
        })
}

fn filter_requires(scope: &Scope, kind: CardKind) -> bool {
    scope
        .filter()
        .is_some_and(|f| f.0.contains(&Atom::Type { kind }))
}

/// CR 613.8: conditions on a layer-4 change read nothing any layer changes.
fn layer_free_condition(condition: &Cond) -> bool {
    match condition {
        Cond::Compare { left, right, .. } => [left, right]
            .iter()
            .all(|a| matches!(a, Amount::Fixed { .. } | Amount::Devotion { .. })),
        Cond::Among { player, players } => {
            *player == PlayerExpr::active() && player_is_bound(players)
        }
        // CR 726.3: a player's designation is not a layered characteristic.
        Cond::Designated { players, .. } => player_is_bound(players),
        Cond::Not { condition } => layer_free_condition(condition),
        Cond::All { conditions } => conditions.iter().all(layer_free_condition),
        _ => false,
    }
}

/// CR 613.1, 613.8a: a gate on a layer-4 effect that counts battlefield
/// permanents ("as long as you control five or more enchantments"). The
/// engine reads it against the in-progress layer-4 state, so an effect that
/// changes what it counts is a dependency. Its counts may read only what is
/// settled by layer 4: card types, subtypes, supertypes, token status and a
/// bound controller (layer 2). `Ok(false)` is not a gate; a count reading a
/// later layer (color, abilities, P/T) is rejected.
fn layer4_gate(condition: &Cond) -> Result<bool, String> {
    fn counted(atom: &Atom) -> bool {
        match atom {
            Atom::Type { .. }
            | Atom::NotType { .. }
            | Atom::AnyType { .. }
            | Atom::Subtype { .. }
            | Atom::NotSubtype { .. }
            | Atom::Legendary
            | Atom::NotLegendary
            | Atom::Basic
            | Atom::NotBasic
            | Atom::ManaCostX {}
            // CR 613.1a: a name is settled in layer 1.
            | Atom::Named { .. }
            | Atom::NotNamed { .. }
            | Atom::Token
            | Atom::NotToken => true,
            Atom::ControlledBy { player } => player_is_bound(player),
            _ => false,
        }
    }
    Ok(match condition {
        Cond::Compare { left, right, .. } => {
            let mut counts = false;
            for amount in [left, right] {
                match amount {
                    Amount::Fixed { .. } => {}
                    Amount::Count {
                        set:
                            SetExpr::Matching {
                                zone: ZoneExpr::Battlefield,
                                filter,
                            },
                    } => {
                        if !filter.0.iter().all(counted) {
                            return Err("cell:static:condition:higher_layer_read".into());
                        }
                        counts = true;
                    }
                    _ => return Ok(false),
                }
            }
            counts
        }
        Cond::Not { condition } => layer4_gate(condition)?,
        // At least one part counts; the others read nothing layered.
        Cond::All { conditions } => {
            let (mut all, mut counts) = (true, false);
            for c in conditions {
                let gate = layer4_gate(c)?;
                counts |= gate;
                all &= gate || layer_free_condition(c);
            }
            all && counts
        }
        _ => false,
    })
}

/// Scopes for type replacement and ability removal. The interpreter orders
/// layer-4 effects by dependency (CR 613.8), so a filter may read card types
/// and the noun of an Aura or Equipment; a filtered scope reaching other
/// permanents reads only what entering permanents show before any layer
/// (CR 614.12): card types, supertypes, token status and control.
fn replacement_scope_valid(scope: &Scope, d: &crate::Definition, changes: &[Change]) -> bool {
    fn entry_stable(filter: &Pred) -> bool {
        filter.0.iter().all(|atom| match atom {
            Atom::Type { .. }
            | Atom::NotType { .. }
            | Atom::Legendary
            | Atom::NotLegendary
            | Atom::Basic
            | Atom::NotBasic
            | Atom::ManaCostX {}
            // CR 614.12: a name is a copiable value an entering
            // permanent shows, like its card types.
            | Atom::Named { .. }
            | Atom::NotNamed { .. }
            | Atom::Token
            | Atom::NotToken => true,
            Atom::ControlledBy { player } => player_is_bound(player),
            Atom::IsNot { object } => *object == Ref::Source,
            _ => false,
        })
    }
    if let Some(rest) = scope.attachment() {
        return host_bound(scope, d)
            && rest.len() <= 1
            && rest.iter().all(|a| matches!(a, Atom::Type { .. }));
    }
    match scope {
        Scope::Source => !changes.iter().any(ability_removal),
        // CR 305.7: Blood Moon's "nonbasic lands"; a removal reads layer 5.
        // An entering permanent's controller is not yet bound (CR 614.12),
        // so a scope that removes its abilities reads no control.
        Scope::Matching { filter, .. } => {
            entry_stable(filter)
                && (!changes.iter().any(|c| {
                    matches!(
                        c,
                        Change::RemoveAllAbilities { .. }
                            | Change::Subtypes {
                                op: ChangeOp::Set,
                                family: SubtypeFamily::Land,
                                ..
                            }
                    )
                }) || !filter
                    .0
                    .iter()
                    .any(|a| matches!(a, Atom::ControlledBy { .. })))
                && changes.iter().all(|c| {
                    c.layer() != Layer::Type
                        || (matches!(
                            c,
                            Change::Subtypes {
                                op: ChangeOp::Set,
                                family: SubtypeFamily::Land,
                                ..
                            }
                        ) && filter.0.iter().all(|a| {
                            matches!(
                                a,
                                Atom::Type {
                                    kind: CardKind::Land
                                } | Atom::Basic
                                    | Atom::NotBasic
                                    | Atom::ManaCostX {}
                                    | Atom::ControlledBy { .. }
                            )
                        }))
                })
        }
    }
}

/// CR 208.3a, 308.2: a subtype grant or modifier can include kindred
/// permanents. Power and toughness apply only while they are creatures.
fn creature_type_scope(scope: &Scope, d: &crate::Definition) -> bool {
    match scope {
        Scope::Source => d.characteristics.can_have_creature_types(),
        Scope::Matching { .. } => scope.filter().is_some_and(|f| f.creature_filter(true)),
    }
}

/// CR 113.10a, 602.1, 613.1f: the admitted quoted activated abilities. Each
/// recipient activates its own copy from the battlefield; the holder pays
/// its costs and is the ability's source (CR 113.7, 602.2). The grant is
/// read once, as the activation is announced (CR 602.2a); from then on the
/// ability on the stack is independent of the grant (CR 113.7a), so a
/// condition that stops holding while costs are paid changes nothing, and
/// only a recipient filter that tapping could change is refused. A chosen
/// tap (CR 702.122a), sacrifice (CR 701.21a) or discard from the
/// activating player's hand (CR 701.9a) is paid from the stack entry
/// like a printed one's. Counter placement can charge the holder (CR
/// 122.1). Removing counters from the source or payer remains excluded.
pub fn granted_activated_supported(affects: &Scope, a: &crate::ActivatedAbility) -> bool {
    affects.filter().is_none_or(|filter| !untap_status(&filter))
        && a.functioning_zone == crate::FunctioningZone::Battlefield
        && a.restriction.is_none()
        && a.cost_changes.is_empty()
        && !a.announces_x()
        && a.hybrid_mana.is_empty()
        && a.modal.is_none()
        && a.cost.chosen().is_none_or(|c| {
            matches!(
                c.action,
                crate::ChosenCostAction::Tap
                    | crate::ChosenCostAction::Sacrifice
                    | crate::ChosenCostAction::Discard
            )
        })
        && a.cost.removed_counters().is_none()
        && !a
            .cost
            .0
            .iter()
            .any(|term| matches!(term, crate::CostTerm::RemovePlayerCounters { .. }))
        && !a.cost.exiles_source()
}

/// CR 113.10a, 603.1-603.4: a granted trigger functions on the battlefield
/// and its source is the holder. A static condition gates the grant in
/// layer 6 (CR 611.3a, 613.1f), so the trigger exists only while it holds
/// as the event occurs (CR 603.2). A look-back event under a condition is
/// refused: it would need the condition read before the event (CR 603.10a).
/// A limit or
/// turn window (use rows are keyed by printed index), an intervening "if",
/// modes, a chapter, an event that reads an attachment and a trigger its
/// program creates in a shape [`granted_creator_refused`] names
/// (CR 603.7, 603.12) are not granted.
pub fn granted_triggered_supported(condition: Option<&Cond>, a: &crate::TriggeredAbility) -> bool {
    condition.is_none_or(|_| !a.condition.pattern().looks_back())
        && held_trigger_supported(a, crate::FunctioningZone::Battlefield)
}

/// CR 114.4: an emblem's triggered ability functions in the command zone
/// and is held as a granted one is, with the emblem as its source.
pub fn emblem_triggered_supported(a: &crate::TriggeredAbility) -> bool {
    held_trigger_supported(a, crate::FunctioningZone::Command)
        && a.condition.match_if().is_none_or(|gate| {
            HistoryQuery::compared(gate).is_some_and(|(q, _, _)| *q == HistoryQuery::temptations())
                && super::check_trigger_gate(a.condition.pattern(), gate).is_ok()
        })
        && !a.condition.pattern().alternatives().any(|event| {
            event.casts_source()
                || event.object().is_some_and(super::check::names_object)
                || matches!(
                    event,
                    EventPattern::Cast {
                        targets_source: true,
                        ..
                    }
                )
                || event.discards_source()
                || event.taps_for_mana()
                || matches!(
                    event,
                    EventPattern::BecomesTarget { .. } | EventPattern::BecomesStatus { .. }
                )
        })
}

/// CR 509.1b: a block restriction's filter, read at declaration. A power or
/// toughness term may compare with the affected creature's own value (bound
/// as `Recipient`), read at the same declaration.
fn block_filter_valid(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Power {
            value:
                Amount::SignedStatOf {
                    object: Ref::Recipient,
                    stat: Stat::Power | Stat::Toughness,
                },
            ..
        }
        | Atom::Toughness {
            value:
                Amount::SignedStatOf {
                    object: Ref::Recipient,
                    stat: Stat::Power | Stat::Toughness,
                },
            ..
        } => true,
        atom => declaration_pred_valid(&Pred(vec![atom.clone()])),
    })
}

fn block_restriction_valid(restriction: &BlockRestriction, linked: impl Fn(&Pred) -> bool) -> bool {
    match restriction {
        BlockRestriction::Blockers { filter, .. } | BlockRestriction::Attackers { filter, .. } => {
            block_filter_valid(filter) && linked(filter)
        }
        BlockRestriction::AtMost { count } => *count >= 1,
        BlockRestriction::AtLeast { count } => *count >= 2,
    }
}

/// CR 114.4, 613.1: an emblem's static ability functions in the command
/// zone and is a continuous effect over battlefield objects it matches by
/// filter, or a player keyword. It has no host, so it never names its
/// source, and it grants no quoted ability.
pub fn emblem_static_supported(a: &crate::StaticAbility) -> bool {
    a.functioning_zone == crate::FunctioningZone::Command
        && match &a.effect {
            // Core reads these on battlefield permanents in layers 6 and
            // 7c with the owner as "you" and no card source.
            StaticEffect::Continuous {
                affects:
                    Scope::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                        ..
                    },
                changes,
                condition: None,
            } => {
                // CR 613.6: no card carries a layer-4 set to later layers,
                // so a type change is the effect's only layer.
                let typed = changes.iter().any(|c| c.layer() == Layer::Type);
                !super::check::names_object(filter)
                    && (!typed
                        || (layer4_scope(filter)
                            && changes.iter().all(|c| c.layer() == Layer::Type)))
                    && changes.iter().all(|change| match change {
                        Change::AddSupertype {
                            supertype: Supertype::Legendary,
                        } => true,
                        change if change.grants_unquoted() => true,
                        Change::PowerToughness { power, toughness } => {
                            power.as_fixed().is_some() && toughness.as_fixed().is_some()
                        }
                        _ => false,
                    })
            }
            StaticEffect::Rule {
                rule:
                    StaticRule::Block {
                        affects:
                            Scope::Matching {
                                filter,
                                zone: ZoneExpr::Battlefield,
                                member: None,
                            },
                        restriction,
                    },
                condition: None,
            } => {
                // CR 509.1b: read with the other block rules at declaration.
                declaration_pred_valid(filter)
                    && !super::check::names_object(filter)
                    && block_restriction_valid(restriction, |f| !super::check::names_object(f))
            }
            StaticEffect::Rule {
                rule: StaticRule::PlayerKeywords { .. },
                condition: None,
            } => true,
            _ => false,
        }
}

/// CR 113.10a, 603.4: a held trigger lacks a printed ability index for
/// turn limits. Only grants in exile support an intervening condition.
pub(super) fn held_trigger_supported(
    a: &crate::TriggeredAbility,
    zone: crate::FunctioningZone,
) -> bool {
    a.functioning_zone == zone
        && (!granted_program_creates_trigger(&a.program)
            || (zone == crate::FunctioningZone::Battlefield
                && !granted_creator_refused(&a.program))
            || (zone == crate::FunctioningZone::Command && matches!(a.program.instructions.as_slice(),
                [crate::Instruction::Kernel { node:Node::Delayed {capture_event_object:Some(EventObjectRole::CombatCounterpart), capture_from:None, ..}, .. }])
                && a.condition.pattern().supplies_battlefield_object(EventObjectRole::CombatCounterpart)))
        && a.chapter.is_none()
        && a.modal.is_none()
        && (zone == crate::FunctioningZone::Exile || a.condition.intervening_if().is_none())
        && !a.condition.once_each_turn()
        && !a.condition.action_once_each_turn()
        && !a.condition.your_turn()
        // CR 113.7a, 303.4: the source is the holder, never an Aura, so the
        // event must check as a non-attachment source's would.
        && super::events::check_event(a.condition.pattern(), false, false).is_ok()
        && !a
            .condition
            .pattern()
            .alternatives()
            .any(|event| matches!(event, super::EventPattern::ManaSpent { .. }))
}

/// CR 603.7, 603.12: whether a program creates a delayed or reflexive
/// trigger.
pub fn granted_program_creates_trigger(program: &crate::SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|crate::Instruction::Kernel { node, .. }| {
            node.any_node(&mut |node| matches!(node, Node::Delayed { .. } | Node::Reflexive { .. }))
        })
}

/// CR 603.7c, 603.7e, 603.12: a trigger a granted creator cannot make. Its
/// delayed trigger takes the granted ability's source and controller and may
/// capture only the tokens this program creates; a reflexive trigger, a
/// trigger inside a created trigger and every other capture are refused.
pub fn granted_creator_refused(program: &crate::SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|crate::Instruction::Kernel { node, .. }| {
            node.any_along(Edges::RESOLUTION, &mut |node| match node {
                Node::Reflexive { .. } => true,
                Node::Delayed {
                    capture_from,
                    capture_event_object,
                    capture_target,
                    program: created,
                    ..
                } => {
                    capture_event_object.is_some()
                        || capture_target.is_some()
                        || granted_program_creates_trigger(created)
                        || capture_from.is_some_and(|producer| {
                            program
                                .instructions
                                .get(producer as usize)
                                .is_none_or(|i| i.controller_creation().is_none())
                        })
                }
                _ => false,
            })
        })
}

/// Whether a recipient filter reads tapped status.
fn untap_status(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::Designated { .. } | Atom::Tapped | Atom::Untapped => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(untap_status),
        _ => false,
    })
}

/// CR 113.10a, 605.1a, 613.1f: the admitted quoted mana abilities. A
/// granted ability belongs to each recipient, which pays its tap cost and
/// optional life (CR 118.3, 119.4) and adds the mana itself; "you" is the
/// player who activates it (CR 109.5). The activation must keep its
/// ability while the activation is open, so no admitted cost or condition
/// can change which objects have it: tapping cannot change a recipient
/// filter without tapped status and no condition guards the grant or the
/// granted ability. A cost that sacrifices the holder (CR 602.2, 605.3)
/// is paid by the holder, and the receipt reads the grant as it stood at
/// activation (CR 113.7a). A spend restriction rides on the produced mana
/// as on printed mana (CR 106.6). Riders, activation restrictions, mana
/// costs and other chosen costs need their own admission rows.
pub fn granted_mana_supported(
    affects: &Scope,
    condition: Option<&Cond>,
    a: &crate::ManaAbility,
) -> bool {
    let stable = affects.filter().is_none_or(|filter| !untap_status(&filter));
    stable
        && condition.is_none()
        && {
            super::immediate_mana_payment_supported(a)
                && a.costs.taps_source()
                && a.costs.chosen().is_none()
                && a.costs.mana().is_none()
                // CR 107.4e: hybrid symbols are mana costs too.
                && a.hybrid_mana.is_empty()
                && a.costs.removed_counters().is_none()
                && !a.costs.0.iter().any(|term| matches!(term, crate::CostTerm::RemovePlayerCounters { .. }))
                && a.costs.life()
                    .is_none_or(|life| *life >= Quantity::from(1))
                && a.restriction.is_none()
                && a.condition.is_none()
                && a.riders.is_empty()
                // CR 106.6: the holder carries no creature-type choice, and
                // a spend effect's trigger is indexed by a printed face.
                && a.spend_restriction.as_ref().is_none_or(|r| {
                    r.valid_production() && !r.reads_creature_type_choice() && r.on_spend.is_none()
                })
                && !a.production.reads_source_chosen()
                && super::mana_production_supported(&a.production)
        }
}

/// CR 113.6b, 611.3, 613.1f: the owner binds "you". Only read
/// battlefield facts settled before the ability layer.
fn graveyard_grant(affects: &Scope, changes: &[Change], condition: Option<&Cond>) -> bool {
    fn guard(c: &Cond) -> bool {
        match c {
            Cond::All { conditions } => !conditions.is_empty() && conditions.iter().all(guard),
            Cond::Exists {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
            } => entry_pred(filter),
            _ => false,
        }
    }
    matches!(affects, Scope::Matching { zone: ZoneExpr::Battlefield, member: None, filter }
        if predicate_in_layer(filter, Layer::Ability)
            && filter.0.contains(&Atom::ControlledBy { player: PlayerExpr::static_controller() }))
        && condition.is_none_or(guard)
        && changes.iter().all(|c| {
            c.grants_unquoted()
                || matches!(
                    c,
                    Change::GrantAbility {
                        ability: GrantedAbility::Mana(_)
                    }
                )
        })
}

impl crate::StaticAbility {
    pub(crate) fn validate_static(&self, definition: &crate::Definition) -> Result<(), String> {
        use crate::FunctioningZone::{Battlefield, Stack};
        let kind = definition.characteristics.kind;
        let permanent = !matches!(kind, CardKind::Instant | CardKind::Sorcery);
        let on_battlefield = permanent && self.functioning_zone == Battlefield;
        let invalid = |reason| Err(format!("cell:static:{reason}"));
        match &self.effect {
            // CR 105.1: an exclusion names distinct colors and leaves one.
            StaticEffect::ChooseOnEntry {
                choice: EntryChoiceSpec::Color { excluding },
            } if !excluding.is_empty()
                && (excluding.contains(&crate::Color::C)
                    || excluding.len() >= 5
                    || excluding
                        .iter()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                        != excluding.len()) =>
            {
                invalid("entry-choice:excluding")
            }
            // CR 614.12c: two distinct words, each marking triggered
            // abilities of this definition that no other word marks.
            StaticEffect::ChooseOnEntry {
                choice: EntryChoiceSpec::Anchor { options },
            } if !on_battlefield
                || options.len() != 2
                || options[0].word == options[1].word
                || options.iter().any(|o| {
                    o.word.trim().is_empty()
                        || o.triggered.is_empty()
                        || o.triggered
                            .iter()
                            .any(|&i| i as usize >= definition.triggered.len())
                })
                || options[0]
                    .triggered
                    .iter()
                    .any(|i| options[1].triggered.contains(i)) =>
            {
                invalid("entry-choice:anchor")
            }
            StaticEffect::ChooseOnEntry { .. } if on_battlefield => Ok(()),
            StaticEffect::ChooseOnEntry { .. } => invalid("entry-choice"),
            StaticEffect::EnterAsCopy {
                choices,
                exceptions,
                counters,
                ..
            } if on_battlefield
                && declaration_pred_valid(choices)
                && counters.iter().all(EntryCopyCounter::valid) =>
            {
                for exception in exceptions {
                    match exception {
                        CopyException::Ability { ability } => match &**ability {
                            GrantedAbility::Mana(_) => return invalid("enter-as-copy:mana"),
                            GrantedAbility::Activated(a)
                                if granted_activated_supported(&Scope::Source, a) => {}
                            GrantedAbility::Triggered(a)
                                if granted_triggered_supported(None, a) => {}
                            _ => return invalid("enter-as-copy:ability"),
                        },
                        change if change.valid_change() => {}
                        _ => return invalid("enter-as-copy:change"),
                    }
                }
                Ok(())
            }
            StaticEffect::EnterAsCopy { .. } => invalid("enter-as-copy"),
            StaticEffect::EntersTapped { affects, condition } => match affects {
                Scope::Source if on_battlefield => match condition {
                    None => Ok(()),
                    Some(condition) if check_cond(CondSite::Entry, condition).is_ok() => Ok(()),
                    Some(_) => invalid("conditional-entry-tapped"),
                },
                Scope::Matching {
                    filter,
                    member: None,
                    zone: ZoneExpr::Battlefield,
                } if on_battlefield && condition.is_none() && entry_tap_filter(filter) => Ok(()),
                _ => invalid("enters-tapped"),
            },
            // CR 723.3a: only a preparation card enters prepared.
            StaticEffect::EntersDesignated {
                designation: ObjectDesignation::Prepared,
            } if on_battlefield
                && definition.layout == crate::FaceLayout::Preparation
                && definition.back_face.is_some() =>
            {
                Ok(())
            }
            StaticEffect::EntersDesignated { .. } => invalid("enters-designated"),
            StaticEffect::PayLifeOrEnterTapped { amount } => {
                if on_battlefield && kind == CardKind::Land && *amount > Quantity::zero() {
                    Ok(())
                } else {
                    invalid("entry-life-payment")
                }
            }
            StaticEffect::RevealOrEnterTapped { filter } => {
                if on_battlefield
                    && kind == CardKind::Land
                    && !filter.0.is_empty()
                    && super::check::hidden_card_filter(filter)
                {
                    Ok(())
                } else {
                    invalid("entry-reveal")
                }
            }
            StaticEffect::EntersWithAnnouncedXCounters { kind } => {
                if on_battlefield && kind.admitted() {
                    Ok(())
                } else {
                    invalid("entry-counters:announced-x")
                }
            }
            StaticEffect::EntersWithCounters {
                affects,
                kind,
                amount,
                condition,
            } => {
                let costs = definition
                    .spell
                    .as_ref()
                    .map_or(&[][..], |p| &p.optional_additional_costs);
                let fixed = matches!(amount, Amount::Fixed { .. });
                let scope = match affects {
                    Scope::Source => condition.as_ref().is_none_or(|c| {
                        fixed
                            && c.entry_cast_test().is_some_and(|(query, _)| {
                                query.paid_identity().is_none_or(|id| {
                                    costs.iter().any(|cost| cost.identity == id)
                                        || definition.declares_paid_cost(id)
                                })
                            })
                    }),
                    Scope::Matching {
                        filter,
                        member: None,
                        zone: ZoneExpr::Battlefield,
                    } => fixed && condition.is_none() && entry_tap_filter(filter),
                    _ => false,
                };
                if on_battlefield
                    && scope
                    && entry_counter_kind(kind, affects)
                    && entry_amount(amount, costs)
                {
                    Ok(())
                } else {
                    invalid("entry-counters")
                }
            }
            StaticEffect::Continuous {
                affects,
                changes,
                condition,
            } => {
                if counts_all_counter_kinds(None, condition.as_ref()) {
                    return invalid("all-kinds-counter-count");
                }
                let Some(first_layer) = changes.iter().map(Change::layer).min() else {
                    return invalid("empty-continuous");
                };
                // CR 303.4, 613.1b: "You control enchanted …" is an Aura's
                // whole layer-2 effect. Its recipient is whatever the Aura
                // is attached to (CR 303.4m); the type noun repeats the
                // enchant restriction, which the CR 303.4c/704.5m
                // state-based action enforces, not a filter. "You" is the Aura's
                // controller as layer 2 orders it (CR 613.8a). A control
                // change with a later-layer part or a condition is rejected.
                if first_layer == Layer::Control {
                    return match (changes.as_slice(), affects.attachment(), condition) {
                        ([Change::Controller { player }], Some(filter), None)
                            if on_battlefield
                                && *player == PlayerExpr::static_controller()
                                && definition
                                    .characteristics
                                    .subtypes
                                    .iter()
                                    .any(|s| s == "Aura")
                                && filter.iter().all(|atom| matches!(atom, Atom::Type { .. })) =>
                        {
                            Ok(())
                        }
                        _ => invalid("continuous-change"),
                    };
                }
                let replaces = changes.iter().any(type_replacement);
                let removes = changes.iter().any(ability_removal);
                let scope_ok = if replaces || removes {
                    replacement_scope_valid(affects, definition, changes)
                } else {
                    scope_valid(
                        affects,
                        definition,
                        if changes.iter().any(|change| {
                            matches!(
                                change,
                                Change::Subtypes {
                                    op: ChangeOp::Add,
                                    family: SubtypeFamily::Creature,
                                    ..
                                }
                            )
                        }) && affects
                            .filter()
                            .is_some_and(|f| only_stable_creature_filter(&f))
                        {
                            Layer::Color
                        } else {
                            first_layer
                        },
                    )
                };
                // CR 613.8: a layer-4 condition may read only what no layer
                // changes (devotion reads mana costs and control), or count
                // permanents by what layer 4 itself settles (`layer4_gate`).
                let gate = match condition {
                    Some(c) if first_layer == Layer::Type && !removes => layer4_gate(c)?,
                    _ => false,
                };
                let condition_ok = |c: &Cond| {
                    condition_supported(c)
                        && if first_layer <= Layer::Type {
                            gate || replaces
                                && !removes
                                && *affects == Scope::Source
                                && layer_free_condition(c)
                        } else {
                            !removes
                        }
                };
                let from_graveyard = self.functioning_zone == crate::FunctioningZone::Graveyard
                    && graveyard_grant(affects, changes, condition.as_ref());
                if !(on_battlefield || from_graveyard)
                    || !scope_ok
                    || condition.as_ref().is_some_and(|c| !condition_ok(c))
                {
                    return invalid("continuous-scope");
                }
                // CR 109.2a-b, 611.3a: a scope reaching spells or cards off the
                // battlefield is admitted for layer-4 and layer-5 changes the
                // off-battlefield readers apply (no Land: land play reads printed
                // types). They
                // are idempotent, so an object matched by two members of one
                // printed group is changed once (CR 613.1d).
                if affects.zone().is_some_and(|zone| !zone.is_battlefield())
                    && !(matches!(
                        affects.zone(),
                        Some(ZoneExpr::Stack | ZoneExpr::NotBattlefield)
                    ) && condition.is_none()
                        && affects.member().is_none()
                        && affects.attachment().is_none()
                        && changes.iter().all(|change| {
                            matches!(
                                change,
                                Change::AddTypes { kinds } if !kinds.contains(&CardKind::Land)
                            ) || matches!(
                                change,
                                Change::AllCreatureTypes
                                    | Change::Colors { .. }
                                    | Change::Subtypes {
                                        op: ChangeOp::Add,
                                        ..
                                    }
                            )
                        }))
                {
                    return invalid("continuous-zone");
                }
                // CR 208.3, 613.6: an effect that makes its recipients
                // creatures in layer 4 sets both base P/T in 7b, for the
                // same recipients.
                let animates = changes.iter().any(|c| {
                    matches!(c, Change::AddTypes { kinds } if kinds.contains(&CardKind::Creature))
                });
                let sets_base = changes.iter().any(|c| {
                    matches!(
                        c,
                        Change::SetPowerToughness {
                            power: Some(_),
                            toughness: Some(_)
                        }
                    )
                });
                // CR 611.3a, 613.1: "its mana value" reads each recipient as
                // the change applies to it. Mana value is copiable (CR 202.3,
                // 707.2, 708.2): only layer 1 changes it, and a layer-7 read
                // sees the result of every layer-1 effect (CR 613.8a), so it
                // depends on no other effect. Only additive modifications may
                // also read counters on the recipient (CR 122.1, 613.4c).
                let member_read = |amount: &Amount| {
                    affects.member().is_some_and(|id| {
                        *amount
                            == Amount::StatOf {
                                object: Ref::BoundVar { id },
                                stat: Stat::ManaValue,
                            }
                    })
                };
                let modifier_member = |amount: &Amount| {
                    member_read(amount)
                        || matches!(pt_operand(amount),
                        Amount::CountersOn {object: Ref::BoundVar { id }, counter: Some(kind)}
                        if Some(*id) == affects.member() && *kind != CounterKind::Loyalty)
                };
                if affects.member().is_some()
                    && !changes.iter().any(|change| match change {
                        Change::PowerToughness { power, toughness } => {
                            modifier_member(power) || modifier_member(toughness)
                        }
                        Change::SetPowerToughness { power, toughness } => {
                            [power, toughness].into_iter().flatten().any(member_read)
                        }
                        _ => false,
                    })
                {
                    return invalid("member-unread");
                }
                for change in changes {
                    let supported = match change {
                        // CR 613.4c, 613.8a: live opponents and counters
                        // on objects are independent of layer-7 results.
                        Change::PowerToughness { power, toughness } => {
                            creature_type_scope(affects, definition)
                                && [power, toughness].into_iter().all(|n| {
                                    n.as_fixed().is_some()
                                        || pt_modifier_amount(n)
                                        || modifier_member(n)
                                })
                        }
                        Change::SetPowerToughness {
                            power: Some(power),
                            toughness: Some(toughness),
                        } => {
                            (creature_type_scope(affects, definition) || animates)
                                && [power, toughness]
                                    .into_iter()
                                    .all(|n| n.as_fixed().is_some() || member_read(n))
                        }
                        Change::SetPowerToughness { .. } => false,
                        // CR 702.16a, 903.4f: live protection is read in layer 6.
                        Change::ColorProtection {
                            colors: ColorsValue::OutsideCommanderIdentity {},
                        } => creature_type_scope(affects, definition),
                        Change::ColorProtection {
                            colors: ColorsValue::Listed { colors },
                        } => {
                            colors_within(colors, 1, 5) && creature_type_scope(affects, definition)
                        }
                        Change::ColorProtection { .. } => false,
                        Change::QualityProtection { qualities } => {
                            Pred::valid_protection(qualities)
                                && creature_type_scope(affects, definition)
                        }
                        Change::AddKeywords { keywords } => {
                            !keywords.is_empty()
                                && keywords.iter().all(|k| {
                                    match k {
                                        _ if k.is_color_protection() => false,
                                        // CR 702.11, 702.12, 702.18: these work on
                                        // noncreature permanents as well.
                                        KeywordAbility::Ascend
                                        | KeywordAbility::Hexproof
                                        | KeywordAbility::Indestructible
                                        | KeywordAbility::Shroud => true,
                                        KeywordAbility::Flash
                                        | KeywordAbility::ProtectionFromEverything
                                        | KeywordAbility::Decayed
                                        | KeywordAbility::Flanking => false,
                                        _ => creature_type_scope(affects, definition),
                                    }
                                })
                        }
                        Change::GrantAbility {
                            ability: GrantedAbility::Mana(ability),
                        } => granted_mana_supported(affects, condition.as_ref(), ability),
                        Change::GrantAbility {
                            ability: GrantedAbility::Activated(ability),
                        } => granted_activated_supported(affects, ability),
                        Change::GrantAbility {
                            ability: GrantedAbility::Triggered(ability),
                        } => granted_triggered_supported(condition.as_ref(), ability),
                        Change::Controller { .. }
                        | Change::Copy { .. }
                        | Change::SwitchPowerToughness => false,
                        Change::RemoveKeywords { keywords }
                        | Change::ForbidKeywords { keywords } => {
                            removable_keywords(keywords) && creature_type_scope(affects, definition)
                        }
                        Change::RemoveAllAbilities { except_own_grants } => {
                            let grants = changes.iter().any(|c| {
                                c.grants_unquoted() || matches!(c, Change::GrantAbility { .. })
                            });
                            *except_own_grants == grants
                        }
                        Change::SetCardTypes { kinds } => {
                            let creature = kinds.contains(&CardKind::Creature);
                            replacement_kinds(kinds)
                                && !affects.is_set()
                                && (!creature
                                    || filter_requires(affects, CardKind::Creature)
                                    || changes
                                        .iter()
                                        .any(|c| matches!(c, Change::SetPowerToughness { .. })))
                        }
                        Change::RemoveCardTypes { kinds } => {
                            *kinds == [CardKind::Creature]
                                && *affects == Scope::Source
                                && kind == CardKind::Creature
                                && changes.len() == 1
                        }
                        Change::Subtypes {
                            op: ChangeOp::Set,
                            family: SubtypeFamily::Creature,
                            subtypes,
                        } => {
                            distinct(subtypes)
                                && subtypes.iter().all(|s| is_creature_subtype(s))
                                && !affects.is_set()
                                && (creature_type_scope(affects, definition)
                                    || changes.iter().any(|c| {
                                        matches!(c, Change::SetCardTypes { kinds }
                                            if kinds.contains(&CardKind::Creature))
                                    }))
                        }
                        Change::Subtypes {
                            op: ChangeOp::Set,
                            family: SubtypeFamily::Land,
                            subtypes,
                        } => {
                            distinct(subtypes)
                                && subtypes.iter().all(|s| super::is_basic_land_type(s))
                                && (filter_requires(affects, CardKind::Land)
                                    || changes.iter().any(|c| {
                                        matches!(c, Change::SetCardTypes { kinds }
                                            if kinds.contains(&CardKind::Land))
                                    }))
                        }
                        Change::Colors { colors, .. } => match colors {
                            ColorsValue::Listed { colors } => {
                                colors.iter().all(|color| *color != Color::C)
                            }
                            // CR 607.2d, 613.8a: the source's linked entry
                            // color, which no layer changes.
                            ColorsValue::SourceChosen {} => entry_choice(definition, true),
                            ColorsValue::Chosen { .. }
                            | ColorsValue::OutsideCommanderIdentity {} => false,
                        },
                        Change::Subtypes {
                            op: ChangeOp::Add,
                            family: SubtypeFamily::Creature,
                            subtypes,
                        } => {
                            !replaces
                                && creature_type_scope(affects, definition)
                                && affects
                                    .filter()
                                    .is_none_or(|f| only_stable_creature_filter(&f))
                                && !subtypes.is_empty()
                                && subtypes.iter().all(|s| is_creature_subtype(s))
                                && changes.iter().filter(|c| c.layer() == Layer::Type).count() == 1
                        }
                        // CR 205.1b, 205.3d, 305.6: "in addition to its other
                        // land types" on lands; a basic land type brings its
                        // intrinsic mana ability.
                        Change::Subtypes {
                            op: ChangeOp::Add,
                            family: SubtypeFamily::Land,
                            subtypes,
                        } => {
                            !replaces
                                && distinct(subtypes)
                                && !subtypes.is_empty()
                                && subtypes.iter().all(|s| is_land_subtype(s))
                                && filter_requires(affects, CardKind::Land)
                        }
                        // CR 205.1b: a static adds card types, keeping every
                        // other type; a creature gets its base P/T from the
                        // same effect.
                        Change::AddSupertype { .. } => false,
                        Change::AddTypes { kinds } => {
                            !replaces
                                && !kinds.is_empty()
                                && kinds.iter().all(|k| match k {
                                    CardKind::Artifact | CardKind::Enchantment => true,
                                    CardKind::Creature => sets_base,
                                    _ => false,
                                })
                        }
                        // CR 205.3d, 205.3m: every creature type counts only
                        // while the recipient is a creature, so the change
                        // needs no type filter and its scope reads nothing a
                        // layer-4 effect changes beyond the card types the
                        // layer-4 resolver re-tests (CR 613.8a), as for
                        // `AddTypes`.
                        Change::AllCreatureTypes => {
                            !replaces
                                && changes.len() == 1
                                && match affects {
                                    Scope::Source => kind == CardKind::Creature,
                                    Scope::Matching { .. } => {
                                        affects.attachment().is_none_or(<[Atom]>::is_empty)
                                    }
                                }
                        }
                    };
                    if !supported {
                        return invalid("continuous-change");
                    }
                }
                Ok(())
            }
            StaticEffect::DefinePowerToughness { power, toughness } => {
                let c = &definition.characteristics;
                let defines = |amount: &Option<Amount>, printed: &Option<Quantity>| {
                    amount
                        .as_ref()
                        .is_none_or(|amount| printed.is_some() && cda_amount(amount))
                };
                // Each stat has at most one definition, possibly printed on
                // separate lines.
                let definitions = |power_stat: bool| {
                    definition
                        .static_abilities
                        .iter()
                        .filter(|a| match &a.effect {
                            StaticEffect::DefinePowerToughness { power, toughness } => {
                                if power_stat { power } else { toughness }.is_some()
                            }
                            _ => false,
                        })
                        .count()
                };
                if self.functioning_zone == crate::FunctioningZone::Any
                    && c.has_type(CardKind::Creature)
                    && (power.is_some() || toughness.is_some())
                    && defines(power, &c.power)
                    && defines(toughness, &c.toughness)
                    && definitions(true) <= 1
                    && definitions(false) <= 1
                {
                    Ok(())
                } else {
                    invalid("characteristic-power-toughness")
                }
            }
            StaticEffect::Rule { rule, condition } => {
                let multiplier = match rule {
                    StaticRule::SpellCost { multiplier, .. } => multiplier.as_ref(),
                    _ => None,
                };
                if counts_all_counter_kinds(multiplier, condition.as_ref()) {
                    return invalid("all-kinds-counter-count");
                }
                // CR 604.1, 611.3a: read as the rule applies, over the
                // current game; a battlefield static reads its permanent.
                let site = CondSite::Rule {
                    source: self.functioning_zone == crate::FunctioningZone::Battlefield,
                };
                if condition
                    .as_ref()
                    .is_some_and(|c| check_cond(site, c).is_err())
                {
                    return invalid("rule-condition");
                }
                // A member is bound only by a continuous effect's `affects`.
                // The kernel rejects every resolving move replacement
                // (`check::audit`, "resolving move replacement"), so a rule is
                // the only other place a `Scope` can carry one.
                if rule.scopes().iter().any(|s| s.member().is_some()) {
                    return invalid("rule:member-unconsumed");
                }
                let on_stack = kind != CardKind::Land && self.functioning_zone == Stack;
                // CR 601.2f: a spell's keywords are not read; its other
                // values are the spell's as it is proposed or on the stack.
                let spell_scope = |s: &Scope| {
                    s.attachment().is_none()
                        && action_scope_valid(s, definition)
                        && s.filter().is_none_or(|p| {
                            !super::events::any_atom(&p, &|atom| {
                                matches!(atom, Atom::Keyword { .. } | Atom::NotKeyword { .. })
                            })
                        })
                };
                let supported = match rule {
                    StaticRule::CostContribution { contribution } => {
                        on_battlefield && condition.is_none() && contribution.valid()
                    }
                    StaticRule::Combat {
                        affects,
                        requirement: CombatRequirement::Designated(designation),
                    } => {
                        *designation == ObjectDesignation::Goaded
                            && on_battlefield
                            && condition.is_none()
                            && declaration_scope_valid(affects, definition, kind)
                            && affects.filter().is_none_or(|p| {
                                !super::events::any_atom(&p, &|a| {
                                    matches!(a, Atom::Designated { .. })
                                })
                            })
                    }
                    StaticRule::Combat {
                        affects,
                        requirement,
                    } => {
                        on_battlefield
                            && requirement.resolve::<()>(None).is_some()
                            && declaration_scope_valid(affects, definition, kind)
                    }
                    StaticRule::CantBeCountered { affects } => {
                        spell_scope(affects)
                            && match affects {
                                Scope::Source => on_stack,
                                _ => on_battlefield,
                            }
                    }
                    StaticRule::RestrictStackActions => on_stack && condition.is_none(),
                    StaticRule::Replacement { effect } => {
                        let public = |zone: &ZoneExpr| {
                            matches!(
                                zone,
                                ZoneExpr::Battlefield
                                    | ZoneExpr::Exile
                                    | ZoneExpr::Graveyards
                                    | ZoneExpr::Stack
                            )
                        };
                        condition.is_none()
                            && !matches!(effect, ReplacementRule::Move { instead, .. } if !instead.entry_counters().is_empty())
                            && match effect {
                                ReplacementRule::Move {
                                    affects: Scope::Source,
                                    from,
                                    to,
                                    instead: Destination::Exile { .. },
                                    cause: None,
                                } => {
                                    self.functioning_zone == crate::FunctioningZone::Any
                                        && from.as_ref().is_none_or(public)
                                        && public(to)
                                }
                                // CR 702.35a: madness's discard replacement
                                // functions while the card is in hand.
                                ReplacementRule::Move {
                                    affects: Scope::Source,
                                    from: None,
                                    to: ZoneExpr::Graveyards,
                                    instead: Destination::Exile { .. },
                                    cause: Some(crate::kir::MoveCause::Discard),
                                } => self.functioning_zone == crate::FunctioningZone::Hand,
                                ReplacementRule::Move {
                                    affects:
                                        Scope::Matching {
                                            filter,
                                            member: None,
                                            zone: ZoneExpr::Battlefield,
                                        },
                                    from: None | Some(ZoneExpr::Battlefield),
                                    to: ZoneExpr::Graveyards,
                                    instead: Destination::Exile { .. },
                                    cause: None,
                                } => on_battlefield && move_subject(filter),
                                ReplacementRule::Destroyed { .. } => {
                                    on_battlefield
                                        && effect.static_destruction(
                                            &definition.characteristics.subtypes,
                                        )
                                }
                                _ => false,
                            }
                    }
                    StaticRule::SpellCost {
                        affects,
                        caster,
                        change,
                        multiplier,
                        targets,
                    } => {
                        let mana = change.mana();
                        // CR 601.2c, 601.2f: only the spell's own reduction
                        // waits on its targets, read as permanents.
                        targets.as_ref().is_none_or(|t| {
                            *affects == Scope::Source
                                && matches!(change, SpellCostChange::Reduce { .. })
                                && condition.is_none()
                                && chosen_permanents(t)
                        }) && !change.floored()
                            && spell_scope(affects)
                            && player_is_bound(caster)
                            && !mana.generic.is_negative()
                            && multiplier.as_ref().is_none_or(|m| {
                                // A repeated change names no {C}, as the
                                // activation and attack admissions require.
                                !mana.colored.contains(&crate::Color::C)
                                    && (matches!(m, Amount::SpellTargets { .. })
                                        || (cost_amount(m)
                                            && !m.as_fixed().is_some_and(Quantity::is_negative)))
                            })
                            && match affects {
                                Scope::Source => on_stack,
                                _ => on_battlefield,
                            }
                    }
                    StaticRule::MaximumHandSize { player, change } => {
                        on_battlefield
                            && player_is_bound(player)
                            && !matches!(change, HandSizeChange::Set { size } if size.is_negative())
                    }
                    StaticRule::AdditionalLandPlays { player, allowance } => {
                        on_battlefield
                            && player_is_bound(player)
                            && !matches!(allowance, Allowance::Additional { count } if *count <= Quantity::zero())
                    }
                    // The turn walk reads a skip only before a draw step.
                    StaticRule::SkipStep { player, step } => {
                        on_battlefield && player_is_bound(player) && *step == BeginningStep::Draw
                    }
                    // CR 603.2d: permanents' triggered abilities, counted
                    // where they trigger.
                    StaticRule::AdditionalTriggers {
                        affects,
                        cause,
                        count,
                    } => {
                        on_battlefield
                            && *count > 0
                            && matches!(
                                affects,
                                Scope::Matching {
                                    zone: ZoneExpr::Battlefield,
                                    member: None,
                                    ..
                                }
                            )
                            && affects.attachment().is_none()
                            && scope_valid(affects, definition, Layer::Ability)
                            && super::events::check_additional_trigger_cause(cause).is_ok()
                    }
                    StaticRule::RevealAsDrawn => {
                        self.functioning_zone == crate::FunctioningZone::Hand && condition.is_none()
                    }
                    StaticRule::LinkedExileLook => on_battlefield && condition.is_none(),
                    StaticRule::LookPermission { player, audience } => {
                        on_battlefield
                            && condition.is_none()
                            && (*player == PlayerExpr::static_controller()
                                || (*audience == LookAudience::AllPlayers
                                    && *player == PlayerExpr::EachPlayer))
                    }
                    StaticRule::PlayPermission {
                        zone: PlayZone::OwnLibraryTop,
                        affects: affects @ Scope::Matching { .. },
                        action: PlayAction::Cast | PlayAction::Play,
                        use_limit: None,
                        cost: None,
                    } => on_battlefield && spell_scope(affects),
                    // CR 118.9, 702.34a: a card's own permission may carry an
                    // alternative or added cost; a granted one only the
                    // flashback "equal to that card's mana cost".
                    StaticRule::PlayPermission {
                        zone,
                        affects,
                        action,
                        use_limit,
                        cost,
                    } => {
                        *zone == PlayZone::OwnGraveyard
                            // CR 116.2a: lands are played only under an
                            // unlimited, uncosted permission over a scope.
                            && (*action == PlayAction::Cast
                                || matches!(affects, Scope::Matching { .. })
                                    && use_limit.is_none()
                                    && cost.is_none())
                            && use_limit.is_none_or(|limit| limit.maximum > 0)
                            && cost.as_ref().is_none_or(PermissionCost::valid)
                            && match affects {
                                Scope::Source => {
                                    self.functioning_zone == crate::FunctioningZone::Graveyard
                                        && use_limit.is_none()
                                }
                                Scope::Matching { .. } => {
                                    on_battlefield
                                        && definition.layout == crate::FaceLayout::Single
                                        && spell_scope(affects)
                                        && cost.as_ref().is_none_or(|cost| {
                                            use_limit.is_none() && cost.own_mana_flashback()
                                        })
                                }
                            }
                    }
                    StaticRule::CastAsThoughFlash { affects, caster } => {
                        on_battlefield
                            && matches!(affects, Scope::Matching { .. })
                            && spell_scope(affects)
                            && player_is_bound(caster)
                    }
                    StaticRule::Block {
                        affects,
                        restriction,
                    } => {
                        on_battlefield
                            && declaration_scope_valid(affects, definition, kind)
                            && block_restriction_valid(restriction, |f| {
                                choice_predicate_linked(f, definition)
                            })
                    }
                    StaticRule::AttackRestriction {
                        affects, defender, ..
                    } => {
                        on_battlefield
                            && declaration_scope_valid(affects, definition, kind)
                            && *defender == PlayerExpr::static_controller()
                    }
                    StaticRule::DeclarationLimit {
                        declaration,
                        maximum,
                        defender,
                    } => {
                        on_battlefield
                            && *maximum >= 1
                            && match defender {
                                None => true,
                                Some(defender) => {
                                    *declaration == Declaration::Attack
                                        && *defender == PlayerExpr::static_controller()
                                }
                            }
                    }
                    StaticRule::DeclarationCost {
                        affects,
                        declaration,
                        mana,
                        hybrid_mana,
                        multiplier,
                    } => {
                        on_battlefield
                            && declaration_scope_valid(affects, definition, kind)
                            && declaration.valid()
                            && !mana.generic.is_negative()
                            && (mana.generic > Quantity::zero()
                                || !mana.colored.is_empty()
                                || !hybrid_mana.is_empty())
                            && !mana.colored.contains(&crate::Color::C)
                            && hybrid_mana.len() <= crate::ManaCost::MAX_REPEATED_COLORED
                            && hybrid_mana
                                .iter()
                                .all(crate::ColorHybridSymbol::is_phyrexian)
                            && (hybrid_mana.is_empty() || multiplier.is_none())
                            && multiplier.as_ref().is_none_or(|m| {
                                cost_amount(m) && !m.as_fixed().is_some_and(Quantity::is_negative)
                            })
                    }
                    StaticRule::RedirectDamage { event, to } => {
                        if event.to.is_none() || !damage_recipient_scope_valid(event) {
                            return invalid("replacement:damage_recipient:battle");
                        }
                        on_battlefield
                            && damage_event_valid(event, definition)
                            && match to {
                                Ref::Source => true,
                                Ref::AttachedTo => {
                                    host_bound(&Scope::attached(Pred(vec![])), definition)
                                }
                                _ => false,
                            }
                    }
                    StaticRule::PreventDamage {
                        event,
                        prevent,
                        after,
                    } => {
                        // Preserve the existing per-event partial prevention
                        // shapes, including "half" to you and your permanents.
                        if *prevent == PreventionAmount::All && !damage_recipient_scope_valid(event)
                        {
                            return invalid("replacement:damage_recipient:battle");
                        }
                        // CR 615.5: the permanent's controller performs the
                        // follow-up, which may put counters on the permanent.
                        let you = Ref::Controller {
                            role: ControllerRole::StaticController,
                        };
                        on_battlefield
                            && damage_event_valid(event, definition)
                            && match prevent {
                                PreventionAmount::All | PreventionAmount::Half { .. } => true,
                                PreventionAmount::UpTo { amount } => *amount > Quantity::zero(),
                            }
                            && after.as_deref().is_none_or(|body| {
                                prevention_follow_up_valid(body, &you, &[Ref::Source])
                            })
                    }
                    StaticRule::ModifyDamage { event, change } => {
                        on_battlefield
                            && damage_event_valid(event, definition)
                            && match change {
                                DamageModification::Multiply { factor } => {
                                    *factor >= Quantity::from(2)
                                }
                                DamageModification::Add { amount } => *amount > Quantity::zero(),
                            }
                    }
                    StaticRule::DamageCantBePrevented { event } => {
                        on_battlefield && damage_event_valid(event, definition)
                    }
                    StaticRule::ActivationProhibition(ActivationProhibition {
                        affects, ..
                    }) => on_battlefield && action_scope_valid(affects, definition),
                    // CR 601.2f, 118.7: a reduction of generic mana; a floor
                    // keeps one mana of a cost that had any.
                    StaticRule::ActivationCost {
                        affects,
                        activator,
                        change: SpellCostChange::Reduce { mana, .. },
                        keyword,
                        abilities,
                        targets,
                    } => {
                        on_battlefield
                            && condition.is_none()
                            && action_scope_valid(affects, definition)
                            // "[Keyword] abilities you activate" names no
                            // permanent; any other scope names permanents.
                            && match affects {
                                Scope::Matching {
                                    filter,
                                    member: None,
                                    zone: ZoneExpr::Anywhere,
                                } => keyword.is_some() && filter.0.is_empty(),
                                scope => scope.zone().is_none_or(ZoneExpr::is_battlefield),
                            }
                            // CR 605.1a: mana abilities can't target. Only
                            // the source is admitted; no producer names a
                            // wider scope.
                            && match targets {
                                None => true,
                                Some(Scope::Source) => *abilities == ActivationBan::NonMana,
                                Some(_) => false,
                            }
                            && player_is_bound(activator)
                            && mana.colored.is_empty()
                            && mana.generic > Quantity::zero()
                    }
                    StaticRule::ActivationCost { .. } => false,
                    StaticRule::PlayerRestriction(PlayerRestriction { player, action }) => {
                        on_battlefield && player_is_bound(player) && action.admitted()
                    }
                    StaticRule::PlayerKeywords { player, keywords } => {
                        on_battlefield
                            && player_is_bound(player)
                            && !keywords.is_empty()
                            && keywords.iter().all(|keyword| {
                                matches!(keyword, KeywordAbility::Hexproof | KeywordAbility::Shroud)
                            })
                    }
                    StaticRule::SpellAbility(grant) => {
                        on_battlefield && condition.is_none() && grant.admitted()
                    }
                    // CR 502.3: read at the step, outside the layers, so a
                    // power or keyword term reads the current value; any
                    // permanent can be kept tapped.
                    StaticRule::UntapStep {
                        step:
                            UntapStepRule::Limit {
                                players, filter, ..
                            },
                    } => {
                        on_battlefield
                            && (*players == PlayerExpr::EachPlayer
                                || *players == PlayerExpr::static_controller())
                            && declaration_pred_valid(filter)
                    }
                    StaticRule::UntapStep {
                        step:
                            step @ (UntapStepRule::Skip { affects }
                            | UntapStepRule::Join { affects, .. }),
                    } => {
                        let players_bound = match step {
                            UntapStepRule::Join { players, .. } => players.is_each_other_than_you(),
                            _ => true,
                        };
                        on_battlefield
                            && players_bound
                            && matches!(
                                affects,
                                Scope::Source
                                    | Scope::Matching {
                                        zone: ZoneExpr::Battlefield,
                                        ..
                                    }
                            )
                            && action_scope_valid(affects, definition)
                    }
                    // CR 614.1a: tokens only multiply in the first tranche;
                    // counter kinds are object counters (CR 122.1).
                    StaticRule::ModifyQuantity { event, change } => {
                        if matches!(event, QuantityEvent::ProduceMana)
                            && !matches!(change, crate::QuantityModification::Multiply { .. })
                        {
                            return invalid("replacement:mana-noncommuting");
                        }
                        on_battlefield
                            && condition.is_none()
                            && change.validate().is_ok()
                            && match event {
                                QuantityEvent::DrawCards { .. } => {
                                    matches!(change, crate::QuantityModification::Add { .. })
                                }
                                QuantityEvent::DrawFromEmptyLibrary => {
                                    matches!(change, crate::QuantityModification::Skip)
                                }
                                QuantityEvent::DrawCard { .. } => {
                                    matches!(change, crate::QuantityModification::Multiply { .. })
                                }
                                QuantityEvent::GainLife { player } => match change {
                                    crate::QuantityModification::Skip => {
                                        *player == PlayerExpr::EachPlayer
                                    }
                                    crate::QuantityModification::Multiply { .. }
                                    | crate::QuantityModification::Add { .. } => {
                                        *player == PlayerExpr::static_controller()
                                    }
                                    crate::QuantityModification::Subtract { .. } => false,
                                },
                                QuantityEvent::ProduceMana => {
                                    matches!(change, crate::QuantityModification::Multiply { .. })
                                }
                                QuantityEvent::PutCounters { counter, .. } => {
                                    !matches!(change, crate::QuantityModification::Skip)
                                        && counter.as_ref().is_none_or(|c| {
                                            c.admitted() || *c == CounterKind::Loyalty
                                        })
                                }
                            }
                    }
                    // CR 111.3-111.4: a replacing recipe has fixed values; a
                    // non-plain one is checked as a created token's abilities.
                    StaticRule::ModifyTokens { tokens, change, .. } => {
                        let recipe = match change {
                            TokenChange::Multiply { factor } => {
                                if *factor < Quantity::from(2) {
                                    return invalid("replacement:tokens:factor");
                                }
                                None
                            }
                            TokenChange::Substitute { recipe } => Some(recipe),
                            TokenChange::Augment { recipe, count } => {
                                if matches!(count, TokenAugmentCount::Fixed { amount }
                                    if *amount < Quantity::from(1) || amount.to_u32().is_none())
                                {
                                    return invalid("replacement:tokens:count");
                                }
                                Some(recipe)
                            }
                        };
                        if let Some(recipe) = recipe {
                            recipe.validate().map_err(|e| format!("cell:static:{e}"))?;
                            if !recipe.evaluated() {
                                return invalid("replacement:tokens:recipe");
                            }
                            let abilities = &recipe.abilities;
                            if !(abilities.mana_abilities.is_empty()
                                && abilities.activated.is_empty()
                                && abilities.triggered.is_empty()
                                && abilities.static_abilities.is_empty())
                            {
                                super::tiers::token_ability_tiers(
                                    &recipe.definition(String::new()),
                                )
                                .map_err(|e| format!("cell:static:{e:?}"))?;
                            }
                        }
                        on_battlefield
                            && condition.is_none()
                            && tokens.iter().all(|atom| {
                                matches!(atom, Atom::Type { .. } | Atom::Subtype { .. })
                            })
                    }
                };
                if supported {
                    Ok(())
                } else {
                    invalid("rule-scope")
                }
            }
        }
    }
}
