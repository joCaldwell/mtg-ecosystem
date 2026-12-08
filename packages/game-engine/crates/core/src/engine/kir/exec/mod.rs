//! One executor module per kernel verb the interpreter performs directly.
//! Verbs that keep an established executor (targeted removal, damage,
//! tokens, player actions) are dispatched by `execute_kernel` to it.
mod attach;
mod combat;
mod continuous;
mod fight;
mod game_result;
mod install;
pub(super) mod library;
mod single_move;
mod tap;
mod transform;
