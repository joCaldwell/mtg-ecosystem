//! CR 608.2d: the record of a resolving choice: who chose, for whom, and
//! what. Every reader of a choice reads this record.
use std::borrow::Cow;

use mtg_contracts::kir::{Answered, PickedValue, Ref};
use serde::{Deserialize, Serialize};

use super::{Binding, Task};
use crate::engine::{ObjectId, PlayerId};

/// One question of a choice: `by` answers it, `for_` is the player it is
/// asked of or about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct Asked {
    pub by: PlayerId,
    #[serde(rename = "for")]
    pub for_: PlayerId,
}

/// One answer. `by` is empty when chance chose.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChoiceAnswer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<PlayerId>,
    #[serde(rename = "for")]
    pub for_: PlayerId,
    pub picked: Picked,
}

/// What an answer names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Picked {
    /// Distinct, at least one, in the order picked.
    Things(Vec<ObjectId>),
    /// Distinct, at least one.
    Players(Vec<PlayerId>),
    Value(PickedValue),
    /// The index of a printed option: a voted word (CR 701.38b), or an
    /// instruction (CR 608.2d).
    Option(u32),
    /// Declined, or nothing could be chosen (CR 609.3).
    Nothing,
}

impl Picked {
    pub fn things(objects: Vec<ObjectId>) -> Self {
        if objects.is_empty() {
            Self::Nothing
        } else {
            Self::Things(objects)
        }
    }

    pub fn players(players: Vec<PlayerId>) -> Self {
        if players.is_empty() {
            Self::Nothing
        } else {
            Self::Players(players)
        }
    }

    pub fn objects(&self) -> &[ObjectId] {
        match self {
            Self::Things(objects) => objects,
            _ => &[],
        }
    }

    /// Whether a saved pick is written the one way this module writes it.
    pub fn is_canonical(&self) -> bool {
        fn distinct<T: PartialEq>(items: &[T]) -> bool {
            !items.is_empty() && (1..items.len()).all(|i| !items[..i].contains(&items[i]))
        }
        match self {
            Self::Things(objects) => distinct(objects),
            Self::Players(players) => distinct(players),
            Self::Value(_) | Self::Option(_) | Self::Nothing => true,
        }
    }
}

impl Asked {
    /// A player's own question.
    pub fn own(player: PlayerId) -> Self {
        Self {
            by: player,
            for_: player,
        }
    }

    pub fn answered(self, picked: Picked) -> ChoiceAnswer {
        ChoiceAnswer {
            by: Some(self.by),
            for_: self.for_,
            picked,
        }
    }
}

impl Binding {
    /// The record of one answer.
    pub(super) fn answered(answer: ChoiceAnswer) -> Self {
        Self::Answers {
            answers: vec![answer],
            vote: None,
        }
    }
}

impl Task {
    fn answers(&self, var: u32) -> Option<&[ChoiceAnswer]> {
        match self.bindings.get(&var)? {
            Binding::Answers { answers, .. } => Some(answers),
            _ => None,
        }
    }

    /// The objects bound to `var`: a loop's member, a counted pool, or all
    /// that a choice picked, each once.
    pub(in crate::engine) fn objects(&self, var: u32) -> Option<Cow<'_, [ObjectId]>> {
        if let Binding::Objects(objects) = self.bindings.get(&var)? {
            return Some(Cow::Borrowed(objects));
        }
        let answers = self.answers(var)?;
        if !(answers.iter()).all(|a| matches!(a.picked, Picked::Things(_) | Picked::Nothing)) {
            return None;
        }
        if let [answer] = answers {
            return Some(Cow::Borrowed(answer.picked.objects()));
        }
        let mut all = Vec::new();
        for &object in answers.iter().flat_map(|answer| answer.picked.objects()) {
            if !all.contains(&object) {
                all.push(object);
            }
        }
        Some(Cow::Owned(all))
    }

    /// The players bound to `var`: a loop's member, or all that a choice
    /// picked, each once.
    pub(super) fn players(&self, var: u32) -> Option<Cow<'_, [PlayerId]>> {
        if let Binding::Players(players) = self.bindings.get(&var)? {
            return Some(Cow::Borrowed(players));
        }
        let mut all = Vec::new();
        for answer in self.answers(var)? {
            match &answer.picked {
                Picked::Players(players) => {
                    for player in players {
                        if !all.contains(player) {
                            all.push(*player);
                        }
                    }
                }
                Picked::Nothing => {}
                _ => return None,
            }
        }
        Some(Cow::Owned(all))
    }

    /// Every value the choice bound to `var` named, in the order they were.
    pub(super) fn values(&self, var: u32) -> Option<Vec<&PickedValue>> {
        (self.answers(var)?.iter())
            .map(|answer| match &answer.picked {
                Picked::Value(value) => Some(value),
                _ => None,
            })
            .collect()
    }

    /// The one value the choice bound to `var` named.
    pub(super) fn value(&self, var: u32) -> Option<&PickedValue> {
        match self.answers(var)? {
            [
                ChoiceAnswer {
                    picked: Picked::Value(value),
                    ..
                },
            ] => Some(value),
            _ => None,
        }
    }

    /// The value `of` names, when an enclosing choice gave it.
    pub(in crate::engine) fn answer(&self, of: &Ref) -> Option<&PickedValue> {
        let Ref::Answer {
            of: Answered::Var { id },
            by,
        } = of
        else {
            return None;
        };
        let Some(by) = by else {
            return self.value(*id);
        };
        let player = match self.players(by.var())?[..] {
            [player] => player,
            _ => return None,
        };
        let theirs = self.answers(*id)?.iter();
        theirs
            .filter(|answer| answer.for_ == player)
            .find_map(|answer| match &answer.picked {
                Picked::Value(value) => Some(value),
                _ => None,
            })
    }

    /// CR 701.38a: the votes cast for the word at index `word`.
    pub(super) fn votes(&self, var: u32, word: u32) -> Option<usize> {
        Some(
            self.answers(var)?
                .iter()
                .filter(|answer| answer.picked == Picked::Option(word))
                .count(),
        )
    }
}
