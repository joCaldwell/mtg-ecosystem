//! CR 400.7j, 608.2c, 608.2h: what each verb takes, what it leaves for a
//! later part of the same effect to read, how much, and whether what it makes
//! outlasts it. Every verb may stand inside another instruction. One row per verb ([`Verb::row`]); the compiler,
//! the checker and core ask this table and hold no list of verbs of their own.
use super::signatures::slots::*;
use super::*;

/// What a step acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes<'a> {
    /// Each of these, all of them.
    Set(&'a SetExpr),
    /// Some of these, which a player picks as it is done.
    From(&'a SetExpr),
    /// One object, player or thing on the stack.
    One(&'a Ref),
    /// Only players, or nothing the words name.
    Nothing,
}

/// The objects a step leaves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leaves<'a> {
    Things {
        home: Home,
        /// At most one: if this set holds one at most, and the rest of the
        /// verb allows it.
        one_of: Option<&'a SetExpr>,
        one: bool,
    },
    /// CR 400.7h, 608.2g: the spells a permit cast, which are on the stack.
    Spells(&'a Permit),
    /// No object a later part could name.
    Nothing,
}

/// What a step's record can be asked for as a number. The first one is the
/// number the record holds ("that many").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Things,
    Damage,
    Excess,
    Life,
    Counters,
}

/// Who acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doer<'a> {
    /// CR 608.2c: the controller of the resolving spell or ability.
    You,
    Players(&'a PlayerExpr),
}

impl Doer<'_> {
    pub fn is_you(self) -> bool {
        match self {
            Self::You => true,
            Self::Players(player) => player.is_you(),
        }
    }
}

/// What one verb says of itself. What the loops and variables around it add
/// is [`Step`]'s.
#[derive(Clone)]
pub struct StepRow<'a> {
    pub takes: Takes<'a>,
    pub leaves: Leaves<'a>,
    pub much: &'static [Measure],
    /// CR 603.12: its record tells only that it was done, and names no number
    /// ("When you do" after a surveil or an attachment).
    pub done: bool,
    pub who: Doer<'a>,
    /// Whether its record lists the players it acted on, or who acted.
    pub lists_players: bool,
    /// CR 400.7, 608.2h: whether its objects changed zones, so its record shows
    /// each as it last was and as it became.
    pub moves: bool,
    /// The name its record goes by, for a verb that leaves one.
    pub kind: Option<EvaluatedVerb>,
    /// The checked operands, for a verb the resolving evaluator performs.
    pub evaluated: Option<(&'static VerbSignature, Evaluated<'a>)>,
    /// CR 111.1, 611.2: whether what it makes outlasts it and records the one
    /// address that made it, so no loop may repeat it.
    pub lasts: bool,
}

impl<'a> StepRow<'a> {
    /// A verb with a procedure of its own.
    fn own(who: Doer<'a>) -> Self {
        Self {
            takes: Takes::Nothing,
            leaves: Leaves::Nothing,
            much: &[],
            done: false,
            who,
            lists_players: false,
            moves: false,
            kind: None,
            evaluated: None,
            lasts: false,
        }
    }

    /// A verb the resolving evaluator performs.
    fn by(who: Doer<'a>, signature: &'static VerbSignature, operands: Evaluated<'a>) -> Self {
        Self {
            kind: Some(signature.verb),
            evaluated: Some((signature, operands)),
            ..Self::own(who)
        }
    }

    fn takes(self, what: &'a SetExpr) -> Self {
        Self {
            takes: Takes::Set(what),
            ..self
        }
    }

    fn takes_any(self, what: Option<&'a SetExpr>) -> Self {
        match what {
            Some(what) => self.takes(what),
            None => self,
        }
    }

    /// It takes `what` and leaves it at `home`.
    fn puts(self, what: &'a SetExpr, home: Home) -> Self {
        let row = self.takes(what);
        row.leaves(home, Some(what), true)
    }

    fn leaves(self, home: Home, one_of: Option<&'a SetExpr>, one: bool) -> Self {
        Self {
            leaves: Leaves::Things { home, one_of, one },
            ..self
        }
    }

    fn much(self, much: &'static [Measure]) -> Self {
        Self { much, ..self }
    }

    fn done(self) -> Self {
        Self { done: true, ..self }
    }

    fn lists(self) -> Self {
        Self {
            lists_players: true,
            ..self
        }
    }

    fn moves(self) -> Self {
        Self {
            moves: true,
            ..self
        }
    }

    fn named(self, kind: EvaluatedVerb) -> Self {
        Self {
            kind: Some(kind),
            ..self
        }
    }

    fn lasting(self) -> Self {
        Self {
            lasts: true,
            ..self
        }
    }

    /// CR 614.9: the one recipient named before damage can be redirected.
    pub fn named_recipient(&self) -> Option<&'a Ref> {
        if !self.much.contains(&Measure::Excess) {
            return None;
        }
        match self.takes {
            Takes::One(who) | Takes::Set(SetExpr::One { object: who }) => Some(who),
            _ => None,
        }
    }

    /// Whether its record answers for `role`.
    pub fn tells(&self, role: StepRole) -> bool {
        match role {
            StepRole::Amount => !self.much.is_empty(),
            StepRole::Excess => self.much.contains(&Measure::Excess),
            StepRole::ExcessToNamed => self.named_recipient().is_some(),
            StepRole::Objects => self.leaves != Leaves::Nothing,
            StepRole::Player => self.lists_players,
        }
    }

    /// The set it acts on whole.
    pub fn on(&self) -> Option<&'a SetExpr> {
        match self.takes {
            Takes::Set(what) => Some(what),
            _ => None,
        }
    }

    /// CR 400.7, 608.2c: the zone where the one object it was told to move is
    /// found after it. One a player picked is known only by what the move did.
    pub fn arrival(&self) -> Option<&ZoneExpr> {
        match (&self.takes, &self.leaves) {
            (
                Takes::Set(SetExpr::One { object }),
                Leaves::Things {
                    home: Home::Reached(zone),
                    ..
                },
            ) if self.moves && !matches!(object, Ref::BoundVar { .. }) => Some(zone),
            _ => None,
        }
    }

    /// CR 608.2h: the inspected cards it takes, which stay unknown in a
    /// hidden zone unless they were shown.
    pub(crate) fn viewed_pool(&self) -> Option<u32> {
        self.on()?.shown_cards().map(|shown| shown.var)
    }

    /// CR 400.7j, 608.2h: the objects it leaves, where `around` tells which
    /// sets hold one at most.
    fn left(&self, around: Singles<'_>) -> Option<Supply> {
        let one = |set: &SetExpr| holds_one(set, around);
        match &self.leaves {
            Leaves::Things {
                home,
                one_of,
                one: single,
            } => Some(Supply {
                one: *single && one_of.is_none_or(one),
                home: home.clone(),
            }),
            Leaves::Spells(permit) => Some(Supply {
                one: permit.plays_one(),
                home: if !permit.plays_one() && !one(&permit.cards) {
                    Home::Hidden
                } else {
                    Home::Reached(ZoneExpr::Stack)
                },
            }),
            Leaves::Nothing => None,
        }
    }
}

fn is_one(amount: &Amount) -> bool {
    amount.as_fixed() == Some(&Quantity::from(1))
}

impl Verb {
    /// CR 608.2f, 700.1: only a whole-set operand can be replaced by
    /// the union of identical actions. Hits and recipes retain multiplicity.
    pub fn joint_set(&mut self) -> Option<&mut SetExpr> {
        self.row().on()?;
        match self {
            Self::Destroy { what, .. }
            | Self::Move { what, .. }
            | Self::Tap { what }
            | Self::Untap { what }
            | Self::PhaseOut { what } => Some(what),
            Self::Continuous(effect)
                if effect.changes.iter().all(|change| {
                    matches!(change, Change::PowerToughness { .. }) || change.grants_unquoted()
                }) =>
            {
                Some(&mut effect.hold.what)
            }
            _ => None,
        }
    }

    /// What this verb takes, leaves and counts. A new verb states its row
    /// here; there is no default.
    pub fn row(&self) -> StepRow<'_> {
        use Doer::{Players, You};
        type Row<'a> = StepRow<'a>;
        const THINGS: &[Measure] = &[Measure::Things];
        const LIFE: &[Measure] = &[Measure::Life];
        const COUNTED: &[Measure] = &[Measure::Counters];
        match self {
            Self::Draw { player, amount } => Row::by(
                Players(player),
                &DRAW,
                Evaluated::PlayerAmount { player, amount },
            )
            .leaves(Home::Hidden, None, !player.is_group() && is_one(amount))
            .much(THINGS)
            .lists(),
            Self::GainLife { player, amount } => Row::by(
                Players(player),
                &GAIN,
                Evaluated::PlayerAmount { player, amount },
            )
            .much(LIFE)
            .lists(),
            Self::LoseLife { player, amount } => Row::by(
                Players(player),
                &LOSS,
                Evaluated::PlayerAmount { player, amount },
            )
            .much(LIFE)
            .lists(),
            Self::SetLife { player, amount } => Row::by(
                Players(player),
                &SET_LIFE,
                Evaluated::PlayerAmount { player, amount },
            ),
            Self::Damage { source, hits, .. } => {
                let row = Row::by(You, &DAMAGE, Evaluated::Damage { source, hits });
                // CR 115.4: a damaged player is no object of the step.
                let row = match hits.as_slice() {
                    [DamageHit { to, .. }] => match to.as_slice() {
                        [DamageTo::Objects { set }] => row.puts(set, Home::Stay),
                        [DamageTo::Ref { who }] => StepRow {
                            takes: Takes::One(who),
                            ..row.leaves(Home::Stay, None, true)
                        },
                        _ => row.leaves(Home::Stay, None, false),
                    },
                    _ => row.leaves(Home::Stay, None, false),
                };
                row.much(&[Measure::Damage, Measure::Excess]).lists()
            }
            Self::Destroy {
                what,
                regeneration_forbidden,
            } => Row::by(
                You,
                &DESTROY,
                Evaluated::Destroy {
                    what,
                    regeneration_forbidden: *regeneration_forbidden,
                },
            )
            .puts(what, Home::Public)
            .moves()
            .much(THINGS),
            // CR 608.2n: the resolving spell's own departure is no movement of
            // this step (`Self::spell_departure`).
            Self::Move { what, to } => Row::by(You, &MOVE, Evaluated::Move { what, to })
                .puts(
                    what,
                    match to {
                        Destination::OwnerGraveyard => Home::Public,
                        to => move_result_zone(to).map_or(Home::Hidden, Home::Reached),
                    },
                )
                .moves()
                .much(THINGS),
            Self::Tap { what } | Self::Untap { what } => Row::by(
                You,
                &TAP_STATUS,
                Evaluated::TapStatus {
                    what,
                    tap: matches!(self, Self::Tap { .. }),
                },
            )
            .puts(what, Home::Stay)
            .much(THINGS),
            Self::PhaseOut { what } => {
                Row::by(You, &PHASE_OUT, Evaluated::PhaseOut { what }).takes(what)
            }
            Self::ExchangeControl { what } => {
                Row::by(You, &EXCHANGE_CONTROL, Evaluated::ExchangeControl { what }).takes(what)
            }
            Self::ClearStatus { what, status } => Row::by(
                You,
                &CLEAR_STATUS,
                Evaluated::ClearStatus {
                    what,
                    status: *status,
                },
            )
            .takes(what),
            Self::ChangeFace { what, to } => {
                Row::by(You, &CHANGE_FACE, Evaluated::ChangeFace { what, to }).takes(what)
            }
            Self::PutCounters { parts } => {
                let row = Row::by(You, &COUNTERS, Evaluated::Counters { parts });
                let row = match parts.as_slice() {
                    [part] => row.puts(&part.on, Home::Stay),
                    [first, rest @ ..] if rest.iter().all(|part| part.on == first.on) => {
                        row.leaves(Home::Stay, Some(&first.on), true)
                    }
                    _ => row.leaves(Home::Stay, None, false),
                };
                row.much(COUNTED)
            }
            Self::AddExistingCounters {
                on,
                players,
                number,
                proliferate,
            } => Row::by(
                You,
                &EXISTING_COUNTERS,
                Evaluated::ExistingCounters {
                    on: on.as_ref(),
                    players: players.as_ref(),
                    number,
                    proliferate: *proliferate,
                },
            )
            .takes_any(on.as_ref()),
            Self::Mark { on, .. } => match on {
                MarkHolder::Objects(on) => Row::own(You)
                    .named(EvaluatedVerb::Mark)
                    .puts(on, Home::Stay),
                MarkHolder::Player(player) => Row::own(Players(player)),
            },
            Self::MarkExiled { on, .. } => Row::own(You)
                .named(EvaluatedVerb::Mark)
                .puts(on, Home::Stay),
            Self::RemoveCounters { from, .. } => Row::own(You)
                .named(EvaluatedVerb::RemoveCounters)
                .puts(from, Home::Stay)
                .much(COUNTED),
            Self::TransferCounters { from, .. } => StepRow {
                takes: Takes::One(from),
                ..Row::own(You)
            },
            Self::GiveCounters { player, .. } | Self::RemovePlayerCounters { player, .. } => {
                Row::own(Players(player))
            }
            Self::CreateTokens {
                controller,
                parts,
                tapped,
                attacking,
                counters,
                attached,
            } => {
                let row = Row::by(
                    Players(controller),
                    &TOKENS,
                    Evaluated::Tokens {
                        controller,
                        parts,
                        tapped: *tapped,
                        attacking: attacking.as_ref(),
                        counters,
                        attached: attached.as_ref(),
                    },
                )
                // CR 111.1: a singular word needs exactly one printed token.
                .leaves(Home::Stay, None, single_token(parts))
                .much(THINGS);
                // CR 111.1, 707.2: a copy carries the original it copied, so
                // it is proved wherever the step stands.
                match TokenPart::sole_copy(parts) {
                    Some(_) => row,
                    None => row.lasting(),
                }
            }
            // CR 707.12: a card copy is made in its card's zone, which the
            // checker keeps to exile. The linked ability exiled the one card
            // its text names (CR 607.2a).
            Self::CopyCard { what, count } => {
                Row::by(You, &COPY_CARD, Evaluated::CopyCard { what, count })
                    .takes(what)
                    .leaves(
                        Home::Reached(ZoneExpr::Exile),
                        (!what.reads_links()).then_some(what),
                        is_one(count),
                    )
            }
            Self::Mill { player, amount } => Row::by(
                Players(player),
                &MILL,
                Evaluated::PlayerAmount { player, amount },
            )
            .leaves(Home::Public, None, !player.is_group() && is_one(amount))
            .moves()
            .much(THINGS)
            .lists(),
            Self::ExileLibraryTop {
                player,
                amount,
                until,
            } => Row::by(
                Players(player),
                &EXILE_LIBRARY_TOP,
                Evaluated::PlayerAmount { player, amount },
            )
            .leaves(
                Home::Reached(ZoneExpr::Exile),
                None,
                until.is_none() && !player.is_group() && is_one(amount),
            )
            .moves()
            .much(THINGS)
            .lists(),
            Self::Discard {
                player,
                amount,
                up_to,
                random,
                what,
            } => {
                let row = Row::by(
                    Players(player),
                    &DISCARD,
                    Evaluated::Discard {
                        player,
                        amount: amount.as_ref(),
                        up_to: *up_to,
                        random: *random,
                        what: what.as_ref(),
                    },
                )
                .moves()
                .much(THINGS)
                .lists();
                let single = !player.is_group()
                    && match amount {
                        Some(amount) => is_one(amount),
                        None => what.is_some(),
                    };
                let one_of = what.as_ref().filter(|_| amount.is_none());
                StepRow {
                    takes: what.as_ref().map_or(Takes::Nothing, Takes::Set),
                    ..row.leaves(Home::Public, one_of, single)
                }
            }
            Self::Sacrifice {
                player,
                count,
                up_to,
                what,
            } => {
                let row = Row::by(
                    Players(player),
                    &SACRIFICE,
                    Evaluated::Sacrifice {
                        player,
                        count: count.as_ref(),
                        up_to: *up_to,
                        what,
                    },
                )
                .moves()
                .much(THINGS)
                .lists();
                let (takes, one_of, single) = match count {
                    Some(count) => (Takes::From(what), None, is_one(count)),
                    None => (Takes::Set(what), Some(what), true),
                };
                StepRow {
                    takes,
                    ..row.leaves(Home::Public, one_of, !player.is_group() && single)
                }
            }
            Self::Counter { what, to, only } => StepRow {
                takes: Takes::One(what),
                ..Row::by(
                    You,
                    &COUNTER,
                    Evaluated::Counter {
                        what,
                        to: to.as_ref(),
                        only: only.as_ref(),
                    },
                )
            },
            Self::Play { permit } => StepRow {
                leaves: Leaves::Spells(permit),
                ..Row::by(You, &PLAY, Evaluated::Play { permit }).takes(&permit.cards)
            },
            Self::Permit { permit, until } => {
                Row::by(You, &PERMIT, Evaluated::Permit { permit, until }).takes(&permit.cards)
            }
            Self::LetLook { what, who } => {
                Row::by(You, &LET_LOOK, Evaluated::LetLook { what, who }).takes(what)
            }
            Self::Shuffle { player, except } => Row::by(
                Players(player),
                if player.is_group() {
                    &SHUFFLE_GROUP
                } else {
                    &SHUFFLE
                },
                Evaluated::Shuffle {
                    player,
                    except: except.as_ref(),
                },
            ),
            Self::PartitionLibraryTop {
                player,
                amount,
                destination,
            } => Row::by(
                Players(player),
                &PARTITION_LIBRARY,
                Evaluated::PartitionLibrary {
                    player,
                    amount,
                    destination: *destination,
                },
            )
            .done(),
            Self::Continuous(Lasting {
                hold: Fixed { what, .. },
                ..
            }) => Row::own(You)
                .named(EvaluatedVerb::Continuous)
                .puts(what, Home::Stay)
                .lasting(),
            Self::InstallRule {
                rule:
                    Rule::Combat {
                        affects: Subject::Held { what },
                        ..
                    },
                ..
            } => Row::own(You).takes(what).lasting(),
            Self::InstallReplacement { .. } | Self::InstallRule { .. } => Row::own(You).lasting(),
            Self::Attach { what, .. } => Row::own(You)
                .named(EvaluatedVerb::Attach)
                .takes(what)
                .done(),
            Self::Venture { player, .. } => Row::own(Players(player)),
            Self::Fight { .. } | Self::AddPhases { .. } | Self::SetDayNight { .. } => Row::own(You),
            Self::CopyStackObject { copier, .. } => Row::own(Players(copier)),
            Self::AddTurns { player, .. }
            | Self::GameResult { player, .. }
            | Self::LoseMana { player }
            | Self::Skip { player, .. }
            | Self::AddMana { player, .. }
            | Self::CreateEmblem { player, .. } => Row::own(Players(player)),
            Self::ExchangeLife { player, .. } => Row::own(Players(player)).lasting(),
            Self::RetargetStackObject { what, .. } => StepRow {
                takes: Takes::One(what),
                ..Row::own(You)
            },
            Self::ReturnFromLinkedExile | Self::EndTurn {} => Row::own(You),
        }
    }
}

/// Where the objects of a step are found after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Home {
    /// The step left them what and where they were, or created them there
    /// (CR 111.1).
    Stay,
    /// The new objects a move, a cast or a creation put in that one zone.
    Reached(ZoneExpr),
    /// CR 400.7j, 614.6: the new objects in whichever public zone the action
    /// took them to: a graveyard, or exile when a replacement sent them there.
    Public,
    /// CR 400.7j: new objects in a hidden zone, which nothing later finds.
    Hidden,
}

/// The objects of a step, as a later part of the effect finds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Supply {
    /// At most one object, however the step goes (CR 614.1 aside).
    pub one: bool,
    pub home: Home,
}

impl Supply {
    /// CR 608.2c: whether the step left battlefield permanents, or whatever
    /// objects it acted on, for an action on permanents to find.
    pub fn permanents(&self) -> bool {
        self.home == Home::Stay || self.enters()
    }

    /// The set of live objects a later action takes from the entry `id`;
    /// `None` when nothing later finds them.
    pub fn live(&self, id: u32) -> Option<SetExpr> {
        let reached = match &self.home {
            Home::Stay | Home::Public => None,
            Home::Reached(zone) => Some(zone.clone()),
            Home::Hidden => return None,
        };
        Some(SetExpr::Past {
            of: Past::Step { id },
            reached,
            filter: Pred::default(),
        })
    }

    /// Whether the step put its objects onto the battlefield.
    pub fn enters(&self) -> bool {
        self.home == Home::Reached(ZoneExpr::Battlefield)
    }
}

/// The step that supplies the objects of an entry: the verb, and the address
/// it acts at below the named node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step<'a> {
    pub verb: &'a Verb,
    pub below: Vec<u32>,
    /// What each variable around the verb is bound to, outermost first.
    bound: Vec<Bound<'a>>,
    /// CR 608.2c: whether the verb is performed for each of several players
    /// or passes. The entry gathers what all of them did.
    pub repeats: bool,
    /// Whether every choice around it is the resolving controller's.
    yours: bool,
    /// The sets it is performed for each member of.
    loops: Vec<&'a SetExpr>,
}

/// The objects bound to a variable around a step.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Bound<'a> {
    var: u32,
    /// The set they are picked from or are the members of; `None` for
    /// cards looked at.
    set: Option<&'a SetExpr>,
    one: bool,
}

/// The one action `node` performs: a direct one, or one guarded by a
/// question, a payment, a condition or the pick of what it acts on, done on
/// cards looked at, or repeated by a loop.
pub fn step_of(node: &Node) -> Option<Step<'_>> {
    let mut bound = vec![];
    let mut repeats = false;
    let mut yours = true;
    let mut loops = vec![];
    let mut below = vec![];
    let mut node = node;
    let one = |amount: &Amount| amount.as_fixed() == Some(&Quantity::from(1));
    let verb = loop {
        node = match node.unnamed() {
            Node::Do(verb) => break verb,
            Node::Choose {
                var,
                chooser,
                domain: ChoiceDomain::Objects { set, maximum, .. },
                body,
                ..
            } => {
                yours &= matches!(chooser, ChoiceBy::Decision { player, .. } if player.is_you());
                bound.push(Bound {
                    var: *var,
                    set: Some(set),
                    one: one(maximum),
                });
                body
            }
            Node::Inspect {
                var, source, body, ..
            } => {
                bound.push(Bound {
                    var: *var,
                    set: None,
                    one: matches!(source, InspectSource::LibraryTop { player, count, until: None }
                        if !player.is_group() && one(count)),
                });
                body
            }
            Node::ForEach {
                var,
                over: Domain::Objects { set },
                body,
            } => {
                bound.push(Bound {
                    var: *var,
                    set: Some(set),
                    one: true,
                });
                loops.push(set);
                body
            }
            Node::ForEach { body, .. } | Node::Repeat { body, .. } => {
                repeats = true;
                body
            }
            // CR 700.2, 608.2d: the instruction follows from a named value.
            Node::Choose {
                chooser: ChoiceBy::Decision { .. },
                domain: ChoiceDomain::Value { .. },
                body,
                ..
            } => body,
            // CR 701.62a: "that creature" is the card manifested, not the
            // one put into the graveyard.
            Node::Perform {
                action: KeywordAction::ManifestDread,
                body,
                ..
            } => {
                below.push(0);
                let Node::Inspect { var, body, .. } = body.unnamed() else {
                    return None;
                };
                bound.push(Bound {
                    var: *var,
                    set: None,
                    one: false,
                });
                below.push(0);
                body.child(0)?
            }
            Node::Optional { chooser, node, .. }
            | Node::Attempt {
                actor: chooser,
                node,
            } => {
                yours &= chooser.is_you();
                node
            }
            Node::If {
                then: node,
                otherwise: None,
                ..
            } => node,
            // CR 701.20a: "reveal it and put it into your hand" is one
            // action, the reveal only showing what the other moves. CR
            // 701.47a: to amass is to do two things to one Army.
            Node::Seq(members) => {
                let (last, earlier) = members.split_last()?;
                let same = |node: &Node| {
                    let on = |node: &Node| node.verb()?.row().on().cloned();
                    let picked = |set: &SetExpr| {
                        matches!(
                            set,
                            SetExpr::Pool {
                                pool: Ref::BoundVar { .. }
                            }
                        )
                    };
                    on(node).is_some_and(|set| picked(&set) && on(last) == Some(set))
                };
                if !earlier.iter().all(|node| only_shows(node) || same(node)) {
                    return None;
                }
                below.push(earlier.len() as u32);
                node = last;
                continue;
            }
            _ => return None,
        };
        below.push(0);
    };
    Some(Step {
        verb,
        below,
        bound,
        repeats,
        yours,
        loops,
    })
}

/// Whether `node` only reveals cards.
fn only_shows(node: &Node) -> bool {
    matches!(node, Node::Inspect { visibility: InspectVisibility::Public, body, .. }
        if matches!(&**body, Node::Seq(members) if members.is_empty()))
}

/// What is known where a step stands: which earlier entries, and which
/// variables around it, hold at most one object.
#[derive(Clone, Copy)]
pub struct Singles<'a> {
    pub kept: &'a dyn Fn(u32) -> bool,
    pub var: &'a dyn Fn(u32) -> bool,
}

impl Singles<'_> {
    /// Nothing is known.
    pub const NONE: Singles<'static> = Singles {
        kept: &|_| false,
        var: &|_| false,
    };
}

impl Step<'_> {
    /// CR 608.2c: the one set the step acts on, when it names one.
    pub fn on(&self) -> Option<&SetExpr> {
        self.verb.row().on()
    }

    /// [`Self::on`], or the set it was picked from.
    pub fn out_of(&self) -> Option<&SetExpr> {
        let on = self.on()?;
        let picked = match on {
            SetExpr::Pool {
                pool: Ref::BoundVar { id },
            }
            | SetExpr::One {
                object: Ref::BoundVar { id },
            } => self.bound.iter().find(|bound| bound.var == *id),
            _ => None,
        };
        Some(picked.and_then(|bound| bound.set).unwrap_or(on))
    }

    /// CR 400.7j, 608.2h: what the step supplies. `None` for a verb whose
    /// step records no objects.
    pub fn supply(&self, singles: Singles<'_>) -> Option<Supply> {
        let var = |id: u32| {
            let bound = self.bound.iter().find(|bound| bound.var == id);
            bound.map_or_else(|| (singles.var)(id), |bound| bound.one)
        };
        let singles = Singles {
            var: &var,
            ..singles
        };
        let mut supply = self.verb.row().left(singles)?;
        // CR 608.2c: a loop over at most one object has one pass.
        supply.one &= !self.repeats && self.loops.iter().all(|set| holds_one(set, singles));
        Some(supply)
    }
}

/// CR 603.12, 603.12a: the step "When you do" after `node` names: your own
/// action, done once, whose record counts how much of it happened. The one
/// rule for the compiler, the checker and core.
pub fn you_did(node: &Node) -> Result<Step<'_>, &'static str> {
    // CR 118.12: a payment is its own event.
    let step = step_of(node).ok_or("reflexive trigger producer")?;
    let row = step.verb.row();
    if step.repeats || !step.loops.is_empty() {
        return Err("reflexive trigger producer");
    }
    if (row.much.is_empty() && !row.done) || row.kind.is_none() {
        return Err("reflexive trigger performed verb");
    }
    if !step.yours || !row.who.is_you() {
        return Err("reflexive trigger actor");
    }
    Ok(step)
}

/// [`Step::supply`] of the step `node`.
pub fn supplies(node: &Node, singles: Singles<'_>) -> Option<Supply> {
    step_of(node)?.supply(singles)
}

/// Whether `set` is of at most one object.
fn holds_one(set: &SetExpr, singles: Singles<'_>) -> bool {
    match set {
        SetExpr::One { .. } => true,
        SetExpr::Past {
            of: Past::Step { id },
            ..
        } => (singles.kept)(*id),
        SetExpr::Pool {
            pool: Ref::BoundVar { id },
        }
        | SetExpr::Past {
            of: Past::Shown { var: id },
            ..
        } => (singles.var)(*id),
        _ => false,
    }
}

/// CR 400.7j, 614.6: the public zone a plain move puts its objects in.
pub fn move_result_zone(to: &Destination) -> Option<ZoneExpr> {
    match to {
        Destination::Exile { .. } | Destination::ExileUntilSourceLeaves => Some(ZoneExpr::Exile),
        Destination::Battlefield { .. } => Some(ZoneExpr::Battlefield),
        _ => None,
    }
}

/// CR 111.1: a singular reference needs exactly one printed token.
pub fn single_token(parts: &[TokenPart]) -> bool {
    matches!(parts, [part] if part.count.as_fixed() == Some(&Quantity::from(1)))
}
