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
pub(crate) use verbs::{
    MoveExile, ObjectChoice, StepCx, acted_operand, append_spell_effects, attach_to_result,
    card_result, cast_keyword_operands, copies_linked, exile_until_cast, gained_keyword,
    library_owner, member_placement, move_exile, move_replaced, named, object_choice,
    plain_distribution, shown_card, step_supply, tap_x, tied_operand,
};
pub(crate) use verbs::{dealt_this_way, owned_by_an_opponent, same_but_entry};
