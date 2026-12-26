//! CR 607.2d, 608.2c-d: what was chosen earlier, and the words that read it.
//! Every reader names one answer by [`Ref::Answer`]: of the choice around the
//! step that reads it, or of a choosing ability of its own card.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// The choice an answer was given to.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "choice", rename_all = "snake_case", deny_unknown_fields)]
pub enum Answered {
    /// CR 608.2c-d: the enclosing [`Node::Choose`] that binds `id`.
    Var { id: u32 },
    /// CR 607.2d: the last answer the card's choosing ability `link` got, kept
    /// by the permanent.
    Kept { link: u32 },
}

/// Whose answer, when a choice had several.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub enum By {
    /// The player an enclosing loop or choice bound to `id`.
    Var { id: u32 },
}

impl By {
    pub fn var(self) -> u32 {
        let Self::Var { id } = self;
        id
    }
}

impl Ref {
    /// The answer of the enclosing choice that binds `id`.
    pub fn answer(id: u32) -> Self {
        Self::Answer {
            of: Answered::Var { id },
            by: None,
        }
    }

    /// The answer the card's choosing ability `link` got last.
    pub fn linked(link: u32) -> Self {
        Self::Answer {
            of: Answered::Kept { link },
            by: None,
        }
    }

    /// The enclosing choice this reads an answer of.
    pub fn answer_var(&self) -> Option<u32> {
        match self {
            Self::Answer {
                of: Answered::Var { id },
                ..
            } => Some(*id),
            _ => None,
        }
    }

    /// The choosing ability of the card this reads an answer of.
    pub fn answer_link(&self) -> Option<u32> {
        match self {
            Self::Answer {
                of: Answered::Kept { link },
                ..
            } => Some(*link),
            _ => None,
        }
    }
}

/// CR 614.1c, 614.12: what a player chooses as a permanent enters. The
/// permanent keeps the answer, and the abilities linked to this one read it by
/// `link` (CR 607.2d). Links number the choosing abilities of a whole card,
/// both faces: what the front chose, the back may read (CR 607.1b).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryChoice {
    pub link: u32,
    pub chooser: ChoiceBy,
    pub domain: ChoiceDomain,
}

impl EntryChoice {
    /// The entering permanent's controller chooses once from `domain`.
    pub fn yours(link: u32, domain: ChoiceDomain) -> Self {
        Self {
            link,
            chooser: ChoiceBy::decision(PlayerExpr::Is {
                who: Ref::Controller {
                    role: ControllerRole::StaticController,
                },
            }),
            domain,
        }
    }
}

/// CR 607.2d: what each choosing ability of a card answers with, by link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Links {
    pub(super) affected_player: bool,
    kinds: [Option<RefKind>; Links::MOST],
    /// The secret answers, which only the ability whose cost reveals one reads.
    secret: [bool; Links::MOST],
}

impl Links {
    /// No printed card has more choosing abilities.
    pub const MOST: usize = 4;

    /// A scan admits nothing, so it reads any link.
    pub fn any() -> Self {
        Self {
            kinds: [Some(RefKind::Value(ValueKind::CreatureType)); Self::MOST],
            ..Self::default()
        }
    }

    /// Links that answer with `kinds`, in their order.
    pub fn listed(kinds: impl IntoIterator<Item = RefKind>) -> Self {
        let mut links = Self::default();
        for (slot, kind) in links.kinds.iter_mut().zip(kinds) {
            *slot = Some(kind);
        }
        links
    }

    pub fn of(definition: &crate::Definition) -> Self {
        let affected_player = definition
            .triggered
            .iter()
            .flat_map(|a| &a.program.instructions)
            .any(|crate::Instruction::Kernel { node, .. }| node.link() == Some(1));
        let mut links = Self {
            affected_player,
            ..Self::default()
        };
        for (link, by, domain) in definition.kept_choices() {
            if let Some(kind) = links.kinds.get_mut(link as usize) {
                *kind = domain.answer();
                links.secret[link as usize] = by.is_secret();
            }
        }
        links
    }

    /// The links an ability with this cost reads.
    pub fn revealed_by(mut self, cost: &super::Cost) -> Self {
        for link in cost.terms.revealed_choices() {
            if let Some(secret) = self.secret.get_mut(link as usize) {
                *secret = false;
            }
        }
        self
    }

    /// What the choosing ability `link` answers with, secret or not.
    pub fn kept(self, link: u32) -> Option<RefKind> {
        self.kinds.get(link as usize).copied().flatten()
    }

    pub fn is_secret(self, link: u32) -> bool {
        self.secret.get(link as usize) == Some(&true)
    }

    /// What an ability may read of the choosing ability `link`.
    pub fn kind(self, link: u32) -> Option<RefKind> {
        self.kept(link).filter(|_| !self.is_secret(link))
    }

    /// Whether `player` is one the card has a player choose.
    pub fn names(self, player: &PlayerExpr) -> bool {
        (player.answer_link()).is_some_and(|link| self.kind(link) == Some(RefKind::Player))
    }

    /// Whether `of` names an answer of kind `what`.
    pub fn answers(self, of: &Ref, what: ValueKind) -> bool {
        matches!(of, Ref::Answer { of: Answered::Kept { link }, by: None }
            if self.kind(*link) == Some(RefKind::Value(what)))
    }
}

impl PlayerExpr {
    /// CR 607.2d: the player the card's choosing ability `link` got last.
    pub fn chosen(link: u32) -> Self {
        Self::Is {
            who: Ref::linked(link),
        }
    }

    /// The choosing ability of the card whose answer this player is.
    pub fn answer_link(&self) -> Option<u32> {
        match self {
            Self::Is { who } => who.answer_link(),
            _ => None,
        }
    }
}

impl ChoiceDomain {
    /// The one value a player names.
    pub fn value(kind: ValueDomain) -> Self {
        Self::Value { kind }
    }

    /// CR 105.4: one color, none of `except`.
    pub fn color(except: Vec<Color>) -> Self {
        Self::value(ValueDomain::Colors {
            minimum: 1,
            maximum: 1,
            except,
        })
    }

    /// Exactly one of `players`.
    pub fn player(players: PlayerExpr) -> Self {
        Self::Players {
            players,
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
        }
    }

    pub fn words(&self) -> Option<&[String]> {
        match self {
            Self::Words { words } => Some(words),
            _ => None,
        }
    }

    /// What one answer names, for a reader of it.
    pub fn answer(&self) -> Option<RefKind> {
        match self {
            Self::Value { kind } => kind.kind().map(RefKind::Value),
            Self::Players {
                minimum, maximum, ..
            } => (minimum == maximum && *minimum == Amount::fixed(1)).then_some(RefKind::Player),
            Self::Words { .. } => Some(RefKind::Word),
            Self::Objects { .. }
            | Self::PerType { .. }
            | Self::Pile { .. }
            | Self::Division { .. }
            | Self::Instructions { .. } => None,
        }
    }
}

/// Whether `words` can be told apart as the options of one choice.
pub fn distinct_words(words: &[String]) -> bool {
    words.len() >= 2
        && (words.iter().enumerate())
            .all(|(at, word)| !word.trim().is_empty() && !words[..at].contains(word))
}

impl Atom {
    /// The answer this term reads, and the kind it names.
    pub fn answer_read(&self) -> Option<(Ref, ValueKind)> {
        match self {
            Self::Chosen { what, of, .. } => Some((*of, *what)),
            Self::Power { value, .. }
            | Self::Toughness { value, .. }
            | Self::ManaValue { value, .. } => match value {
                Amount::Var {
                    of: of @ Ref::Answer { .. },
                } => Some((*of, ValueKind::Number)),
                _ => None,
            },
            Self::Parity {
                is: Parity::Chosen { of },
                ..
            } => Some((*of, ValueKind::Parity)),
            _ => None,
        }
    }

    /// Whether it reads an answer the source keeps.
    pub fn reads_kept(&self) -> bool {
        (self.answer_read()).is_some_and(|(of, _)| of.answer_link().is_some())
    }

    /// This term once the answer it reads is `value`; `None` for a value that
    /// says nothing of an object.
    pub fn told(&self, value: &PickedValue) -> Option<Self> {
        let mut told = self.clone();
        match (&mut told, value) {
            (Self::Chosen { negated, .. }, _) => return value.atom(*negated),
            (
                Self::Power { value, .. }
                | Self::Toughness { value, .. }
                | Self::ManaValue { value, .. },
                PickedValue::Number { number },
            ) => *value = Amount::fixed(number.clone()),
            (Self::Parity { is, .. }, PickedValue::Parity { odd }) => {
                *is = if *odd { Parity::Odd } else { Parity::Even };
            }
            _ => return None,
        }
        Some(told)
    }
}

impl Pred {
    /// Whether a term reads the answer of an enclosing choice.
    pub fn reads_bound_answer(&self) -> bool {
        self.has(&|atom| (atom.answer_read()).is_some_and(|(of, _)| of.answer_var().is_some()))
    }

    pub fn reads_answer(&self) -> bool {
        self.has(&|atom| atom.answer_read().is_some())
    }

    /// Whether a term reads who is attacked as a player the source keeps.
    pub fn attacks_chosen(&self) -> bool {
        self.has(&Atom::attacks_chosen)
    }

    /// Whether a term reads an answer the source keeps.
    pub fn reads_kept_answer(&self) -> bool {
        self.has(&Atom::reads_kept)
    }

    /// The terms that read no answer: what an effect that saves the answers
    /// as it is created asks later.
    pub fn without_answers(&self) -> Self {
        self.without(&|atom| atom.answer_read().is_some())
    }

    /// The terms a thing answers alone: neither an answer nor another object
    /// is compared with it.
    pub fn of_itself(&self) -> Self {
        self.without(&|atom| atom.answer_read().is_some() || atom.compares())
    }

    fn without(&self, gone: &impl Fn(&Atom) -> bool) -> Self {
        let stays = |atom: &&Atom| match atom {
            Atom::Not { is } => !is.has(gone),
            atom => !gone(atom),
        };
        Self(
            (self.0.iter().filter(stays))
                .map(|atom| match atom {
                    Atom::AnyOf { alternatives } => Atom::AnyOf {
                        alternatives: (alternatives.iter()).map(|is| is.without(gone)).collect(),
                    },
                    atom => atom.clone(),
                })
                .collect(),
        )
    }

    /// Whether `saved` is this with a value in the place of each answer read.
    pub fn answered_as(&self, saved: &Self) -> bool {
        self.0.len() == saved.0.len()
            && (self.0.iter().zip(&saved.0)).all(|(printed, saved)| match (printed, saved) {
                (Atom::AnyOf { alternatives: a }, Atom::AnyOf { alternatives: b }) => {
                    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.answered_as(b))
                }
                _ => printed == saved || printed.answer_read().is_some(),
            })
    }

    /// Adds each answer its terms read, with the kind each names.
    pub fn answers_read(&self, read: &mut Vec<(Ref, ValueKind)>) {
        for atom in &self.0 {
            match atom {
                Atom::AnyOf { alternatives } => {
                    alternatives.iter().for_each(|pred| pred.answers_read(read));
                }
                atom => read.extend(atom.answer_read()),
            }
        }
    }

    /// CR 607.2d, 608.2c-d: the predicate with each answer `read` knows in its
    /// place, as the one term its value stands for. A
    /// choice with no answer names no quality, so the term matches nothing.
    /// `read` gives `None` for an answer another reader supplies.
    pub fn answered<E>(
        &self,
        read: &mut impl FnMut(&Ref) -> Result<Option<Option<PickedValue>>, E>,
    ) -> Result<Self, E> {
        let mut terms = Vec::with_capacity(self.0.len());
        for atom in &self.0 {
            terms.push(match atom {
                Atom::AnyOf { alternatives } => Atom::AnyOf {
                    alternatives: alternatives
                        .iter()
                        .map(|alternative| alternative.answered(read))
                        .collect::<Result<_, _>>()?,
                },
                atom => match atom.answer_read().map(|(of, _)| read(&of)).transpose()? {
                    Some(Some(value)) => (value.and_then(|value| atom.told(&value)))
                        .unwrap_or(Atom::AnyType { kinds: vec![] }),
                    _ => atom.clone(),
                },
            });
        }
        Ok(Self(terms))
    }

    /// [`Self::answered`] with the answers the source keeps.
    pub fn with_kept(&self, kept: &impl Fn(u32) -> Option<PickedValue>) -> Self {
        let read = &mut |of: &Ref| Ok::<_, std::convert::Infallible>(of.answer_link().map(kept));
        self.answered(read).unwrap_or_else(|never| match never {})
    }
}
