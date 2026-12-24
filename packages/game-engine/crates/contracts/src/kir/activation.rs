//! CR 602.1b, 602.5 (2026-11-06): "Activate only if [condition]" is an
//! activation instruction. A player can't begin to activate an ability whose
//! condition is false; the condition is read from the current game state as
//! the activation begins and never again for that activation. Mana abilities
//! follow the same instruction (CR 605.3a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

impl Atom {
    /// CR 400.7: whether this incarnation entered the battlefield this turn.
    pub fn entered_this_turn(entered: bool) -> Self {
        Self::History {
            query: Box::new(HistoryQuery {
                window: HistoryWindow::Turn,
                event: HistoryEvent::Move {
                    from: HistoryZone::Any,
                    to: HistoryZone::Battlefield,
                    object: Pred::default(),
                    candidate: true,
                },
                player: HistoryPlayer::Any,
                aggregate: HistoryAggregate::Exists {},
            }),
            cmp: if entered { Cmp::AtLeast } else { Cmp::Exactly },
            value: Quantity::from(i64::from(entered)),
        }
    }

    /// CR 400.7, 608.2i: that the record says so of the bound candidate.
    pub fn history(query: HistoryQuery) -> Self {
        Self::History {
            query: Box::new(query),
            cmp: Cmp::AtLeast,
            value: 1.into(),
        }
    }
}

impl Cond {
    /// CR 102.2-102.3: some player among `players`, bound as `var`, for whom
    /// `condition` holds.
    pub fn some_player(var: u32, players: PlayerExpr, condition: Self) -> Self {
        Self::is_any(PlayerExpr::Where {
            players: Box::new(players),
            var,
            condition: Box::new(condition),
        })
    }

    /// Whether `players` names anyone.
    pub fn is_any(players: PlayerExpr) -> Self {
        Self::Compare {
            left: Amount::CountPlayers { players },
            cmp: Cmp::AtLeast,
            right: Amount::fixed(1),
        }
    }

    /// CR 800.4i: whether this says that something happened this turn, which
    /// is still so of a player who left since.
    pub fn happened(&self) -> bool {
        HistoryQuery::compared(self)
            .is_some_and(|(_, cmp, value)| cmp == Cmp::AtLeast && value.is_positive())
    }

    /// CR 400.7: this incarnation of the source entered the battlefield this
    /// turn.
    pub fn source_entered() -> Self {
        Self::Satisfies {
            object: Ref::Source,
            filter: Pred(vec![Atom::entered_this_turn(true)]),
        }
    }

    /// CR 305.2: "if you played a land this turn".
    pub fn lands_played() -> Self {
        HistoryQuery::count(
            HistoryWindow::Turn,
            HistoryEvent::PlayLand {},
            HistoryPlayer::Controller,
        )
        .compare(Cmp::AtLeast, Quantity::from(1))
    }
}
