//! Predicates, zones and object sets (CR 608.2h).
use super::*;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Cmp {
    AtLeast,
    AtMost,
    Exactly,
}

/// Overlap of current values (CR 201.2a, 205.2a, 205.3m, 105.2c).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SharedCharacteristic {
    Name,
    CreatureType,
    Color,
    CardType,
}

/// Which ability [`Atom::Has`] asks for.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AbilityTest {
    /// CR 605.1: a mana ability, activated or triggered.
    Mana,
    /// An activated ability that isn't a mana ability.
    Nonmana,
    /// CR 107.5: an activated ability with {T} in its cost.
    TapCost,
}

/// CR 702.95, 702.99. Relationships are between incarnations.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Paired,
    Encoded,
    /// CR 607.2a: exiled with it.
    Exiled,
}
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Ends {
    Other,
    Both,
}

/// One conjunct of an object predicate. Card types, supertypes and subtypes
/// are the object's current ones (CR 205, 613.1d); colors are current colors
/// (CR 105, 613.1e); power, toughness and keywords are fully derived
/// (CR 613.4, 613.1f).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "atom", rename_all = "snake_case", deny_unknown_fields)]
pub enum Atom {
    Related {
        kind: LinkKind,
        ends: Ends,
        source: Option<Ref>,
    },
    History {
        query: Box<HistoryQuery>,
        cmp: Cmp,
        value: Quantity,
    },
    Type {
        kind: CardKind,
    },
    /// Has at least one of the listed card types.
    AnyType {
        kinds: Vec<CardKind>,
    },
    Subtype {
        subtype: String,
    },
    /// CR 205.4b.
    Supertype {
        supertype: Supertype,
    },
    /// CR 107.3, 202.1: the object's mana cost contains `{X}`, read from
    /// the printed cost, whatever X was announced.
    ManaCostX {},
    /// CR 201.2a: one of the object's names is this printed Oracle name. A
    /// name changes only in layer 1 (CR 613.1a); an object with no name
    /// (CR 708.2a) is named nothing.
    Named {
        name: String,
    },
    Color {
        color: Color,
    },
    /// CR 607.2d: read the source's linked choice in a continuous scope.
    /// CR 607.2d, 608.2c-d: has the value the answer `of` names, whose kind
    /// `what` the card prints ("of the chosen type"); `negated`: "isn't of the
    /// chosen type".
    Chosen {
        what: ValueKind,
        of: Ref,
        #[serde(default, skip_serializing_if = "super::is_false")]
        negated: bool,
    },
    /// CR 109.5: controlled by one of the denoted players.
    ControlledBy {
        player: PlayerExpr,
    },
    OwnedBy {
        player: PlayerExpr,
    },
    /// CR 903.3: designation is an attribute of the card across zones and
    /// does not depend on its current characteristics or controller.
    CommanderOf {
        player: PlayerExpr,
    },
    /// At least one member has a value in common with the candidate.
    SharesValue {
        characteristic: SharedCharacteristic,
        set: SetExpr,
    },
    /// CR 109.3, 717.2d: what the permanent has become.
    Marked {
        name: MarkName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is: Option<MarkIs>,
    },
    #[serde(deserialize_with = "no_operands")]
    Tapped,
    #[serde(deserialize_with = "no_operands")]
    Untapped,
    /// CR 110.5, 708.2: status of the permanent, independent of its copiable values.
    #[serde(deserialize_with = "no_operands")]
    FaceUp,
    #[serde(deserialize_with = "no_operands")]
    FaceDown,
    /// CR 506.4: an attacking creature; with `defender`, one attacking a
    /// player or planeswalker that passes the test (CR 506.2, 508.1b). A
    /// creature whose planeswalker was removed from combat attacks no one
    /// (CR 506.4c).
    Attacking {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        defender: Option<AttackDefenderTest>,
    },
    /// CR 509.1g: a blocking creature; with `attacker`, one that blocks the
    /// referenced creature.
    Blocking {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attacker: Option<Ref>,
    },
    /// CR 509.1h: a blocked creature; with `by`, one the referenced creature
    /// blocks.
    Blocked {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<Ref>,
    },
    /// CR 509.1h: an attacking creature with no creatures declared as
    /// blockers for it, from the declare blockers step until combat ends
    /// (CR 508.4d, 506.3d: one put onto the battlefield attacking after
    /// blockers are declared is unblocked too).
    #[serde(deserialize_with = "no_operands")]
    Unblocked,
    #[serde(deserialize_with = "no_operands")]
    Token,
    Keyword {
        keyword: KeywordAbility,
    },
    /// CR 208.4b: with `base`, the value before anything that changes it
    /// without setting it.
    Power {
        cmp: Cmp,
        value: Amount,
        #[serde(default, skip_serializing_if = "super::is_false")]
        base: bool,
    },
    Toughness {
        cmp: Cmp,
        value: Amount,
        #[serde(default, skip_serializing_if = "super::is_false")]
        base: bool,
    },
    ManaValue {
        cmp: Cmp,
        value: Amount,
    },
    /// CR 107.1: the value is odd, or even; zero is even.
    Parity {
        stat: Stat,
        is: Parity,
    },
    /// CR 122.1: compare the current count of one kind, or of all counters.
    Counters {
        counter: Option<CounterKind>,
        cmp: Cmp,
        value: Quantity,
    },
    /// CR 605.1, 602.1: it has such an ability, printed or given.
    Has {
        ability: AbilityTest,
    },
    /// CR 700.9: a permanent with a counter on it, an Equipment attached
    /// to it, or an Aura attached to it that its controller controls.
    #[serde(deserialize_with = "no_operands")]
    Modified,
    /// CR 301.5a/d: a current Equipment is attached, whoever controls it.
    #[serde(deserialize_with = "no_operands")]
    Equipped,
    /// CR 303.4b: an Aura is attached, whoever controls it.
    #[serde(deserialize_with = "no_operands")]
    Enchanted,
    /// CR 701.27h: "transformed": a double-faced permanent with its back face up.
    #[serde(deserialize_with = "no_operands")]
    BackFaceUp,
    /// CR 712, 715.2b, 716: how the card it is, or copies, is printed:
    /// "that has an Adventure", "double-faced".
    Layout {
        layout: crate::FaceLayout,
    },
    /// CR 201.5, 400.7: the referenced object itself. For a move event,
    /// a step's Objects projection denotes any one of those incarnations.
    Is {
        object: Ref,
    },
    /// "Other", "another": not the referenced object.
    IsNot {
        object: Ref,
    },
    /// CR 301.5, 303.4b: attached to the referenced permanent, read from
    /// the attachment's own record, the relation `Is { AttachedTo }` reads
    /// from the other end. "Enchanted" pairs it with `Subtype Aura`.
    AttachedTo {
        host: Ref,
    },
    /// CR 301.5, 303.4: attached to a permanent that is all of `to`.
    Attached {
        to: Pred,
    },
    /// CR 115.9b-c: a spell or ability that targets one of `things` as it is
    /// now, or, with `only`, that chose no other object or player. A target
    /// that left its zone or the game is ignored.
    Targets {
        things: Vec<TargetKind>,
        #[serde(default, skip_serializing_if = "super::is_false")]
        only: bool,
    },
    /// CR 113.7a: an ability of a source that is such an object now, or was
    /// as it last existed.
    From {
        source: Pred,
    },
    /// Satisfies at least one alternative.
    AnyOf {
        alternatives: Vec<Pred>,
    },
    /// Isn't such an object. It reads no choice and no computed number: one
    /// that is missing can't be denied ([`Self::Chosen`] has its own word).
    Not {
        is: Pred,
    },
}

/// CR 122.1: a nonnegative threshold for a supported kind or for all counters.
pub(super) fn counter_test_valid(kind: Option<&CounterKind>, value: &Quantity) -> bool {
    !value.is_negative() && kind.is_none_or(CounterKind::valid)
}

/// How a permanent stands to one other permanent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Linked(LinkKind, Ends),
    /// CR 301.5, 303.4b: attached to it.
    Attached,
    /// CR 509.1g: blocking it.
    Blocking,
    /// CR 509.1h: blocked by it.
    Blocked,
}

const COLORS: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];
impl Atom {
    pub const LEGENDARY: Self = Self::Supertype {
        supertype: Supertype::Legendary,
    };
    pub const BASIC: Self = Self::Supertype {
        supertype: Supertype::Basic,
    };

    /// CR 607.2a: "exiled with this".
    pub const fn exiled_with_source() -> Self {
        Self::Related {
            kind: LinkKind::Exiled,
            ends: Ends::Other,
            source: Some(Ref::Source),
        }
    }

    /// What this says of the object and another permanent, and which one.
    pub fn relation(&self) -> Option<(Relation, &Ref)> {
        match self {
            Self::Related {
                kind,
                ends,
                source: Some(source),
            } => Some((Relation::Linked(*kind, *ends), source)),
            Self::AttachedTo { host } => Some((Relation::Attached, host)),
            Self::Blocking {
                attacker: Some(attacker),
            } => Some((Relation::Blocking, attacker)),
            Self::Blocked { by: Some(by) } => Some((Relation::Blocked, by)),
            _ => None,
        }
    }

    /// CR 208.4b: compares base power or toughness.
    pub fn reads_base(&self) -> bool {
        matches!(
            self,
            Self::Power { base: true, .. } | Self::Toughness { base: true, .. }
        )
    }

    /// CR 608.2h: "that player controls": the player, unless it is "you".
    pub fn named_controller(&self) -> Option<&Ref> {
        match self {
            Self::ControlledBy {
                player: PlayerExpr::Is { who },
            } if !matches!(who, Ref::Controller { .. }) => Some(who),
            _ => None,
        }
    }

    /// "Isn't": the denial of one term.
    pub fn isnt(atom: Self) -> Self {
        Self::Not {
            is: Pred(vec![atom]),
        }
    }

    /// The one term this denies.
    pub fn denied(&self) -> Option<&Self> {
        match self {
            Self::Not { is } => match is.0.as_slice() {
                [atom] => Some(atom),
                _ => None,
            },
            _ => None,
        }
    }

    /// The term this asserts, or the one it denies.
    pub fn stripped(&self) -> &Self {
        self.denied().unwrap_or(self)
    }

    /// The descriptions inside this one.
    pub fn parts(&self) -> &[Pred] {
        match self {
            Self::AnyOf { alternatives } => alternatives,
            Self::Not { is } => std::slice::from_ref(is),
            _ => &[],
        }
    }

    /// CR 105.2a: exactly one of the five colors.
    pub fn monocolored() -> Self {
        Atom::AnyOf {
            alternatives: COLORS
                .map(|only| {
                    Pred(
                        COLORS
                            .map(|color| {
                                if color == only {
                                    Atom::Color { color }
                                } else {
                                    Atom::isnt(Atom::Color { color })
                                }
                            })
                            .into(),
                    )
                })
                .into(),
        }
    }
    /// CR 105.2b: at least one pair of distinct colors.
    pub fn multicolored() -> Atom {
        let alternatives = COLORS
            .iter()
            .enumerate()
            .flat_map(|(index, &first)| {
                COLORS[index + 1..].iter().map(move |&second| {
                    Pred(vec![
                        Atom::Color { color: first },
                        Atom::Color { color: second },
                    ])
                })
            })
            .collect();
        Atom::AnyOf { alternatives }
    }

    /// CR 607.2d, 508.1b: whether this asks if something attacks the player
    /// its source chose.
    pub(in crate::kir) fn attacks_chosen(&self) -> bool {
        matches!(self, Self::Attacking { defender: Some(test) } if test.reads_chosen())
    }

    /// An attacking test no object reader answers
    /// ([`AttackDefenderTest::filter_readable`]); every admission rejects it.
    pub fn unreadable_attack(&self) -> bool {
        matches!(self, Self::Attacking { defender: Some(test) } if !test.filter_readable())
    }

    /// CR 702.78a: "that shares a color with it", of the source.
    pub fn shares_source_color(&self) -> bool {
        matches!(
            self,
            Atom::SharesValue {
                characteristic: SharedCharacteristic::Color,
                set: SetExpr::One {
                    object: Ref::Source
                }
            }
        )
    }

    /// CR 702.38a: "that shares a creature type with it", of the source.
    pub fn shares_source_type(&self) -> bool {
        matches!(
            self,
            Atom::SharesValue {
                characteristic: SharedCharacteristic::CreatureType,
                set: SetExpr::One {
                    object: Ref::Source
                }
            }
        )
    }

    /// CR 607.2a: comparison with any member of this source's linked exile.
    pub fn shares_linked_name(&self) -> bool {
        matches!(
            self,
            Atom::SharesValue {
                characteristic: SharedCharacteristic::Name,
                set: SetExpr::Past { of: Past::Linked { .. }, filter, .. }
            } if filter.is_empty()
        )
    }

    /// CR 110.4a: "a permanent card" is an artifact, battle, creature,
    /// enchantment, land, or planeswalker card. Battle cards are rejected at
    /// admission (see [`crate::CardKind`]), so these five are complete. Every
    /// printed "permanent card" filter lowers through this one atom.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    pub fn permanent_card() -> Self {
        use crate::CardKind;
        Self::AnyType {
            kinds: vec![
                CardKind::Artifact,
                CardKind::Creature,
                CardKind::Enchantment,
                CardKind::Land,
                CardKind::Planeswalker,
            ],
        }
    }

    /// Evaluates the characteristic-only atoms shared by object queries,
    /// mana payment, a spell target and a cast ban: types, supertypes,
    /// subtypes, colours and their alternatives. `None` for any other atom;
    /// [`Self::is_characteristic`] names the same arms.
    pub fn matches_characteristics(&self, c: &crate::Characteristics) -> Option<bool> {
        Some(match self {
            Self::AnyOf { alternatives } if !alternatives.is_empty() => {
                alternatives.iter().try_fold(false, |any, alternative| {
                    Some(alternative.matches_characteristics(c)? || any)
                })?
            }
            Self::Not { is } => !is.matches_characteristics(c)?,
            Self::Type { kind } => c.has_type(*kind),
            Self::AnyType { kinds } => kinds.iter().any(|kind| c.has_type(*kind)),
            Self::Subtype { subtype } => c.has_subtype(subtype),
            Self::Supertype { supertype } => supertype.of(c),
            Self::ManaCostX {} => c.mana_cost_x > 0,
            Self::Color { color } => c.colors.contains(color),
            _ => return None,
        })
    }

    /// Whether [`Self::matches_characteristics`] reads this atom: the same
    /// arms, kept beside it.
    pub fn is_characteristic(&self) -> bool {
        match self {
            Self::Type { .. }
            | Self::AnyType { .. }
            | Self::Subtype { .. }
            | Self::Color { .. }
            | Self::Supertype { .. }
            | Self::ManaCostX {} => true,
            Self::AnyOf { alternatives } => {
                !alternatives.is_empty() && alternatives.iter().all(Pred::characteristics_only)
            }
            Self::Not { is } => is.characteristics_only(),
            _ => false,
        }
    }
}

/// A conjunction of atoms. The empty predicate admits every object of the
/// zone it is evaluated in.
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct Pred(pub Vec<Atom>);

impl Pred {
    /// What the filter says of an object besides whose it is
    /// ([`Atom::named_controller`]).
    pub fn without_named_controllers(&self) -> Self {
        Self(
            (self.0.iter())
                .filter(|atom| atom.named_controller().is_none())
                .cloned()
                .collect(),
        )
    }

    /// CR 111.1: whether it names no token outright.
    pub fn asks_nontoken(&self) -> bool {
        self.0.contains(&Atom::isnt(Atom::Token))
    }

    /// CR 105.2c: no color.
    pub fn colorless() -> Self {
        Self(COLORS.map(|color| Atom::isnt(Atom::Color { color })).into())
    }

    /// CR 702.16a,g: fixed characteristic qualities. A lone color has
    /// its own keyword. Even inside an alternative, X is outside this surface.
    pub fn valid_protection(qualities: &[Self]) -> bool {
        !qualities.is_empty()
            && qualities.iter().enumerate().all(|(i, q)| {
                q.fixed_quality()
                    && !matches!(q.0.as_slice(), [Atom::Color { color: Color::C }])
                    && !qualities[..i].contains(q)
            })
    }

    /// Whether it is a quality an object has or not by its characteristics
    /// alone, whatever X was.
    pub fn fixed_quality(&self) -> bool {
        fn fixed(pred: &Pred) -> bool {
            !pred.is_empty()
                && pred.0.iter().all(|atom| match atom {
                    Atom::ManaCostX {} => false,
                    Atom::AnyOf { alternatives } => alternatives.iter().all(fixed),
                    Atom::Not { is } => fixed(is),
                    _ => true,
                })
        }
        self.told_characteristics() && fixed(self)
    }

    /// CR 109.3, 406.3a: whether it asks only who owns a card and what it was
    /// exiled with, which are known of one exiled face down.
    pub fn asks_public(&self) -> bool {
        self.0
            .iter()
            .all(|atom| matches!(atom, Atom::OwnedBy { .. }) || *atom == Atom::exiled_with_source())
    }

    /// True when the predicate has no atoms and admits every object.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// [`Atom::matches_characteristics`] for every atom; `None` when one
    /// atom is not a characteristic.
    pub fn matches_characteristics(&self, c: &crate::Characteristics) -> Option<bool> {
        self.0.iter().try_fold(true, |all, atom| {
            Some(atom.matches_characteristics(c)? && all)
        })
    }

    /// The power, toughness and mana value bounds that are not fixed, at
    /// any depth.
    pub fn computed_bounds(&self) -> impl Iterator<Item = &Amount> {
        self.0
            .iter()
            .flat_map(|atom| -> Box<dyn Iterator<Item = &Amount> + '_> {
                match atom {
                    Atom::Power { value, .. }
                    | Atom::Toughness { value, .. }
                    | Atom::ManaValue { value, .. }
                        if value.as_fixed().is_none() =>
                    {
                        Box::new(std::iter::once(value))
                    }
                    Atom::AnyOf { .. } | Atom::Not { .. } => {
                        Box::new(atom.parts().iter().flat_map(Pred::computed_bounds))
                    }
                    _ => Box::new(std::iter::empty()),
                }
            })
    }

    /// CR 601.2c, 608.2b, 608.2h: the predicate with each computed bound
    /// fixed by `read`. `read` answers `None` for a bound not known yet
    /// (X before it is announced), which drops that term; an absent bound
    /// admits nothing, so the whole predicate is absent.
    pub fn measured<E>(
        &self,
        read: &mut impl FnMut(&Amount) -> Result<Option<Resolved<Quantity>>, E>,
    ) -> Result<Resolved<Pred>, E> {
        let mut atoms = Vec::with_capacity(self.0.len());
        for atom in &self.0 {
            let mut atom = atom.clone();
            match &mut atom {
                Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. }
                    // What reads the thing described is read for each one.
                    if value.as_fixed().is_none() && value.described_stat().is_none() =>
                {
                    match read(value)? {
                        Some(Resolved::Present(bound)) => *value = Amount::fixed(bound),
                        Some(Resolved::Absent(reason)) => return Ok(Resolved::Absent(reason)),
                        None => continue,
                    }
                }
                Atom::AnyOf { alternatives } => {
                    for alternative in alternatives {
                        match alternative.measured(read)? {
                            Resolved::Present(fixed) => *alternative = fixed,
                            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                        }
                    }
                }
                Atom::Not { is } => {
                    let terms = is.0.len();
                    match is.measured(read)? {
                        Resolved::Present(fixed) => *is = fixed,
                        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                    }
                    // A term not known yet can't be denied.
                    if is.0.len() < terms {
                        continue;
                    }
                }
                _ => {}
            }
            atoms.push(atom);
        }
        Ok(Resolved::Present(Pred(atoms)))
    }

    /// [`Self::matches_characteristics`], of a card or spell whose names are
    /// `names`, so that a name is read too (CR 201.2).
    pub fn matches_card(&self, names: &[&str], c: &crate::Characteristics) -> Option<bool> {
        self.0.iter().try_fold(true, |all, atom| {
            Some(
                match atom {
                    Atom::Named { name } => names.contains(&name.as_str()),
                    Atom::Not { is } => !is.matches_card(names, c)?,
                    Atom::AnyOf { alternatives } if !alternatives.is_empty() => {
                        alternatives.iter().try_fold(false, |any, alternative| {
                            Some(alternative.matches_card(names, c)? || any)
                        })?
                    }
                    atom => atom.matches_characteristics(c)?,
                } && all,
            )
        })
    }

    /// Whether it names a card by the source's choice or outright.
    pub fn reads_name(&self) -> bool {
        self.has(&|atom| {
            let what = ValueKind::CardName;
            matches!(atom, Atom::Named { .. })
                || matches!(atom, Atom::Chosen { what: read, .. } if *read == what)
        })
    }

    /// Whether [`Self::matches_card`] reads it once what it says of a chosen
    /// value is told.
    pub fn told_card(&self) -> bool {
        (self.0.iter()).all(|atom| match atom {
            Atom::Chosen { .. } | Atom::Named { .. } => true,
            Atom::Not { is } => is.told_card(),
            Atom::AnyOf { alternatives } => {
                !alternatives.is_empty() && alternatives.iter().all(Self::told_card)
            }
            atom => atom.is_characteristic(),
        })
    }

    /// Whether [`Self::matches_characteristics`] reads every atom.
    pub fn characteristics_only(&self) -> bool {
        self.0.iter().all(Atom::is_characteristic)
    }

    /// Whether it reads characteristics alone once what it says of a chosen
    /// value is told: each such value names one.
    pub fn told_characteristics(&self) -> bool {
        self.told_card() && !self.reads_name()
    }

    /// CR 109.1: the description without "other": whoever reads the rest
    /// leaves the source out.
    pub fn others(&self) -> Pred {
        let other = Atom::IsNot {
            object: Ref::Source,
        };
        Pred(
            self.0
                .iter()
                .filter(|atom| **atom != other)
                .cloned()
                .collect(),
        )
    }

    /// Whether `is` holds of an atom at any depth.
    pub fn has(&self, is: &impl Fn(&Atom) -> bool) -> bool {
        (self.0.iter()).any(|atom| match atom {
            Atom::AnyOf { .. } | Atom::Not { .. } => atom.parts().iter().any(|part| part.has(is)),
            atom => is(atom),
        })
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "zone", rename_all = "snake_case", deny_unknown_fields)]
pub enum ZoneExpr {
    /// No zone restriction. Readers must separately audit hidden-zone access (CR 400.2).
    #[serde(deserialize_with = "no_operands")]
    Anywhere,
    /// CR 110.1, 702.26b: phased-in permanents.
    #[serde(deserialize_with = "no_operands")]
    Battlefield,
    /// Every graveyard (CR 404).
    #[serde(deserialize_with = "no_operands")]
    Graveyards,
    Graveyard {
        of: PlayerExpr,
    },
    Hand {
        of: PlayerExpr,
    },
    Library {
        of: PlayerExpr,
    },
    /// CR 408.3, 903.3d: the cards in the command zone this player owns.
    Command {
        of: PlayerExpr,
    },
    #[serde(deserialize_with = "no_operands")]
    Exile,
    #[serde(deserialize_with = "no_operands")]
    Stack,
    /// CR 109.2a: every zone but the battlefield, the stack and the command
    /// zone included ("cards that aren't on the battlefield").
    #[serde(deserialize_with = "no_operands")]
    NotBattlefield,
}

impl ZoneExpr {
    /// CR 400.2: hands and libraries are hidden zones.
    pub fn hidden(&self) -> bool {
        matches!(
            self,
            Self::Hand { .. } | Self::Library { .. } | Self::NotBattlefield
        )
    }

    pub fn battlefield() -> Self {
        Self::Battlefield
    }

    pub fn is_battlefield(&self) -> bool {
        matches!(self, Self::Battlefield)
    }
}

/// A cost paid by tapping permanents whose payers an ability reads.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TapCost {
    /// CR 702.51c: each creature that convoked the spell.
    Convoke,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "set", rename_all = "snake_case", deny_unknown_fields)]
pub enum SetExpr {
    /// The single object a reference denotes.
    One { object: Ref },
    /// CR 608.2h: every object of `zone` that satisfies `filter` at the
    /// moment the verb is performed.
    Matching { zone: ZoneExpr, filter: Pred },
    /// The cards of a linked pool.
    Pool { pool: Ref },
    /// CR 115.3, 608.2b: the still-legal announced objects, acted on
    /// together. A variable occurrence's sole slot supplies every member.
    Targets { slots: Vec<u32> },
    /// CR 400.7, 702.51c: the exact permanents tapped to pay this cost of
    /// the spell, or of the spell that became this permanent.
    TappedFor { cost: TapCost },
    /// CR 608.2c, 608.2h: the objects of an earlier action that reached
    /// `reached` (any public zone without it) and match `filter`. The slot
    /// decides how they are read. A slot that acts on them takes each object
    /// the action made, or the object itself if it moved nothing, only while
    /// it is still that object there (CR 400.7j). A slot that counts or tests
    /// them takes them as it happened (CR 608.2i): none need still be there.
    Past {
        of: Past,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reached: Option<ZoneExpr>,
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        filter: Pred,
    },
    /// CR 608.2c: what `from` names but `less` does not ("the rest").
    Without {
        from: Box<SetExpr>,
        less: Vec<SetExpr>,
    },
    /// CR 609.7a: the sources of damage a player may choose from, each with
    /// `filter`'s properties (CR 609.7b): permanents, spells on the stack,
    /// objects that an object on the stack or a waiting effect or trigger
    /// refers to, and face-up objects in the command zone.
    DamageSources {
        #[serde(default, skip_serializing_if = "Pred::is_empty")]
        filter: Pred,
    },
    /// CR 608.2c, 700.1: "A and B" for an action that acting on an object
    /// twice does not repeat, read as one set: each part evaluated as the
    /// verb would read it alone, members combined once. Only parts of
    /// different shapes use it; announced parts are `Targets` and filters
    /// of one zone are `Matching` with `AnyOf`.
    Union { parts: Vec<SetExpr> },
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Stat {
    Power,
    Toughness,
    ManaValue,
}

/// "Odd", "even" or "of the chosen quality".
#[mtg_de::via_value(crate)]
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "parity", rename_all = "snake_case", deny_unknown_fields)]
pub enum Parity {
    #[serde(deserialize_with = "no_operands")]
    Odd,
    #[serde(deserialize_with = "no_operands")]
    Even,
    /// The one the answer `of` names.
    Chosen { of: Ref },
}

impl Parity {
    /// Whether `value` is so; `None` for one an answer names.
    pub fn holds(self, value: &Quantity) -> Option<bool> {
        match self {
            Self::Odd => Some(value.is_odd()),
            Self::Even => Some(!value.is_odd()),
            Self::Chosen { .. } => None,
        }
    }
}

impl Pred {
    /// CR 608.2h: a controller read from the resolving frame must remain
    /// at the top level of its own set. AnyOf tests only candidate facts.
    pub fn needs_controller_binding(&self) -> bool {
        self.0.iter().any(|atom| match atom {
            Atom::ControlledBy { player } => {
                !player.is_you()
                    && !player.is_opponents_of_you()
                    && *player != PlayerExpr::EachPlayer
            }
            Atom::Not { is } => is.needs_controller_binding(),
            _ => false,
        })
    }

    /// "Lands you control" (CR 205.2a, 109.5).
    pub fn lands_you_control(context: Context) -> Self {
        Self(vec![
            Atom::Type {
                kind: CardKind::Land,
            },
            Atom::ControlledBy {
                player: PlayerExpr::you(context),
            },
        ])
    }
    /// "Creatures" (CR 205.2a).
    pub fn creatures() -> Self {
        Self(vec![Atom::Type {
            kind: CardKind::Creature,
        }])
    }
    /// CR 308.2: a bare subtype cannot prove creature membership.
    pub fn only_creatures(&self) -> bool {
        self.creature_filter(false)
    }

    /// CR 301.7: everything the filter admits is a Vehicle.
    pub fn only_vehicles(&self) -> bool {
        (self.0.iter())
            .any(|atom| matches!(atom, Atom::Subtype { subtype } if subtype == "Vehicle"))
    }

    /// CR 301.5, 303.4: everything the filter admits can be attached.
    pub fn only_attachments(&self) -> bool {
        (self.0.iter()).any(|atom| {
            matches!(atom, Atom::Subtype { subtype } if subtype == "Equipment" || subtype == "Aura")
        })
    }

    /// CR 115.9b: "that targets this permanent".
    pub fn aims_at_source(&self) -> bool {
        let source = |kind: &TargetKind| {
            kind.is.0.contains(&Atom::Is {
                object: Ref::Source,
            })
        };
        self.0.iter().any(|atom| match atom {
            Atom::Targets { things, .. } => things.iter().any(source),
            Atom::AnyOf { alternatives } => alternatives.iter().any(Self::aims_at_source),
            _ => false,
        })
    }

    /// CR 115.9b: whether some term asks what a spell or ability targets.
    pub fn reads_targets(&self) -> bool {
        self.0.iter().any(|atom| match atom {
            Atom::Targets { .. } => true,
            Atom::AnyOf { .. } | Atom::Not { .. } => atom.parts().iter().any(Self::reads_targets),
            Atom::Attached { to } => to.reads_targets(),
            _ => false,
        })
    }

    /// CR 120.3: everything this names can be dealt damage. One conjunct
    /// proves it for the whole; a disjunction needs every alternative to
    /// prove it (CR 120.1a, 120.3h: battles are not admitted). CR 506.3:
    /// only creatures attack and block.
    pub fn damageable(&self) -> bool {
        let kind = |kind: &CardKind| matches!(kind, CardKind::Creature | CardKind::Planeswalker);
        self.0.iter().any(|atom| match atom {
            Atom::Type { kind: one } => kind(one),
            Atom::AnyType { kinds } => !kinds.is_empty() && kinds.iter().all(kind),
            Atom::Attacking { .. } | Atom::Blocking { .. } | Atom::Blocked { .. } => true,
            Atom::AnyOf { alternatives } => {
                !alternatives.is_empty() && alternatives.iter().all(Pred::damageable)
            }
            _ => false,
        })
    }

    /// CR 109.2: "Zombies you control" means creatures, as a keyword that
    /// says "this creature" reads its holder.
    pub fn names_creatures(&self) -> bool {
        self.creature_filter(true)
    }

    /// CR 109.2, 308.2: a modifier may name a creature type alone
    /// ("other Goblins") in each alternative of its scope.
    pub(super) fn creature_filter(&self, allow_subtypes: bool) -> bool {
        self.0.iter().any(|atom| match atom {
            Atom::Type { kind } => *kind == CardKind::Creature,
            Atom::Subtype { subtype } => allow_subtypes && is_creature_subtype(subtype),
            Atom::AnyOf { alternatives } => {
                !alternatives.is_empty()
                    && alternatives
                        .iter()
                        .all(|p| p.creature_filter(allow_subtypes))
            }
            _ => false,
        })
    }
    /// "Nonland permanent" (CR 110.1, 205.2a).
    pub fn nonland_permanents() -> Self {
        Self(vec![Atom::isnt(Atom::Type {
            kind: CardKind::Land,
        })])
    }
    /// True when some conjunct names the invocation's controller.
    pub fn names_you(&self) -> bool {
        self.0.iter().any(|atom| match atom {
            Atom::ControlledBy { player } | Atom::OwnedBy { player } => player.is_you(),
            Atom::AnyOf { .. } | Atom::Not { .. } => atom.parts().iter().any(Self::names_you),
            Atom::Attached { to } => to.names_you(),
            _ => false,
        })
    }
}

/// What [`SetExpr::shown_cards`] reads.
#[derive(Clone, Copy)]
pub struct ShownCards<'a> {
    pub var: u32,
    pub filter: &'a Pred,
    /// The pick among them the set leaves out.
    pub except: Option<u32>,
}

impl<'a> ShownCards<'a> {
    /// These, whatever their filter.
    pub fn any(self) -> Self {
        static ANY: Pred = Pred(vec![]);
        Self {
            filter: &ANY,
            ..self
        }
    }

    /// Every card shown under `var`.
    pub fn all_of(&self, var: u32) -> bool {
        self.var == var && self.filter.is_empty() && self.except.is_none()
    }
}

impl SetExpr {
    /// The parts of a union, or the set itself.
    pub fn parts(&self) -> &[SetExpr] {
        match self {
            Self::Union { parts } => parts,
            other => std::slice::from_ref(other),
        }
    }

    /// CR 701.26b: the lands "you" in `context` control, on the battlefield.
    pub fn lands_you_control(context: Context) -> Self {
        Self::battlefield(Pred::lands_you_control(context))
    }
    /// Every card in one player's graveyard (CR 404.1).
    pub fn graveyard_of(player: PlayerExpr) -> Self {
        Self::Matching {
            zone: ZoneExpr::Graveyard { of: player },
            filter: Pred::default(),
        }
    }
    /// Every card in every graveyard (CR 404).
    pub fn graveyards() -> Self {
        Self::Matching {
            zone: ZoneExpr::Graveyards,
            filter: Pred::default(),
        }
    }
    /// The filter of a board-wide or graveyard-wide set.
    pub fn filter(&self) -> Option<&Pred> {
        match self {
            Self::Matching { filter, .. } => Some(filter),
            _ => None,
        }
    }
    /// Everything `of` names, wherever it is.
    pub fn past(of: Past) -> Self {
        Self::Past {
            of,
            reached: None,
            filter: Pred::default(),
        }
    }

    /// CR 701.20a, 701.20e: the cards of `filter` an enclosing look, reveal
    /// or pick among them holds under `var`.
    pub fn shown(var: u32, filter: Pred) -> Self {
        Self::Past {
            of: Past::Shown { var },
            reached: None,
            filter,
        }
    }

    /// CR 608.2c: this set but for `less`, or the whole of it.
    pub fn without(self, less: impl IntoIterator<Item = SetExpr>) -> Self {
        let less: Vec<_> = less.into_iter().collect();
        match less.is_empty() {
            true => self,
            false => Self::Without {
                from: Box::new(self),
                less,
            },
        }
    }

    /// CR 607.2a: the cards exiled with the source, or all but some of them.
    pub fn reads_links(&self) -> bool {
        matches!(
            self.whole(),
            Self::Past {
                of: Past::Linked { .. },
                ..
            }
        )
    }

    /// The zone it describes the things of, and what each is: the cards
    /// exiled with the source are in exile (CR 607.2a).
    pub fn described_in(&self) -> Option<(&ZoneExpr, &Pred)> {
        match self {
            Self::Matching { zone, filter } => Some((zone, filter)),
            Self::Past {
                of: Past::Linked { link: 0 },
                reached: None,
                filter,
            } => Some((&ZoneExpr::Exile, filter)),
            _ => None,
        }
    }

    /// The set a remainder is taken from, or the set itself.
    pub fn whole(&self) -> &SetExpr {
        match self {
            Self::Without { from, .. } => from.whole(),
            set => set,
        }
    }

    /// The shown cards this names, or names all of but one pick.
    pub fn shown_cards(&self) -> Option<ShownCards<'_>> {
        let (set, except) = match self {
            Self::Without { from, less } => match less.as_slice() {
                [
                    Self::Past {
                        of: Past::Shown { var },
                        reached: None,
                        filter,
                    },
                ] if filter.is_empty() => (&**from, Some(*var)),
                _ => return None,
            },
            set => (set, None),
        };
        match set {
            Self::Past {
                of: Past::Shown { var },
                reached: None,
                filter,
            } => Some(ShownCards {
                var: *var,
                filter,
                except,
            }),
            _ => None,
        }
    }

    /// CR 607.2a: the cards of `filter` the source's linked ability exiled.
    pub fn linked(filter: Pred) -> Self {
        Self::Past {
            of: Past::Linked { link: 0 },
            reached: None,
            filter,
        }
    }

    /// CR 603.2c: the members of the event in `role`.
    pub fn event(role: EventObjectRole) -> Self {
        Self::past(Past::Event { role })
    }

    /// CR 400.7e, 603.2c: the cards the members of a grouped event became.
    pub fn event_cards(&self) -> bool {
        matches!(
            self,
            Self::Past {
                of: Past::Event {
                    role: EventObjectRole::ZoneChangeSuccessor
                },
                ..
            }
        )
    }

    /// The live objects of the saved entry `id`, wherever public they are.
    pub fn kept(id: u32) -> Self {
        Self::Past {
            of: Past::Step { id },
            reached: None,
            filter: Pred::default(),
        }
    }
    /// The entry [`Self::kept`] reads, whatever zone or filter narrows it.
    pub fn kept_id(&self) -> Option<u32> {
        match self {
            Self::Past { of, .. } => of.kept_id(),
            _ => None,
        }
    }
    /// CR 400.7: one object, only while it is in this zone.
    pub fn one_in(&self) -> Option<(&ZoneExpr, &Ref)> {
        match self {
            Self::Matching { zone, filter } => match filter.0.as_slice() {
                [Atom::Is { object }] => Some((zone, object)),
                _ => None,
            },
            _ => None,
        }
    }
    /// CR 406.3: the cards an earlier step exiled, while they stay there.
    pub fn exiled_by_step(&self) -> bool {
        matches!(
            self,
            Self::Past {
                of: Past::Step { .. },
                reached: Some(ZoneExpr::Exile),
                ..
            }
        )
    }
    pub fn target(slot: u32) -> Self {
        Self::One {
            object: Ref::target(slot),
        }
    }
    /// CR 608.2b: every legal pick of one target group.
    pub fn group(slot: u32) -> Self {
        Self::Targets { slots: vec![slot] }
    }
    pub fn source() -> Self {
        Self::One {
            object: Ref::Source,
        }
    }
    pub fn battlefield(filter: Pred) -> Self {
        Self::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        }
    }
    pub fn target_slot(&self) -> Option<u32> {
        match self {
            Self::One {
                object: Ref::Target { slot, .. },
            } => Some(*slot),
            _ => None,
        }
    }
}

/// CR 107.3a, 601.2b–c: a power, toughness or mana-value comparison
/// reads the invocation's X, including a strict inequality's offset.
/// `computed_bounds` supplies the comparisons under every alternative.
pub(crate) fn bound_reads_announced_x(value: &Amount) -> bool {
    match value {
        Amount::Sum { terms } => terms.iter().any(bound_reads_announced_x),
        Amount::Difference {
            minuend,
            subtrahend,
        } => bound_reads_announced_x(minuend) || bound_reads_announced_x(subtrahend),
        Amount::Times { of, .. } => bound_reads_announced_x(of),
        _ => value.is_announced_x(),
    }
}

impl Pred {
    /// CR 707.12. Every nonempty alternative requires a nonpermanent spell.
    pub fn requires_instant_or_sorcery(&self) -> bool {
        let spell = |kinds: &[CardKind]| {
            !kinds.is_empty()
                && kinds
                    .iter()
                    .all(|kind| matches!(kind, CardKind::Instant | CardKind::Sorcery))
        };
        self.0.iter().any(|atom| match atom {
            Atom::Type { kind } => spell(std::slice::from_ref(kind)),
            Atom::AnyType { kinds } => spell(kinds),
            Atom::AnyOf { alternatives } => {
                !alternatives.is_empty()
                    && alternatives.iter().all(Pred::requires_instant_or_sorcery)
            }
            _ => false,
        })
    }
}
