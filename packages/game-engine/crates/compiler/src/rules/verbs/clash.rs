//! CR 701.30: "clash with an opponent" and "clash with defending player".
//! Both reveal the top card of their library, say in APNAP order whether it
//! goes to the top or the bottom, and both cards are put there (701.30c).
//! Who revealed the higher mana value wins (701.30d): with no card there is
//! nothing to win with and nothing to beat. Your win comes last, where the
//! instruction leaves it for "if you win" ([`kir::Node::done_by`]).
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{ChoiceBy, ChoiceDomain, Cond, Node};

const BOTTOM: &str = "bottom";

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    clash: &ast::EffectClash,
) -> Result<Instruction, Failure> {
    reads_only(s, &["who", "with"])?;
    if !matches!(*clash.who, ast::PlayerRef::You(_)) {
        return Err(step("clash", "who"));
    }
    let node = match &*clash.with {
        with @ ast::PlayerRef::AnOpponent(_) => {
            choose_object::decide(cx, with, None, |cx, other| Ok(contest(cx, other)))?
        }
        with @ ast::PlayerRef::DefendingPlayer(_) => {
            let other = pilot_player(cx, with)?;
            contest(cx, other)
        }
        _ => return Err(step("clash", "with")),
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}

fn contest(cx: &mut StepCx<'_>, other: PlayerExpr) -> Node {
    let you = PlayerExpr::you(cx.context);
    let (yours, theirs) = (cx.vars.bind(), cx.vars.bind());
    let sides = [(&other, &theirs, &yours), (&you, &yours, &theirs)];
    let revealed = |var: u32| SetExpr::Revealed {
        var,
        filter: kir::Pred::default(),
        except: None,
    };
    let (place, asked, holder) = (cx.vars.bind(), cx.vars.bind(), cx.vars.bind());
    // CR 101.4: a player with no card has nothing to place.
    let placing = sides.iter().map(|(player, own, _)| PlayerExpr::Where {
        players: Box::new((*player).clone()),
        var: holder.id(),
        condition: Box::new(Cond::Exists {
            set: revealed(own.id()),
        }),
    });
    let players = PlayerExpr::Union {
        members: placing.collect(),
    };
    let moves = sides.iter().map(|(player, own, _)| Node::If {
        condition: Cond::Among {
            player: (*player).clone(),
            players: PlayerExpr::Where {
                players: Box::new((*player).clone()),
                var: holder.id(),
                condition: Box::new(Cond::ChoseWord {
                    of: Ref::Answer {
                        of: kir::Answered::Var { id: place.id() },
                        by: Some(kir::By::Var { id: holder.id() }),
                    },
                    word: BOTTOM.into(),
                }),
            },
        },
        then: Box::new(Node::Do(Verb::Move {
            what: revealed(own.id()),
            to: kir::Destination::library(kir::LibraryPlace::Bottom),
        })),
        otherwise: None,
    });
    let placed = Node::Choose {
        var: place.id(),
        chooser: ChoiceBy::each(asked.id(), players),
        domain: ChoiceDomain::Words {
            words: vec!["top".into(), BOTTOM.into()],
        },
        body: Box::new(Node::Seq(moves.collect())),
        keep: None,
    };
    let value = |var: u32| Amount::Total {
        set: revealed(var),
        stat: kir::Stat::ManaValue,
    };
    let wins = sides.iter().map(|(player, own, rival)| Node::If {
        condition: Cond::All {
            conditions: vec![
                Cond::Exists {
                    set: revealed(own.id()),
                },
                Cond::Not {
                    condition: Box::new(Cond::All {
                        conditions: vec![
                            Cond::Exists {
                                set: revealed(rival.id()),
                            },
                            Cond::Compare {
                                left: value(rival.id()),
                                cmp: kir::Cmp::AtLeast,
                                right: value(own.id()),
                            },
                        ],
                    }),
                },
            ],
        },
        then: Box::new(Node::Perform {
            actor: holder.id(),
            participant: match player {
                PlayerExpr::Is { who } => *who,
                _ => unreachable!("one player clashes"),
            },
            action: kir::KeywordAction::WinClash,
            body: Box::new(Node::Seq(vec![])),
        }),
        otherwise: None,
    });
    let look = |var: u32, player: &PlayerExpr, body: Node| Node::Inspect {
        var,
        viewer: player.clone(),
        source: kir::InspectSource::LibraryTop {
            player: player.clone(),
            count: Amount::fixed(1),
            until: None,
        },
        visibility: kir::InspectVisibility::Public,
        body: Box::new(body),
    };
    let body = Node::Seq(std::iter::once(placed).chain(wins).collect());
    look(yours.id(), &you, look(theirs.id(), &other, body))
}
