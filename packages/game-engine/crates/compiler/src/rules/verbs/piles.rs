//! CR 700.3a–d: a pile is a subset of the revealed cards, in place.
//! Its complement includes every other card, even when either pile is empty.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{ChoiceBy, ChoiceDomain, Node};

pub(super) struct Split {
    pool: u32,
    count: u32,
    separator: Box<ast::PlayerRef>,
    chooser: Option<Box<ast::PlayerRef>>,
}

fn reject(detail: &str) -> Failure {
    step("separate-piles", detail)
}

/// Consume the linked instructions in order across sentence boundaries.
/// A partial run cannot emit a choice or escape its enclosing control.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    pending: &mut Option<Split>,
    effect: &ast::Effect,
) -> Result<(), Failure> {
    match (pending.take(), effect) {
        (None, ast::Effect::SeparatePiles(split)) => {
            reads_only(effect, &["who", "what", "piles"])?;
            if [&split.piles.0, &split.piles.1]
                .iter()
                .any(|pile| pile.facing == Some(ast::EffectTurnFaceFace::Down))
            {
                return Err(reject("face_down"));
            }
            match split.what.as_ref() {
                ast::ObjectRef::Them(_) => {}
                ast::ObjectRef::That(that)
                    if that.plural.is_some()
                        && that.filter.cls == Some(ast::ObjectFilterCls::Card)
                        && crate::operands::lower_card_filter(&that.filter)?.is_empty() => {}
                _ => return Err(reject("whole_reveal")),
            }
            let (pool, _) =
                crate::references::inspection(&split.what).ok_or_else(|| reject("inspection"))?;
            let count = cx
                .program
                .instructions
                .iter()
                .rev()
                .find_map(|instruction| match instruction {
                    Instruction::Kernel {
                        source_block,
                        node:
                            Node::Inspect {
                                var,
                                visibility: kir::InspectVisibility::Public,
                                source:
                                    kir::InspectSource::LibraryTop {
                                        player,
                                        count,
                                        until: None,
                                    },
                                ..
                            },
                    } if *source_block == cx.source_block && *var == pool && player.is_you() => {
                        Some(*count)
                    }
                    _ => None,
                })
                .ok_or_else(|| reject("public_prefix"))?;
            *pending = Some(Split {
                pool,
                count,
                separator: split.who.clone(),
                chooser: None,
            });
        }
        (Some(mut split), ast::Effect::ChoosePile(choice)) if split.chooser.is_none() => {
            reads_only(effect, &["who"])?;
            split.chooser = Some(choice.who.clone());
            *pending = Some(split);
        }
        (Some(split), ast::Effect::Simultaneous(group)) => {
            reads_only(effect, &["steps"])?;
            let [hand, grave] = group.steps.as_slice() else {
                return Err(reject("paired_moves"));
            };
            let ast::ObjectRef::Variant(pile) = moved(hand, ast::Zone::Hand)? else {
                return Err(reject("hand_pile"));
            };
            if !matches!(moved(grave, ast::Zone::Graveyard)?, ast::ObjectRef::Rest(rest)
                if rest.of.is_none() && rest.exclude.is_none())
            {
                return Err(reject("other_pile"));
            }
            let chooser = match (pile.as_ref(), split.chooser.as_deref()) {
                (ast::ObjectRefVariant::Choice(choice), None) => &*choice.who,
                (ast::ObjectRefVariant::Chosen(_), Some(who)) => who,
                _ => return Err(reject("chooser")),
            };
            let node = decide(cx, &split.separator, |separator| {
                let chosen = cx.vars.bind();
                let pile = |var, except| SetExpr::Revealed {
                    var,
                    filter: kir::Pred::default(),
                    except,
                };
                let a = pile(chosen.id(), None);
                let b = pile(split.pool, Some(chosen.id()));
                // CR 608.2c,f: one event per group in written order.
                let option = |hand, grave| {
                    Node::Seq(vec![
                        Node::Do(Verb::Move {
                            what: hand,
                            to: Destination::OwnerHand,
                        }),
                        Node::Do(Verb::Move {
                            what: grave,
                            to: Destination::OwnerGraveyard,
                        }),
                    ])
                };
                let body = decide(cx, chooser, |player| {
                    Ok(Node::Choose {
                        var: cx.vars.bind().id(),
                        chooser: ChoiceBy::decision(player),
                        domain: ChoiceDomain::Instructions {
                            options: vec![option(a.clone(), b.clone()), option(b, a)],
                        },
                        body: Box::new(Node::Seq(vec![])),
                    })
                })?;
                Ok(Node::Choose {
                    var: chosen.id(),
                    chooser: ChoiceBy::decision(separator),
                    domain: ChoiceDomain::Objects {
                        set: pile(split.pool, None),
                        minimum: Amount::fixed(0),
                        maximum: Amount::fixed(i64::from(split.count)),
                    },
                    body: Box::new(body),
                })
            })?;
            cx.program.instructions.push(Instruction::Kernel {
                node,
                source_block: cx.source_block,
            });
        }
        _ => return Err(reject("paired_moves")),
    }
    Ok(())
}

fn moved(effect: &ast::Effect, zone: ast::Zone) -> Result<&ast::ObjectRef, Failure> {
    reads_only(effect, &["what", "to"])?;
    match effect {
        ast::Effect::MoveZone(m) if reveal::own_zone(&m.to, zone) => Ok(&m.what),
        _ => Err(reject("destination")),
    }
}

/// CR 608.2d: the controller names an opponent at the point of that decision.
fn decide(
    cx: &StepCx<'_>,
    who: &ast::PlayerRef,
    body: impl FnOnce(PlayerExpr) -> Result<Node, Failure>,
) -> Result<Node, Failure> {
    let you = PlayerExpr::you(cx.context);
    match who {
        ast::PlayerRef::You(_) => body(you),
        ast::PlayerRef::AnOpponent(_) => {
            let players = cx.vars.bind();
            let member = cx.vars.bind();
            let bound = |id| PlayerExpr::Is {
                who: Ref::BoundVar { id },
            };
            Ok(Node::Choose {
                var: players.id(),
                chooser: ChoiceBy::decision(you),
                domain: ChoiceDomain::Players {
                    players: PlayerExpr::opponents(cx.context),
                    minimum: Amount::fixed(1),
                    maximum: Amount::fixed(1),
                },
                body: Box::new(Node::ForEach {
                    var: member.id(),
                    over: kir::Domain::Players {
                        players: bound(players.id()),
                    },
                    body: Box::new(body(bound(member.id()))?),
                }),
            })
        }
        _ => Err(reject("player")),
    }
}
