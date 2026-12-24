//! CR 605.1a, 605.3b: what the steps of a mana ability after its mana do, as a
//! payment offer tells them and as the rest of the payment must expect them.
use crate::engine::decision_context::verb_words;
use mtg_contracts::kir::{DamageTo, InstallableRule, SetExpr};
use mtg_contracts::kir::{Node, Ref, Verb};
use mtg_contracts::{Instruction, ManaAbility, Quantity};
use mtg_view::{ManaEffect, ManaSteps};

fn names_source(what: &SetExpr) -> bool {
    matches!(
        what,
        SetExpr::One {
            object: Ref::Source
        }
    )
}

fn to_controller(to: &[DamageTo]) -> bool {
    match to {
        [DamageTo::Ref { who }] => matches!(who, Ref::Controller { .. }),
        [DamageTo::Players { players }] => players.is_you(),
        _ => false,
    }
}

/// Whether the ability's own steps can take its source off the battlefield.
pub(crate) fn steps_move_source(ability: &ManaAbility) -> bool {
    let mut moves = false;
    for node in ability.steps() {
        mtg_contracts::kir::visit_verbs(node, &mut |verb| {
            moves |= match verb {
                Verb::Sacrifice { what, .. }
                | Verb::Destroy { what, .. }
                | Verb::Move { what, .. }
                | Verb::PhaseOut { what } => names_source(what),
                _ => false,
            };
        });
    }
    moves
}

/// Whether the ability's own steps may create a permanent or move another
/// object than its source; when unsure, they may.
pub(crate) fn steps_bring_objects(ability: &ManaAbility) -> bool {
    let mut brings = false;
    for node in ability.steps() {
        mtg_contracts::kir::visit_verbs(node, &mut |verb| {
            brings |= match verb {
                Verb::Sacrifice { what, .. } => !names_source(what),
                Verb::Damage { .. }
                | Verb::GainLife { .. }
                | Verb::LoseLife { .. }
                | Verb::PutCounters { .. }
                | Verb::AddExistingCounters { .. }
                | Verb::InstallRule { .. } => false,
                _ => true,
            };
        });
    }
    brings
}

pub(crate) fn steps_place_counters(ability: &ManaAbility) -> bool {
    let mut places = false;
    for node in ability.steps() {
        mtg_contracts::kir::visit_verbs(node, &mut |verb| {
            places |= matches!(
                verb,
                Verb::PutCounters { .. } | Verb::AddExistingCounters { .. }
            );
        });
    }
    places
}

/// The most life the steps can give their controller, each amount as it is
/// printed; `None` for one that a step works out.
pub(crate) fn life_gained(ability: &ManaAbility) -> Vec<Option<Quantity>> {
    let mut gained = vec![];
    for node in ability.steps() {
        mtg_contracts::kir::visit_verbs(node, &mut |verb| match verb {
            Verb::GainLife { player, amount } if !player.is_opponents_of_you() => {
                gained.push(amount.as_fixed().cloned());
            }
            Verb::SetLife { .. } | Verb::ExchangeLife { .. } => gained.push(None),
            _ => {}
        });
    }
    gained
}

/// What the steps of a mana ability mean to the player who activates it, and
/// each step, its damage as printed.
pub(crate) fn step_effects(steps: &[Instruction]) -> (ManaSteps, Vec<ManaEffect>) {
    let mut effects = vec![];
    let class =
        (steps.iter()).map(|Instruction::Kernel { node, .. }| step(node, false, &mut effects));
    (class.max().unwrap_or_default(), effects)
}

/// `guarded`: the step may not happen, as its condition says.
fn step(node: &Node, guarded: bool, effects: &mut Vec<ManaEffect>) -> ManaSteps {
    let verb = match node {
        Node::Seq(steps) => {
            let class = steps.iter().map(|node| step(node, guarded, effects));
            return class.max().unwrap_or_default();
        }
        Node::If {
            then, otherwise, ..
        } => {
            let class = [Some(then), otherwise.as_ref()].into_iter().flatten();
            let class = class.map(|node| step(node, true, effects));
            return class.max().unwrap_or_default();
        }
        // CR 603.7: it waits until the payment is over.
        Node::Delayed { program, .. } => {
            let draws = matches!(program.instructions.as_slice(),
                [Instruction::Kernel { node: Node::Do(Verb::Draw { player, .. }), .. }]
                    if player.is_you());
            effects.push(ManaEffect::Step {
                text: if draws {
                    "Draw a card later".into()
                } else {
                    "Has a later effect".into()
                },
            });
            return if draws {
                ManaSteps::Harmless
            } else {
                ManaSteps::Costly
            };
        }
        Node::Do(verb) => verb,
        _ => {
            effects.push(ManaEffect::Step {
                text: "Use effect".into(),
            });
            return ManaSteps::Unknown;
        }
    };
    let (class, effect) = match verb {
        Verb::Damage { hits, .. } => match hits.as_slice() {
            [hit] if to_controller(&hit.to) => (
                ManaSteps::Costly,
                Some(ManaEffect::Damage {
                    amount: hit.amount.as_fixed().cloned(),
                }),
            ),
            _ => (ManaSteps::Unknown, None),
        },
        Verb::LoseLife { player, amount } if player.is_you() => (
            ManaSteps::Costly,
            Some(ManaEffect::Life {
                amount: amount.as_fixed().cloned(),
            }),
        ),
        Verb::GainLife { player, .. } if player.is_you() => (ManaSteps::Harmless, None),
        Verb::GainLife { .. } => (ManaSteps::Costly, None),
        Verb::PutCounters { parts } if parts.iter().all(|part| names_source(&part.on)) => {
            (ManaSteps::Harmless, None)
        }
        Verb::Sacrifice { what, .. } if names_source(what) => (
            ManaSteps::Costly,
            Some(ManaEffect::Sacrifice { source: true }),
        ),
        Verb::InstallRule {
            rule: InstallableRule::UntapSkip { affects, .. },
            ..
        } if names_source(affects) => (
            ManaSteps::Costly,
            Some(ManaEffect::Step {
                text: "Stays tapped in your next untap step".into(),
            }),
        ),
        _ => (ManaSteps::Unknown, None),
    };
    effects.push(effect.unwrap_or_else(|| {
        let mut text = verb_words(verb).unwrap_or_else(|| "Use effect".into());
        if guarded {
            text.push_str(" if its condition holds");
        }
        ManaEffect::Step { text }
    }));
    class
}
