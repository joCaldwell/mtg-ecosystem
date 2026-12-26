//! CR 107, 608.2h: what a number asks of the game. One row per leaf of an
//! [`Amount`] ([`Ask`]); the place that reads it says what it knows
//! ([`Knows::measures`]) and what arithmetic it does ([`Knows::works_out`]).
use super::*;

/// What one leaf of a number reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask<'a> {
    /// The things a set names.
    Things {
        set: &'a SetExpr,
        fact: OfThings<'a>,
    },
    /// CR 608.2h: one thing, as it is or as it last was.
    Thing { object: &'a Ref, fact: OfThing<'a> },
    Player {
        who: &'a PlayerExpr,
        fact: OfPlayer<'a>,
    },
    /// CR 608.2i: what happened.
    Past { query: &'a HistoryQuery },
    /// A number the spell, ability, event or an earlier step holds.
    Held(Held<'a>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfThings<'a> {
    Number,
    Greatest(Stat),
    Least(Stat),
    Total(Stat),
    Distinct(DistinctCharacteristic),
    Alike(SharedCharacteristic),
    /// CR 122.1: the counters on them all.
    Counters(&'a CounterPick),
    /// The greatest or least of a number no one stat gives.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfThing<'a> {
    Stat(Stat),
    Counters(&'a CounterPick),
    Blockers,
    /// CR 702.140d.
    Merged,
    /// CR 702.30a: upkeeps it has been under a player's control.
    Upkeeps(&'a PlayerExpr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfPlayer<'a> {
    Life,
    StartingLife,
    /// Or what the player has become.
    Counters,
    Devotion(&'a [Color]),
    CommanderColors,
    Party,
    /// How many players there are.
    Number,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held<'a> {
    Number(&'a Ref),
    Votes,
    Uses(UseMade),
    Share,
    Payments(&'a [CastOptionKey]),
}

/// How a number is worked out from others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Math<'a> {
    Times(&'a Quantity),
    Fraction,
    /// Of so many terms.
    Sum(usize),
    /// The greatest of so many terms.
    GreaterOf(usize),
    Difference,
    /// CR 102.2-102.3: the greatest or least for one of these players.
    Among(&'a PlayerExpr),
}

/// One [`Amount`], before its parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row<'a> {
    Fixed(&'a Quantity),
    Leaf(Ask<'a>),
    Math(Math<'a>),
}

impl Amount {
    pub fn row(&self) -> Row<'_> {
        let things = |set, fact| Row::Leaf(Ask::Things { set, fact });
        let thing = |object, fact| Row::Leaf(Ask::Thing { object, fact });
        let player = |who, fact| Row::Leaf(Ask::Player { who, fact });
        match self {
            Self::Fixed { value } => Row::Fixed(value),
            Self::Count { set } => things(set, OfThings::Number),
            Self::Total { set, stat } => things(set, OfThings::Total(*stat)),
            Self::Distinct {
                set,
                characteristic,
            } => things(set, OfThings::Distinct(*characteristic)),
            Self::MostAlike { set, sharing } => things(set, OfThings::Alike(*sharing)),
            Self::Greatest { over, .. } | Self::Least { over, .. } => match over {
                Domain::Players { players, .. } => Row::Math(Math::Among(players)),
                Domain::Objects { set } => things(
                    set,
                    match self.extremum_stat() {
                        Some((Extremum::Greatest, _, stat)) => OfThings::Greatest(stat),
                        Some((Extremum::Least, _, stat)) => OfThings::Least(stat),
                        None => OfThings::Other,
                    },
                ),
            },
            Self::StatOf { object, stat } => thing(object, OfThing::Stat(*stat)),
            Self::CountersOn { on, counter } => match on {
                SetExpr::One { object } => thing(object, OfThing::Counters(counter)),
                set => things(set, OfThings::Counters(counter)),
            },
            Self::BlockersOf { object, .. } => thing(object, OfThing::Blockers),
            Self::Mutations {} => thing(&Ref::Source, OfThing::Merged),
            Self::UpkeepsInControl { object, player } => thing(object, OfThing::Upkeeps(player)),
            Self::LifeOf { player: who } => player(who, OfPlayer::Life),
            Self::StartingLife { player: who } => player(who, OfPlayer::StartingLife),
            Self::Party { player: who } => player(who, OfPlayer::Party),
            Self::PlayerCounters { player: who, .. } | Self::PlayerMark { player: who, .. } => {
                player(who, OfPlayer::Counters)
            }
            Self::Devotion {
                player: who,
                colors,
            } => player(who, OfPlayer::Devotion(colors)),
            Self::CommanderIdentityColors { player: who } => player(who, OfPlayer::CommanderColors),
            Self::CountPlayers { players } => player(players, OfPlayer::Number),
            Self::History { query } => Row::Leaf(Ask::Past { query }),
            Self::Var { of } => Row::Leaf(Ask::Held(Held::Number(of))),
            Self::Votes { .. } => Row::Leaf(Ask::Held(Held::Votes)),
            Self::AbilityUses { made } => Row::Leaf(Ask::Held(Held::Uses(*made))),
            Self::Share { .. } => Row::Leaf(Ask::Held(Held::Share)),
            Self::CostPayments { options } => Row::Leaf(Ask::Held(Held::Payments(options))),
            Self::Times { factor, .. } => Row::Math(Math::Times(factor)),
            Self::Fraction { .. } => Row::Math(Math::Fraction),
            Self::Sum { terms } => Row::Math(Math::Sum(terms.len())),
            Self::GreaterOf { terms } => Row::Math(Math::GreaterOf(terms.len())),
            Self::Difference { .. } => Row::Math(Math::Difference),
        }
    }

    /// Whether `test` holds of everything this number reads.
    pub fn all_asks(&self, test: &mut impl FnMut(Ask<'_>) -> bool) -> bool {
        match self.row() {
            Row::Fixed(_) => true,
            Row::Leaf(ask) => test(ask),
            Row::Math(math) => {
                let among = match math {
                    Math::Among(who) => test(Ask::Player {
                        who,
                        fact: OfPlayer::Number,
                    }),
                    Math::Times(_)
                    | Math::Fraction
                    | Math::Sum(_)
                    | Math::GreaterOf(_)
                    | Math::Difference => true,
                };
                among && self.parts().all(|part| part.all_asks(test))
            }
        }
    }

    pub fn any_ask(&self, mut test: impl FnMut(Ask<'_>) -> bool) -> bool {
        !self.all_asks(&mut |ask| !test(ask))
    }

    pub fn needs(&self) -> Needs {
        let mut needs = Needs::default();
        self.all_asks(&mut |ask| {
            needs = needs.and(ask.needs());
            true
        });
        needs
    }
}

impl Ask<'_> {
    pub fn needs(self) -> Needs {
        let board = Needs {
            board: true,
            ..Needs::default()
        };
        match self {
            Self::Things { set, fact } => {
                let members = set.parts().iter().map(|part| match part {
                    SetExpr::Matching { filter, .. } => filter.needs(),
                    // What a step or a choice named may be told by anything.
                    _ => Needs::ALL,
                });
                let fact = match fact {
                    OfThings::Number | OfThings::Counters(_) => Needs::default(),
                    OfThings::Greatest(stat) | OfThings::Least(stat) | OfThings::Total(stat) => {
                        stat.needs()
                    }
                    OfThings::Distinct(what) => what.needs(),
                    OfThings::Alike(what) => what.needs(),
                    OfThings::Other => Needs::ALL,
                };
                members.fold(board.and(fact), Needs::and)
            }
            Self::Thing { fact, .. } => match fact {
                OfThing::Stat(stat) => board.and(stat.needs()),
                OfThing::Blockers => Needs {
                    combat: true,
                    ..board
                },
                OfThing::Counters(_) | OfThing::Merged | OfThing::Upkeeps(_) => board,
            },
            Self::Player { who, fact } => match (who, fact) {
                // A condition tells them apart.
                (PlayerExpr::Where { .. }, _) => Needs::ALL,
                // CR 700.5: mana costs are copiable.
                (_, OfPlayer::Devotion(_)) => Needs {
                    settled: Some(Layer::Control),
                    ..board
                },
                (_, OfPlayer::Party) => Needs {
                    settled: Some(Layer::Type),
                    ..board
                },
                (
                    _,
                    OfPlayer::Life
                    | OfPlayer::StartingLife
                    | OfPlayer::Counters
                    | OfPlayer::CommanderColors
                    | OfPlayer::Number,
                ) => board,
            },
            Self::Past { .. } | Self::Held(_) => board,
        }
    }
}

impl Ask<'_> {
    /// CR 400.2: whether it reads cards of a hidden zone beyond their number.
    pub fn shows_hidden(self) -> bool {
        match self {
            Self::Things { set, fact } => set.parts().iter().any(|part| match part {
                SetExpr::Matching { zone, filter } => {
                    *zone == ZoneExpr::Anywhere
                        || zone.hidden() && !(fact == OfThings::Number && filter.is_empty())
                }
                _ => false,
            }),
            _ => false,
        }
    }

    /// CR 608.2c: a number an earlier step settled.
    pub fn settled_result(self) -> bool {
        matches!(
            self,
            Self::Held(Held::Number(Ref::Past {
                of: Past::Step { .. },
                role: StepRole::Amount | StepRole::Excess | StepRole::ExcessToNamed,
                ..
            }))
        )
    }
}

/// CR 601.2c, 603.3d: what is known as targets are announced, before any
/// target, step result or vote exists.
pub(crate) struct Announcing<'a> {
    pub context: Context,
    /// The repeatable costs a payment count can read: a trigger's source's, or
    /// the spell's own, announced before its targets (CR 601.2b).
    pub own: &'a [CastOption],
    /// CR 603.7c: the numbers a created trigger took.
    pub taken: Option<&'a dyn Fn(&Ref) -> bool>,
}

impl Announcing<'_> {
    pub fn knows(&self, amount: &Amount) -> bool {
        numbered(self, amount).is_ok()
    }
}

impl Knows for Announcing<'_> {
    fn here(&self) -> FoundOn {
        FoundOn::PERMANENT
    }
    fn measures(&self, ask: Ask<'_>) -> Result<(), KirError> {
        let object = |object: &Ref| {
            matches!(
                object,
                Ref::Source
                    | Ref::AttachedTo
                    | Ref::Grantor
                    | Ref::Controller { .. }
                    | Ref::ActivePlayer
            )
        };
        let player = |who: &PlayerExpr| match who {
            PlayerExpr::Is { who } => object(who),
            PlayerExpr::ControllerOf { object: of } | PlayerExpr::OwnerOf { object: of } => {
                object(of)
            }
            _ => false,
        };
        let triggered = self.context == Context::Triggered;
        let known = match ask {
            Ask::Things {
                set: SetExpr::Matching { zone, .. },
                fact,
            } => {
                (match fact {
                    OfThings::Number => match zone {
                        ZoneExpr::Battlefield | ZoneExpr::Graveyards => true,
                        ZoneExpr::Graveyard { of } => of.is_you(),
                        _ => false,
                    },
                    OfThings::Counters(_)
                    | OfThings::Distinct(DistinctCharacteristic::Color)
                    | OfThings::Total(Stat::Power | Stat::Toughness) => {
                        *zone == ZoneExpr::Battlefield
                    }
                    _ => false,
                }) && announced(ask)
            }
            Ask::Things { .. } => false,
            Ask::Thing { object: of, fact } => match fact {
                OfThing::Stat(_) | OfThing::Counters(_) => object(of),
                OfThing::Merged => triggered,
                OfThing::Blockers | OfThing::Upkeeps(_) => false,
            },
            Ask::Player { who, fact } => match fact {
                OfPlayer::Life
                | OfPlayer::StartingLife
                | OfPlayer::Counters
                | OfPlayer::Party
                | OfPlayer::Devotion(_) => player(who),
                OfPlayer::Number => who.is_opponents_of_you(),
                OfPlayer::CommanderColors => false,
            },
            Ask::Past { .. } => announced(ask),
            Ask::Held(Held::Payments(options)) => {
                self.context != Context::Activated && counts_repeatable(self.own, options)
            }
            Ask::Held(Held::Number(Ref::EventAmount { .. })) => triggered,
            Ask::Held(Held::Number(of)) => self.taken.is_some_and(|taken| taken(of)),
            Ask::Held(Held::Votes | Held::Uses(_) | Held::Share) => false,
        };
        match known {
            true => Ok(()),
            false => Err(KirError::Unaudited("number of a later moment".into())),
        }
    }
    fn works_out(&self, math: Math<'_>) -> Result<(), KirError> {
        match math {
            Math::Times(_)
            | Math::Fraction
            | Math::Sum(_)
            | Math::GreaterOf(_)
            | Math::Difference => Ok(()),
            Math::Among(_) => Err(KirError::Unaudited("number of a later moment".into())),
        }
    }
}

impl Amount {
    /// CR 601.2c, 603.3d: whether this is known as targets are announced.
    pub fn known_at_announcement(&self, context: Context, own: &[CastOption]) -> bool {
        let taken = None;
        let site = Announcing {
            context,
            own,
            taken,
        };
        site.knows(self)
    }
}

/// Whether `site` can work out `amount`.
pub(crate) fn numbered(site: &impl Knows, amount: &Amount) -> Result<(), KirError> {
    match amount.row() {
        Row::Fixed(value) => site.fixed(value),
        // CR 102.2-102.3: of the players a condition tells apart, one by one.
        Row::Leaf(Ask::Player {
            who:
                PlayerExpr::Where {
                    players,
                    var,
                    condition,
                },
            fact,
        }) if let Some(member) = site.binding(*var) => {
            site.measures(Ask::Player { who: players, fact })?;
            super::condition::asked(&member, condition)
        }
        Row::Leaf(ask) => site.measures(ask),
        Row::Math(math) => {
            site.works_out(math)?;
            let member = match amount {
                Amount::Greatest { var, .. } | Amount::Least { var, .. } => site.binding(*var),
                _ => None,
            };
            let site = member.as_ref().unwrap_or(site);
            amount.parts().try_for_each(|part| numbered(site, part))
        }
    }
}
