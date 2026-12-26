use super::combat::permanents_valid;
use super::*;

/// CR 401.5: who can see a library owner's current top card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LookAudience {
    Holder,
    AllPlayers,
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

/// CR 113.10, 601.2i, 611.2f, 611.3a: each spell `caster` casts that
/// matches `spells` (and, when stated, was cast from `from` and is one of
/// `casts`) is given `gives`. A trigger on its own cast (CR 702.40a,
/// 702.85a) is read as the spell becomes cast, so it is the spell's own and
/// an instance of each triggers (CR 702.85c). A copy is never cast (CR
/// 707.10).
///
/// (D) `spells` reads the spell's characteristics as it became cast, and
/// its mana value with the announced X (CR 202.3e), so it admits only
/// [`Acting::Spell`] atoms. A step's names no mana value: its `Next` picks
/// its spell as that moves to the stack, before X is announced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpellRule {
    pub caster: PlayerExpr,
    pub spells: Pred,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<HistoryZone>,
    #[serde(default, skip_serializing_if = "SpellCasts::is_every")]
    pub casts: SpellCasts,
    pub gives: SpellRuleGift,
}

/// Which of the matching spells a [`SpellRule`] reaches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SpellCasts {
    #[default]
    Every,
    /// CR 611.3a: "the first spell [caster] casts [from zone] each turn",
    /// counting every matching cast of the turn. A static's.
    Nth(u32),
    /// CR 601.2a, 611.2f: the first one put on the stack after the rule
    /// begins, which uses it up. A step's.
    Next,
}

impl SpellCasts {
    fn is_every(&self) -> bool {
        *self == Self::Every
    }
}

impl SpellRule {
    /// CR 601.3b: "you may cast this spell as though it had flash".
    pub fn own_flash(targets: Option<TargetMeasure>) -> Self {
        Self {
            caster: PlayerExpr::static_controller(),
            spells: Pred::source(),
            from: None,
            casts: SpellCasts::Every,
            gives: SpellRuleGift::AsThoughFlash { targets },
        }
    }

    fn is_own_flash(&self, definition: &crate::Definition) -> bool {
        let SpellRuleGift::AsThoughFlash { targets } = &self.gives else {
            return false;
        };
        *self == Self::own_flash(targets.clone()) && targets.as_ref().is_none_or(|test| {
            matches!(test, TargetMeasure::Any(scope @ Scope::Matching { zone: ZoneExpr::Battlefield, .. }) if chosen_scope(scope))
                && definition.modal_spell.is_none()
                && definition.spell.as_ref().is_some_and(|p| matches!(p.targets.as_slice(), [t] if t.number.is_one() && t.permanent().is_some()))
                && definition.cast_options.iter().all(|o| o.program().is_none() && o.timing.is_none())
        })
    }

    /// CR 601.2i, 113.10: the caster is bound, the filter is read, the zone is one a spell is
    /// cast from, and the gift is a trigger on its holder's own cast with no
    /// condition, limit or window (each would key a use row or gate by a
    /// printed index the grant does not have), a tap payment (CR 702.51a,
    /// 702.126a) or a cast option (CR 118.8-9) or flash, whose filter may say
    /// what any static says of a spell. (D) A tap payment is read before X is
    /// announced and an ordinal counts casts, so both read characteristics
    /// alone ([`Pred::matches_characteristics`]).
    fn printed(&self, definition: &crate::Definition) -> bool {
        let steady = self.spells.0.iter().all(Atom::is_characteristic);
        player_is_bound(&self.caster)
            && cast_zone_admitted(self.from)
            && match self.casts {
                SpellCasts::Every => true,
                SpellCasts::Nth(nth) => (1..=4).contains(&nth) && steady,
                SpellCasts::Next => false,
            }
            && match &self.gives {
                SpellRuleGift::Trigger { ability } => {
                    Acting::Spell.reads(&self.spells) && cast_trigger_admitted(ability)
                }
                SpellRuleGift::TapPayment { .. } => steady,
                SpellRuleGift::Option(given) => self.told_live(definition) && given.admitted(),
                SpellRuleGift::AsThoughFlash { targets } => {
                    targets.is_none() && self.told_live(definition)
                }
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
        && !creates_trigger(&a.program)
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
    AsThoughFlash {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        targets: Option<TargetMeasure>,
    },
    /// CR 614.1c: what the cast does to the permanent the spell becomes. (D)
    /// Only a `next` rule gives it; a permission has [`Permit::then`].
    Follows { does: Follows },
    /// CR 601.2f: the spell costs more or less. The multiplier is read once,
    /// as the rule is installed (CR 608.2h). (D) Installed rules only; a
    /// static has [`Rule::CostChange`].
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
            | Self::AsThoughFlash { .. }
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
    /// Whether a step can say it.
    pub fn admitted(&self) -> bool {
        let next = self.casts == SpellCasts::Next;
        Acting::Spell.reads(&self.spells)
            && cast_zone_admitted(self.from)
            && !matches!(self.casts, SpellCasts::Nth(_))
            && !reads_mana_value(&self.spells)
            && match &self.gives {
                SpellRuleGift::Trigger { ability } => cast_trigger_admitted(ability),
                SpellRuleGift::CantBeCountered | SpellRuleGift::TapPayment { .. } => next,
                SpellRuleGift::Option(given) => given.option.alternative() && given.admitted(),
                SpellRuleGift::AsThoughFlash { targets } => targets.is_none(),
                SpellRuleGift::Follows { does } => next && matches!(does, Follows::Enters { .. }),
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
        atom => atom.parts().iter().any(reads_mana_value),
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

/// CR 115.3, 601.2c: one qualifying target, distinct objects, or
/// target occurrences (including players and repeated identities).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TargetMeasure {
    Any(Scope),
    Distinct(Scope),
    Occurrences { beyond: u32 },
}

impl TargetMeasure {
    pub fn scope(&self) -> Option<&Scope> {
        match self {
            Self::Any(scope) | Self::Distinct(scope) => Some(scope),
            Self::Occurrences { .. } => None,
        }
    }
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<TargetMeasure>,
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
            targets: vec![],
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
                && self.targets.is_empty()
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
                    && (self.reads_target()
                        || Counting::cost().supplies(m) && !m.as_fixed().is_some_and(Quantity::is_negative))
            })
            && (self.when.as_ref()).is_none_or(|c| condition_supported(c, Moment::Now))
            && self.targets.iter().filter_map(TargetMeasure::scope).all(chosen_scope)
            && self.targets.iter().filter(|m| matches!(m, TargetMeasure::Any(_))).count() <= 1
            && self.targets.iter().filter(|m| !matches!(m, TargetMeasure::Any(_))).count()
                + usize::from(self.for_each.is_some()) <= 1
            && (self.only_tests_targets() || !mana.colored.contains(&Color::C))
    }

    fn only_tests_targets(&self) -> bool {
        self.targets
            .iter()
            .all(|m| matches!(m, TargetMeasure::Any(_)))
    }

    /// CR 601.2f, 602.2b: an ability's own change.
    pub fn own_supported(&self) -> bool {
        self.admitted()
            && !self.by.floored()
            && !self.by.colored_only()
            && self.only_tests_targets()
    }
}

/// What a [`Rule::CostChange`] reaches.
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
        #[serde(default, skip_serializing_if = "SpellCasts::is_every")]
        casts: SpellCasts,
        /// CR 601.2b: chosen on the proposal, paid on completed casts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paid: Option<crate::CastKeyword>,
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
        sort: Option<AbilitySort>,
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
        } => Acting::Permanent.reads(filter),
        Scope::Matching {
            member: None,
            zone: ZoneExpr::Stack | ZoneExpr::Graveyards,
            filter,
        } => Acting::Spell.reads(filter),
        Scope::Matching { .. } => false,
    }
}

fn spell_scope(s: &Scope, definition: &crate::Definition) -> bool {
    s.attachment().is_none() && scope_read(s, definition, Acting::Proposal)
}

/// Whether a static of `definition` can say this of a spell.
pub(in crate::kir) fn spell_told(spell: &Pred, definition: &crate::Definition) -> bool {
    spell_scope(&Scope::matching(spell.clone()), definition)
}

pub(super) fn validate_spell_or_player_rule(
    rule: &Rule,
    functioning_zone: crate::FunctioningZone,
    condition: Option<&Cond>,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> bool {
    let kind = definition.characteristics.kind;
    let on_stack = kind != CardKind::Land && functioning_zone == crate::FunctioningZone::Stack;
    let spell_scope = |s: &Scope| spell_scope(s, definition);
    match rule {
        Rule::RestrictStackActions => on_stack && condition.is_none(),
        Rule::CostChange { of, change } => {
            change.admitted()
                && !change.reads_target()
                && !change.own_mana_cost
                && change.when.is_none()
                && match of {
                    // CR 601.2a, 601.2f: a cast qualifier reads other spells
                    // as they are cast, including those cast before this holder arrived.
                    Priced::Spells {
                        affects,
                        caster,
                        cast_from,
                        casts,
                        paid,
                    } => {
                        !change.by.floored()
                            && paid.is_none_or(|k| {
                                k == crate::CastKeyword::Kicker && *affects != Scope::Source
                            })
                            && (*affects != Scope::Source
                                || !change
                                    .targets
                                    .iter()
                                    .any(|m| m.scope() == Some(&Scope::Source)))
                            && (match casts {
                                SpellCasts::Every => true,
                                SpellCasts::Nth(1..=4) => {
                                    matches!(affects, Scope::Matching { filter, member: None, .. } if
                                    HistoryQuery::casts(HistoryWindow::Turn, HistoryPlayer::Controller, HistoryCast {
                                        spell: filter.clone(), paid_cost: paid.map(crate::PaidOptions::Keyword), ..HistoryCast::default()
                                    }).check().is_ok())
                                        && *caster == PlayerExpr::static_controller()
                                        && !matches!(cast_from, Some(CastOrigin::NotFrom { .. }))
                                }
                                _ => false,
                            })
                            && ((cast_from.is_none() && casts.is_every())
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
                        sort,
                    } => {
                        on_battlefield
                            && (sort.is_none() || *abilities == ActivationBan::NonMana)
                            && !change.by.colored_only()
                            && change.only_tests_targets()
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
                            && (change.targets.is_empty() || *abilities == ActivationBan::NonMana)
                            && player_is_bound(activator)
                    }
                    Priced::Action { player, .. } => {
                        on_battlefield
                            && change.targets.is_empty()
                            && !change.by.colored_only()
                            && change.only_tests_targets()
                            && player_is_bound(player)
                    }
                }
        }
        Rule::MaximumHandSize { player, change } => {
            on_battlefield
                && player_is_bound(player)
                && !matches!(change, HandSizeChange::Set { size } if size.is_negative())
        }
        Rule::UnspentMana { player, .. } => on_battlefield && player_is_bound(player),
        Rule::SpendMana { player, on, .. } => {
            on_battlefield
                && player_is_bound(player)
                && crate::mana_spend::valid_static_purchases(on)
        }
        Rule::AdditionalLandPlays { player, allowance } => {
            on_battlefield
                && player_is_bound(player)
                && !matches!(allowance, Allowance::Additional { count } if *count <= Quantity::zero())
        }
        // Nobody would take another turn while a static skipped every one.
        Rule::Skip { player, what } => {
            on_battlefield && *what != TurnPart::Turn && player_is_bound(player)
        }
        // CR 603.2d: permanents' triggered abilities, counted
        // where they trigger.
        Rule::AdditionalTriggers {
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
        Rule::NoTriggers { cause, affects } => {
            on_battlefield
                && (affects.as_ref()).is_none_or(|affects| permanents_scope(affects, definition))
                && super::super::events::check_trigger_cause(cause).is_ok()
        }
        Rule::RevealAsDrawn => {
            functioning_zone == crate::FunctioningZone::Hand && condition.is_none()
        }
        Rule::LinkedExileLook => on_battlefield && condition.is_none(),
        Rule::LookPermission { player, audience } => {
            on_battlefield
                && condition.is_none()
                && (*player == PlayerExpr::static_controller()
                    || (*audience == LookAudience::AllPlayers && *player == PlayerExpr::EachPlayer))
        }
        Rule::Permit(given) => super::super::check::permit(
            given,
            super::super::check::Stands::Static {
                zone: functioning_zone,
                of: definition,
            },
        )
        .is_ok(),
        Rule::Cant { who, deed } => {
            deed.fits(who)
                && match who {
                    Whom::Players { player } => {
                        on_battlefield
                            && player_is_affected(player, definition)
                            && deed.static_admitted(definition)
                    }
                    Whom::Things { things } => things.printed().is_some_and(|affects| match deed {
                        Deed::BeCountered => {
                            spell_scope(affects)
                                && match affects {
                                    Scope::Source => on_stack,
                                    _ => on_battlefield,
                                }
                        }
                        Deed::Activate { .. } => {
                            on_battlefield && action_scope_valid(affects, definition)
                        }
                        Deed::UntapInStep { next: true, .. } => false,
                        Deed::UntapInStep { of: Some(of), .. } => {
                            on_battlefield
                                && player_is_bound(of)
                                && permanents_valid(affects, definition)
                        }
                        // CR 614.17d: what the permanent would be.
                        Deed::Enter { .. } => {
                            on_battlefield
                                && matches!(affects, Scope::Matching { .. })
                                && permanents_valid(affects, definition)
                        }
                        _ => on_battlefield && permanents_valid(affects, definition),
                    }),
                }
        }
        Rule::PlayerKeywords {
            player,
            keywords,
            protection,
        } => {
            on_battlefield
                && player_is_bound(player)
                && (!keywords.is_empty() || protection.is_some())
                && match protection {
                    None | Some(ProtectionFrom::Everything) => true,
                    Some(ProtectionFrom::Qualities(q)) => {
                        Pred::valid_protection(q) && q.iter().all(|q| answers_linked(q, definition))
                    }
                    Some(ProtectionFrom::Player(who)) => {
                        who.is_opponents_of_you() || Links::of(definition).names(who)
                    }
                    _ => false,
                }
                && keywords.iter().all(|keyword| {
                    matches!(keyword, KeywordAbility::Hexproof | KeywordAbility::Shroud)
                })
        }
        Rule::SpellAbility(grant) => {
            on_battlefield && grant.printed(definition)
                || on_stack
                    && grant.is_own_flash(definition)
                    && (condition.is_none()
                        || matches!(grant.gives, SpellRuleGift::AsThoughFlash { targets: None }))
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
