use crate::{
    ActivationCost, Color, ColorHybridSymbol, FunctioningZone, HybridPayment, Instruction,
    ManaCost, ManaUnitRule, ModalSpell, Quantity, SpellProgram, is_false, is_zero_u8, kir,
    modal_programs, x_part,
};
use kir::PlayerExpr;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// CR 118.3, 122.1, 602.2b: remove this many counters of one kind from the source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveCounterCost {
    pub kind: kir::CounterKind,
    pub amount: CounterCostAmount,
}

/// CR 107.1c, 601.2b, 602.2b: a variable removal count is announced as
/// part of the activation. The fixed case retains its quantity encoding.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum CounterCostAmount {
    Fixed(Quantity),
    Chosen { minimum: Quantity },
}

impl CounterCostAmount {
    pub fn minimum(&self) -> &Quantity {
        match self {
            Self::Fixed(amount) | Self::Chosen { minimum: amount } => amount,
        }
    }

    pub fn fixed(&self) -> Option<&Quantity> {
        match self {
            Self::Fixed(amount) => Some(amount),
            Self::Chosen { .. } => None,
        }
    }
}

impl RemoveCounterCost {
    pub(crate) fn valid(&self) -> bool {
        self.kind.admitted()
            && match &self.amount {
                CounterCostAmount::Fixed(amount) => *amount > Quantity::zero(),
                CounterCostAmount::Chosen { minimum } => *minimum >= Quantity::zero(),
            }
    }
}

/// The most fixed bundles a production lists or a fixed combination offers.
pub const MAX_MANA_BUNDLES: usize = 128;

/// CR 106.1, 106.4: the mana added by one resolving instruction.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mana", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaProduction {
    /// CR 106.1a, 605.3b, 608.2h: one simultaneous bundle of the colors present.
    EachColorAmong {
        set: kir::SetExpr,
    },
    Fixed {
        symbols: Vec<Color>,
    },
    /// CR 605.3b, 608.2h: add this bundle for each unit of the count
    /// read at the production step.
    Repeated {
        symbols: Vec<Color>,
        count: Box<kir::Amount>,
    },
    Bundles {
        options: Vec<Vec<Color>>,
    },
    /// CR 106.1a, 605.3b, 608.2h: `count` mana in any combination of
    /// `colors`, with the count read and the split chosen as the ability
    /// resolves ("Add X mana in any combination of {B} and/or {R}").
    Combination {
        colors: Vec<Color>,
        count: Box<kir::Amount>,
    },
    AnyColor,
    /// CR 607.2d: the linked public color chosen as the source entered.
    SourceChosenColor,
    CommanderColor,
    /// `amount` mana of one color its controller chooses from `colors` as
    /// the ability resolves (CR 106.1a, 605.3b): "Add {W} or {U}" and "Add
    /// three mana of any one color". With `source_chosen`, the linked
    /// color chosen as the source entered is also an option (CR 607.2d:
    /// "Add {G} or one mana of the chosen color"); like
    /// [`Self::SourceChosenColor`], such a choice is bound by
    /// [`Self::bind_color`] before anything adds or plans its mana. A
    /// count other than a fixed one is read at the production step (CR
    /// 608.2h): "Remove X ki counters: Add X mana of any one color".
    Choose {
        colors: Vec<Color>,
        amount: Box<kir::Amount>,
        #[serde(default, skip_serializing_if = "is_false")]
        source_chosen: bool,
    },
    /// CR 700.5, 605.3b: choose a color and add its current devotion in mana.
    ChooseDevotion {},
    /// CR 106.7: one mana of a type that a land controlled by `controller`
    /// could produce, chosen as the ability resolves. `colors_only` reads
    /// "any color" and excludes colorless; otherwise "any type".
    LandsCouldProduce {
        controller: ManaLandController,
        colors_only: bool,
    },
    /// CR 106.1b, 106.12a, 605.4a: one mana chosen from the types
    /// actually added by the production that triggered this ability.
    EventProducedType {},
    /// CR 614.15, 605.3b: a self-replacement changes the production before
    /// any mana is added. For CR 106.7 the same selection ignores costs.
    Instead {
        condition: ManaReplacementCondition,
        original: Box<ManaProduction>,
        replacement: Box<ManaProduction>,
    },
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "test", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaReplacementCondition {
    /// A count of controlled permanents using the audited board predicate.
    Controlled { condition: kir::Cond },
    /// Whether this ability's controller has played a land this turn.
    LandPlayedThisTurn,
}

impl ManaProduction {
    /// CR 106.1a: each split of `count` mana among `colors`, as sorted
    /// multisets in color order; none when there are more than `limit`.
    pub fn combinations(
        colors: &[Color],
        count: &Quantity,
        limit: usize,
    ) -> Option<Vec<Vec<Color>>> {
        fn collect(
            colors: &[Color],
            left: usize,
            split: &mut Vec<Color>,
            out: &mut Vec<Vec<Color>>,
            limit: usize,
        ) -> bool {
            if left == 0 {
                out.push(split.clone());
                return out.len() <= limit;
            }
            for (i, &color) in colors.iter().enumerate() {
                split.push(color);
                let more = collect(&colors[i..], left - 1, split, out, limit);
                split.pop();
                if !more {
                    return false;
                }
            }
            true
        }
        let mut out = vec![];
        let n = count.to_usize().filter(|n| *n <= limit)?;
        collect(colors, n, &mut Vec::with_capacity(n), &mut out, limit).then_some(out)
    }

    /// How the counters paid by this activation become mana: each unit the
    /// one repeated symbol or any color of a combination, or every unit one
    /// color chosen from a list (CR 106.1a, 107.3a, 602.2b).
    pub fn counter_removal_colors(&self) -> Option<CounterMana<'_>> {
        let (colors, count) = match self {
            Self::Repeated { symbols, count } if symbols.len() == 1 => {
                (CounterMana::EachOf(symbols), count)
            }
            Self::Combination { colors, count } => (CounterMana::EachOf(colors), count),
            Self::Choose {
                colors,
                amount,
                source_chosen: false,
            } => (CounterMana::OneOf(colors), amount),
            _ => return None,
        };
        matches!(
            count.as_ref(),
            kir::Amount::Var {
                of: kir::Ref::CostResult {
                    role: kir::StepRole::Amount
                }
            }
        )
        .then_some(colors)
    }

    /// Whether the production reads the source's entry color (CR 607.2d)
    /// and so needs [`Self::bind_color`] before use.
    pub fn reads_source_chosen(&self) -> bool {
        matches!(
            self,
            Self::SourceChosenColor
                | Self::Choose {
                    source_chosen: true,
                    ..
                }
        )
    }

    pub fn bind_color(&self, chosen: Option<Color>) -> Self {
        match self {
            Self::SourceChosenColor => Self::Fixed {
                symbols: chosen.into_iter().collect(),
            },
            Self::Choose {
                colors,
                amount,
                source_chosen: true,
            } => {
                let mut colors = colors.clone();
                if let Some(color) = chosen.filter(|color| !colors.contains(color)) {
                    colors.push(color);
                }
                match colors.as_slice() {
                    [color] => Self::Fixed {
                        symbols: vec![*color],
                    },
                    _ => Self::Choose {
                        colors,
                        amount: amount.clone(),
                        source_chosen: false,
                    },
                }
            }
            production => production.clone(),
        }
    }
}

/// The colors a mana activation's paid counters become
/// ([`ManaProduction::counter_removal_colors`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterMana<'a> {
    /// Each unit independently any of these colors.
    EachOf(&'a [Color]),
    /// Every unit the same color, chosen from these.
    OneOf(&'a [Color]),
}

impl<'a> CounterMana<'a> {
    pub fn colors(self) -> &'a [Color] {
        match self {
            Self::EachOf(colors) | Self::OneOf(colors) => colors,
        }
    }
}

/// Whose lands a "could produce" ability inspects, relative to the mana
/// ability's controller (CR 109.5, 102.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ManaLandController {
    You,
    Opponents,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaAbility {
    /// CR 602.5b: how often one object may activate it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Limit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<crate::PlayWindow>,
    /// CR 605.1, 605.3a: none is whenever mana may be paid. `Instant` is
    /// "Activate only as an instant": only with priority. `MainPhase` is
    /// "Activate only as a sorcery".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<crate::SpellTiming>,
    /// CR 602.5, 605.3a: "Activate only if"; one
    /// [`kir::Cond`] read as the activation begins, admitted by
    /// [`kir::check_cond`] at the activation site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<kir::Cond>,
    pub costs: ActivationCost,
    /// CR 107.4e, 602.2b, 605.3a: two-color hybrid symbols of the mana
    /// cost, in printed order, each announced as one of its colors before
    /// the nested payment.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_mana: Vec<ColorHybridSymbol>,
    pub production: ManaProduction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend_restriction: Option<ManaUnitRule>,
    /// CR 106.4, 500.5: how long unspent mana this adds stays.
    #[serde(default, skip_serializing_if = "crate::ManaUntil::is_step")]
    pub until: crate::ManaUntil,
    /// CR 605.1a, 605.3b, 608.2c: the instructions printed after the mana,
    /// performed at once and without the stack. None has a target, adds mana
    /// or moves a card to or from a library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Box<SpellProgram>>,
    pub source_block: u32,
}

impl ManaAbility {
    /// CR 305.6: "{T}: Add [mana symbol]", as a basic land type gives it.
    pub fn intrinsic(color: Color) -> Self {
        Self {
            limit: None,
            window: None,
            timing: None,
            condition: None,
            costs: ActivationCost(vec![crate::CostTerm::TapSource]),
            hybrid_mana: vec![],
            production: ManaProduction::Fixed {
                symbols: vec![color],
            },
            spend_restriction: None,
            until: crate::ManaUntil::Step,
            then: None,
            source_block: 0,
        }
    }

    pub fn taps_source(&self) -> bool {
        self.costs.taps_source()
    }

    /// The nodes of [`Self::then`], in printed order.
    pub fn steps(&self) -> impl Iterator<Item = &kir::Node> {
        (self.then.iter())
            .flat_map(|program| &program.instructions)
            .map(|Instruction::Kernel { node, .. }| node)
    }

    /// CR 602.5b: how many times each turn one object may activate it.
    pub fn each_turn_limit(&self) -> Option<u32> {
        self.limit.map(|Limit::EachTurn { times }| times)
    }
}

/// CR 602.5b: "Activate only once each turn", "no more than three times
/// each turn".
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "per", rename_all = "snake_case", deny_unknown_fields)]
pub enum Limit {
    EachTurn { times: u32 },
}

/// CR 602.5b-d (2026-11-06): restrictions on an individual printed stack
/// activation. Sorcery timing uses the program's existing timing field.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivationRestriction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<crate::PlayWindow>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub once_each_turn: bool,
    /// CR 602.5b: "Activate no more than [N] times each turn", N of at
    /// least two; once is `once_each_turn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times_each_turn: Option<u32>,
    /// CR 602.1b, 602.5: "Activate only if"; one
    /// [`kir::Cond`] read as the activation begins, admitted by
    /// [`kir::check_cond`] at the activation site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<kir::Cond>,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivatedAbility {
    pub functioning_zone: FunctioningZone,
    /// CR 107.3a, 107.3i, 602.2b: the number of `{X}` symbols the mana cost
    /// begins with. X is announced as the ability is activated, and each
    /// symbol adds it to the generic mana.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub x_mana: u8,
    /// CR 107.4e-f, 602.2b: two-color hybrid and single-color Phyrexian
    /// symbols of the mana cost, in printed order, each announced as one of
    /// its alternatives before targets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_mana: Vec<ColorHybridSymbol>,
    /// CR 701.67a-b: untapped artifacts and creatures may tap for the
    /// generic mana of this cost.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub tap_generic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restriction: Option<ActivationRestriction>,
    pub cost: ActivationCost<kir::Amount>,
    pub program: SpellProgram,
    /// CR 602.2b, 700.2: a modal ability chooses its modes as it is
    /// activated; `program` then carries timing only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<ModalSpell>,
    /// CR 601.2f, 602.2b: "This ability costs [mana] more/less to activate",
    /// in printed order, locked into the total as the activation begins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cost_changes: Vec<ActivationCostChange>,
    /// The keyword ability this is, for effects that name it ("equip
    /// abilities", "cycling abilities"); none for any other ability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<ActivationKeyword>,
    /// CR 207.2c: the printed keyword or ability word ("Cycling", "Channel")
    /// a player sees for an ability that functions from hand or graveyard;
    /// none otherwise. No rules code reads `name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// CR 702.6a, 702.29a, 702.29f: a keyword family an effect can name among
/// activated abilities. Typecycling abilities are cycling abilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActivationKeyword {
    Crew,
    /// Named alongside Crew by a contribution, never an admitted activation.
    Saddle,
    Equip,
    Cycling,
}

/// CR 601.2f, 602.2b (2026-11-06): one printed change to an ability's own
/// activation cost. `multiplier` ("for each ...") and `condition` ("if ...")
/// are read from the source as a static ability reads them, once, as the
/// total cost is determined; increases apply before reductions, and generic
/// mana is never reduced below zero (CR 118.7d).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivationCostChange {
    pub change: kir::SpellCostChange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiplier: Option<kir::Amount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<kir::Cond>,
    /// CR 601.2c, 602.2b: the change applies only when some object target
    /// the activation chose is in this scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<kir::Scope>,
}

impl ActivationRestriction {
    /// CR 602.5b: how many times each turn one object may activate the
    /// ability, when limited.
    pub fn each_turn_limit(&self) -> Option<u32> {
        if self.once_each_turn {
            Some(1)
        } else {
            self.times_each_turn
        }
    }
}

impl ActivatedAbility {
    /// CR 107.3a, 602.2b: the activation announces an X, for `{X}` mana or
    /// a chosen-object count.
    pub fn announces_x(&self) -> bool {
        self.x_mana > 0 || self.cost.announces_x()
    }

    /// CR 506.1, 602.1b: the ability can be activated only during a combat
    /// phase.
    pub fn only_in_combat(&self) -> bool {
        self.restriction
            .as_ref()
            .and_then(|r| r.window.as_ref())
            .is_some_and(crate::PlayWindow::only_in_combat)
    }

    /// CR 107.3a, 107.4e-f, 601.2f, 602.2b: the total mana cost of an
    /// activation: its fixed mana, each announced hybrid color (a 2-life
    /// Phyrexian payment adds none) and its announced X.
    pub fn announced_cost(&self, hybrid: &[HybridPayment], x: Option<&Quantity>) -> ManaCost {
        let mut total = self.cost.fixed_mana();
        for payment in hybrid {
            payment.add_to(&mut total);
        }
        total.generic.add(&x_part(self.x_mana, x));
        total
    }

    /// Executable versions of this ability's program: its selections when
    /// modal, otherwise the program itself.
    pub fn programs(&self) -> impl Iterator<Item = &SpellProgram> {
        modal_programs(&self.program, self.modal.as_ref())
    }
}

/// CR 603.2, 603.8: an ordinary triggered ability's event, and the intervening
/// "if" it checks when the event occurs and again as it resolves (CR 603.4).
/// [`kir::check_event`] admits the pattern and [`kir::check_cond`] at the
/// trigger site the condition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TriggerCondition {
    Event {
        pattern: kir::EventPattern,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        intervening_if: Option<kir::Cond>,
        /// CR 603.2: a condition of the triggering occurrence itself, read
        /// once as the event occurs: a turn ordinal, or a printed "while"
        /// ([`kir::check_trigger_gate`]). Never beside `intervening_if`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_if: Option<kir::Cond>,
        /// "This ability triggers only once each turn": each incarnation of
        /// the source triggers this ability at most once per turn (CR 400.7).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        once_each_turn: bool,
        /// CR 603.2h: "[Instruction]. Do this only once each turn." The
        /// ability triggers only if its source's controller has not yet
        /// taken the indicated action, the program's one optional action,
        /// this turn; taking it spends the allowance.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        action_once_each_turn: bool,
        /// "[Event] during your turn" or "during each opponent's turn": whose
        /// turn the event occurs in, read as it occurs (CR 102.1, 500.1).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn: Option<TurnWindow>,
    },
    /// CR 603.8: a state trigger. It triggers whenever the game state
    /// matches `condition`, read at [`kir::CondSite::Rule`] for the source,
    /// and not again while an instance of it from the same source
    /// incarnation is pending or on the stack.
    State { condition: kir::Cond },
}

/// CR 102.1, 102.3, 500.1: the turn an event trigger's event must occur in,
/// by its active player: the ability's controller, or an opponent of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TurnWindow {
    Controller,
    Opponent,
}

impl TriggerCondition {
    /// An event with no intervening condition.
    pub fn on(pattern: kir::EventPattern) -> Self {
        Self::on_if(pattern, None)
    }

    /// CR 603.4: an event with an optional intervening "if".
    pub fn on_if(pattern: kir::EventPattern, intervening_if: Option<kir::Cond>) -> Self {
        Self::Event {
            pattern,
            intervening_if,
            match_if: None,
            once_each_turn: false,
            action_once_each_turn: false,
            turn: None,
        }
    }

    /// The turn window of an event trigger, if it prints one.
    pub fn turn(&self) -> Option<TurnWindow> {
        match self {
            Self::Event { turn, .. } => *turn,
            Self::State { .. } => None,
        }
    }

    pub fn once_each_turn(&self) -> bool {
        matches!(
            self,
            Self::Event {
                once_each_turn: true,
                ..
            }
        )
    }

    pub fn action_once_each_turn(&self) -> bool {
        matches!(
            self,
            Self::Event {
                action_once_each_turn: true,
                ..
            }
        )
    }

    /// CR 603.2: the triggering event; `None` for a state trigger (CR 603.8).
    pub fn event(&self) -> Option<&kir::EventPattern> {
        match self {
            Self::Event { pattern, .. } => Some(pattern),
            Self::State { .. } => None,
        }
    }

    /// CR 603.8: the state a state trigger watches.
    pub fn state(&self) -> Option<&kir::Cond> {
        match self {
            Self::Event { .. } => None,
            Self::State { condition } => Some(condition),
        }
    }

    /// The event's alternatives; none for a state trigger (CR 603.8).
    pub fn event_alternatives(&self) -> impl Iterator<Item = &kir::EventPattern> {
        self.event()
            .into_iter()
            .flat_map(kir::EventPattern::alternatives)
    }

    /// CR 506.1: the ability triggers only during a combat phase.
    pub fn only_in_combat(&self) -> bool {
        self.event().is_some_and(kir::EventPattern::only_in_combat)
    }

    pub fn intervening_if(&self) -> Option<&kir::Cond> {
        match self {
            Self::Event { intervening_if, .. } => intervening_if.as_ref(),
            Self::State { .. } => None,
        }
    }

    pub fn match_if(&self) -> Option<&kir::Cond> {
        match self {
            Self::Event { match_if, .. } => match_if.as_ref(),
            Self::State { .. } => None,
        }
    }

    /// The one condition read as the event occurs: the occurrence's own
    /// condition (CR 603.2) or the first read of an intervening "if"
    /// (CR 603.4). The executes tier admits at most one of them.
    pub fn match_condition(&self) -> Option<&kir::Cond> {
        self.match_if().or(self.intervening_if())
    }

    /// Stable reporting vocabulary, independent of the serde representation.
    pub fn reporting_key(&self) -> &'static str {
        self.event()
            .map_or("state", kir::EventPattern::reporting_key)
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TriggeredAbility {
    /// CR 715.2d, 715.4: the printed chapter of this ability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter: Option<u32>,
    pub functioning_zone: FunctioningZone,
    pub condition: TriggerCondition,
    /// This mandatory stack program is placed by the rules, never cast or
    /// activated. Its existing Instant shape carries no timing permission.
    pub program: SpellProgram,
    /// CR 603.3c, 700.2: a modal trigger's modes are chosen as it is put on
    /// the stack; `program` then carries timing only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<ModalSpell>,
}

impl TriggeredAbility {
    /// CR 605.1b: an untargeted trigger of a mana ability that could add mana
    /// is itself a mana ability. The admitted immediate program is one output.
    pub fn immediate_mana_output(&self) -> Option<(&PlayerExpr, &ManaProduction)> {
        if !self
            .condition
            .event()
            .is_some_and(kir::EventPattern::taps_for_mana)
            || self.condition.intervening_if().is_some()
            || self.modal.is_some()
            || !self.program.targets.is_empty()
        {
            return None;
        }
        match self.program.instructions.as_slice() {
            [
                Instruction::Kernel {
                    node:
                        kir::Node::Do(kir::Verb::AddMana {
                            player,
                            production,
                            spend_restriction: None,
                            until: crate::ManaUntil::Step,
                        }),
                    ..
                },
            ] if kir::immediate_trigger_mana_output(player, production) => {
                Some((player, production))
            }
            _ => None,
        }
    }

    /// CR 607.2d: whether its event or its immediate mana is of the color
    /// its source chose as it entered.
    pub fn reads_source_chosen_color(&self) -> bool {
        self.condition
            .event_alternatives()
            .any(kir::EventPattern::names_source_chosen)
            || self
                .immediate_mana_output()
                .is_some_and(|(_, production)| production.reads_source_chosen())
    }

    /// Executable versions of this ability's program: its selections when
    /// modal, otherwise the program itself.
    pub fn programs(&self) -> impl Iterator<Item = &SpellProgram> {
        modal_programs(&self.program, self.modal.as_ref())
    }
}
