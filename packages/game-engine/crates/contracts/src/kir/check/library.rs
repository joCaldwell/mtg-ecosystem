//! Library verbs: shuffle, scry and surveil (CR 701.22-701.25),
//! mill and exile from the top.
//!
//! A library is a hidden zone (CR 401.2). Only the player who searches,
//! scries or surveils looks at its cards. Each player names its own library: "you", or the
//! last-known controller of one announced target (CR 608.2h), the
//! player Path to Exile-style text calls "its controller".
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Library;

impl VerbDesc for Library {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            // CR 607.2a: only an ability of the source exiles cards with it.
            Verb::ExileLibraryTop { linked: true, .. }
                if !walk.scan
                    && !matches!(walk.env.context, Context::Activated | Context::Triggered) =>
            {
                unaudited("linked library exile outside an ability of its object")
            }
            // CR 701.57a, 702.85a: the found cards are counted.
            Verb::ExileLibraryTop {
                player,
                amount,
                until: Some(until),
                linked: _,
            } => {
                walk.player(player)?;
                walk.amount(amount)?;
                if until.is_empty() || amount.as_fixed() != Some(&Quantity::from(1)) {
                    return unaudited("library exile until");
                }
                walk.pred(until)
            }
            Verb::Mill { player, amount }
            | Verb::ExileLibraryTop {
                player,
                amount,
                until: None,
                linked: _,
            }
            | Verb::PartitionLibraryTop { player, amount, .. } => {
                walk.player(player)?;
                walk.amount(amount)
            }
            Verb::Shuffle { player, except } => {
                walk.player(player)?;
                except.as_ref().map_or(Ok(()), |except| walk.set(except))
            }
            _ => foreign(verb),
        }
    }

    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError> {
        let Some((signature, operands)) = evaluated else {
            foreign(verb)
        };
        match operands {
            Evaluated::PlayerAmount { player, amount } => {
                walk.audit_player_amount(signature.verb, player, amount)
            }
            Evaluated::Shuffle { player, except } => {
                walk.audit_shuffle(player, except)?;
                Ok(Tiers::EXECUTES)
            }
            Evaluated::PartitionLibrary { player, amount, .. } => {
                walk.audit_look(player, amount)?;
                Ok(Tiers::EXECUTES)
            }
            _ => foreign(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::ExileLibraryTop { until, .. } => {
                out.insert(Capability::ExilePlayPermissionV1);
                if until.is_some() {
                    out.insert(Capability::LibraryExileUntilV1);
                }
            }
            Verb::Mill { amount, .. } => {
                out.insert(if amount.is_announced_x() {
                    Capability::AnnouncedXEffectsV1
                } else {
                    Capability::FixedMillProgramV1
                });
            }
            Verb::PartitionLibraryTop { .. } | Verb::Shuffle { .. } => {}
            _ => foreign(verb),
        }
    }
}

impl Walk<'_, '_> {
    /// A library operation acts on the controller's library, a target
    /// player's (CR 115.1), each player's own (CR 101.4), or the
    /// last-known controller's of a target whose controller the frame
    /// records (CR 608.2h). Returns true for a targeted player or target
    /// controller.
    pub(super) fn library_player(&self, player: &PlayerExpr) -> Result<bool, KirError> {
        match player {
            PlayerExpr::Is {
                who: Ref::Controller { .. },
            } => Ok(false),
            PlayerExpr::ControllerOf {
                object: Ref::Target { slot, .. },
            } if self.target_records_controller(*slot) => Ok(true),
            PlayerExpr::Is {
                who: Ref::Target { slot, .. },
            } if self.target_player(*slot) => Ok(true),
            // CR 101.4: each player, or each of your opponents, acts on
            // their own library.
            PlayerExpr::EachPlayer => Ok(false),
            PlayerExpr::Targets { .. } => Ok(true),
            PlayerExpr::OpponentsOf { player } if player.is_you() => Ok(false),
            // CR 608.2c: the members of such a group that meet a condition.
            PlayerExpr::Where { players, .. } if players.is_group() => self.library_player(players),
            // CR 701.23a: whoever searched their library in an earlier step.
            PlayerExpr::Is {
                who:
                    Ref::Past {
                        of: Past::Step { id },
                        role: StepRole::Player,
                        ..
                    },
            } if self.producer(*id).is_some_and(StepProducer::searched) => Ok(false),
            // CR 608.2h: the controller of the object a loop is at.
            PlayerExpr::ControllerOf {
                object: Ref::BoundVar { .. },
            } if self.names(player).is_ok() => Ok(true),
            _ => unaudited("library player"),
        }
    }

    /// CR 608.2h: the last-known controller of a target, the
    /// chooser Path to Exile-style text calls "its controller".
    pub(super) fn target_controller_chooser(&self, chooser: &PlayerExpr) -> bool {
        match chooser {
            PlayerExpr::ControllerOf {
                object: Ref::Target { slot, .. },
            } => self.target_records_controller(*slot),
            // CR 603.7c, 608.2h: the controller a departed target had.
            PlayerExpr::ControllerOf {
                object: Ref::BoundVar { .. },
            } => self.names(chooser).is_ok(),
            PlayerExpr::ControllerOf { object } => self.took_controller(object),
            _ => false,
        }
    }

    /// CR 115.1: `slot` targets a player, whose library the player searches
    /// and shuffles; an illegal target at resolution does nothing (608.2b).
    pub(super) fn target_player(&self, slot: u32) -> bool {
        self.target(slot).is_ok_and(TargetSpec::is_player)
    }

    /// Every verb of `node` searches or shuffles `player`'s own library.
    pub(super) fn own_library(node: &Node, player: &PlayerExpr) -> bool {
        match node {
            Node::Seq(nodes) => nodes.iter().all(|node| Self::own_library(node, player)),
            Node::Do(Verb::Shuffle { player: p, .. }) => p == player,
            Node::Inspect {
                source: InspectSource::Search { of, .. },
                ..
            } => of == player,
            _ => false,
        }
    }

    /// CR 701.24a: a player shuffles their own library.
    fn audit_shuffle(&self, player: &PlayerExpr, except: Option<&SetExpr>) -> Result<(), KirError> {
        // CR 701.24b: the found cards, which the searcher puts back.
        if let Some(except) = except
            && !(except.shown_cards())
                .and_then(|shown| self.inspected_zone(shown.var))
                .is_some_and(|zone| zone.player == *player && !zone.hand)
        {
            return unaudited("cards left out of a shuffle");
        }
        match player {
            // CR 108.3, 701.24a: an object put into its owner's library has
            // that library shuffled, whoever controlled the object.
            PlayerExpr::OwnerOf {
                object: Ref::Source,
            } => self.names(player),
            _ => self.library_player(player).map(drop),
        }
    }

    /// CR 701.20e, 701.22a, 701.25a: the controller privately looks at a
    /// fixed positive number, or a number the step measures (CR 608.2h; 0
    /// is no event, CR 701.22b, 701.25c), for an audited library procedure.
    fn audit_look(&self, player: &PlayerExpr, amount: &Amount) -> Result<(), KirError> {
        if self.library_player(player)? {
            return unaudited("look player");
        }
        if amount.as_fixed().is_some() {
            Self::fixed_at_least(amount, 1, "look amount")?;
        }
        if amount.as_fixed().is_some_and(|n| n.to_u32().is_none()) {
            return kind("look amount exceeds the card bound");
        }
        Ok(())
    }
}

/// Whether `body` begins by moving every card the inspection `var` showed to
/// `to`, and never reads those cards again. With several libraries shown,
/// "that card" and "the rest" would each be one per player, which no binding
/// holds; what follows may read only the move's result.
pub(super) fn moves_every_revealed_card(var: u32, body: &Node, to: &Destination) -> bool {
    match body.unnamed() {
        Node::Seq(steps) => steps.split_first().is_some_and(|(first, rest)| {
            moves_every_revealed_card(var, first, to)
                && rest
                    .iter()
                    .all(|step| bound_reads(step).is_some_and(|reads| !reads.contains(&var)))
        }),
        Node::Do(Verb::Move {
            what,
            to: destination,
        }) => what.shown_cards().is_some_and(|shown| shown.all_of(var)) && destination == to,
        _ => false,
    }
}
