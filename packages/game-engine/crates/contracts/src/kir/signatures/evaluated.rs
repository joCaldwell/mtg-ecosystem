//! Evaluated verb operand views, slot classification (`classes`).
use crate::kir::{
    Amount, AttackEntry, Change, ClearedStatus, CounterPart, DamageHit, Destination, EntryCounter,
    FaceTurn, Fixed, Lasting, LibraryPartitionDestination, Permit, PlayerExpr, Pred, Ref, Rule,
    SetExpr, Subject, TokenPart, Until, Verb,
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
        attached: Option<&'a SetExpr>,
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
    LetLook {
        what: &'a SetExpr,
        who: &'a PlayerExpr,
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
        to: &'a FaceTurn,
    },
    Counter {
        what: &'a Ref,
        to: Option<&'a Destination>,
        only: Option<&'a Pred>,
    },
    Shuffle {
        player: &'a PlayerExpr,
        except: Option<&'a SetExpr>,
    },
    PartitionLibrary {
        player: &'a PlayerExpr,
        amount: &'a Amount,
        destination: LibraryPartitionDestination,
    },
    Permit {
        permit: &'a Permit,
        until: &'a Until,
    },
    Play {
        permit: &'a Permit,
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
            Self::ExistingCounters { amount, .. } if amount.kinds_held_by().is_some() => None,
            Self::PlayerAmount { amount, .. }
            | Self::ExistingCounters { amount, .. }
            | Self::CopyCard { count: amount, .. }
            | Self::PartitionLibrary { amount, .. } => Some(amount),
            Self::Discard { amount, .. } | Self::Sacrifice { count: amount, .. } => amount,
            Self::Move { .. }
            | Self::TapStatus { .. }
            | Self::PhaseOut { .. }
            | Self::ExchangeControl { .. }
            | Self::ClearStatus { .. }
            | Self::Destroy { .. }
            | Self::ChangeFace { .. }
            | Self::Counter { .. }
            | Self::Shuffle { .. }
            | Self::LetLook { .. }
            | Self::Permit { .. }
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
            | Self::PartitionLibrary { player, amount, .. } => vec![
                (slot(0), OperandClass::player(player)),
                (slot(1), OperandClass::amount(amount)),
            ],
            Self::Shuffle { player, .. } => vec![(slot(0), OperandClass::player(player))],
            Self::TapStatus { what, .. }
            | Self::PhaseOut { what }
            | Self::ChangeFace { what, .. }
            | Self::ExchangeControl { what }
            | Self::ClearStatus { what, .. }
            | Self::Destroy { what, .. } => OperandClass::sets(what)
                .into_iter()
                .map(|class| (slot(0), class))
                .collect(),
            Self::Permit { permit, .. } | Self::Play { permit } => {
                (OperandClass::sets(&permit.cards).into_iter())
                    .map(|class| (slot(0), class))
                    .collect()
            }
            Self::LetLook { what, .. } => vec![(slot(0), OperandClass::set(what))],
            Self::CopyCard { what, count } => vec![
                (slot(0), OperandClass::set(what)),
                (slot(1), OperandClass::amount(count)),
            ],
            Self::Counter { what, .. } => vec![(slot(0), OperandClass::reference(what))],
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
                if let Destination::Battlefield { controller, .. } = to {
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
    /// CR 611.2e: the fixed changes this move creates on each entrant.
    pub fn entry_changes(&self) -> Option<&[Change]> {
        match self {
            Self::Move {
                to: Destination::Battlefield { changes, .. },
                ..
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
            | Self::InstallRule {
                rule:
                    Rule::Combat {
                        affects: Subject::Held { what },
                        ..
                    },
                ..
            } => what.kept_id(),
            _ => None,
        }
    }

    /// CR 608.2n, 701.24c: in a spell's program, the resolving spell's own
    /// departure from the stack (a shuffle into its owner's library, "exile
    /// [this spell]" or a return to its owner's hand). The executes tier and the core kernel route
    /// both read it, each with its own "this is a spell" fact; elsewhere a
    /// source's exile is the ordinary evaluated movement.
    pub fn spell_departure(&self) -> Option<&Destination> {
        match self {
            Self::Move {
                what: SetExpr::One {
                    object: Ref::Source,
                },
                to,
            } if matches!(
                to,
                Destination::Exile { .. } | Destination::OwnerHand | Destination::Library { .. }
            ) =>
            {
                Some(to)
            }
            _ => None,
        }
    }
}
