//! Hand evaluated operands to the specialist authorities: the damage
//! transaction (CR 120), counter placement (CR 122.6) and the graveyard group
//! that performs a sacrifice (CR 701.21a). Each transaction resumes the saved
//! task with its actual result.
//! - `collect`: sacrifice and discard collection, move commitment, and collection validation.
//! - `counters`: counter placement, existing-counter proliferation, player counter awards, and validation.
//! - `damage`: damage source resolution, recipient merging, proposal, completion, and validation.
//! - `fight`: the two fighters and the damage they deal each other.
//! - `tokens`: token creation, card copies, and token-group validation.

use mtg_contracts::kir::{Distribution, Evaluated, KeywordAction, OfEachKind, VerbSignature};

use super::hidden::any_number;
use super::{StepResult, Task};
use crate::engine::{InstructionOutcome, ProposedEvent, Quantity, RulesTxn};

pub(super) mod collect;
pub(super) mod counters;
mod damage;
mod fight;
mod tokens;

pub(super) use counters::own_amount;
pub(in crate::engine::kir::control) use fight::{fighters, perform as fight};
pub(super) use tokens::{perform_card_copies, perform_tokens, token_creations};

impl RulesTxn {
    #[inline]
    pub(super) fn perform_step(
        &mut self,
        task: Task,
        signature: &'static VerbSignature,
        operands: &Evaluated<'_>,
        amount: Quantity,
        block: u32,
        empty: InstructionOutcome,
    ) -> Result<(), String> {
        perform_step(self, task, signature, operands, amount, block, empty)
    }
}

fn perform_step(
    txn: &mut RulesTxn,
    task: Task,
    signature: &'static VerbSignature,
    operands: &Evaluated<'_>,
    amount: Quantity,
    block: u32,
    empty: InstructionOutcome,
) -> Result<(), String> {
    let performed = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    match (signature.distribution, *operands) {
        (Distribution::EachSimultaneous, Evaluated::Damage { source, hits }) => {
            damage::perform_damage(txn, task, signature, source, hits, block, empty, performed)
        }
        (Distribution::EachSimultaneous, Evaluated::Counters { parts }) => {
            counters::perform_counters(txn, task, signature, parts, block, empty, performed)
        }
        (
            Distribution::EachSimultaneous,
            Evaluated::ExistingCounters {
                on: Some(on),
                number: OfEachKind::HeldBy { object: held },
                ..
            },
        ) => {
            let objects = txn.counter_recipients(&task, on)?;
            let members = counters::given_counters(txn, &task, held, &objects)?;
            if members.is_empty() {
                return txn.complete_evaluated(&task, Some(performed), [empty]);
            }
            let amounts = members.iter().map(|m| m.amount.clone()).collect();
            txn.begin_kernel_counters(task, amounts, vec![objects], members, block)
        }
        (
            Distribution::EachSimultaneous,
            Evaluated::ExistingCounters {
                on,
                players,
                number,
                proliferate,
            },
        ) => {
            let (objects, players) = txn.existing_counter_holders(&task, on, players)?;
            // CR 701.34a: it is done even when nothing was chosen.
            if proliferate {
                let root = txn.kernel_root()?;
                let player = txn.entry(root.stack_id)?.controller;
                if txn.is_live(player) {
                    let cause = txn.instruction_cause(root, block)?;
                    let action = KeywordAction::Proliferate;
                    txn.commit(ProposedEvent::PlayerActed { player, action }, cause)?;
                }
            }
            if objects.is_empty() && players.is_empty() {
                return txn.complete_evaluated(&task, Some(performed), [empty]);
            }
            txn.begin_existing_counters(task, objects, players, number, block)
        }
        // CR 701.9a-b, 609.3: the named cards still in the player's own
        // hand are discarded in one event, without a choice.
        (
            Distribution::CollectThenSimultaneous,
            Evaluated::Discard {
                player,
                amount,
                random,
                what: Some(what),
                ..
            },
        ) => collect::perform_named_discard(txn, task, player, amount, random, what, block, empty),
        (
            Distribution::CollectThenSimultaneous,
            Evaluated::Discard {
                player,
                amount: mode,
                up_to,
                random,
                what: None,
            },
        ) => {
            let Some(players) = RulesTxn::present_operand(
                &signature.slots[0],
                txn.evaluated_players(&task, player)?,
            )?
            else {
                return txn.complete_evaluated(&task, None, [empty]);
            };
            let most = match mode {
                None if up_to => any_number(),
                Some(_) => amount,
                None => {
                    let hands = players.into_iter();
                    let cards = hands
                        .flat_map(|p| txn.action_hand(p).into_iter().map(move |o| (p, o)))
                        .collect();
                    return txn.commit_kernel_moves(task, cards, block);
                }
            };
            let counts = players.into_iter().map(|p| (p, most.clone())).collect();
            txn.begin_discard(task, counts, random, block)
        }
        (Distribution::CollectThenSimultaneous, Evaluated::Sacrifice { player, up_to, .. }) => {
            collect::perform_sacrifice(
                txn, task, signature, operands, player, up_to, amount, block, empty, performed,
            )
        }
        _ => Err("unsupported evaluated distribution".into()),
    }
}
