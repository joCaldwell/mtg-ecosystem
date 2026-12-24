//! Distributed player/object action checks, `kept_step`, and reflexive `performed_producer`.
use crate::Quantity;
use crate::kir::{
    Amount, Atom, AttackEntry, ChoiceBy, ChoiceDomain, DamageTo, Destination, EntryFace, Node,
    Past, PlayerExpr, Ref, SetExpr, StepRole, TokenPart, TokenSpec, Verb, ZoneExpr,
    move_result_zone,
};

/// CR 609.3, 701.9, 701.21: these group actions settle a player
/// projection even when nobody can act. An admitted destination redirect
/// preserves the discard or sacrifice action (CR 614.6).
pub fn group_movement_player(verb: &Verb) -> Option<&PlayerExpr> {
    let (player, amount) = match verb {
        Verb::Discard {
            player,
            amount,
            up_to: false,
            random: false,
            what: None,
        } => (player, amount),
        Verb::Sacrifice {
            player,
            count,
            up_to: false,
            what:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                },
        } => (player, count),
        _ => return None,
    };
    (amount.as_ref().and_then(Amount::as_fixed) == Some(&Quantity::from(1))
        && (*player == PlayerExpr::EachPlayer || player.is_opponents_of_you()))
    .then_some(player)
}

/// CR 101.4, 118.12a: each member decides about a price of their own, and one
/// action answers for whoever paid or didn't. Members follow one another.
pub fn asks_each_player(var: u32, body: &Node) -> bool {
    let Node::Seq(steps) = body else {
        return false;
    };
    matches!(steps.as_slice(), [pay, next]
        if matches!(pay.bought(next), Some((pay, _, act))
            if pay.who == PlayerExpr::Is { who: Ref::BoundVar { id: var } }
                && distributes_player_actions(var, act)))
}

/// CR 608.2e–f: the straight-line player bodies the executor can perform
/// one action at a time, across all members. A draw's count, settled by
/// an earlier step or read from the member, is fixed for every member
/// before the first of them draws in APNAP order (CR 121.2c, 608.2h).
pub fn distributes_player_actions(var: u32, body: &Node) -> bool {
    let member = |player: &PlayerExpr| matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if *id == var);
    let attacks_member = |attack: &Option<AttackEntry>| {
        matches!(attack,
            Some(AttackEntry::Player { player: Ref::BoundVar { id } }
                | AttackEntry::Chosen { player: Some(Ref::BoundVar { id }) }) if *id == var)
    };
    let steps = match body {
        Node::Seq(steps) => steps.as_slice(),
        body => std::slice::from_ref(body),
    };
    !steps.is_empty()
        && steps.iter().all(|step| {
            let Some(verb) = step.verb() else { return false };
            match verb {
                // CR 608.2c: each member creates its tokens, or you create
                // tokens attacking that member or their planeswalker (CR 508.4).
                Verb::CreateTokens {
                    controller,
                    parts,
                    attacking,
                    ..
                } if parts.iter().all(|part| matches!(part.token, TokenSpec::Recipe(_))) => member(controller) || controller.is_you() && attacks_member(attacking),
                Verb::CreateTokens { controller, parts, attacking, .. } if matches!(TokenPart::sole_copy(parts), Some(TokenSpec::Copy { original: Ref::Source, .. })) =>
                    controller.is_you() && (attacking.is_none() || matches!(attacking,
                        Some(AttackEntry::Chosen { player: Some(Ref::BoundVar { id }) }) if *id == var)),
                // Only source copies report separate object sets by member.
                // The ordinary projection walk also requires dominance.
                Verb::SetCombatRules { .. } | Verb::Continuous(_) =>
                    verb.member_result().and_then(|id| kept_step(steps, id)).is_some_and(|step|
                        matches!(step.verb(), Some(Verb::CreateTokens { parts, .. }) if TokenPart::sole_copy(parts).is_some())),
                // CR 702.144a, 707.10: the member copies the spell.
                Verb::CopyStackObject { copier, .. } => member(copier),
                // CR 121.2c, 608.2h: each member's count is read before
                // the first draw; the members then draw in APNAP order.
                Verb::Draw { player, amount } => {
                    member(player)
                        && (settled_player_quantity(amount)
                            || crate::kir::check::member_amount(var, amount))
                }
                Verb::Discard { player, amount, .. }
                | Verb::Sacrifice {
                    player,
                    count: amount,
                    ..
                } => {
                    member(player)
                        && amount
                            .as_ref()
                            .is_none_or(|amount| amount.as_fixed().is_some())
                }
                // CR 120.3, 608.2h: once a hit's amount reads the member,
                // the step is read once per member, so every hit deals its
                // amount only to that member and what they control.
                Verb::Damage { hits, .. } => {
                    hits.iter().all(|hit| hit.amount.as_fixed().is_some())
                        || hits.iter().all(|hit| {
                            (hit.amount.as_fixed().is_some()
                                || crate::kir::check::member_amount(var, &hit.amount))
                                && hit.to.iter().all(|to| member_recipient(var, to))
                        })
                }
                Verb::LoseLife { player, amount } | Verb::SetLife { player, amount } => {
                    member(player)
                        && (amount.as_fixed().is_some()
                            || crate::kir::check::member_amount(var, amount))
                }
                Verb::GainLife { player, amount } | Verb::Mill { player, amount, .. } => {
                    member(player) && amount.as_fixed().is_some()
                }
                _ => false,
            }
        })
        && steps
            .iter()
            .filter(|step| matches!(step.verb(), Some(Verb::CreateTokens { .. })))
            .count()
            <= 1
}

/// CR 120.3, 608.2f, 608.2h: the object bodies the executor performs as
/// one simultaneous event with one reader per member: damage the member
/// deals, each hit's amount fixed or read from that member; your fixed
/// number of token copies of the member (CR 707.2); or the member's return
/// to the battlefield under its owner's control (CR 110.2a). Every other
/// object body is performed member by member.
pub fn distributes_object_actions(var: u32, body: &Node) -> bool {
    let member = |original: &Ref| matches!(original, Ref::BoundVar { id } if *id == var);
    match body.unnamed() {
        Node::Do(Verb::Move {
            what: SetExpr::One { object },
            to:
                Destination::Battlefield {
                    face: EntryFace::Front | EntryFace::Transformed,
                    controller: PlayerExpr::OwnerOf { object: owner },
                    ..
                },
        }) => member(object) && member(owner),
        Node::Do(Verb::Damage {
            source: Ref::BoundVar { id },
            hits,
            ..
        }) => {
            *id == var
                && !hits.is_empty()
                && hits.iter().all(|hit| {
                    hit.amount.as_fixed().is_some()
                        || crate::kir::check::member_amount(var, &hit.amount)
                })
        }
        Node::Do(Verb::CreateTokens {
            controller,
            parts,
            tapped: false,
            attacking: None,
            counters,
        }) => {
            controller.is_you()
                && counters.is_empty()
                && matches!(parts.as_slice(), [TokenPart { count, token: TokenSpec::Copy { original, .. } }]
                    if count.as_fixed().is_some() && member(original))
        }
        _ => false,
    }
}

/// A damage recipient that is the member bound as `var`, or the
/// permanents that member controls.
fn member_recipient(var: u32, to: &DamageTo) -> bool {
    let member = PlayerExpr::Is {
        who: Ref::BoundVar { id: var },
    };
    match to {
        DamageTo::Attacked { .. } => false,
        DamageTo::Ref {
            who: Ref::BoundVar { id },
        } => *id == var,
        DamageTo::Objects {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        } => filter
            .0
            .iter()
            .any(|atom| matches!(atom, Atom::ControlledBy { player } if *player == member)),
        _ => false,
    }
}

fn settled_player_quantity(amount: &Amount) -> bool {
    match amount {
        Amount::Fixed { .. }
        | Amount::Var {
            of:
                Ref::Past {
                    of: Past::Kept { .. },
                    role: StepRole::Amount,
                    ..
                },
        } => true,
        Amount::Difference {
            minuend,
            subtrahend,
        } => settled_player_quantity(minuend) && settled_player_quantity(subtrahend),
        _ => false,
    }
}

/// The member of `steps` that saves the entry `id`.
pub fn kept_step(steps: &[Node], id: u32) -> Option<&Node> {
    steps.iter().find(|step| step.kept() == Some(id))
}

/// Why an instruction cannot be the event of a "When you do" trigger
/// ([`performed_producer`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerformedRejection {
    /// Not a direct or optional action. A payment is its own event
    /// (CR 118.12, 603.12a), with no verb.
    Producer,
    /// The verb's result amount has not been checked to count its action.
    Verb,
    /// Not the ability controller's own action.
    Actor,
}

impl PerformedRejection {
    /// The checker's and the compiler's shared name.
    pub fn detail(self) -> &'static str {
        match self {
            Self::Producer => "reflexive trigger producer",
            Self::Verb => "reflexive trigger performed verb",
            Self::Actor => "reflexive trigger actor",
        }
    }
}

/// CR 603.12, 603.12a: the action `node` performs, when "When you do"
/// may read it as the trigger event: the ability controller's own direct
/// or optional action whose result amount counts how much of it happened.
/// The one rule for the compiler, the checker and core.
///
/// * Created tokens, however many a replacement made (CR 111.1, 614.1).
/// * Cards milled: as many as possible (CR 701.17b-c).
/// * Permanents sacrificed or cards discarded, a redirected one included
///   (CR 701.9a, 701.21a, 614.6).
/// * Cards drawn (CR 121.2), permanents tapped (CR 701.26a), damage dealt
///   (CR 120.8), and counters put or removed (CR 122.1).
/// * Objects moved to exile, the battlefield or their owners' hands: only
///   those that reached the verb's destination (CR 608.2c, 614.6).
///
/// The action may be on objects the controller first chooses. Any other verb
/// or destination rejects by name until its amount is checked.
pub fn performed_producer(node: &Node) -> Result<&Verb, PerformedRejection> {
    let mut node = node.unnamed();
    let verb = loop {
        let (yours, inner) = match node {
            Node::Do(verb) => break verb,
            Node::Optional {
                chooser: actor,
                up_to: false,
                node,
            }
            | Node::Attempt { actor, node } => (actor.is_you(), node),
            // CR 603.12: with a false condition nothing was performed.
            Node::If {
                then,
                otherwise: None,
                ..
            } => (true, then),
            Node::Choose {
                chooser,
                domain: ChoiceDomain::Objects { .. },
                body,
                ..
            } => (
                matches!(chooser, ChoiceBy::Decision { player, .. } if player.is_you()),
                body,
            ),
            _ => return Err(PerformedRejection::Producer),
        };
        if !yours {
            return Err(PerformedRejection::Actor);
        }
        node = inner;
    };
    let own = match verb {
        Verb::CreateTokens { controller, .. } => controller.is_you(),
        Verb::Mill { player, .. }
        | Verb::Sacrifice { player, .. }
        | Verb::Discard { player, .. }
        | Verb::Draw { player, .. } => player.is_you(),
        // CR 608.2c: the resolving ability's controller does it.
        Verb::Tap { .. }
        | Verb::PutCounters { .. }
        | Verb::RemoveCounters { .. }
        | Verb::Damage { .. } => true,
        Verb::Move {
            to: Destination::OwnerHand,
            ..
        } => true,
        Verb::Move { to, .. } if move_result_zone(to).is_some() => true,
        _ => return Err(PerformedRejection::Verb),
    };
    if own {
        Ok(verb)
    } else {
        Err(PerformedRejection::Actor)
    }
}

/// CR 400.7, 608.2c: the zone of the one movement the performed `verb` leaves
/// with its trigger, when it is a move whose object is found there.
pub fn performed_movement(verb: &Verb) -> Option<ZoneExpr> {
    match verb {
        // An object the player chose is known only by what the move did.
        Verb::Move {
            what: SetExpr::One { object },
            to,
        } if !matches!(object, Ref::BoundVar { .. }) => move_result_zone(to),
        _ => None,
    }
}
