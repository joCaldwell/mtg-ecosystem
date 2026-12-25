//! Verb and block lowerers composition drives block by block.
use super::*;
use crate::compose::vars::VarIds;

pub(crate) mod activations;
mod chosen;
mod declarations;
mod procedures;
mod statics;
mod triggers;
mod type_changes;
mod verbs;
pub(crate) use activations::*;
pub(crate) use chosen::*;
pub(crate) use declarations::*;
pub(crate) use procedures::*;
pub(crate) use statics::*;
pub(crate) use triggers::*;
pub(crate) use verbs::same_but_entry;
pub(crate) use verbs::{
    MoveExile, ObjectChoice, StepCx, acted_operand, append_spell_effects, attach_to_result,
    card_result, named, cast_keyword_operands, casts_own_graveyard_card, creates_replacement,
    each_other_player, exile_until_cast, gained_keyword, listed_player_group, member_placement,
    move_exile, move_replaced, object_choice, plain_distribution, reveal, step_supply, tap_x,
    tied_operand, unqualified_distribution,
};
