//! What a permanent or a player has become: public facts that are neither
//! abilities nor copiable values (CR 109.3, 701.15, 701.37, 707.2, 726).
//! One table says what each name holds, who has it and what ends it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::kir::{Cmp, SplitHalf};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MarkName {
    /// CR 701.37.
    Monstrous,
    /// CR 723.3a: held by a permanent with a prepare spell.
    Prepared,
    /// CR 701.54a.
    RingBearer,
    /// CR 701.15a: by each player who goaded it.
    Goaded,
    /// CR 701.43a: by each player who exerted it.
    Exerted,
    /// CR 717.2: a Class without one is level one.
    Level,
    /// CR 709.5c: an unlocked door of a Room.
    Unlocked,
    /// CR 720.3b.
    Solved,
    /// CR 702.112b.
    Renowned,
    /// CR 701.60c: with it come menace and "This creature can't block".
    Suspected,
    /// CR 702.171b.
    Saddled,
    /// CR 702.131c.
    CitysBlessing,
    /// CR 702.195b.
    EnduringStory,
    /// CR 702.179b: a player without it has no speed.
    Speed,
    /// CR 726.1.
    Monarch,
    /// CR 727.1–3.
    Initiative,
}

/// What a mark carries besides its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkForm {
    Flag,
    Number,
    Half,
    /// One for each player who gave it.
    Giver,
}

/// What ends a mark while its holder stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkEnd {
    Never,
    /// CR 701.15a, 800.4m: its giver's next turn begins.
    GiversTurn,
    /// CR 701.43a: its giver's next untap step has untapped.
    GiversUntap,
    /// CR 701.54a: another player gains control of its holder.
    ControlChange,
    /// CR 514.2, 702.171b.
    EndOfTurn,
}

/// Who else loses a mark when a holder gains it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkShare {
    /// Any number have it at once.
    Many,
    /// CR 726.3: one in the game.
    One,
    /// CR 701.54a: one for each controller.
    OnePerController,
}

/// CR 702.179e: "max speed".
pub const MAX_SPEED: u32 = 4;

impl MarkName {
    pub fn share(self) -> MarkShare {
        match self {
            Self::Monarch | Self::Initiative => MarkShare::One,
            Self::RingBearer => MarkShare::OnePerController,
            Self::Monstrous
            | Self::Prepared
            | Self::Goaded
            | Self::Exerted
            | Self::Level
            | Self::Unlocked
            | Self::Solved
            | Self::Renowned
            | Self::Suspected
            | Self::Saddled
            | Self::CitysBlessing
            | Self::EnduringStory
            | Self::Speed => MarkShare::Many,
        }
    }
    pub fn of_player(self) -> bool {
        matches!(
            self,
            Self::CitysBlessing
                | Self::EnduringStory
                | Self::Speed
                | Self::Monarch
                | Self::Initiative
        )
    }
    pub fn form(self) -> MarkForm {
        match self {
            Self::Monstrous
            | Self::Prepared
            | Self::RingBearer
            | Self::Solved
            | Self::Renowned
            | Self::Suspected
            | Self::Saddled
            | Self::CitysBlessing
            | Self::EnduringStory
            | Self::Monarch
            | Self::Initiative => MarkForm::Flag,
            Self::Goaded | Self::Exerted => MarkForm::Giver,
            Self::Level | Self::Speed => MarkForm::Number,
            Self::Unlocked => MarkForm::Half,
        }
    }
    pub fn ends(self) -> MarkEnd {
        match self {
            Self::Goaded => MarkEnd::GiversTurn,
            Self::Exerted => MarkEnd::GiversUntap,
            Self::RingBearer => MarkEnd::ControlChange,
            Self::Saddled => MarkEnd::EndOfTurn,
            Self::Monstrous
            | Self::Prepared
            | Self::Level
            | Self::Unlocked
            | Self::Solved
            | Self::Renowned
            | Self::Suspected
            | Self::CitysBlessing
            | Self::EnduringStory
            | Self::Speed
            | Self::Monarch
            | Self::Initiative => MarkEnd::Never,
        }
    }
    /// The number a holder without the mark has.
    pub fn unset(self) -> u32 {
        u32::from(self == Self::Level)
    }
}

/// CR 709.5i, 717.2d: what a reader asks of a mark besides its name.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum MarkIs {
    Number { cmp: Cmp, number: u32 },
    Half(SplitHalf),
}

impl MarkIs {
    pub fn fits(this: Option<&Self>, name: MarkName) -> bool {
        match this {
            None => name.form() != MarkForm::Number,
            Some(Self::Number { .. }) => name.form() == MarkForm::Number,
            Some(Self::Half(_)) => name.form() == MarkForm::Half,
        }
    }
}

fn holds(cmp: Cmp, has: u32, number: u32) -> bool {
    match cmp {
        Cmp::Exactly => has == number,
        Cmp::AtLeast => has >= number,
        Cmp::AtMost => has <= number,
    }
}

/// One mark of a holder; `P` names a player.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields, bound(deserialize = "P: Deserialize<'de>"))]
#[schemars(rename = "Mark")]
pub struct Mark<P> {
    pub name: MarkName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub half: Option<SplitHalf>,
    /// The player who gave it, where that decides when it ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<P>,
}

impl<P> Mark<P> {
    pub fn flag(name: MarkName) -> Self {
        Self {
            name,
            number: None,
            half: None,
            by: None,
        }
    }
    pub fn by(name: MarkName, giver: P) -> Self {
        Self {
            by: Some(giver),
            ..Self::flag(name)
        }
    }
    pub fn number(name: MarkName, number: u32) -> Self {
        Self {
            number: Some(number),
            ..Self::flag(name)
        }
    }
    pub fn unlocked(half: SplitHalf) -> Self {
        Self {
            half: Some(half),
            ..Self::flag(MarkName::Unlocked)
        }
    }
    /// Whether it carries what its name asks for, and nothing else.
    pub fn formed(&self) -> bool {
        let carried = (
            self.number.is_some(),
            self.half.is_some(),
            self.by.is_some(),
        );
        carried
            == match self.name.form() {
                MarkForm::Flag => (false, false, false),
                MarkForm::Number => (true, false, false),
                MarkForm::Half => (false, true, false),
                MarkForm::Giver => (false, false, true),
            }
            && self.number.is_none_or(|n| n > self.name.unset())
    }
    fn passes(&self, name: MarkName, is: Option<&MarkIs>) -> bool {
        self.name == name
            && match is {
                None => true,
                Some(MarkIs::Half(half)) => self.half == Some(*half),
                Some(MarkIs::Number { cmp, number }) => {
                    self.number.is_some_and(|has| holds(*cmp, has, *number))
                }
            }
    }
    /// CR 717.2a: whether gaining this mark is what `is` names.
    pub fn gained(&self, name: MarkName, is: Option<&MarkIs>) -> bool {
        self.passes(name, is)
    }
}

/// All the marks of one holder, sorted.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
#[schemars(rename = "Marks")]
pub struct Marks<P>(Vec<Mark<P>>);

impl<P> Default for Marks<P> {
    fn default() -> Self {
        Self(vec![])
    }
}

impl<P: Copy + Ord> FromIterator<Mark<P>> for Marks<P> {
    fn from_iter<I: IntoIterator<Item = Mark<P>>>(marks: I) -> Self {
        let mut all = Self::default();
        for mark in marks {
            all.give(mark);
        }
        all
    }
}

impl<P> Marks<P> {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<P: Copy + Ord> Marks<P> {
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn iter(&self) -> impl Iterator<Item = &Mark<P>> {
        self.0.iter()
    }
    pub fn has(&self, name: MarkName) -> bool {
        self.0.iter().any(|mark| mark.name == name)
    }
    /// CR 717.2d: a number nothing set is the one its rule starts from.
    pub fn number(&self, name: MarkName) -> u32 {
        (self.0.iter().find(|mark| mark.name == name))
            .and_then(|mark| mark.number)
            .unwrap_or(name.unset())
    }
    pub fn halves(&self) -> impl Iterator<Item = SplitHalf> {
        self.0.iter().filter_map(|mark| mark.half)
    }
    pub fn givers(&self, name: MarkName) -> impl Iterator<Item = P> {
        (self.0.iter().filter(move |mark| mark.name == name)).filter_map(|mark| mark.by)
    }
    pub fn passes(&self, name: MarkName, is: Option<&MarkIs>) -> bool {
        match is {
            Some(MarkIs::Number { cmp, number }) => holds(*cmp, self.number(name), *number),
            is => self.0.iter().any(|mark| mark.passes(name, is)),
        }
    }
    pub fn contains(&self, mark: &Mark<P>) -> bool {
        self.0.binary_search(mark).is_ok()
    }
    /// Give `mark`, a number in place of the one it had. Whether anything
    /// changed.
    pub fn give(&mut self, mark: Mark<P>) -> bool {
        if self.contains(&mark) {
            return false;
        }
        if mark.number.is_some() {
            self.0.retain(|had| had.name != mark.name);
        }
        let at = self.0.partition_point(|had| *had < mark);
        self.0.insert(at, mark);
        true
    }
    /// Whether it had it.
    pub fn take(&mut self, name: MarkName) -> bool {
        self.retain(|mark| mark.name != name)
    }
    /// Whether any went.
    pub fn retain(&mut self, keep: impl FnMut(&Mark<P>) -> bool) -> bool {
        let had = self.0.len();
        self.0.retain(keep);
        self.0.len() != had
    }
    /// Whether a holder in play could have exactly these.
    pub fn valid(&self, of_player: bool, seated: impl Fn(P) -> bool) -> bool {
        self.0
            .windows(2)
            .all(|two| two[0] < two[1] && (two[0].name != two[1].name || two[0].number.is_none()))
            && (self.0.iter()).all(|mark| {
                mark.formed() && mark.name.of_player() == of_player && mark.by.is_none_or(&seated)
            })
    }
}
