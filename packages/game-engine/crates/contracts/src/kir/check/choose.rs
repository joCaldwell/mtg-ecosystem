//! Resolution choices (CR 608.2d): who chooses, from what, and what the
//! enclosing body may read of the result.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! - `random_vote`: random outcomes (coins, dice, random picks) and votes.
//! - `each`: per-player choices (`ChoiceBy::Each`), opt-ins and per-player object picks.
//! - `objects`: decided object choices (`ChoiceDomain::Objects`) and bound audits.
//! - `values`: decided value, instruction, player, and division choices.
//! - `patterns`: `Node` choice-shape queries (one chosen player and pile partitions).
use super::*;

mod each;
mod objects;
mod patterns;
mod random_vote;
mod values;

impl Walk<'_, '_> {
    /// One `Node::Choose`, as [`Walk::node`] checks it.
    pub(super) fn choose(&mut self, node: &Node, in_control: bool) -> Result<(), KirError> {
        // CR 607.2d: the permanent whose triggered ability chose keeps the
        // answer, which nothing in the same resolution reads.
        if let Node::Choose {
            keep: Some(link),
            domain,
            chooser,
            body,
            ..
        } = node
            && !self.scan
            && (self.env.context != Context::Triggered
                || self.env.source_zone != FunctioningZone::Battlefield
                || domain.answer().is_none()
                || self.env.links.kept(*link) != domain.answer()
                || !matches!(chooser, ChoiceBy::Decision { player, .. } if player.is_you())
                || **body != Node::Seq(vec![]))
        {
            return unaudited("a kept choice");
        }
        if let Node::Choose {
            keep: None,
            domain: ChoiceDomain::Value { kind },
            body,
            ..
        } = node
            && !self.scan
            && kind.kind().is_some()
            && **body == Node::Seq(vec![])
        {
            return unaudited("a value nothing reads");
        }
        // An answer nobody else may see is kept until a cost reveals it, or
        // given beside the others' and revealed with them.
        if let Node::Choose {
            keep,
            domain,
            chooser,
            ..
        } = node
            && !self.scan
            && chooser.is_secret()
            && !match chooser {
                ChoiceBy::Each { vote, .. } => {
                    !vote && matches!(domain, ChoiceDomain::Words { .. })
                }
                _ => keep.is_some(),
            }
        {
            return unaudited("a secret choice");
        }
        match node {
            // CR 608.2d: "choose an opponent at random".
            Node::Choose {
                var,
                chooser: ChoiceBy::Random { player },
                domain:
                    ChoiceDomain::Players {
                        players,
                        minimum,
                        maximum,
                    },
                body,
                ..
            } if player.is_you() && node.chosen_player().is_some() => self.choose_players(
                node, *var, player, players, minimum, maximum, body, in_control,
            ),
            // CR 705.1-705.2, 706.1a, 608.2d: a random outcome asks nobody.
            // The controller flips a coin, rolls a die (CAP-10 slices
            // 5.5-5.6), or picks objects at random from a public set. A
            // flip or roll reads as a number, never as a value an object
            // has; a pick binds the objects it took.
            Node::Choose {
                var,
                chooser: ChoiceBy::Random { player },
                domain,
                body,
                ..
            } => self.choose_random(*var, player, domain, body),
            // CR 701.38a-b: each player still in the game votes for one of
            // two named words, in turn order from the controller (every
            // admitted "starting with" text says "you"). The tally is bound
            // for the body, which is performed once and reads it only
            // through `Amount::Votes`.
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Each {
                        member,
                        players,
                        decider: None,
                        start: Some(start),
                        vote: true,
                        ..
                    },
                domain: ChoiceDomain::Words { words },
                body,
                ..
            } => self.choose_vote(*var, *member, players, start, words, body),
            // CR 701.38a, 701.38b: or for one of the objects of a public set.
            // The body reads those with the most votes, ties included.
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Each {
                        member,
                        players: players @ PlayerExpr::EachPlayer,
                        decider: None,
                        start: Some(start),
                        vote: true,
                        ..
                    },
                domain:
                    domain @ ChoiceDomain::Objects {
                        minimum, maximum, ..
                    },
                body,
                ..
            } if start.is_you()
                && minimum.as_fixed() == Some(&Quantity::from(1))
                && maximum == minimum =>
            {
                self.choose_each_objects(*var, *member, players, None, domain, body)
            }
            // CR 101.4, 608.2d, 608.2f: "each player may [act]". Each live
            // member says yes or no in APNAP order; the members who said
            // yes are bound together as `var` for a body performed once.
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Each {
                        member,
                        players,
                        decider: None,
                        start: None,
                        vote: false,
                        ..
                    },
                domain:
                    ChoiceDomain::Players {
                        players:
                            PlayerExpr::Is {
                                who: Ref::BoundVar { id },
                            },
                        minimum,
                        maximum,
                    },
                body,
                ..
            } if id == member
                && minimum.as_fixed() == Some(&Quantity::zero())
                && maximum.as_fixed() == Some(&Quantity::from(1)) =>
            {
                self.choose_each_may(*var, players, body)
            }
            // CR 101.4: each player names a value of their own.
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Each {
                        players,
                        decider: None,
                        start: None,
                        vote: false,
                        ..
                    },
                domain: ChoiceDomain::Value { kind: value },
                body,
                ..
            } => self.choose_each_value(*var, players, value, body),
            // CR 608.2d: one of the named words for each player.
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Each {
                        players,
                        decider,
                        start: None,
                        vote: false,
                        ..
                    },
                domain: ChoiceDomain::Words { words },
                body,
                ..
            } => self.choose_each_word(*var, players, decider.as_ref(), words, body),
            // CR 101.4, 101.4b: one public choice of objects for each
            // player, in APNAP order, bound together for a body performed
            // once. A member's choice reads that member as `member`; the
            // body never does. With no `decider`, each member is the one who
            // puts the counters the body puts on what they chose (CR 122.6).
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Each {
                        member,
                        players,
                        decider,
                        start,
                        vote: false,
                        ..
                    },
                domain,
                body,
                ..
            } => {
                if let Some(start) = start {
                    self.control_player(start, true)?;
                }
                let decider = decider.as_ref();
                self.choose_each_objects(*var, *member, players, decider, domain, body)
            }
            Node::Choose {
                domain: ChoiceDomain::PerType { .. },
                ..
            } => kind("a per-type choice is made for each player"),
            Node::Choose {
                chooser: ChoiceBy::Each { vote: true, .. },
                ..
            }
            | Node::Choose {
                domain: ChoiceDomain::Words { .. },
                ..
            } => kind("named words are chosen for each player"),
            Node::Choose {
                domain:
                    ChoiceDomain::Value {
                        kind: ValueDomain::Coin { .. } | ValueDomain::Die { .. },
                    },
                ..
            } => kind("a coin is flipped and a die rolled, not chosen"),
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Decision {
                        player: chooser, ..
                    },
                domain: ChoiceDomain::Value { kind: value },
                body,
                ..
            } => self.choose_value(*var, chooser, value, body),
            Node::Choose {
                chooser:
                    ChoiceBy::Decision {
                        player: chooser, ..
                    },
                domain: ChoiceDomain::Instructions { options, .. },
                body,
                ..
            } => self.choose_instructions(chooser, options, body),
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Decision {
                        player: chooser, ..
                    },
                domain:
                    ChoiceDomain::Objects {
                        set: from,
                        minimum,
                        maximum,
                        together,
                    },
                body,
                ..
            } => {
                self.picked_together(from, together.as_ref(), minimum, maximum)?;
                self.choose_objects(node, *var, chooser, from, minimum, maximum, body)
            }
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Decision {
                        player: chooser, ..
                    },
                domain: ChoiceDomain::Pile { set, first },
                body,
                ..
            } => self.choose_pile(*var, chooser, set, *first, body),
            // CR 608.2d: players chosen together as the instruction
            // resolves, bound as one set the body reads by `var`.
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Decision {
                        player: chooser, ..
                    },
                domain:
                    ChoiceDomain::Players {
                        players,
                        minimum,
                        maximum,
                    },
                body,
                ..
            } => self.choose_players(
                node, *var, chooser, players, minimum, maximum, body, in_control,
            ),
            // CR 608.2d: the controller divides a total among any number of
            // the matching permanents as the instruction resolves; the body
            // puts (or moves, CR 122.5) each chosen member's share.
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Decision {
                        player: chooser, ..
                    },
                domain: ChoiceDomain::Division { among, total, .. },
                body,
                ..
            } => self.choose_division(*var, chooser, among, total, body),
            _ => unaudited("not a resolution choice"),
        }
    }
}

impl Domain {
    // CR 109.4, 608.2h: use the event appearance, never the successor
    // card, which can be in a graveyard or exile and have no controller.
    pub(super) fn event_controller(&self) -> bool {
        matches!(self, Self::Players {
            players: PlayerExpr::ControllerOf { object: Ref::EventObject { role } },
            ..
        } if *role != EventObjectRole::ZoneChangeSuccessor)
    }
}
