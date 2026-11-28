//! CR 109.5, 102.2–102.3, 603.4 and 602.5. Comparisons of public
//! battlefield counts bind an individual player before counting.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComparedPlayer {
    Opponents { var: u32 },
    Event(EventPlayerRole),
}

/// The admitted fragment compares each denoted player's count against the
/// invocation controller's, with the same filter on the two sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardCountComparison {
    pub filter: Pred,
    pub player: ComparedPlayer,
}

impl BoardCountComparison {
    pub fn condition(&self, context: Context) -> Cond {
        let actor = match self.player {
            ComparedPlayer::Opponents { var } => PlayerExpr::Is {
                who: Ref::BoundVar { id: var },
            },
            ComparedPlayer::Event(role) => PlayerExpr::event(role),
        };
        let count = |player| {
            let mut filter = self.filter.clone();
            filter.0.push(Atom::ControlledBy { player });
            Amount::Count {
                set: SetExpr::battlefield(filter),
            }
        };
        let comparison = Cond::Not {
            condition: Box::new(Cond::Compare {
                left: count(actor),
                cmp: Cmp::AtMost,
                right: count(PlayerExpr::you(context)),
            }),
        };
        match self.player {
            ComparedPlayer::Opponents { var } => Cond::AnyPlayer {
                var,
                players: PlayerExpr::EachOpponent,
                condition: Box::new(comparison),
            },
            ComparedPlayer::Event(_) => comparison,
        }
    }

    pub(super) fn of(condition: &Cond, context: Context) -> Option<Self> {
        let unbound = match condition {
            Cond::AnyPlayer { condition, .. } => condition.as_ref(),
            _ => condition,
        };
        let Cond::Not { condition: nested } = unbound else {
            return None;
        };
        let Cond::Compare {
            left:
                Amount::Count {
                    set: SetExpr::Matching { filter, .. },
                },
            ..
        } = nested.as_ref()
        else {
            return None;
        };
        let [
            Atom::Type {
                kind: CardKind::Land | CardKind::Creature,
            },
            Atom::ControlledBy { player },
        ] = filter.0.as_slice()
        else {
            return None;
        };
        let player = match player {
            PlayerExpr::Is {
                who: Ref::BoundVar { id },
            } => ComparedPlayer::Opponents { var: *id },
            PlayerExpr::Is {
                who:
                    Ref::EventPlayer {
                        role:
                            role @ (EventPlayerRole::ActivePlayer
                            | EventPlayerRole::ControllerOfEventObject),
                    },
            } if context == Context::Triggered => ComparedPlayer::Event(*role),
            _ => return None,
        };
        let candidate = Self {
            filter: Pred(vec![filter.0[0].clone()]),
            player,
        };
        (candidate.condition(context) == *condition).then_some(candidate)
    }
}

impl ComparedPlayer {
    /// A comparison can name the player from an event only when its
    /// pattern proves that role is bound to an opponent.
    pub fn admits(&self, pattern: &EventPattern) -> bool {
        match (self, pattern) {
            (Self::Opponents { .. }, _) => true,
            (
                Self::Event(EventPlayerRole::ActivePlayer),
                EventPattern::StepBegins {
                    active: PlayerExpr::EachOpponent,
                    ..
                },
            ) => true,
            (
                Self::Event(EventPlayerRole::ControllerOfEventObject),
                EventPattern::Enters { object },
            ) => object.0.contains(&Atom::ControlledBy {
                player: PlayerExpr::EachOpponent,
            }),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_comparison_proves_the_bound_player_and_domain() {
        let comparison = BoardCountComparison {
            filter: Pred::creatures(),
            player: ComparedPlayer::Opponents { var: 7 },
        };
        let context = Context::Triggered;
        let expression = comparison.condition(context);
        assert_eq!(
            BoardCountComparison::of(&expression, context),
            Some(comparison)
        );
        let Cond::AnyPlayer { condition, .. } = expression else {
            unreachable!();
        };
        assert!(BoardCountComparison::of(&condition, context).is_none());
        assert!(
            BoardCountComparison::of(
                &Cond::AnyPlayer {
                    var: 8,
                    players: PlayerExpr::EachOpponent,
                    condition: condition.clone()
                },
                context
            )
            .is_none()
        );
        assert!(
            BoardCountComparison::of(
                &Cond::AnyPlayer {
                    var: 7,
                    players: PlayerExpr::EachPlayer,
                    condition
                },
                context
            )
            .is_none()
        );
    }
}
