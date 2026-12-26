//! CR 605.1a, 605.3b: what the steps of a mana ability after its mana do, as a
//! payment offer tells them and as the rest of the payment must expect them.
use crate::engine::condition::compare;
use crate::engine::decision_context::verb_words;
use mtg_contracts::kir::{
    Amount, Cond, CounterKind, CounterPick, DamageTo, Deed, Rule, SetExpr, Subject, Whom,
};
use mtg_contracts::kir::{Node, Ref, Verb};
use mtg_contracts::{CostTerm, Instruction, ManaAbility, On, Quantity};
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

/// CR 602.2h, 608.2c: whether a step's condition on its source's counters, now
/// `count`, holds once the ability's cost has removed some. `None` for any
/// other condition, and when the count isn't known yet.
pub(crate) fn holds_once_paid(
    ability: &ManaAbility,
    condition: &Cond,
    count: impl Fn(&CounterKind) -> Option<Quantity>,
) -> Option<bool> {
    let Cond::Compare {
        left:
            Amount::CountersOn {
                on: SetExpr::One {
                    object: Ref::Source,
                },
                counter: CounterPick::Named(kind),
            },
        cmp,
        right: Amount::Fixed { value },
    } = condition
    else {
        return None;
    };
    if steps_place_counters(ability) {
        return None;
    }
    let mut left = count(kind)?;
    for term in ability.cost().terms.iter() {
        match term {
            CostTerm::Counters {
                put: false,
                on: On::The(Ref::Source),
                kind: removed,
                n,
            } => {
                if removed.named()? == kind {
                    left.subtract(n.fixed()?);
                }
            }
            CostTerm::Counters { .. } => return None,
            _ => {}
        }
    }
    Some(compare(&left, *cmp, value))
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
    step_effects_if(steps, &|_| None)
}

/// [`step_effects`] without the steps `holds` knows won't happen. `None`:
/// the condition may go either way.
pub(crate) fn step_effects_if(
    steps: &[Instruction],
    holds: &dyn Fn(&Cond) -> Option<bool>,
) -> (ManaSteps, Vec<ManaEffect>) {
    let mut effects = vec![];
    let class = (steps.iter())
        .map(|Instruction::Kernel { node, .. }| step(node, false, holds, &mut effects));
    (class.max().unwrap_or_default(), effects)
}

/// `guarded`: the step may not happen, as its condition says.
fn step(
    node: &Node,
    guarded: bool,
    holds: &dyn Fn(&Cond) -> Option<bool>,
    effects: &mut Vec<ManaEffect>,
) -> ManaSteps {
    let verb = match node {
        Node::Seq(steps) => {
            let class = steps.iter().map(|node| step(node, guarded, holds, effects));
            return class.max().unwrap_or_default();
        }
        Node::If {
            condition,
            then,
            otherwise,
            ..
        } => {
            let holds_now = holds(condition);
            let branches = [
                (holds_now != Some(false)).then_some(then),
                otherwise.as_ref().filter(|_| holds_now != Some(true)),
            ];
            let guarded = guarded || holds_now.is_none();
            let class =
                (branches.into_iter().flatten()).map(|node| step(node, guarded, holds, effects));
            return class.max().unwrap_or_default();
        }
        // CR 603.7: it waits until the payment is over.
        Node::Delayed { ability, .. } => {
            let draws = matches!(ability.program.instructions.as_slice(),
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
            rule:
                Rule::Cant {
                    who:
                        Whom::Things {
                            things: Subject::Held { what: affects },
                        },
                    deed: Deed::UntapInStep { .. },
                },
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
