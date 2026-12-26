//! What a condition reads at any depth, and what of that a player may not
//! know (CR 400.2, 406.3, 708.5).
use super::*;

/// One thing a condition or a number reads.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Read<'a> {
    Ask(Ask<'a>),
    Atom(&'a Atom),
    History(&'a HistoryQuery),
}

type Test<'t> = &'t mut dyn FnMut(Read<'_>) -> bool;

/// What an answer may tell that not every player knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unseen {
    /// CR 708.2, 903.3: which card a face-down object is.
    pub face_down: bool,
    /// CR 400.2: which cards a hidden zone has.
    pub hidden_cards: bool,
}

impl Unseen {
    pub fn and(self, other: Self) -> Self {
        Self {
            face_down: self.face_down || other.face_down,
            hidden_cards: self.hidden_cards || other.hidden_cards,
        }
    }
}

impl Cond {
    /// Whether `test` holds of anything this reads.
    pub(crate) fn any_read(&self, test: Test<'_>) -> bool {
        self.any_cond(&mut |cond| match cond {
            // Their parts are visited on their own.
            Self::Not { .. } | Self::All { .. } => false,
            Self::Compare { left, right, .. } => left.any_read(test) || right.any_read(test),
            Self::Exists { set } => {
                let fact = OfThings::Number;
                test(Read::Ask(Ask::Things { set, fact })) || in_set(set, test)
            }
            Self::Satisfies { filter, .. } => in_pred(filter, test),
            Self::Among { player, players } => {
                in_players(player, test) || in_players(players, test)
            }
            Self::CompletedDungeon {
                player: players, ..
            }
            | Self::Marked { players, .. } => in_players(players, test),
            Self::Past { .. }
            | Self::AsCast { .. }
            | Self::DeclaredAttackers { .. }
            | Self::CurrentPhase { .. }
            | Self::DayNight { .. }
            | Self::ChoseWord { .. } => false,
        })
    }

    /// What the answer may tell that not every player knows. An answer kept
    /// in secret is not told here: the source's own choices say who sees it.
    pub fn unseen(&self) -> Unseen {
        let mut unseen = Unseen::default();
        self.any_read(&mut |read| {
            unseen.face_down |= matches!(read, Read::Atom(Atom::CommanderOf { .. }));
            unseen.hidden_cards |= match read {
                Read::Ask(ask) => ask.shows_hidden() || of_linked_cards(ask),
                Read::Atom(Atom::SharesValue { set, .. }) => match set {
                    SetExpr::One { .. } => false,
                    SetExpr::Matching { zone, .. } => zone.hidden() || *zone == ZoneExpr::Anywhere,
                    _ => true,
                },
                Read::Atom(_) => false,
                Read::History(query) => query.event.tells_hidden_cards(),
            };
            false
        });
        unseen
    }
}

/// CR 406.3, 607.2a: a linked card may be face down; only how many there are
/// is public.
fn of_linked_cards(ask: Ask<'_>) -> bool {
    matches!(ask, Ask::Things { set, fact } if set.parts().iter().any(|part| {
        matches!(part, SetExpr::Past { filter, .. }
            if fact != OfThings::Number || !filter.is_empty())
    }))
}

impl Amount {
    /// Whether `test` holds of anything this reads.
    pub(crate) fn any_read(&self, test: Test<'_>) -> bool {
        self.any_ask(|ask| {
            test(Read::Ask(ask))
                || match ask {
                    Ask::Things { set, .. } => in_set(set, test),
                    Ask::Player { who, .. } => in_players(who, test),
                    Ask::Past { query } => in_history(query, test),
                    Ask::Thing { .. } | Ask::Held(_) => false,
                }
        })
    }
}

fn in_players(who: &PlayerExpr, test: Test<'_>) -> bool {
    match who {
        PlayerExpr::Where {
            players, condition, ..
        } => in_players(players, test) || condition.any_read(test),
        PlayerExpr::OpponentsOf { player } => in_players(player, test),
        PlayerExpr::Union { members } => members.iter().any(|who| in_players(who, test)),
        PlayerExpr::Is { .. }
        | PlayerExpr::ControllerOf { .. }
        | PlayerExpr::OwnerOf { .. }
        | PlayerExpr::EachPlayer
        | PlayerExpr::Targets { .. } => false,
    }
}

fn in_set(set: &SetExpr, test: Test<'_>) -> bool {
    match set {
        SetExpr::Matching { filter, .. }
        | SetExpr::Past { filter, .. }
        | SetExpr::DamageSources { filter } => in_pred(filter, test),
        SetExpr::Without { from, less } => {
            in_set(from, test) || less.iter().any(|set| in_set(set, test))
        }
        SetExpr::Union { parts } => parts.iter().any(|set| in_set(set, test)),
        SetExpr::One { .. }
        | SetExpr::Pool { .. }
        | SetExpr::Targets { .. }
        | SetExpr::TappedFor { .. } => false,
    }
}

fn in_pred(filter: &Pred, test: Test<'_>) -> bool {
    filter.0.iter().any(|atom| {
        test(Read::Atom(atom))
            || match atom {
                Atom::History { query, .. } => in_history(query, test),
                Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. } => value.any_read(test),
                Atom::ControlledBy { player }
                | Atom::OwnedBy { player }
                | Atom::CommanderOf { player } => in_players(player, test),
                Atom::SharesValue { set, .. } => in_set(set, test),
                Atom::From { source: of } | Atom::Attached { to: of } => in_pred(of, test),
                Atom::Targets { things, .. } => things.iter().any(|kind| in_pred(&kind.is, test)),
                Atom::AnyOf { .. } | Atom::Not { .. } => {
                    atom.parts().iter().any(|filter| in_pred(filter, test))
                }
                Atom::Type { .. }
                | Atom::AnyType { .. }
                | Atom::Subtype { .. }
                | Atom::Supertype { .. }
                | Atom::ManaCostX {}
                | Atom::Named { .. }
                | Atom::Color { .. }
                | Atom::Chosen { .. }
                | Atom::Marked { .. }
                | Atom::Tapped
                | Atom::DealtDamage
                | Atom::Untapped
                | Atom::FaceUp
                | Atom::FaceDown
                | Atom::Attacking { .. }
                | Atom::Blocking { .. }
                | Atom::Blocked { .. }
                | Atom::Unblocked
                | Atom::Token
                | Atom::Keyword { .. }
                | Atom::Parity { .. }
                | Atom::Counters { .. }
                | Atom::Modified
                | Atom::Has { .. }
                | Atom::Equipped
                | Atom::Enchanted
                | Atom::BackFaceUp
                | Atom::Layout { .. }
                | Atom::Is { .. }
                | Atom::IsNot { .. }
                | Atom::Related { .. }
                | Atom::AttachedTo { .. } => false,
            }
    })
}

fn in_history(query: &HistoryQuery, test: Test<'_>) -> bool {
    test(Read::History(query)) || query.event.filters().any(|filter| in_pred(filter, test))
}
