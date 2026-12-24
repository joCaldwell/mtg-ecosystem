//! CR 608.2h: what a resolving spell or ability knows of the numbers it reads.
use super::*;

/// Who reads the number, as a spell or ability resolves.
#[derive(Clone, Copy)]
pub(super) enum Read {
    /// An instruction of a program, with what its other steps left.
    Step,
    /// An instruction that is read apart from any other.
    Flat,
    /// CR 611.2c, 613.4: a change to power or toughness, as it begins.
    Size,
    /// CR 107.1b, 613.4b: a base power or toughness, sign kept.
    Base,
    /// CR 608.2c: an "if", with the players bound around it.
    Question(Members),
    /// CR 707.10: how many times a spell is copied.
    Copies,
    /// CR 118.3: a generic price for a player who isn't bound.
    Price,
}

#[derive(Clone, Copy)]
pub(super) struct Counting<'w, 'a, 'e> {
    pub walk: &'w Walk<'a, 'e>,
    pub read: Read,
}

impl Counting<'_, '_, '_> {
    /// CR 402.3, 119.1, 608.2h: a player bound by a choice or a quantifier.
    fn member(&self, player: &PlayerExpr) -> bool {
        let named = matches!(self.read, Read::Question(members) if members.names(player));
        named
            || matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } }
            if self.walk.bound_player(*id))
    }

    fn one(&self, player: &PlayerExpr) -> Result<(), KirError> {
        match player.names_one() {
            true => self.walk.names(player),
            false => self.closed(),
        }
    }

    /// Nothing here supplies it.
    fn closed(&self) -> Result<(), KirError> {
        unaudited(match self.read {
            Read::Step | Read::Flat | Read::Size | Read::Base => "resolution count",
            Read::Question(_) => "control amount",
            Read::Copies => "spell copy count",
            Read::Price => "resolution mana price",
        })
    }

    fn open(&self, supplied: bool) -> Result<(), KirError> {
        if supplied { Ok(()) } else { self.closed() }
    }

    /// CR 608.2h, 109.5: how many things a set has.
    fn size(&self, set: &SetExpr) -> Result<(), KirError> {
        let walk = self.walk;
        match (self.read, set) {
            (Read::Copies, _) => self.closed(),
            (Read::Step | Read::Question(_), SetExpr::Past { .. }) => Ok(()),
            // CR 402.3: a hand's size is public, its cards are not.
            (
                Read::Step,
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { of },
                    filter,
                },
            ) if filter.is_empty() && of.names_one() => walk.names(of),
            (
                Read::Question(_),
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { of },
                    filter,
                },
            ) if filter.is_empty() && (of.is_you() || self.member(of)) => Ok(()),
            (
                Read::Step,
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { of },
                    filter,
                },
            ) if of.names_one() => {
                walk.names(of)?;
                walk.reads(&ZoneExpr::Graveyards, filter)
            }
            (Read::Question(_), set) => walk.audit_control_set(set),
            (Read::Step, set) if walk.audit_control_set(set).is_ok() => Ok(()),
            (Read::Price, set) if !matches!(set, SetExpr::Matching { .. }) => self.closed(),
            (Read::Step | Read::Flat | Read::Size | Read::Base | Read::Price, set) => {
                walk.audit_verb_count(set)
            }
        }
    }

    /// CR 208.1, 202.3, 105.2, 205.2a: one number over the things of a set.
    /// Which sets show it at all is the operand's own check (`Walk::amount`).
    fn over(&self, set: &SetExpr, fact: OfThings) -> Result<(), KirError> {
        let step = matches!(self.read, Read::Step);
        let size = matches!(self.read, Read::Size | Read::Base);
        let question = matches!(self.read, Read::Question(_));
        if !step && !size && !question && !matches!(self.read, Read::Flat) {
            return self.closed();
        }
        match (set, fact) {
            // CR 404.2: every graveyard is public.
            (SetExpr::Matching { zone, .. }, OfThings::Distinct(_))
                if matches!(zone, ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. }) =>
            {
                self.open(size || question)
            }
            (
                SetExpr::Matching {
                    zone: zone @ ZoneExpr::Battlefield,
                    filter,
                },
                fact,
            ) => {
                self.open(match fact {
                    OfThings::Greatest(_) => !question,
                    OfThings::Total(stat) => {
                        stat == Stat::Power || question && stat == Stat::Toughness
                    }
                    OfThings::Distinct(what) => step && what == DistinctCharacteristic::Color,
                    OfThings::Number | OfThings::Least(_) | OfThings::Other => false,
                })?;
                self.walk.reads(zone, filter)
            }
            // CR 607.2a, 607.3: the linked exiled cards.
            (SetExpr::LinkedExile { .. }, OfThings::Total(_)) => self.open(step || question),
            (SetExpr::Revealed { .. }, OfThings::Total(_)) => self.open(step),
            (
                SetExpr::Past { .. },
                OfThings::Total(_) | OfThings::Distinct(_) | OfThings::Greatest(_),
            ) => self.open(step || size && set.kept_id().is_some()),
            // CR 105.2: of one event object everyone sees.
            (
                SetExpr::One {
                    object: Ref::EventObject { .. },
                },
                OfThings::Distinct(DistinctCharacteristic::Color),
            ) => self.open(step),
            _ => self.closed(),
        }
    }

    /// CR 113.7a, 608.2h: one thing, as it is or as it last was.
    fn of_thing(&self, object: &Ref, fact: OfThing<'_>) -> Result<(), KirError> {
        let walk = self.walk;
        let question = matches!(self.read, Read::Question(_));
        if matches!(self.read, Read::Copies | Read::Price) {
            return self.closed();
        }
        let step = matches!(self.read, Read::Step);
        match (fact, object) {
            (OfThing::Merged, _) | (OfThing::Stat(_), Ref::Source) => Ok(()),
            (OfThing::Counters(kind), object) => {
                let supplied = match object {
                    Ref::Source => true,
                    Ref::EventObject { .. }
                    | Ref::Past { of: Past::Cost, .. }
                    | Ref::BoundVar { .. } => step,
                    // CR 113.7a: a granted ability records its grantor.
                    Ref::Grantor => step && walk.env.granted,
                    Ref::Target { slot, .. } => step && walk.permanent_target(*slot)?,
                    _ => false,
                };
                self.open(supplied && kind.is_none_or(CounterKind::admitted))
            }
            // The event object's or the paid object's facts are recorded.
            (OfThing::Stat(_), Ref::EventObject { .. }) => Ok(()),
            (OfThing::Stat(_), Ref::Target { slot, .. }) => self.open(match self.read {
                Read::Size | Read::Base => walk.target_has_facts(*slot),
                _ => step || question,
            }),
            (
                OfThing::Stat(_),
                Ref::Past {
                    of: Past::Cost,
                    role: StepRole::Objects,
                    ..
                },
            ) => self.open(!question),
            (
                OfThing::Stat(_),
                Ref::Past {
                    of: Past::Kept { .. },
                    ..
                },
            ) => self.open(step || matches!(self.read, Read::Size | Read::Base)),
            (OfThing::Stat(_), Ref::BoundVar { .. }) => self.open(step),
            // CR 702.23a: creatures blocking the ability's own source.
            (OfThing::Blockers, Ref::Source) => self.open(!question),
            _ => self.closed(),
        }
    }

    fn of_player(&self, who: &PlayerExpr, fact: OfPlayer<'_>) -> Result<(), KirError> {
        let step = matches!(self.read, Read::Step);
        let question = matches!(self.read, Read::Question(_));
        if matches!(self.read, Read::Copies | Read::Price) {
            return self.closed();
        }
        match fact {
            // CR 119.1, 800.4i: "you", or a player bound around the "if".
            OfPlayer::Life if step => self.one(who),
            OfPlayer::Life => self.open(question && (who.is_you() || self.member(who))),
            // CR 122.1: one player's, or a group's added together.
            OfPlayer::Counters if question && self.member(who) => Ok(()),
            OfPlayer::Counters if step || question => self.walk.names(who),
            OfPlayer::Counters => self.closed(),
            // CR 700.5.
            OfPlayer::Devotion(colors) => self.open(
                !question && who.is_you() && !colors.is_empty() && !colors.contains(&Color::C),
            ),
            OfPlayer::CommanderColors => self.closed(),
            // CR 102.2-102.3.
            OfPlayer::Number if step => self.walk.names(who),
            OfPlayer::Number => self.open(!question && who.is_opponents_of_you()),
        }
    }

    fn held(&self, held: Held<'_>) -> Result<(), KirError> {
        let walk = self.walk;
        let own_cast = walk.env.event.is_some_and(EventPattern::casts_source);
        let size = matches!(self.read, Read::Size | Read::Base);
        self.open(match (self.read, held) {
            (Read::Price, _) | (_, Held::Share | Held::Targets) => false,
            // CR 702.56a, 107.3i: the spell's own cast.
            (Read::Copies, Held::Payments(_) | Held::Number(Ref::AnnouncedX)) => own_cast,
            (Read::Copies, _) => false,
            (_, Held::Payments(_)) => true,
            // CR 701.38b.
            (read, Held::Votes) => matches!(read, Read::Step | Read::Question(_)),
            (Read::Step, Held::Number(_)) => true,
            (Read::Question(_), Held::Number(of)) => match of {
                Ref::AnnouncedX => true,
                // CR 615.5: the scope proves that the event has one.
                Ref::EventAmount => walk.env.event.is_some(),
                // A control step's number is local to its sequence.
                Ref::Past {
                    of: Past::Kept { id },
                    role: StepRole::Amount,
                    ..
                } => (walk.producer(*id)).is_some_and(|step| step.signature.is_none()),
                // CR 705.2: 1 won or heads, else 0.
                Ref::BoundVar { id } => walk.bound_kind(*id) == Some(RefKind::Number),
                _ => false,
            },
            (Read::Flat | Read::Size | Read::Base, Held::Number(of)) => match of {
                // CR 107.3a, 602.2b: the number the activation cost paid.
                Ref::Past {
                    of: Past::Cost,
                    role: StepRole::Amount,
                    ..
                } => true,
                Ref::Past {
                    of: Past::Kept { .. },
                    role: StepRole::Amount,
                    ..
                } => size,
                Ref::AnnouncedX => matches!(self.read, Read::Base),
                _ => false,
            },
        })
    }
}

impl Knows for Counting<'_, '_, '_> {
    fn here(&self) -> FoundOn {
        FoundOn::PERMANENT
    }
    fn fixed(&self, value: &Quantity) -> Result<(), KirError> {
        match self.read {
            Read::Step if value.is_negative() => kind("negative quantity"),
            Read::Price => self.open(!value.is_negative()),
            Read::Step | Read::Base | Read::Question(_) | Read::Copies => Ok(()),
            Read::Flat | Read::Size => self.closed(),
        }
    }
    fn measures(&self, ask: Ask<'_>) -> Result<(), KirError> {
        match ask {
            Ask::Things {
                set,
                fact: OfThings::Number,
            } => self.size(set),
            Ask::Things { set, fact } => self.over(set, fact),
            Ask::Thing { object, fact } => self.of_thing(object, fact),
            Ask::Player { who, fact } => self.of_player(who, fact),
            // The operand's own check proves the query.
            Ask::Past { .. } => self.open(!matches!(self.read, Read::Price)),
            Ask::Held(held) => self.held(held),
        }
    }
    fn binding(&self, var: u32) -> Option<Self> {
        let Read::Question(members) = self.read else {
            return None;
        };
        let read = Read::Question(members.with(var)?);
        Some(Self { read, ..*self })
    }
    fn may_lack(&self, ask: Ask<'_>) -> bool {
        ask.names_missing(&|object| *object == Ref::AttachedTo)
    }
    fn states(&self, fact: Fact<'_>) -> Result<Answer, KirError> {
        let walk = self.walk;
        let known = match fact {
            Fact::Is { object, is } => return walk.is_thing(object, is),
            Fact::Among { player, players } => return walk.membership(player, players),
            Fact::Designated { players } => return walk.names(players).map(|()| Answer::Always),
            Fact::Decision { of } => {
                return Ok(match walk.decision(of)? {
                    true => Answer::Guarded,
                    false => Answer::Always,
                });
            }
            Fact::Attackers { defender } => walk.whole_declaration() && defender.filter_readable(),
            // Only an added phase is named as a beginning phase.
            Fact::Phase { phase } => phase != PhaseKind::Beginning,
            Fact::DayNight => true,
            Fact::Measure { measure } => {
                matches!(measure, crate::kir::Measure::LifeAboveStarting {})
            }
        };
        match known {
            true => Ok(Answer::Always),
            false => unaudited("condition:fact of another moment"),
        }
    }
    fn works_out(&self, math: Math<'_>) -> Result<(), KirError> {
        let one = Quantity::from(1);
        match (self.read, math) {
            (Read::Step | Read::Question(_), Math::Among(players)) => self.walk.names(players),
            (Read::Step | Read::Question(_), Math::Times(factor)) => self.open(*factor >= one),
            (Read::Price, Math::Times(factor)) => self.open(!factor.is_negative()),
            (Read::Flat | Read::Size | Read::Base, Math::Times(factor)) => self.open(*factor > one),
            (Read::Step, Math::Fraction | Math::Difference)
            | (Read::Copies | Read::Question(_), Math::Difference)
            | (Read::Base, Math::Sum(_)) => Ok(()),
            (Read::Step | Read::Question(_) | Read::Price, Math::Sum(terms)) => {
                self.open(terms >= 2)
            }
            _ => self.closed(),
        }
    }
}

impl Walk<'_, '_> {
    /// Whether `read` can work out `amount`, after the operand's own check.
    pub(super) fn counts(&self, read: Read, amount: &Amount) -> Result<(), KirError> {
        numbered(&Counting { walk: self, read }, amount)
    }

    /// Whether the step can tell which players `player` names.
    pub(super) fn names(&self, player: &PlayerExpr) -> Result<(), KirError> {
        let known = match player {
            PlayerExpr::EachPlayer => true,
            PlayerExpr::Is { who } => {
                if *who == Ref::ActivePlayer {
                    return unaudited("active_player");
                }
                true
            }
            PlayerExpr::OpponentsOf { player }
            | PlayerExpr::Where {
                players: player, ..
            } => return self.names(player),
            PlayerExpr::Union { members } => {
                return members.iter().try_for_each(|player| self.names(player));
            }
            PlayerExpr::ControllerOf { object } => match object {
                Ref::Source
                | Ref::EventObject { .. }
                | Ref::BoundVar { .. }
                | Ref::Past { of: Past::Cost, .. } => true,
                Ref::Grantor => self.env.granted,
                // CR 608.2h: the frame records a battlefield or stack target's.
                Ref::Target { slot, .. } => self.target_records_controller(*slot),
                object => self.took_controller(object),
            },
            PlayerExpr::OwnerOf { object } => match object {
                Ref::Source
                | Ref::EventObject { .. }
                | Ref::BoundVar { .. }
                | Ref::Past { of: Past::Cost, .. }
                // CR 108.3, 301.5f, 303.4m: the host's, while it is one.
                | Ref::AttachedTo => true,
                Ref::Grantor => self.env.granted,
                // A stack target has no object facts.
                Ref::Target { slot, .. } => !matches!(
                    self.target(*slot)?.route(),
                    Some(TargetRoute::Stack | TargetRoute::StackOrBattlefield)
                ),
                _ => false,
            },
        };
        match known {
            true => Ok(()),
            false => unaudited("player relation without object facts"),
        }
    }
}
