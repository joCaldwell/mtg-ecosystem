//! Priority, opening-hand setup, commander return, legend rule, untap, discard, and triggers.

use super::{Prompt, choices, counted, menu, nouns, offers};
use crate::engine::decision_context::{departed_label, object_candidate_text};
use crate::engine::display::capital;
use crate::engine::kir;
use crate::engine::{
    Candidate, Decision, DecisionContext, Flag, Frame, OrderDirection, Reason, Rules, RulesTxn,
    Shape, UntapQuestion, Viewer,
};
use mtg_contracts::kir::{Cond, Node, Past, SetExpr};
use std::borrow::Cow;

/// CR 608.2c: "A nonland card: Create …" when the next step asks what kind of
/// card this discard moved.
fn discard_reward(txn: &RulesTxn, task: &kir::Task) -> Option<String> {
    let (root, _) = txn.resolving_node(txn.kernel_root().ok()?).ok()?;
    let Node::If {
        condition:
            Cond::Exists {
                set:
                    SetExpr::Past {
                        of: Past::Step { id },
                        reached: None,
                        filter,
                    },
            },
        then,
        otherwise: None,
    } = offers::next_step(txn, task)?.unnamed()
    else {
        return None;
    };
    if root.kept_at(task.path()) != Some(*id) {
        return None;
    }
    let card = nouns::object_noun(filter, "card")?.one(false);
    let words = menu::counted_words(then.verb()?, &[])?;
    Some(format!("{}: {words}", capital(&card)))
}

fn describe_setup(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    rules: Option<&Decision<Rules>>,
    ctx: &mut DecisionContext,
    n: u32,
    mut name: Option<String>,
) -> Prompt {
    use Reason::*;
    let viewer = d.player;
    let mut commit = None;
    let mut empty = None;
    let mut verb = None;
    let mut direction = None;
    let (heading, prompt) = match &d.reason {
        Priority => ("Your priority", "Act or pass priority".into()),
        OpeningHand {
            bottom_if_mulligan, ..
        } => {
            // Setup finishes Bottom before the next Declare. This hand
            // already excludes the cards put back for previous mulligans.
            let count = txn.action_hand(viewer).len();
            for (c, l) in d.candidates.iter().zip(&mut ctx.candidates) {
                l.text = match c {
                    Candidate::Flag { flag: Flag::Keep } => format!("Keep {count}"),
                    _ if *bottom_if_mulligan == 0 => "Mulligan free".into(),
                    _ => format!("Mulligan −{bottom_if_mulligan}"),
                }
            }
            ctx.detail = Some(format!(
                "After a mulligan, put {bottom_if_mulligan} on the bottom."
            ));
            ("Opening hand", "Keep this hand?".into())
        }
        BottomOpening => {
            direction = Some(OrderDirection::BottomGroupTopFirst);
            commit = Some("Bottom");
            let order = if n > 1 {
                " · first above the rest"
            } else {
                ""
            };
            ("Opening hand", format!("Bottom {n}{order}"))
        }
        OpeningHandAction => {
            commit = Some("Use action");
            empty = Some("Finish actions");
            for (c, l) in d.candidates.iter().zip(&mut ctx.candidates) {
                if let Candidate::Object { object } = c
                    && let Ok(id) = txn.resolve_handle(viewer, object)
                    && let Ok(def) = txn.card_definition(id.card)
                    && let Some(action) = &def.opening_hand_action
                {
                    l.verb = Some(
                        match action {
                            mtg_contracts::OpeningHandAction::Reveal { .. } => "Reveal",
                            mtg_contracts::OpeningHandAction::BeginOnBattlefield => "Put into play",
                        }
                        .into(),
                    );
                }
            }
            ("Opening hand", "Use an opening hand action?".into())
        }
        CommanderReturn { destination, .. } => {
            // CR 903.3, 731.3: the card, which may leave as part of a pile.
            name = rules.and_then(|d| match d.reason {
                CommanderReturn { designation, .. } => {
                    Some(txn.physical_definition(designation).ok()?.name.clone())
                }
                _ => None,
            });
            for (c, l) in d.candidates.iter().zip(&mut ctx.candidates) {
                if matches!(
                    c,
                    Candidate::Flag {
                        flag: Flag::Destination
                    }
                ) {
                    l.text = choices::zone(*destination).into();
                }
            }
            ("Commander", "Where should your commander go?".into())
        }
        LegendRule { .. } => {
            name = ctx.candidates.first().map(|l| l.text.clone());
            verb = Some("Keep");
            // CR 704.5j: the card's name takes the heading's place.
            ("Legend rule", "Legend rule: choose one to keep".into())
        }
        _ => unreachable!("non-setup reason routed to turn::describe_setup"),
    };
    Prompt {
        heading,
        prompt,
        name,
        commit: commit.map(Cow::Borrowed),
        empty,
        verb,
        direction,
        place: None,
    }
}

pub(super) fn describe(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    rules: Option<&Decision<Rules>>,
    ctx: &mut DecisionContext,
    n: u32,
    mut name: Option<String>,
) -> Prompt {
    use Reason::*;
    let viewer = d.player;
    let frame = &txn.state.rules.frame;
    if matches!(
        d.reason,
        Priority
            | OpeningHand { .. }
            | BottomOpening
            | OpeningHandAction
            | CommanderReturn { .. }
            | LegendRule { .. }
    ) {
        return describe_setup(txn, d, rules, ctx, n, name);
    }
    let commit;
    let mut empty = None;
    let mut verb = None;
    let mut direction = None;
    let (heading, prompt) = match &d.reason {
        StayTapped => {
            verb = Some("Keep tapped");
            commit = verb;
            empty = Some(if n > 1 { "Untap all" } else { "Untap" });
            let prompt = match ctx.candidates.as_slice() {
                [one] => format!("Keep {} tapped?", one.text),
                _ => "Which of these stay tapped?".into(),
            };
            ("Untap step", prompt)
        }
        UntapStep { .. } => {
            verb = Some("Untap");
            commit = verb;
            let limits = match frame {
                Frame::UntapStep { choice } => match &choice.question {
                    UntapQuestion::Limits(limited) => limited.limits.as_slice(),
                    UntapQuestion::Stay { .. } => &[],
                },
                _ => &[],
            };
            if limits.len() > 1 {
                ctx.detail = Some(
                    limits
                        .iter()
                        .map(|limit| {
                            let names = limit
                                .members
                                .iter()
                                .filter_map(|&id| {
                                    let handle = txn.handle_for(viewer, id).ok()?;
                                    Some(object_candidate_text(txn, viewer, &handle, false))
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            format!("Up to {} among {names}", limit.maximum)
                        })
                        .collect::<Vec<_>>()
                        .join(" · "),
                );
            }
            let prompt = if limits.len() == 1 {
                counted("Untap", n, "permanent")
            } else {
                "Choose the next untap".into()
            };
            ("Untap step", prompt)
        }
        Discard | ResolveDiscard => {
            commit = Some("Discard");
            if matches!(d.reason, Discard) {
                let hand = txn.action_hand(viewer).len();
                name = Some(format!(
                    "Hand {hand} · Discard to {}",
                    hand.saturating_sub(n as usize)
                ));
            } else if let Frame::Kernel { task } = frame {
                ctx.detail = discard_reward(txn, task);
                // A player action (e.g. Tempt) has no object binding.
                if let Some(binding) = task.action_parent(txn).ok().flatten()
                    && binding.action == mtg_contracts::kir::KeywordAction::Connive
                {
                    let id = binding.participant.object;
                    if txn.current(id).is_err() {
                        name = Some(departed_label(txn, &binding.participant).text);
                    } else if let Ok(handle) = txn.handle_for(viewer, id) {
                        name = Some(object_candidate_text(txn, viewer, &handle, false));
                        ctx.about = Some(handle);
                    }
                }
            }
            let may_keep = matches!(&d.shape, Shape::Pick { slots, .. }
                if slots.first().is_some_and(|slot| slot.min == 0));
            let verb = if may_keep { "Discard up to" } else { "Discard" };
            ("Discard", counted(verb, n, "card"))
        }
        OrderTriggers => {
            commit = Some("Stack");
            direction = Some(OrderDirection::ResolvesLastFirst);
            ("Triggers", "Choose the order triggers resolve".into())
        }
        _ => unreachable!("non-turn reason routed to turn::describe"),
    };
    Prompt {
        heading,
        prompt,
        name,
        commit: commit.map(Cow::Borrowed),
        empty,
        verb,
        direction,
        place: None,
    }
}
