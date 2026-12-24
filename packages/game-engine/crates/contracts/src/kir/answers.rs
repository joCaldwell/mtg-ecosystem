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
    #[serde(deserialize_with = "no_operands")]
    You,
    /// The player an enclosing loop or choice bound to `id`.
    Var { id: u32 },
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
    /// CR 614.12c, 607.2m: for each word of a choice of words, the abilities
    /// that exist only while it is the permanent's answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anchors: Vec<Anchored>,
}

/// CR 614.12c: the abilities one anchor word marks, by their places in the
/// definition's lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Anchored {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggered: Vec<u32>,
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
            anchors: vec![],
        }
    }

    /// CR 614.12c: the word whose choice keeps triggered ability `index`, if
    /// an anchor word marks it.
    pub fn linked_word(&self, index: u32) -> Option<&str> {
        let at = (self.anchors.iter()).position(|anchor| anchor.triggered.contains(&index))?;
        self.domain.words()?.get(at).map(String::as_str)
    }
}

/// CR 607.2d: what each choosing ability of a card answers with, by link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Links([Option<RefKind>; Links::MOST]);

impl Links {
    /// No printed card has more choosing abilities.
    pub const MOST: usize = 4;

    /// A scan admits nothing, so it reads any link.
    pub fn any() -> Self {
        Self([Some(RefKind::Value(ValueKind::CreatureType)); Self::MOST])
    }

    pub fn of(definition: &crate::Definition) -> Self {
        let mut links = Self::default();
        for choice in definition.entry_choices() {
            if let Some(kind) = links.0.get_mut(choice.link as usize) {
                *kind = choice.domain.answer();
            }
        }
        links
    }

    pub fn kind(self, link: u32) -> Option<RefKind> {
        self.0.get(link as usize).copied().flatten()
    }

    /// Whether `of` names an answer of kind `what`.
    pub fn answers(self, of: &Ref, what: ValueKind) -> bool {
        matches!(of, Ref::Answer { of: Answered::Kept { link }, by: None }
            if self.kind(*link) == Some(RefKind::Value(what)))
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
            | Self::Division { .. }
            | Self::Instructions { .. } => None,
        }
    }
}

impl Pred {
    /// Whether a term reads the answer of an enclosing choice.
    pub fn reads_bound_answer(&self) -> bool {
        self.has(&|atom| matches!(atom, Atom::Chosen { of, .. } if of.answer_var().is_some()))
    }

    /// Whether a term reads an answer the source keeps.
    pub fn reads_kept_answer(&self) -> bool {
        self.has(&|atom| matches!(atom, Atom::Chosen { of, .. } if of.answer_link().is_some()))
    }

    /// Adds each answer its terms read, with the kind each names.
    pub fn answers_read(&self, read: &mut Vec<(Ref, ValueKind)>) {
        for atom in &self.0 {
            match atom {
                Atom::Chosen { what, of, .. } => read.push((*of, *what)),
                Atom::AnyOf { alternatives } => {
                    alternatives.iter().for_each(|pred| pred.answers_read(read));
                }
                _ => {}
            }
        }
    }

    /// CR 607.2d, 608.2c-d: the predicate with each answer `read` knows in its
    /// place, as the one term its value stands for ([`PickedValue::atom`]). A
    /// choice with no answer names no quality, so the term matches nothing.
    /// `read` gives `None` for an answer another reader supplies.
    pub fn answered<E>(
        &self,
        read: &mut impl FnMut(&Ref) -> Result<Option<Option<PickedValue>>, E>,
    ) -> Result<Self, E> {
        let mut terms = Vec::with_capacity(self.0.len());
        for atom in &self.0 {
            terms.push(match atom {
                Atom::Chosen { of, negated, .. } => match read(of)? {
                    Some(value) => (value.and_then(|value| value.atom(*negated)))
                        .unwrap_or(Atom::AnyType { kinds: vec![] }),
                    None => atom.clone(),
                },
                Atom::AnyOf { alternatives } => Atom::AnyOf {
                    alternatives: alternatives
                        .iter()
                        .map(|alternative| alternative.answered(read))
                        .collect::<Result<_, _>>()?,
                },
                atom => atom.clone(),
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
