//! Verb and block lowerers composition drives block by block.
use super::*;
use crate::compose::vars::VarIds;

mod activations;
mod procedures;
mod statics;
mod triggers;
mod verbs;
pub(crate) use activations::*;
pub(crate) use procedures::*;
pub(crate) use statics::*;
pub(crate) use triggers::*;
pub(crate) use verbs::{
    append_spell_effects, card_result, each_other_player, exile_until_cast, listed_player_group,
    look, reads_only, reveal, spell_graveyard_exile,
};
