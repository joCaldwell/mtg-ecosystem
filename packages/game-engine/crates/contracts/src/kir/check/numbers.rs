//! CR 608.2h: what a resolving spell or ability knows of the numbers it reads.
use super::*;

/// Who reads the number, as a spell or ability resolves.
#[derive(Clone, Copy)]
pub(super) enum Read {
    /// An instruction of a program, with what its other steps left.
    Step,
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
        if self.member(player) {
            return Ok(());
        }
        match player.names_one() {
            true => self.walk.names(player),
            false => self.closed(),
        }
    }

    /// Nothing here supplies it.
    fn closed(&self) -> Result<(), KirError> {
        unaudited(match self.read {
            Read::Step | Read::Size | Read::Base => "resolution count",
            Read::Question(_) => "control amount",
            Read::Copies => "spell copy count",
            Read::Price => "resolution mana price",
        })
    }

    fn sized(&self) -> bool {
        matches!(self.read, Read::Size | Read::Base)
    }

    fn open(&self, supplied: bool) -> Result<(), KirError> {
        if supplied { Ok(()) } else { self.closed() }
    }

    /// CR 608.2h, 109.5: how many things a set has.
    fn size(&self, set: &SetExpr) -> Result<(), KirError> {
        let walk = self.walk;
        if let SetExpr::Union { parts } = set {
            return parts.iter().try_for_each(|set| self.size(set));
        }
        match (self.read, set) {
            (
                Read::Step | Read::Question(_),
                SetExpr::Past {
                    of: Past::Step { .. } | Past::Cost { .. },
                    ..
                },
            ) => Ok(()),
            // CR 601.2h: what was paid no longer changes.
            (
                Read::Size,
                SetExpr::Past {
                    of: Past::Cost { .. },
                    ..
                },
            ) => Ok(()),
            // CR 701.20a: every player sees them.
            (
                Read::Size | Read::Base | Read::Price,
                SetExpr::Past {
                    of: Past::Shown { var },
                    ..
                },
            ) if walk.shown_vars.contains(var) => Ok(()),
            // CR 401.3, 402.3: a hand's or library's size is public, its
            // cards are not.
            (
                Read::Step | Read::Question(_),
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { of } | ZoneExpr::Library { of },
                    filter,
                },
            ) if filter.is_empty() && (self.member(of) || of.names_one()) => self.one(of),
            (
                Read::Step | Read::Question(_),
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { of },
                    filter,
                },
            ) if self.member(of) || of.names_one() => {
                self.one(of)?;
                walk.reads(&ZoneExpr::Graveyards, filter)
            }
            (Read::Question(_), set) => walk.audit_control_set(set),
            (Read::Step, set) if walk.audit_control_set(set).is_ok() => Ok(()),
            (Read::Price | Read::Copies, set) if !matches!(set, SetExpr::Matching { .. }) => {
                self.closed()
            }
            (Read::Step | Read::Size | Read::Base | Read::Price | Read::Copies, set) => {
                walk.audit_verb_count(set)
            }
        }
    }

    /// CR 208.1, 202.3, 105.2, 205.2a: one number over the things of a set.
    /// Which sets show it at all is the operand's own check (`Walk::amount`).
    fn over(&self, set: &SetExpr, fact: OfThings) -> Result<(), KirError> {
        if let SetExpr::Union { parts } = set {
            return parts.iter().try_for_each(|set| self.over(set, fact));
        }
        let board = matches!(
            set,
            SetExpr::Matching { .. }
                | SetExpr::Past {
                    of: Past::Shown { .. },
                    ..
                }
        );
        if matches!(self.read, Read::Price | Read::Copies) && !board {
            return self.closed();
        }
        let step = matches!(self.read, Read::Step | Read::Question(_));
        match (set, fact) {
            // CR 608.2b,h: measure only public object targets that
            // survived the single check at the start of resolution.
            (SetExpr::Targets { slots }, OfThings::Total(_)) if step => {
                self.open(slots.iter().all(|&slot| {
                    self.walk
                        .target(slot)
                        .is_ok_and(|target| target.object_zones().is_some())
                }))
            }
            // CR 404.2: every graveyard is public.
            (
                SetExpr::Matching {
                    zone:
                        zone @ (ZoneExpr::Battlefield
                        | ZoneExpr::Graveyards
                        | ZoneExpr::Graveyard { .. }
                        | ZoneExpr::Exile),
                    filter,
                },
                fact,
            ) => {
                self.open(!matches!(fact, OfThings::Number | OfThings::Other))?;
                if let ZoneExpr::Graveyard { of } = zone {
                    self.one(of)?;
                }
                self.walk.reads(zone, filter)
            }
            // CR 607.2a, 607.3: the linked exiled cards, which stay what they
            // are while an effect that measures them begins.
            (
                SetExpr::Past {
                    of: Past::Linked { .. },
                    ..
                },
                OfThings::Total(_),
            ) => self.open(step || self.sized()),
            // CR 701.20a, 701.30d: cards every player sees.
            (
                SetExpr::Past {
                    of: Past::Shown { var },
                    ..
                },
                OfThings::Total(_),
            ) => self.open(self.walk.shown_vars.contains(var)),
            (
                SetExpr::Past {
                    of: Past::Step { .. } | Past::Cost { .. },
                    ..
                },
                OfThings::Total(_)
                | OfThings::Distinct(
                    DistinctCharacteristic::CardType
                    | DistinctCharacteristic::BasicLandType
                    | DistinctCharacteristic::Color
                    | DistinctCharacteristic::Power,
                )
                | OfThings::Greatest(_),
            ) => self.open(step || self.sized() && set.kept_id().is_some()),
            // CR 105.2: of one thing whose facts are kept.
            (SetExpr::One { object }, OfThings::Distinct(DistinctCharacteristic::Color)) => {
                self.of_thing(object, OfThing::Stat(Stat::ManaValue))
            }
            _ => self.closed(),
        }
    }

    /// CR 113.7a, 608.2h: one thing, as it is or as it last was.
    fn of_thing(&self, object: &Ref, fact: OfThing<'_>) -> Result<(), KirError> {
        let walk = self.walk;
        if matches!(self.read, Read::Copies) {
            return self.closed();
        }
        let step = matches!(self.read, Read::Step | Read::Question(_));
        match (fact, object) {
            (OfThing::Merged, _) | (OfThing::Stat(_), Ref::Source | Ref::Recipient) => Ok(()),
            (OfThing::Counters(kind), object) => {
                let supplied = match object {
                    Ref::Source | Ref::Recipient => true,
                    Ref::EventObject { .. }
                    | Ref::Past {
                        of: Past::Cost { .. },
                        ..
                    }
                    | Ref::BoundVar { .. } => step,
                    // CR 113.7a: a granted ability records its grantor.
                    Ref::Grantor => step && walk.env.granted,
                    Ref::Target { slot, .. } => step && walk.permanent_target(*slot)?,
                    _ => false,
                };
                self.open(supplied && kind.is_none_or(CounterKind::valid))
            }
            // The event object's or the paid object's facts are recorded.
            (OfThing::Stat(_), Ref::EventObject { .. }) => Ok(()),
            (OfThing::Stat(_), Ref::AttachedTo) => self.open(step),
            (OfThing::Stat(_), Ref::Target { slot, .. }) => self.open(match self.read {
                Read::Size | Read::Base => walk.target_has_facts(*slot),
                _ => step,
            }),
            (
                OfThing::Stat(_),
                Ref::Past {
                    of: Past::Cost { .. },
                    role: StepRole::Objects,
                    ..
                },
            ) => Ok(()),
            (
                OfThing::Stat(_),
                Ref::Past {
                    of: Past::Step { .. },
                    ..
                },
            ) => self.open(step || self.sized()),
            (OfThing::Stat(_), Ref::BoundVar { .. }) => self.open(step),
            // CR 702.23a: creatures blocking the ability's own source.
            (OfThing::Blockers, Ref::Source) => Ok(()),
            _ => self.closed(),
        }
    }

    fn of_player(&self, who: &PlayerExpr, fact: OfPlayer<'_>) -> Result<(), KirError> {
        let step = matches!(self.read, Read::Step | Read::Question(_));
        if matches!(self.read, Read::Copies) {
            return self.closed();
        }
        match fact {
            // CR 119.1, 800.4i: "you", or a player bound around the "if".
            OfPlayer::Life | OfPlayer::StartingLife if step => self.one(who),
            OfPlayer::Life | OfPlayer::StartingLife => self.closed(),
            // CR 122.1: one player's, or a group's added together.
            OfPlayer::Counters if self.member(who) => Ok(()),
            OfPlayer::Counters
                if matches!(
                    who,
                    PlayerExpr::ControllerOf {
                        object: Ref::Recipient
                    }
                ) =>
            {
                Ok(())
            }
            OfPlayer::Counters if step => self.walk.names(who),
            OfPlayer::Counters => self.closed(),
            // CR 700.5.
            OfPlayer::Devotion(colors) => {
                self.open(who.is_you() && !colors.is_empty() && !colors.contains(&Color::C))
            }
            OfPlayer::Party if step => self.one(who),
            OfPlayer::Party => self.open(who.is_you()),
            OfPlayer::CommanderColors => self.closed(),
            // CR 102.2-102.3.
            OfPlayer::Number if step => self.walk.names(who),
            OfPlayer::Number => self.open(who.is_opponents_of_you()),
        }
    }

    fn held(&self, held: Held<'_>) -> Result<(), KirError> {
        let walk = self.walk;
        let own_cast = walk.env.event.is_some_and(EventPattern::casts_source);
        self.open(match (self.read, held) {
            (Read::Price, _) | (_, Held::Share | Held::Targets) => false,
            // CR 702.56a, 107.3i: the spell's own cast.
            (Read::Copies, Held::Payments(_) | Held::Number(Ref::AnnouncedX)) => own_cast,
            (Read::Copies, _) => false,
            (_, Held::Payments(_)) => true,
            // CR 113.7a: "this ability" is the one on the stack.
            (Read::Question(_), Held::Uses(made)) => {
                !walk.nested_trigger
                    && match made {
                        UseMade::Activated => walk.env.context == Context::Activated,
                        UseMade::Resolved => {
                            matches!(walk.env.context, Context::Activated | Context::Triggered)
                        }
                    }
            }
            (_, Held::Uses(_)) => false,
            // CR 701.38b.
            (read, Held::Votes) => matches!(read, Read::Step | Read::Question(_)),
            (Read::Step | Read::Question(_), Held::Number(_)) => true,
            (Read::Size | Read::Base, Held::Number(of)) => match of {
                // CR 603.2, 608.2h: what the event did no longer changes.
                Ref::EventAmount => matches!(self.read, Read::Size),
                // CR 107.3a, 602.2b: the number the activation cost paid.
                Ref::Past {
                    of: Past::Cost { .. },
                    role: StepRole::Amount,
                    ..
                } => true,
                Ref::Past {
                    of: Past::Step { .. },
                    role: StepRole::Amount | StepRole::Excess | StepRole::ExcessToNamed,
                    ..
                } => self.sized(),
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
            Read::Size => self.closed(),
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
            Fact::Marked { players } => return walk.names(players).map(|()| Answer::Always),
            Fact::Decision { of } => {
                return Ok(match walk.decision(of)? {
                    true => Answer::Guarded,
                    false => Answer::Always,
                });
            }
            Fact::Attackers { defender } => {
                walk.whole_declaration() && defender.filter_readable() && !defender.reads_chosen()
            }
            // Only an added phase is named as a beginning phase.
            Fact::Phase { phase } => phase != PhaseKind::Beginning,
            Fact::DayNight => true,
            Fact::Word { of } => of.answer_var().is_some(),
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
            (Read::Size | Read::Base, Math::Times(factor)) => self.open(*factor > one),
            (Read::Step | Read::Question(_), Math::Fraction | Math::Difference)
            | (Read::Copies, Math::Difference)
            | (Read::Base, Math::Sum(_)) => Ok(()),
            (Read::Step | Read::Question(_) | Read::Price, Math::Sum(terms))
            | (Read::Step | Read::Question(_), Math::GreaterOf(terms)) => self.open(terms >= 2),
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
            PlayerExpr::EachPlayer | PlayerExpr::Targets { .. } => true,
            // CR 608.2h: the frame records the controller of a permanent
            // target, and a target of either sort is one or a player.
            one if one.target_or_controller_slot().is_some() => true,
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
                | Ref::Recipient
                | Ref::EventObject { .. }
                | Ref::BoundVar { .. }
                | Ref::Past {
                    of: Past::Cost { .. },
                    ..
                } => true,
                Ref::Grantor => self.env.granted,
                // CR 608.2h: the frame records a battlefield or stack target's.
                Ref::Target { slot, .. } => self.target_records_controller(*slot),
                object => self.took_controller(object),
            },
            PlayerExpr::OwnerOf { object } => match object {
                Ref::Source
                | Ref::EventObject { .. }
                | Ref::BoundVar { .. }
                | Ref::Past { of: Past::Cost { .. }, .. }
                // CR 108.3, 301.5f, 303.4m: the host's, while it is one.
                | Ref::AttachedTo => true,
                Ref::Grantor => self.env.granted,
                // An ability on the stack has no owner to name.
                Ref::Target { slot, .. } => {
                    (self.target(*slot)?.stack()).is_none_or(|holds| !holds.abilities())
                }
                _ => false,
            },
        };
        match known {
            true => Ok(()),
            false => unaudited("player relation without object facts"),
        }
    }
}
