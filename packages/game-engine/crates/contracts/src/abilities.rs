use crate::{
    Color, FunctioningZone, Instruction, KeywordAbility, ManaProduction, ManaUnitRule, ModalSpell,
    SpellProgram, is_false, kir, modal_programs,
};
use kir::PlayerExpr;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
    pub price: kir::Price,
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
            price: kir::CostTerm::Tap.into(),
            production: ManaProduction::fixed([color]),
            spend_restriction: None,
            until: crate::ManaUntil::Step,
            then: None,
            source_block: 0,
        }
    }

    pub fn cost(&self) -> &kir::Cost {
        self.price.first()
    }

    pub fn taps_source(&self) -> bool {
        self.cost().terms.taps_source()
    }

    /// The nodes of [`Self::then`], in printed order.
    pub fn steps(&self) -> impl Iterator<Item = &kir::Node> {
        (self.instructions().iter()).map(|Instruction::Kernel { node, .. }| node)
    }

    pub fn instructions(&self) -> &[Instruction] {
        (self.then.as_ref()).map_or(&[], |program| &program.instructions)
    }
}

/// CR 602.5b: how often one object may activate the ability: "Activate only
/// once each turn", "Activate each exhaust ability only once" (CR 702.177a).
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "per", rename_all = "snake_case", deny_unknown_fields)]
pub enum Limit {
    Once {},
    EachTurn { times: u32 },
}

impl Limit {
    pub fn uses(self) -> u32 {
        match self {
            Self::Once {} => 1,
            Self::EachTurn { times } => times,
        }
    }
}

/// CR 602.5b-d (2026-11-06): restrictions on an individual printed stack
/// activation. Sorcery timing uses the program's existing timing field.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivationRestriction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<crate::PlayWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Limit>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restriction: Option<ActivationRestriction>,
    pub price: kir::Price,
    pub program: SpellProgram,
    /// CR 602.2b, 700.2: a modal ability chooses its modes as it is
    /// activated; `program` then carries timing only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<ModalSpell>,
    /// CR 601.2f, 602.2b: "This ability costs [mana] more/less to activate",
    /// in printed order, locked into the total as the activation begins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cost_changes: Vec<ActivationCostChange>,
    /// The keyword this ability comes with, for effects that name it
    /// ("equip abilities", "cycling abilities"); none for any other ability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<KeywordAbility>,
    /// CR 207.2c: the printed keyword or ability word ("Cycling", "Channel")
    /// a player sees for an ability that functions from hand or graveyard;
    /// none otherwise. No rules code reads `name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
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
    /// CR 702.193b: the mana is the source's own mana cost as the total is
    /// determined, and `change` names none.
    #[serde(default, skip_serializing_if = "is_false")]
    pub own_mana_cost: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiplier: Option<kir::Amount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<kir::Cond>,
    /// CR 601.2c, 602.2b: the change applies only when some object target
    /// the activation chose is in this scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<kir::Scope>,
}

impl ActivatedAbility {
    pub fn cost(&self) -> &kir::Cost {
        self.price.first()
    }

    /// CR 602.5b: how often one object may activate it.
    pub fn limit(&self) -> Option<Limit> {
        self.restriction.as_ref()?.limit
    }

    /// Whether an effect that names `family` abilities means this one.
    pub fn counts_as(&self, family: KeywordAbility) -> bool {
        self.keyword.is_some_and(|k| k.counts_as(family))
    }

    /// CR 506.1, 506.4, 602.1b: the ability can be activated only during a
    /// combat phase, or only while its source is attacking or blocking.
    pub fn only_in_combat(&self) -> bool {
        let fights = |condition: &kir::Cond| {
            matches!(condition, kir::Cond::Satisfies { object: kir::Ref::Source, filter }
            if filter.0.iter().any(|atom| {
                matches!(atom, kir::Atom::Attacking { .. } | kir::Atom::Blocking { .. })
            }))
        };
        self.restriction.as_ref().is_some_and(|r| {
            (r.window.as_ref()).is_some_and(crate::PlayWindow::only_in_combat)
                || r.condition.as_ref().is_some_and(fights)
        })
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
    /// is itself a mana ability. The admitted immediate program adds its mana
    /// first; [`Self::immediate_steps`] follow it (CR 605.4a, 608.2c).
    pub fn immediate_mana_output(&self) -> Option<(&PlayerExpr, &ManaProduction)> {
        if !self
            .condition
            .event()
            .is_some_and(kir::EventPattern::taps_for_mana)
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
                steps @ ..,
            ] if kir::immediate_trigger_mana_output(player, production)
                && (steps.iter())
                    .all(|Instruction::Kernel { node, .. }| matches!(node, kir::Node::Do(_)))
                && kir::mana_steps(steps).is_ok() =>
            {
                Some((player, production))
            }
            _ => None,
        }
    }

    /// What an immediate mana trigger does after adding its mana.
    pub fn immediate_steps(&self) -> &[Instruction] {
        match self.immediate_mana_output() {
            Some(_) => &self.program.instructions[1..],
            None => &[],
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

    pub(crate) fn programs_mut(&mut self) -> impl Iterator<Item = &mut SpellProgram> {
        let modes = (self.modal.iter_mut()).flat_map(|modal| modal.selections.values_mut());
        std::iter::once(&mut self.program).chain(modes)
    }

    /// CR 603.7: an ability a resolution creates, which sits on no card.
    pub fn created(pattern: kir::EventPattern, program: SpellProgram) -> Self {
        Self {
            chapter: None,
            functioning_zone: FunctioningZone::Command,
            condition: TriggerCondition::on(pattern),
            program,
            modal: None,
        }
    }
}
