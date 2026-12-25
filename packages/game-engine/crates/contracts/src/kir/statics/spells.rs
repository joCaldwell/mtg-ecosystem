use super::*;

/// CR 401.5: who can see a library owner's current top card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LookAudience {
    Holder,
    AllPlayers,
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
    /// `after`: only once the player has cast that many such spells this
    /// turn, any cast before the rule began included (CR 611.3).
    Cast {
        spells: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<PlayedFrom>,
        #[serde(default, skip_serializing_if = "crate::is_zero_u8")]
        after: u8,
    },
    /// CR 101.2, 305.1: the player can't play a land, by any permission. An
    /// effect may still put one onto the battlefield (CR 305.4).
    PlayLand {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<PlayedFrom>,
    },
    /// CR 602.5, 101.2: the player can't begin to activate an activated
    /// ability `abilities` covers (a mana ability is one, CR 605.1a).
    /// `sources: None` describes no source, so it covers every activated
    /// ability the player could begin to activate, in every zone (Abeyance:
    /// "can't activate abilities that aren't mana abilities"). `Some`
    /// describes the source by type with no zone, so it means a permanent
    /// on the battlefield (CR 109.2) whose current characteristics
    /// [`Pred::matches_card`] admits (Grand Abolisher: "abilities of
    /// artifacts, creatures, or enchantments"); "sources with the chosen
    /// name" are in any zone. Triggered abilities and
    /// special actions are not activated (CR 603.2, 116.1).
    Activate {
        abilities: ActivationBan,
        sources: Option<Pred>,
    },
}

/// CR 101.2, 601.3: where a card would be played from: "from graveyards or
/// libraries"; `elsewhere`: "from anywhere other than their hands".
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayedFrom {
    pub zones: Vec<HistoryZone>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub elsewhere: bool,
}

// CR 601.3, 601.3e, 708.4, 109.2: a player rule's filter is read by
// [`Pred::matches_characteristics`]: for a cast, the characteristics of
// the proposal's chosen face (the half, face or Adventure) or its face-down characteristics; for an
// activation, the source permanent's current characteristics as the player
// begins to activate.
//
// (D) No later proposal choice (X, a mode, a cost) changes a value the
// filter reads, apart from two: bestow (an Aura enchantment, not a
// creature, CR 702.103b), read once for each answer as the cast begins,
// and prototype (its colour, CR 719.3b), which is refused. A split spell is its cast half
// (CR 709.3b); a fused split spell's chosen face is the fused definition,
// which has both halves' combined characteristics (CR 702.102b).
impl PlayerAction {
    /// Whether every operand of the action is one its reader reads.
    pub fn admitted(&self) -> bool {
        match self {
            Self::Cast { spells, .. } => spells.characteristics_only(),
            Self::Activate { sources, .. } => {
                sources.as_ref().is_none_or(Pred::characteristics_only)
            }
            Self::PlayLand { .. }
            | Self::GainLife
            | Self::LoseLife
            | Self::LoseGame
            | Self::WinGame => true,
        }
    }

    /// CR 607.2d: the action with the answers the source keeps read in.
    pub fn with_kept(&self, kept: &impl Fn(u32) -> Option<PickedValue>) -> Self {
        let mut told = self.clone();
        if let Self::Cast { spells: read, .. }
        | Self::Activate {
            sources: Some(read),
            ..
        } = &mut told
        {
            *read = read.with_kept(kept);
        }
        told
    }

    /// Whether a permanent whose card is `d` may say this.
    pub(super) fn static_admitted(&self, d: &crate::Definition) -> bool {
        match self {
            // The history of casts keeps no names.
            Self::Cast { spells, after, .. } => {
                answers_linked(spells, d)
                    && spells.told_card()
                    && (*after == 0 || !spells.reads_name())
            }
            Self::Activate {
                sources: Some(sources),
                ..
            } => answers_linked(sources, d) && sources.told_card(),
            _ => self.admitted(),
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
/// [`cast_spell_filter_admitted`] atoms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpellAbilityGrant {
    pub caster: PlayerExpr,
    pub spells: Pred,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<HistoryZone>,
    /// "The first spell [caster] casts [from zone] each turn": the spell is
    /// the caster's `nth` cast this turn from `from` that matches `spells`,
    /// counting every cast of the turn (CR 611.3a).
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
    /// CR 601.3b: "you may cast this spell as though it had flash".
    pub fn own_flash() -> Self {
        Self {
            caster: PlayerExpr::static_controller(),
            spells: Pred::source(),
            from: None,
            nth: None,
            gives: SpellRuleGift::AsThoughFlash,
        }
    }

    fn is_own_flash(&self) -> bool {
        *self == Self::own_flash()
    }

    /// CR 601.2i, 113.10: the caster is bound, the filter is read, the zone is one a spell is
    /// cast from, and the gift is a trigger on its holder's own cast with no
    /// condition, limit or window (each would key a use row or gate by a
    /// printed index the grant does not have), a tap payment (CR 702.51a,
    /// 702.126a) or a cast option (CR 118.8-9) or flash, whose filter may say
    /// what any static says of a spell. (D) A tap payment is read before X is
    /// announced and an ordinal counts casts, so both read characteristics
    /// alone ([`Pred::matches_characteristics`]).
    pub fn admitted(&self, definition: &crate::Definition) -> bool {
        let steady = self.spells.0.iter().all(Atom::is_characteristic);
        player_is_bound(&self.caster)
            && cast_zone_admitted(self.from)
            && self.nth.is_none_or(|nth| (1..=4).contains(&nth) && steady)
            && match &self.gives {
                SpellRuleGift::Trigger { ability } => {
                    cast_spell_filter_admitted(&self.spells) && cast_trigger_admitted(ability)
                }
                SpellRuleGift::TapPayment { .. } => steady,
                SpellRuleGift::Option(given) => self.told_live(definition) && given.admitted(),
                SpellRuleGift::AsThoughFlash => self.told_live(definition),
                SpellRuleGift::CantBeCountered
                | SpellRuleGift::Follows { .. }
                | SpellRuleGift::Cost { .. } => false,
            }
    }

    /// CR 611.3a: the filter with each bound a number the source's
    /// controller counts as the spell is cast.
    fn told_live(&self, definition: &crate::Definition) -> bool {
        let zero = |bound: &Amount| {
            let known = bound.described_stat().is_some() || Counting::cost().supplies(bound);
            known
                .then_some(Some(Resolved::Present(Quantity::zero())))
                .ok_or(())
        };
        matches!(self.spells.measured(&mut { zero }), Ok(Resolved::Present(told))
            if spell_told(&told, definition))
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
        && a.condition.turn().is_none()
        && a.condition.event()
            == Some(&EventPattern::Cast {
                caster: PlayerExpr::you(Context::Triggered),
                spell: Pred::source(),
                from: None,
                not_from: None,
            })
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
                matches!(node, Node::Do(super::super::Verb::Continuous(super::super::Lasting { changes, .. }))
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
/// value. (D) A rule for every spell reads its filter alike.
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
    /// CR 118.8-9, 601.2b: another way to cast the spell or another cost it
    /// may add. An installed rule gives only an alternative cost, and only as
    /// `next`.
    Option(SpellOptionGift),
    /// CR 601.3b: the caster may cast the spell as though it had flash.
    AsThoughFlash,
    /// CR 614.1c: what the cast does to the permanent the spell becomes. (D)
    /// Only a `next` rule gives it; a permission has [`Permit::then`].
    Follows { does: Follows },
    /// CR 601.2f: the spell costs more or less. The multiplier is read once,
    /// as the rule is installed (CR 608.2h). (D) Installed rules only; a
    /// static has [`StaticRule::CostChange`].
    Cost(CostChange),
}

impl SpellRuleGift {
    /// CR 113.7a: the trigger on the spell's own cast that comes with it.
    pub fn trigger(&self) -> Option<&crate::TriggeredAbility> {
        match self {
            Self::Trigger { ability } => Some(ability),
            Self::Option(given) => given.trigger.as_ref(),
            Self::CantBeCountered
            | Self::TapPayment { .. }
            | Self::AsThoughFlash
            | Self::Follows { .. }
            | Self::Cost { .. } => None,
        }
    }
}

/// CR 113.10, 601.2b: a cast option a permanent gives spells ("each red
/// spell you cast has conspire"; "you may pay {W}{U}{B}{R}{G} rather than
/// pay the mana cost for spells you cast").
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpellOptionGift {
    pub option: Box<crate::CastOption>,
    /// CR 702.78a, 702.153a: the keyword's trigger on the spell's own cast.
    /// It triggers only if this gift's option was paid, so it states no
    /// condition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<crate::TriggeredAbility>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Uses>,
}

impl SpellOptionGift {
    /// The grant says which spells, from where and which cast of the turn;
    /// the option states only what is paid.
    fn admitted(&self) -> bool {
        let option = &self.option;
        option.opens.is_empty()
            && option.usable_from.is_empty()
            && option.when.is_none()
            && (option.timing.is_none()
                || option.timing == Some(crate::CastTiming::Flash) && option.alternative())
            && option.less.is_none()
            && !option.opponent
            && option.becomes.is_none()
            && option.then.is_none()
            && option.completion.is_none()
            && self.trigger.as_ref().is_none_or(cast_trigger_admitted)
            && (self.limit.as_ref()).is_none_or(|limit| limit.turn_limit().is_some())
            && crate::kir::tiers::given_cost_admitted(option)
            && match option.role {
                crate::CastRole::Instead => self.trigger.is_none() && !option.cost().own_mana(),
                crate::CastRole::Extra { .. } => {
                    option.optional() && self.trigger.is_some() && self.limit.is_none()
                }
            }
    }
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
            && !reads_mana_value(&self.spells)
            && match &self.gives {
                SpellRuleGift::Trigger { ability } => cast_trigger_admitted(ability),
                SpellRuleGift::CantBeCountered | SpellRuleGift::TapPayment { .. } => self.next,
                SpellRuleGift::Option(given) => given.option.alternative() && given.admitted(),
                SpellRuleGift::AsThoughFlash => true,
                SpellRuleGift::Follows { does } => {
                    self.next && matches!(does, Follows::Enters { .. })
                }
                // The multiplier is a resolving amount, checked where it is read.
                SpellRuleGift::Cost(change) => {
                    let mana = change.by.mana();
                    CostChange::of(change.by.clone(), change.for_each.clone()) == *change
                        && !change.by.floored()
                        && !change.by.colored_only()
                        && mana.parts.is_empty()
                        && !mana.generic.is_negative()
                        && !mana.colored.contains(&Color::C)
                }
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
pub enum ManaChange {
    Increase {
        mana: crate::ManaCost,
    },
    Reduce {
        mana: crate::ManaCost,
        /// CR 601.2f: "This effect can't reduce the mana in that cost to less
        /// than one mana." Generic only; admitted on an activation static.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        floor: bool,
        /// CR 118.7b-c, 601.2f: "This effect reduces only the amount of
        /// colored mana you pay": an unmatched colored symbol reduces
        /// nothing. Colored symbols only; admitted on a spell cost static.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        colored_only: bool,
    },
}

/// CR 118.7, 601.2f, 602.2b: one change of what something costs, read once
/// from its maker as the total is determined. Increases apply before
/// reductions, and generic mana never goes below zero (CR 118.7d).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CostChange {
    pub by: ManaChange,
    /// CR 702.193b: the mana is the source's own mana cost, and `by` names
    /// none. An ability's own change alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_mana_cost: bool,
    /// "For each ...": every symbol of `by`, this many times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_each: Option<Amount>,
    /// CR 601.2c: it applies only when some chosen target is in this scope,
    /// read in its zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<Scope>,
    /// An ability's own "if"; a static ability has its own condition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Cond>,
}

impl CostChange {
    pub fn of(by: ManaChange, for_each: Option<Amount>) -> Self {
        Self {
            by,
            own_mana_cost: false,
            for_each,
            targets: None,
            when: None,
        }
    }

    /// CR 601.2c, 602.2b: `for_each` counts something of the one object the
    /// ability targets, `Ref::Recipient`.
    pub fn reads_target(&self) -> bool {
        let one = |set: &SetExpr| {
            matches!(
                set,
                SetExpr::One {
                    object: Ref::Recipient
                }
            )
        };
        match &self.for_each {
            Some(Amount::Total {
                set,
                stat: Stat::Power | Stat::Toughness,
            }) => one(set),
            Some(Amount::Distinct {
                set,
                characteristic: DistinctCharacteristic::Color,
            }) => one(set),
            Some(Amount::CountersOn { object, counter }) => {
                *object == Ref::Recipient && counter.is_some()
            }
            _ => false,
        }
    }

    fn admitted(&self) -> bool {
        let mana = self.by.mana();
        if self.own_mana_cost {
            let entered = Cond::source_entered();
            return matches!(self.by, ManaChange::Reduce { .. })
                && !self.by.floored()
                && !self.by.colored_only()
                && *mana == crate::ManaCost::default()
                && self.for_each.is_none()
                && self.targets.is_none()
                && (self.when.as_ref())
                    .is_none_or(|c| *c == entered || condition_supported(c, Moment::Now));
        }
        let generic = mana.generic > Quantity::zero();
        mana.parts.is_empty()
            && !mana.generic.is_negative()
            && (generic || !mana.colored.is_empty())
            // CR 118.7b-c: a colored-only reduction names colored symbols
            // and no generic or {C}; a floor keeps one mana of generic.
            && (!self.by.colored_only() || !generic && !mana.colored.contains(&Color::C))
            && (!self.by.floored() || mana.colored.is_empty())
            // A repeated change names no {C}.
            && self.for_each.as_ref().is_none_or(|m| {
                !mana.colored.contains(&Color::C)
                    && (matches!(m, Amount::SpellTargets { .. })
                        || self.reads_target()
                        || Counting::cost().supplies(m) && !m.as_fixed().is_some_and(Quantity::is_negative))
            })
            && (self.when.as_ref()).is_none_or(|c| condition_supported(c, Moment::Now))
            && self.targets.as_ref().is_none_or(chosen_scope)
    }

    /// CR 601.2f, 602.2b: an ability's own change.
    pub fn own_supported(&self) -> bool {
        self.admitted()
            && !self.by.floored()
            && !self.by.colored_only()
            && !matches!(self.for_each, Some(Amount::SpellTargets { .. }))
    }
}

/// What a [`StaticRule::CostChange`] reaches.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "priced", rename_all = "snake_case", deny_unknown_fields)]
pub enum Priced {
    Spells {
        affects: Scope,
        caster: PlayerExpr,
        /// CR 601.2a, 601.2f: only a spell cast from (or not from) this
        /// zone, read from where the cast began.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cast_from: Option<CastOrigin>,
        /// CR 601.2f: "the Nth [spell] you cast each turn": the caster's
        /// earlier casts this turn the affects filter matches number N-1.
        /// The cast being made is recorded only once it is paid for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cast_if: Option<Cond>,
    },
    /// CR 602.2b, 605.1a: activated abilities of the affected permanents
    /// (`abilities` says whether mana abilities are in) that `activator`
    /// activates. The scope may name no permanent (`Anywhere`, empty
    /// filter), reaching the ability wherever it functions.
    Abilities {
        affects: Scope,
        abilities: ActivationBan,
        activator: PlayerExpr,
        /// Only abilities of this keyword ("equip abilities you activate").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keyword: Option<KeywordAbility>,
    },
    /// CR 116.2: the special action, as `player` takes it.
    Action {
        action: PricedAction,
        player: PlayerExpr,
    },
}

/// A special action whose cost cards name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PricedAction {
    /// CR 702.37e: turning a permanent face up for its morph cost.
    Morph,
    /// CR 702.170a.
    Plot,
    /// CR 709.5e.
    Unlock,
}

impl Priced {
    pub fn affects(&self) -> Option<&Scope> {
        match self {
            Self::Spells { affects, .. } | Self::Abilities { affects, .. } => Some(affects),
            Self::Action { .. } => None,
        }
    }
}

/// CR 601.2a: the zone a spell is cast from, "your" zones read for the
/// static's controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CastOrigin {
    From {
        zone: HistoryZone,
    },
    /// "From anywhere other than [zone]".
    NotFrom {
        zone: HistoryZone,
    },
}

impl ManaChange {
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

    /// CR 118.7b-c, 601.2f: a reduction of colored mana only.
    pub fn colored_only(&self) -> bool {
        matches!(
            self,
            Self::Reduce {
                colored_only: true,
                ..
            }
        )
    }
}

impl CastOrigin {
    /// CR 601.2a: a zone a spell can be cast from.
    fn admitted(self) -> bool {
        let (Self::From { zone } | Self::NotFrom { zone }) = self;
        !matches!(zone, HistoryZone::Any | HistoryZone::Battlefield)
    }
}

/// CR 601.2f: "the Nth [spell] you cast each turn" is admitted only as its
/// caster's casts this turn that the affects filter matches numbering N-1
/// (N from 1 to 4, as trigger ordinals), the caster the static's controller.
pub(super) fn ordinal_cast_if(cast_if: &Cond, affects: &Scope, caster: &PlayerExpr) -> bool {
    let Scope::Matching {
        filter,
        member: None,
        ..
    } = affects
    else {
        return false;
    };
    let Some((query, Cmp::Exactly, earlier)) = HistoryQuery::compared(cast_if) else {
        return false;
    };
    *caster == PlayerExpr::static_controller()
        && (0..=3).any(|n| *earlier == Quantity::from(n))
        && *query
            == HistoryQuery::casts(
                HistoryWindow::Turn,
                HistoryPlayer::Controller,
                HistoryCast {
                    spell: filter.clone(),
                    ..HistoryCast::default()
                },
            )
        && query.check().is_ok()
}

/// CR 402.3: the public number of cards in all players' hands together.
pub(super) fn all_hands(set: &SetExpr) -> bool {
    matches!(set, SetExpr::Matching { zone: ZoneExpr::Hand { of: PlayerExpr::EachPlayer }, filter }
        if filter.0.is_empty())
}

/// CR 115.1, 601.2c: a cost change's chosen-target scope names permanents,
/// spells or graveyard cards.
fn chosen_scope(scope: &Scope) -> bool {
    match scope {
        Scope::Source => true,
        Scope::Matching {
            member: None,
            zone: ZoneExpr::Battlefield,
            filter,
        } => declaration_pred_valid(filter),
        Scope::Matching {
            member: None,
            zone: ZoneExpr::Stack | ZoneExpr::Graveyards,
            filter,
        } => cast_spell_filter_admitted(filter),
        Scope::Matching { .. } => false,
    }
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

/// CR 601.2f: a spell's keywords are not read; its other values are the
/// spell's as it is proposed or on the stack.
fn spell_scope(s: &Scope, definition: &crate::Definition) -> bool {
    s.attachment().is_none()
        && action_scope_valid(s, definition)
        && s.filter().is_none_or(|p| {
            !p.has(&|atom| matches!(atom, Atom::Keyword { .. } | Atom::NotKeyword { .. }))
        })
}

/// Whether a static of `definition` can say this of a spell.
pub(in crate::kir) fn spell_told(spell: &Pred, definition: &crate::Definition) -> bool {
    spell_scope(&Scope::matching(spell.clone()), definition)
}

pub(super) fn validate_spell_or_player_rule(
    rule: &StaticRule,
    functioning_zone: crate::FunctioningZone,
    condition: Option<&Cond>,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> bool {
    let kind = definition.characteristics.kind;
    let on_stack = kind != CardKind::Land && functioning_zone == crate::FunctioningZone::Stack;
    let spell_scope = |s: &Scope| spell_scope(s, definition);
    match rule {
        StaticRule::CantBeCountered { affects } => {
            spell_scope(affects)
                && match affects {
                    Scope::Source => on_stack,
                    _ => on_battlefield,
                }
        }
        StaticRule::RestrictStackActions => on_stack && condition.is_none(),
        StaticRule::CostChange { of, change } => {
            change.admitted()
                && !change.reads_target()
                && !change.own_mana_cost
                && change.when.is_none()
                && match of {
                    // CR 601.2a, 601.2f: a cast qualifier reads other spells
                    // as they are cast; `cast_if` is checked by shape above.
                    Priced::Spells {
                        affects,
                        caster,
                        cast_from,
                        cast_if,
                    } => {
                        !change.by.floored()
                            && (*affects != Scope::Source || change.targets != Some(Scope::Source))
                            && ((cast_from.is_none() && cast_if.is_none())
                                || *affects != Scope::Source)
                            && cast_from.is_none_or(CastOrigin::admitted)
                            && spell_scope(affects)
                            && player_is_bound(caster)
                            && match affects {
                                Scope::Source => on_stack,
                                _ => on_battlefield,
                            }
                    }
                    Priced::Abilities {
                        affects,
                        activator,
                        abilities,
                        ..
                    } => {
                        on_battlefield
                            && !change.by.colored_only()
                            && !matches!(change.for_each, Some(Amount::SpellTargets { .. }))
                            && action_scope_valid(affects, definition)
                            // It names no permanent, or permanents.
                            && match affects {
                                Scope::Matching {
                                    filter,
                                    member: None,
                                    zone: ZoneExpr::Anywhere,
                                } => filter.0.is_empty(),
                                scope => scope.zone().is_none_or(ZoneExpr::is_battlefield),
                            }
                            // CR 605.1a: mana abilities can't target.
                            && (change.targets.is_none() || *abilities == ActivationBan::NonMana)
                            && player_is_bound(activator)
                    }
                    Priced::Action { player, .. } => {
                        on_battlefield
                            && change.targets.is_none()
                            && !change.by.colored_only()
                            && !matches!(change.for_each, Some(Amount::SpellTargets { .. }))
                            && player_is_bound(player)
                    }
                }
        }
        StaticRule::MaximumHandSize { player, change } => {
            on_battlefield
                && player_is_bound(player)
                && !matches!(change, HandSizeChange::Set { size } if size.is_negative())
        }
        StaticRule::UnspentMana { player, .. } => on_battlefield && player_is_bound(player),
        StaticRule::SpendMana { player, on, .. } => {
            on_battlefield
                && player_is_bound(player)
                && crate::mana_spend::valid_static_purchases(on)
        }
        StaticRule::AdditionalLandPlays { player, allowance } => {
            on_battlefield
                && player_is_bound(player)
                && !matches!(allowance, Allowance::Additional { count } if *count <= Quantity::zero())
        }
        // Nobody would take another turn while a static skipped every one.
        StaticRule::Skip { player, what } => {
            on_battlefield && *what != TurnPart::Turn && player_is_bound(player)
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
                && permanents_scope(affects, definition)
                && (cause.as_ref())
                    .is_none_or(|cause| super::super::events::check_trigger_cause(cause).is_ok())
        }
        StaticRule::NoTriggers { cause, affects } => {
            on_battlefield
                && (affects.as_ref()).is_none_or(|affects| permanents_scope(affects, definition))
                && super::super::events::check_trigger_cause(cause).is_ok()
        }
        StaticRule::RevealAsDrawn => {
            functioning_zone == crate::FunctioningZone::Hand && condition.is_none()
        }
        StaticRule::LinkedExileLook => on_battlefield && condition.is_none(),
        StaticRule::LookPermission { player, audience } => {
            on_battlefield
                && condition.is_none()
                && (*player == PlayerExpr::static_controller()
                    || (*audience == LookAudience::AllPlayers && *player == PlayerExpr::EachPlayer))
        }
        StaticRule::Permit(given) => super::super::check::permit(
            given,
            super::super::check::Stands::Static {
                zone: functioning_zone,
                of: definition,
            },
        )
        .is_ok(),
        StaticRule::ActivationProhibition(ActivationProhibition { affects, .. }) => {
            on_battlefield && action_scope_valid(affects, definition)
        }
        StaticRule::PlayerRestriction(PlayerRestriction { player, action }) => {
            on_battlefield && player_is_bound(player) && action.static_admitted(definition)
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
            on_battlefield && grant.admitted(definition) || on_stack && grant.is_own_flash()
        }
        _ => unreachable!("non-spell/player rule passed to validate_spell_or_player_rule"),
    }
}

/// Permanents whose triggered abilities a static counts where they trigger.
fn permanents_scope(affects: &Scope, definition: &crate::Definition) -> bool {
    matches!(
        affects,
        Scope::Matching {
            zone: ZoneExpr::Battlefield,
            member: None,
            ..
        }
    ) && action_scope_valid(affects, definition)
}
