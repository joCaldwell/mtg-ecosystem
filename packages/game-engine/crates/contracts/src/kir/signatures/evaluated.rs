//! Evaluated verb operand views, slot classification (`classes`), and `Verb::evaluated`.
use crate::kir::{
    Amount, AttackEntry, Change, ClearedStatus, CombatScope, CounterPart, DamageHit, Destination,
    EntryCounter, EventObjectRole, Fixed, Lasting, LibraryPartitionDestination, PermissionCost,
    PlayAction, PlayCost, PlayHolder, PlayerExpr, Pred, Ref, SearchSpec, SetExpr, SpendAs,
    TokenPart, Until, Verb,
};

use super::slots::{
    CHANGE_FACE, CLEAR_STATUS, COPY_CARD, COUNTER, COUNTERS, DAMAGE, DESTROY, DISCARD, DRAW,
    EXCHANGE_CONTROL, EXILE_LIBRARY_TOP, EXISTING_COUNTERS, GAIN, GRANT_PLAY, GRAVEYARD_RETURN,
    LAND_PLAYS, LOSS, MILL, MOVE, PARTITION_LIBRARY, PHASE_OUT, PLAY, SACRIFICE, SEARCH,
    SEARCH_ENTRY, SEARCH_ENTRY_GROUP, SEARCH_GROUP, SET_LIFE, SHUFFLE, SHUFFLE_GROUP, TAP_STATUS,
    TOKENS,
};
use super::{OperandClass, OperandSlot, VerbSignature};

/// The operands of an evaluated verb, in signature slot order.
#[derive(Clone, Copy, Debug)]
pub enum Evaluated<'a> {
    PlayerAmount {
        player: &'a PlayerExpr,
        amount: &'a Amount,
    },
    /// CR 120.2, 120.4: each hit has its own amount.
    Damage {
        source: &'a Ref,
        hits: &'a [DamageHit],
    },
    /// CR 122.6, 608.2c: each part has its own recipients, kind and
    /// amount; the parts are one simultaneous placement.
    Counters {
        parts: &'a [CounterPart],
    },
    ExistingCounters {
        on: &'a SetExpr,
        players: Option<&'a PlayerExpr>,
        amount: &'a Amount,
    },
    Discard {
        player: &'a PlayerExpr,
        amount: Option<&'a Amount>,
        up_to: bool,
        random: bool,
        what: Option<&'a SetExpr>,
    },
    Sacrifice {
        player: &'a PlayerExpr,
        /// `None`: every qualifying permanent, without a choice.
        count: Option<&'a Amount>,
        up_to: bool,
        what: &'a SetExpr,
    },
    Tokens {
        controller: &'a PlayerExpr,
        parts: &'a [TokenPart],
        tapped: bool,
        attacking: Option<&'a AttackEntry>,
        counters: &'a [EntryCounter],
    },
    Move {
        what: &'a SetExpr,
        to: &'a Destination,
    },
    TapStatus {
        what: &'a SetExpr,
        tap: bool,
    },
    PhaseOut {
        what: &'a SetExpr,
    },
    ExchangeControl {
        what: &'a SetExpr,
    },
    ClearStatus {
        what: &'a SetExpr,
        status: ClearedStatus,
    },
    Destroy {
        what: &'a SetExpr,
        regeneration_forbidden: bool,
    },
    ChangeFace {
        what: &'a SetExpr,
    },
    Counter {
        what: &'a Ref,
    },
    Shuffle {
        player: &'a PlayerExpr,
    },
    Search {
        player: &'a PlayerExpr,
        search: &'a SearchSpec,
    },
    PartitionLibrary {
        player: &'a PlayerExpr,
        amount: &'a Amount,
        destination: LibraryPartitionDestination,
    },
    GrantPlay {
        what: &'a SetExpr,
        action: PlayAction,
        holder: PlayHolder,
        cost: Option<&'a PermissionCost>,
        spend: Option<SpendAs>,
        until: &'a Until,
    },
    Play {
        what: &'a SetExpr,
        action: PlayAction,
        spell: &'a Pred,
        cost: &'a PlayCost,
        any_number: bool,
    },
    CopyCard {
        what: &'a SetExpr,
        count: &'a Amount,
    },
}

impl<'a> Evaluated<'a> {
    /// The quantity read at step start, when the verb names one. Damage
    /// names one per hit. Counters and tokens each name one per part
    /// and therefore have no single amount here.
    pub fn amount(&self) -> Option<&'a Amount> {
        match *self {
            Self::ExistingCounters { amount, .. } if amount.reads_held_kind() => None,
            Self::PlayerAmount { amount, .. }
            | Self::ExistingCounters { amount, .. }
            | Self::CopyCard { count: amount, .. }
            | Self::PartitionLibrary { amount, .. } => Some(amount),
            Self::Discard { amount, .. } | Self::Sacrifice { count: amount, .. } => amount,
            Self::Search { search, .. } => Some(&search.maximum),
            Self::Move { .. }
            | Self::TapStatus { .. }
            | Self::PhaseOut { .. }
            | Self::ExchangeControl { .. }
            | Self::ClearStatus { .. }
            | Self::Destroy { .. }
            | Self::ChangeFace { .. }
            | Self::Counter { .. }
            | Self::Shuffle { .. }
            | Self::GrantPlay { .. }
            | Self::Damage { .. }
            | Self::Counters { .. }
            | Self::Tokens { .. }
            | Self::Play { .. } => None,
        }
    }

    /// CR 107.1c, 608.2d: whether the player may take fewer than the amount.
    pub fn up_to(&self) -> bool {
        matches!(
            self,
            Self::Discard { up_to: true, .. } | Self::Sacrifice { up_to: true, .. }
        )
    }

    /// CR 701.21a: "sacrifice it" names one exact permanent instead of a
    /// choice among the player's permanents.
    pub fn designated(&self) -> Option<&'a Ref> {
        match *self {
            Self::Sacrifice {
                what: SetExpr::One { object },
                ..
            } => Some(object),
            _ => None,
        }
    }

    /// Each slot with the classes of the operands it holds, in slot order.
    pub fn classes(
        &self,
        signature: &'static VerbSignature,
    ) -> Vec<(&'static OperandSlot, Option<OperandClass>)> {
        let slot = |index: usize| &signature.slots[index];
        match *self {
            Self::PlayerAmount { player, amount }
            | Self::PartitionLibrary { player, amount, .. }
            | Self::Search {
                player,
                search: SearchSpec {
                    maximum: amount, ..
                },
            } => vec![
                (slot(0), OperandClass::player(player)),
                (slot(1), OperandClass::amount(amount)),
            ],
            Self::Shuffle { player } => vec![(slot(0), OperandClass::player(player))],
            Self::TapStatus { what, .. }
            | Self::PhaseOut { what }
            | Self::ChangeFace { what }
            | Self::ExchangeControl { what }
            | Self::ClearStatus { what, .. }
            | Self::Destroy { what, .. } => OperandClass::sets(what)
                .into_iter()
                .map(|class| (slot(0), class))
                .collect(),
            Self::GrantPlay { what, .. } | Self::Play { what, .. } => {
                vec![(slot(0), OperandClass::set(what))]
            }
            Self::CopyCard { what, count } => vec![
                (slot(0), OperandClass::set(what)),
                (slot(1), OperandClass::amount(count)),
            ],
            Self::Counter { what } => vec![(slot(0), OperandClass::reference(what))],
            Self::Discard { player, amount, .. } => {
                let mut out = vec![(slot(0), OperandClass::player(player))];
                if let Some(amount) = amount {
                    out.push((slot(1), OperandClass::amount(amount)));
                }
                out
            }
            Self::Damage { source, hits } => {
                let mut out = vec![(slot(0), OperandClass::reference(source))];
                for hit in hits {
                    out.extend(
                        hit.to
                            .iter()
                            .map(|to| (slot(1), OperandClass::recipient(to))),
                    );
                    out.push((slot(2), OperandClass::amount(&hit.amount)));
                }
                out
            }
            Self::Counters { parts } => parts
                .iter()
                .flat_map(|part| {
                    [
                        (slot(0), OperandClass::set(&part.on)),
                        (slot(1), OperandClass::amount(&part.amount)),
                    ]
                })
                .collect(),
            Self::ExistingCounters {
                on,
                players,
                amount,
            } => {
                let mut slots = vec![(slot(0), OperandClass::set(on))];
                if let Some(player) = players {
                    slots.push((slot(1), OperandClass::player(player)));
                    slots.push((slot(2), OperandClass::amount(amount)));
                }
                slots
            }
            Self::Tokens {
                controller,
                parts,
                counters,
                ..
            } => std::iter::once((slot(0), OperandClass::player(controller)))
                .chain(
                    (parts.iter().map(|part| &part.count))
                        .chain(counters.iter().map(|entry| &entry.amount))
                        .map(|amount| (slot(1), OperandClass::amount(amount))),
                )
                .collect(),
            Self::Move { what, to } => {
                let mut out: Vec<_> = OperandClass::sets(what)
                    .into_iter()
                    .map(|class| (slot(0), class))
                    .collect();
                if let Destination::Battlefield { controller, .. }
                | Destination::BattlefieldWithEffects { controller, .. } = to
                {
                    out.push((slot(1), OperandClass::player(controller)));
                }
                out
            }
            Self::Sacrifice {
                player,
                count,
                what,
                ..
            } => [
                Some((slot(0), OperandClass::player(player))),
                count.map(|count| (slot(1), OperandClass::amount(count))),
                Some((slot(2), OperandClass::set(what))),
            ]
            .into_iter()
            .flatten()
            .collect(),
        }
    }
}

impl Verb {
    /// CR 611.2e: the move of a target, or of the card an event's object
    /// became, creates these fixed changes on its actual entrant.
    pub fn entry_changes(&self) -> Option<&[Change]> {
        match self {
            Self::Move {
                what:
                    SetExpr::One {
                        object:
                            Ref::Target { .. }
                            | Ref::EventObject {
                                role: EventObjectRole::ZoneChangeSuccessor,
                            },
                    },
                to: Destination::BattlefieldWithEffects { changes, .. },
            } if !changes.is_empty() => Some(changes),
            _ => None,
        }
    }

    /// CR 611.2c: inside a distributed sequence, an effect on objects
    /// created for this member reads the entry its own creation saved.
    pub fn member_result(&self) -> Option<u32> {
        match self {
            Self::Continuous(Lasting {
                hold: Fixed { what, .. },
                ..
            })
            | Self::SetCombatRules {
                affects: CombatScope::Target { target: what },
                ..
            } => what.kept_id(),
            _ => None,
        }
    }

    /// CR 608.2n, 701.24c: in a spell's program, the resolving spell's own
    /// departure from the stack (a shuffle into its owner's library or
    /// "exile [this spell]"). The executes tier and the core kernel route
    /// both read it, each with its own "this is a spell" fact; elsewhere a
    /// source's exile is the ordinary evaluated movement.
    pub fn spell_departure(&self) -> Option<&Destination> {
        match self {
            Self::Move {
                what: SetExpr::One {
                    object: Ref::Source,
                },
                to: to @ (Destination::OwnerLibraryShuffled | Destination::Exile { .. }),
            } => Some(to),
            _ => None,
        }
    }

    /// The signature and operands of a verb the resolving evaluator performs.
    pub fn evaluated(&self) -> Option<(&'static VerbSignature, Evaluated<'_>)> {
        match self {
            Self::AdditionalLandPlays { player, amount } => {
                Some((&LAND_PLAYS, Evaluated::PlayerAmount { player, amount }))
            }
            Self::Tap { what } | Self::Untap { what } => Some((
                &TAP_STATUS,
                Evaluated::TapStatus {
                    what,
                    tap: matches!(self, Self::Tap { .. }),
                },
            )),
            Self::PhaseOut { what } => Some((&PHASE_OUT, Evaluated::PhaseOut { what })),
            Self::ExchangeControl { what } => {
                Some((&EXCHANGE_CONTROL, Evaluated::ExchangeControl { what }))
            }
            Self::ClearStatus { what, status } => Some((
                &CLEAR_STATUS,
                Evaluated::ClearStatus {
                    what,
                    status: *status,
                },
            )),
            Self::Destroy {
                what,
                regeneration_forbidden,
            } => Some((
                &DESTROY,
                Evaluated::Destroy {
                    what,
                    regeneration_forbidden: *regeneration_forbidden,
                },
            )),
            Self::ChangeFace { what } => Some((&CHANGE_FACE, Evaluated::ChangeFace { what })),
            Self::Counter { what } => Some((&COUNTER, Evaluated::Counter { what })),
            Self::Shuffle { player } => Some((
                if player.is_group() {
                    &SHUFFLE_GROUP
                } else {
                    &SHUFFLE
                },
                Evaluated::Shuffle { player },
            )),
            Self::Search { player, search } => {
                let signature = match (search.result_zone().is_some(), player.is_group()) {
                    (true, false) => &SEARCH_ENTRY,
                    (false, false) if search.returns_from_graveyard() => &GRAVEYARD_RETURN,
                    (false, false) => &SEARCH,
                    (true, true) => &SEARCH_ENTRY_GROUP,
                    (false, true) => &SEARCH_GROUP,
                };
                Some((signature, Evaluated::Search { player, search }))
            }
            Self::PartitionLibraryTop {
                player,
                amount,
                destination,
            } => Some((
                &PARTITION_LIBRARY,
                Evaluated::PartitionLibrary {
                    player,
                    amount,
                    destination: *destination,
                },
            )),
            Self::Mill { player, amount } => {
                Some((&MILL, Evaluated::PlayerAmount { player, amount }))
            }
            Self::ExileLibraryTop { player, amount, .. } => Some((
                &EXILE_LIBRARY_TOP,
                Evaluated::PlayerAmount { player, amount },
            )),
            Self::Play {
                what,
                action,
                spell,
                cost,
                any_number,
                ..
            } => Some((
                &PLAY,
                Evaluated::Play {
                    what,
                    action: *action,
                    spell,
                    cost,
                    any_number: *any_number,
                },
            )),
            Self::CopyCard { what, count } => {
                Some((&COPY_CARD, Evaluated::CopyCard { what, count }))
            }
            Self::GrantPlay {
                what,
                action,
                holder,
                cost,
                spend,
                until,
            } => Some((
                &GRANT_PLAY,
                Evaluated::GrantPlay {
                    what,
                    action: *action,
                    holder: *holder,
                    cost: cost.as_ref(),
                    spend: *spend,
                    until,
                },
            )),
            // CR 608.2n: spell_departure handles the resolving spell
            // before evaluation. An ability moves its source normally.
            Self::Move { what, to } => Some((&MOVE, Evaluated::Move { what, to })),
            Self::Discard {
                player,
                amount,
                up_to,
                random,
                what,
            } => Some((
                &DISCARD,
                Evaluated::Discard {
                    player,
                    amount: amount.as_ref(),
                    up_to: *up_to,
                    random: *random,
                    what: what.as_ref(),
                },
            )),
            Self::Draw { player, amount } => {
                Some((&DRAW, Evaluated::PlayerAmount { player, amount }))
            }
            Self::GainLife { player, amount } => {
                Some((&GAIN, Evaluated::PlayerAmount { player, amount }))
            }
            Self::LoseLife { player, amount } => {
                Some((&LOSS, Evaluated::PlayerAmount { player, amount }))
            }
            Self::SetLife { player, amount } => {
                Some((&SET_LIFE, Evaluated::PlayerAmount { player, amount }))
            }
            Self::Damage { source, hits } => Some((&DAMAGE, Evaluated::Damage { source, hits })),
            Self::PutCounters { parts } => Some((&COUNTERS, Evaluated::Counters { parts })),
            Self::AddExistingCounters {
                on,
                players,
                amount,
            } => Some((
                &EXISTING_COUNTERS,
                Evaluated::ExistingCounters {
                    on,
                    players: players.as_ref(),
                    amount,
                },
            )),
            Self::Sacrifice {
                player,
                count,
                up_to,
                what,
            } => Some((
                &SACRIFICE,
                Evaluated::Sacrifice {
                    player,
                    count: count.as_ref(),
                    up_to: *up_to,
                    what,
                },
            )),
            Self::CreateTokens {
                controller,
                parts,
                tapped,
                attacking,
                counters,
            } => Some((
                &TOKENS,
                Evaluated::Tokens {
                    controller,
                    parts,
                    tapped: *tapped,
                    attacking: attacking.as_ref(),
                    counters,
                },
            )),
            _ => None,
        }
    }

    pub fn is_evaluated(&self) -> bool {
        self.evaluated().is_some()
    }
}
