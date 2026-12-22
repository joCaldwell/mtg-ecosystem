//! Resolving effect steps (CR 608.2): sentences of spell and ability
//! programs. One module per verb lowers its AST step; [`lower_action`] is the
//! dispatch table keyed by the step's AST `effect` tag. A step whose verb has
//! no module, or whose operands a module does not represent, is rejected
//! under its own code (`verb:<effect>:<detail>` or `operand:<kind>:<shape>`).
use super::*;
use crate::step_shape::{PlainMove, plain_move, reads_x};

mod add_phases;
mod amounts;
mod attach;
pub(crate) use attach::attach_to_result;
pub(crate) mod card_result;
mod choices;
mod choose_object;
mod coin;
mod combat;
mod continuous;
mod copy_card;
mod copy_spell;
mod counter;
mod counters;
mod damage;
mod declaration;
mod destroy;
mod discard;
mod dispatch;
mod draw;
mod exile;
mod filters;
mod players;
mod referent;
mod retarget;
mod sentences;
mod targets;
pub(crate) use continuous::change_op;
pub(crate) use exile::exile_until_cast;
pub(crate) use gain_abilities::keyword as gained_keyword;
pub(crate) use install::{cast_keyword_name, cast_keyword_operands};
pub(crate) use move_zone::fixed_entry_counters;
mod emblem;
mod for_each;
mod gain_abilities;
mod game_result;
mod install;
mod keyword_actions;
mod library;
mod life;
pub(crate) mod look;
mod manifest;
mod mill;
mod move_zone;
mod phasing;
mod piles;
mod play_card;
mod play_permission;
pub(crate) mod prevention;
pub(crate) use prevention::damage_kind;
mod pump;
mod random;
mod regenerate;
mod replacement;
pub(crate) use replacement::{MoveExile, creates_replacement, move_exile};
mod return_to_hand;
pub(crate) mod reveal;
mod sacrifice;
mod search_run;
mod selection;
mod simultaneous;
mod tap;
mod target_group;
pub(crate) use target_group::{plain_distribution, unqualified_distribution};
mod tokens;
mod transform;
mod vote;

use amounts::{
    board_for_each, contains_x, named_board_count, per_count, pilot_amount, pilot_amount_relative,
    pilot_each_filter, pilot_x_binding, stable_rereads,
};
pub(crate) use choices::acted_operand;
use choices::{instruction_choice, try_lower_resolution_choice};
pub(crate) use choose_object::{ObjectChoice, object_choice};
pub(crate) use counters::member_placement;
use dispatch::lower_action;
pub(super) use filters::attached_host;
use filters::{
    graveyard_filter, graveyard_set, measured_object, measured_properties, named_board_filter,
    names_controller, pilot_board_set, pilot_filter_relative, pilot_measure_filter, pilot_object,
    printed_controller,
};
use players::{check_optional_chooser, optional_setter, pilot_player};
pub(crate) use players::{each_other_player, listed_player_group};
pub(crate) use sentences::append_spell_effects;
use sentences::lower_step;
use tap::choose_permanents;
pub(crate) use tap::tap_x;
use targets::{
    graveyard_target, owned_graveyard_target, printed_set, printed_target, printed_target_zone,
    target_reads, zoned_target,
};

/// What every verb lowerer reads besides its own step.
pub(crate) struct StepCx<'a> {
    pub program: &'a mut SpellProgram,
    pub slots: &'a mut BTreeMap<String, u32>,
    /// CR 603.2: the trigger's event roles.
    pub event: EventRoles,
    /// CR 201.5, 700.7: the trigger's event object is the source itself.
    pub event_is_source: bool,
    pub spell_source: bool,
    /// CR 700.2: the current mode's first target and instruction.
    pub floor: Floor,
    /// CR 608.2c: the object performing this step ("this creature deals
    /// damage equal to its power"), which its own "its" means.
    pub subject: Option<Ref>,
    pub context: Context,
    pub source_block: u32,
    /// CR 107.3, 608.2h: the sentence's bound X ("where X is ..."), offered
    /// only to a step that reads X. Its lowerer must consume it, and every
    /// announced-X site must take `x.is_none()` (one flag covers the step).
    pub x: Option<kir::Amount>,
    /// The lowerer read [`Self::x`] for every X the step prints.
    pub x_consumed: bool,
    pub result_from: Option<usize>,
    pub captured_result: Option<u32>,
    pub captured_event_object: Option<kir::EventObjectRole>,
    /// CR 603.7c: the account slot of the creator's captured target.
    pub captured_target: Option<i64>,
    /// CR 113.6m: the ability functions from its card's graveyard or hand,
    /// so its own move "from your graveyard" or "from your hand" lowers.
    pub own_zone_source: bool,
    /// The ability's bound-variable ids.
    pub vars: &'a VarIds,
    /// CR 601.2c: the member variable a per-player target's "that player"
    /// names; such a filter reads [`Ref::PickPlayer`] instead.
    pub pick_player: Option<u32>,
    /// Lexical binding for a permanent operand chosen during this step.
    choice: Option<(u32, PlayerExpr, kir::ChoiceDomain)>,
}

impl<'a> StepCx<'a> {
    fn new(
        program: &'a mut SpellProgram,
        slots: &'a mut BTreeMap<String, u32>,
        scope: Scope,
        context: Context,
        source_block: u32,
        vars: &'a VarIds,
    ) -> Self {
        Self {
            program,
            slots,
            context,
            event: scope.event,
            event_is_source: scope.event_is_source,
            spell_source: context == Context::Spell || scope.spell_source,
            floor: scope.floor,
            subject: None,
            source_block,
            x: None,
            x_consumed: false,
            result_from: None,
            captured_result: scope.captured_result,
            captured_event_object: scope.captured_event_object,
            captured_target: scope.captured_target,
            own_zone_source: scope.own_zone_source,
            vars,
            pick_player: None,
            choice: None,
        }
    }

    fn bind_optional_target_group(
        &mut self,
        what: &ast::ObjectRef,
    ) -> Result<Option<u32>, Failure> {
        let Ok((printed, ..)) = crate::operands::object_target_occurrence(what) else {
            return Ok(None);
        };
        let reads = target_reads(self, printed, None);
        bind_optional_target_group(self.program, self.slots, what, &reads)
    }

    pub(crate) fn act(&self, verb: Verb) -> Instruction {
        Instruction::act(verb, self.source_block)
    }

    /// The first name free in the program ([`crate::compose::names`]).
    pub(crate) fn free_name(&self) -> u32 {
        use crate::compose::names::nodes;
        (self.vars.names).free(nodes(&self.program.instructions))
    }

    /// The program instruction the name `id` was given to.
    pub(crate) fn kept(&self, id: u32) -> Option<&Instruction> {
        (self.program.instructions.iter())
            .find(|Instruction::Kernel { node, .. }| node.kept() == Some(id))
    }

    /// The bound X, marking it consumed. A caller uses it for every X of
    /// its step.
    pub(crate) fn bound_x(&mut self) -> Option<kir::Amount> {
        self.x_consumed |= self.x.is_some();
        self.x.clone()
    }
}

/// CR 201.5a: the card's name inside a quoted ability names the grantor.
/// A resolving step's grant has none to read once its spell or ability has
/// resolved (CR 113.7a, 611.2c), so the name is refused there.
pub(crate) fn grantor_allowed() -> Result<(), Failure> {
    if crate::references::in_resolving_quote() {
        return Err(step("gain-abilities", "quoted:grantor"));
    }
    Ok(())
}

/// A step outside every verb module's rows: `verb:<effect>:<detail>`.
pub(crate) fn step(effect: &str, detail: &str) -> Failure {
    unsupported("effects.steps", format!("verb:{effect}:{detail}"))
}

/// CR 608.2c: a lowerer that reads only `read` rejects a step that prints
/// any other field, at that field.
pub(crate) fn reads_only(s: &ast::Effect, read: &[&str]) -> Result<(), Failure> {
    match s.first_unread_field(read) {
        Some(field) => Err(step(s.tag(), field)),
        None => Ok(()),
    }
}

/// The printed duration a row requires.
fn required<'a>(
    effect: &str,
    duration: &'a Option<Box<ast::Duration>>,
) -> Result<&'a ast::Duration, Failure> {
    duration.as_deref().ok_or_else(|| step(effect, "duration"))
}

/// An effect no verb module lowers, by its archived tag (a keyword action
/// by its action).
fn unlowered(s: &ast::Effect) -> Failure {
    let reason = match s {
        ast::Effect::Variant52(action) => action.action.as_str(),
        ast::Effect::Recruit(_) => "recruit",
        _ => "unlowered",
    };
    step(s.tag(), reason)
}
