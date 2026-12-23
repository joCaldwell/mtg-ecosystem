//! The meaning dump (`coverage::meanings`): what the block account answered
//! for each word of a card that names something mentioned earlier (CR
//! 608.2c), for a reader to compare with the English. It also gives the
//! answer of one simple rule, the nearest earlier mention that fits the
//! noun, and says when more than one mention was left to choose from. Only
//! the dump turns recording on; it never changes an answer.
use serde::Serialize;

use super::probe::{Stage, with};
use crate::resolution::ResolvedRef;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Meaning {
    pub face: usize,
    pub block: Option<usize>,
    /// Where the word is in the block.
    pub path: String,
    /// "it", "that creature", "those cards", "that player".
    pub word: String,
    /// The account's answer.
    pub answer: ResolvedRef,
    /// The mention it answers with, and the instruction that mention is in.
    pub at: Option<String>,
    pub step: Option<String>,
    /// The nearest earlier mention that fits the noun and number.
    pub nearest: Option<String>,
    /// Every mention that was still a candidate when prominence or recency
    /// decided; one when nothing had to be decided.
    pub candidates: Vec<String>,
}

/// Record one answer, when the dump asks for them. `meaning` leaves the
/// place in the card to this function. A block may be read more than once.
pub(super) fn note(meaning: impl FnOnce() -> Meaning) {
    let stage = with(|probe| probe.meanings.as_ref().map(|_| probe.stage));
    let Some(Stage::Account { face, block }) = stage else {
        return;
    };
    let meaning = Meaning {
        face,
        block,
        ..meaning()
    };
    with(|probe| {
        let meanings = probe.meanings.get_or_insert_default();
        meanings.retain(|m| (m.face, m.block, &m.path) != (face, block, &meaning.path));
        meanings.push(meaning);
    });
}

/// Every answer recorded while `read` ran.
pub(crate) fn recorded<T>(read: impl FnOnce() -> T) -> (T, Vec<Meaning>) {
    with(|probe| probe.meanings = Some(vec![]));
    let result = read();
    let meanings = with(|probe| probe.meanings.take());
    (result, meanings.unwrap_or_default())
}
