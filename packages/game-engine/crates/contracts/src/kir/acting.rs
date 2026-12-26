//! What an action asks of a thing: a rule read as creatures are declared, a
//! spell is cast, a permanent enters or a cost is paid.
use super::statics::player_is_bound;
use super::*;

/// Where a description is read at an action. Each says whether what it is
/// asked can be answered there ([`Knows`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acting {
    /// CR 509.1b, 601.2f, 609.7a, 613.11: a permanent, or a source of
    /// damage, as it is when the rule is read. Only the source is another
    /// object the rule names.
    Permanent,
    /// CR 509.1b: a creature a block is declared with, whose power or
    /// toughness may be compared with the affected creature's (bound as
    /// `Recipient`) or the source's, read at the same declaration.
    Block,
    /// CR 614.12: a permanent about to enter.
    Entrant,
    /// CR 400.6, 614.1a: an object about to move, from wherever it is.
    Mover,
    /// CR 111.3-111.4: a token about to be created, read by its recipe.
    Recipe,
    /// CR 601.2f, 601.3e: a spell as a rule reads it, proposed or on the
    /// stack, face down or not.
    Proposal,
    /// CR 601.2, 202.3e: a spell by the characteristics it was cast with.
    Spell,
    /// CR 118.3, 601.2h: a thing a cost takes, read as it is paid and again
    /// from what the payment kept of it.
    Payment { battlefield: bool },
}

impl Acting {
    /// Whether everything `is` asks can be answered here.
    pub fn reads(self, is: &Pred) -> bool {
        described(&self, is).is_ok()
    }
}

impl Knows for Acting {
    fn here(&self) -> FoundOn {
        match self {
            Self::Proposal | Self::Spell => FoundOn::SPELL,
            Self::Payment { battlefield: false } => FoundOn::CARD,
            // A mover may be a card anywhere, a token or a spell; `closed`
            // leaves what each of them has.
            Self::Mover => FoundOn::NOWHERE,
            _ => FoundOn::PERMANENT,
        }
    }
    fn player(&self, player: &PlayerExpr) -> bool {
        matches!(
            self,
            Self::Permanent | Self::Block | Self::Entrant | Self::Proposal
        ) && player_is_bound(player)
            || *self == Self::Block && player.marked().is_some()
    }
    /// How one computed number stands in the description, `closed` says.
    fn number(&self, value: &Amount) -> bool {
        *self == Self::Block
            && matches!(
                value,
                Amount::StatOf {
                    object: Ref::Recipient | Ref::Source,
                    stat: Stat::Power | Stat::Toughness,
                }
            )
    }
    fn object(&self, object: &Ref, names: Compared) -> bool {
        match (self, names) {
            (Self::Permanent | Self::Block | Self::Entrant | Self::Proposal, Compared::Other) => {
                *object == Ref::Source
            }
            (Self::Permanent | Self::Block, Compared::Related) => {
                matches!(object, Ref::Source | Ref::AttachedTo)
            }
            // CR 118.3: compared as it is paid. The record of the payment
            // doesn't compare it again.
            (Self::Payment { .. }, Compared::Other) => *object == Ref::Source,
            (Self::Payment { battlefield: true }, Compared::Related) => *object == Ref::Source,
            (Self::Payment { battlefield: true }, Compared::Same) => *object == Ref::AttachedTo,
            _ => false,
        }
    }
    // CR 201.2a, 702.78a: read as it is paid, of the source (a spell once it
    // is proposed) or of permanents.
    fn shares(&self, _: SharedCharacteristic, set: &SetExpr) -> bool {
        matches!(self, Self::Payment { .. })
            && match set {
                SetExpr::One { object } => *object == Ref::Source,
                SetExpr::Matching { zone, filter } => {
                    *zone == ZoneExpr::Battlefield
                        && described(&Plain::within(zone), filter).is_ok()
                }
                _ => false,
            }
    }
    // CR 607.2d: read from the source, which `answers_linked` proves.
    fn answer(&self, _: ValueKind, of: &Ref) -> bool {
        matches!(
            self,
            Self::Permanent
                | Self::Block
                | Self::Entrant
                | Self::Proposal
                | Self::Payment { battlefield: true }
        ) && of.answer_link().is_some()
    }
    /// CR 608.2i: "dealt damage by this creature this turn".
    fn history(&self, query: &HistoryQuery) -> Result<(), KirError> {
        match self {
            Self::Permanent => super::described::candidate_history(query),
            _ => Err(KirError::Unaudited("a history read as it acts".into())),
        }
    }
    fn closed(&self, atom: &Atom, part: bool) -> bool {
        match self {
            Self::Permanent => {
                matches!(
                    atom,
                    Atom::FaceUp | Atom::FaceDown | Atom::AttachedTo { .. } | Atom::Attached { .. }
                )
            }
            Self::Block => {
                let compared = match atom {
                    Atom::Power { value, .. } | Atom::Toughness { value, .. } => {
                        part && self.number(value)
                    }
                    Atom::ManaValue { value, .. } => self.number(value),
                    _ => false,
                };
                compared || Self::Permanent.closed(atom, part)
            }
            Self::Proposal => false,
            // CR 614.12: its own effects are not applied yet.
            Self::Entrant => !matches!(
                atom,
                Atom::Type { .. }
                    | Atom::AnyType { .. }
                    | Atom::Subtype { .. }
                    | Atom::Supertype { .. }
                    | Atom::Color { .. }
                    | Atom::Chosen { .. }
                    | Atom::Token
                    | Atom::Layout { .. }
                    | Atom::IsNot { .. }
                    | Atom::ControlledBy { .. }
            ),
            Self::Mover => !matches!(atom, Atom::Type { .. } | Atom::Token),
            Self::Recipe => !matches!(atom, Atom::Type { .. } | Atom::Subtype { .. }),
            // Read from the characteristics it is cast with.
            Self::Spell => match atom {
                Atom::ManaValue { value, .. } => value.as_fixed().is_none_or(Quantity::is_negative),
                atom => !atom.is_characteristic(),
            },
            Self::Payment { battlefield } => match atom {
                Atom::Token | Atom::Marked { .. } => !battlefield,
                // The paid record doesn't say who was attacked.
                Atom::Attacking { defender } => defender.is_some(),
                Atom::Blocking { .. } | Atom::Blocked { .. } | Atom::BackFaceUp => true,
                _ => false,
            },
        }
    }
}
