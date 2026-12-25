//! Verb and block lowerers composition drives block by block.
use super::*;
use crate::compose::vars::VarIds;

pub(crate) mod activations;
mod chosen;
mod declarations;
pub(crate) mod permits;
mod procedures;
mod statics;
mod triggers;
mod type_changes;
mod verbs;
pub(crate) use activations::*;
pub(crate) use chosen::*;
pub(crate) use declarations::*;
pub(crate) use permits::casts_own_graveyard_card;
pub(crate) use procedures::*;
pub(crate) use statics::*;
pub(crate) use triggers::*;
pub(crate) use verbs::same_but_entry;
pub(crate) use verbs::{
    MoveExile, ObjectChoice, StepCx, acted_operand, append_spell_effects, attach_to_result,
    card_result, cast_keyword_operands, copies_linked, creates_replacement, each_other_player,
    exile_until_cast, from_your_library, gained_keyword, listed_player_group, member_placement,
    move_exile, move_replaced, named, object_choice, plain_distribution, reveal, step_supply,
    tap_x, tied_operand, unqualified_distribution,
};
