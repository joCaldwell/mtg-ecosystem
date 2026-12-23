use super::*;

/// A body whose every verb searches or shuffles `player`'s own library.
fn own_library(node: &Node, player: &PlayerExpr) -> bool {
    use kir::Verb;
    match node.unnamed() {
        Node::Seq(nodes) => nodes.iter().all(|node| own_library(node, player)),
        Node::Do(Verb::Search { player: p, search }) => {
            p == player && search.from == kir::SelectionZone::Library
        }
        Node::Do(Verb::Shuffle { player: p }) => p == player,
        _ => false,
    }
}

/// Whether `node` moves no object between zones: it is built only from
/// verbs that change players, counters, status, mana or permissions, and
/// payments of mana or life. A sacrifice or discard payment (CR 701.21,
/// 701.9), a subject choice, and any shape not listed here may move one.
pub(in super::super) fn keeps_objects(node: &Node) -> bool {
    match node.unnamed() {
        Node::Do(verb) => matches!(
            verb,
            kir::Verb::GainLife { .. }
                | kir::Verb::LoseLife { .. }
                | kir::Verb::SetLife { .. }
                | kir::Verb::ExchangeLife { .. }
                | kir::Verb::ExchangeControl { .. }
                | kir::Verb::Tap { .. }
                | kir::Verb::Untap { .. }
                | kir::Verb::PutCounters { .. }
                | kir::Verb::GiveCounters { .. }
                | kir::Verb::RemoveCounters { .. }
                | kir::Verb::AddMana { .. }
                | kir::Verb::GrantPlay { .. }
                | kir::Verb::SetDesignation { .. }
                | kir::Verb::SetDayNight { .. }
        ),
        Node::Seq(nodes) => nodes.iter().all(keeps_objects),
        Node::If {
            then, otherwise, ..
        } => keeps_objects(then) && otherwise.as_deref().is_none_or(keeps_objects),
        Node::Optional { node, .. } | Node::Attempt { node, .. } => keeps_objects(node),
        Node::UnlessPays { payment, node, .. } | Node::IfPays { payment, node, .. } => {
            matches!(
                payment,
                ResolutionCost::Mana { .. }
                    | ResolutionCost::PayLife { .. }
                    | ResolutionCost::RemovePlayerCounters { .. }
            ) && keeps_objects(node)
        }
        _ => false,
    }
}

/// CR 400.7, 608.2c: whether performing `node` may put any object into a
/// zone, so that a later read of an announced target may not find the
/// object it named. This covers moves by explicit reference, by filter and
/// by mass, and costs paid with objects. Every verb is classified, so a new
/// verb must be decided here. Delayed and reflexive programs trigger only
/// after this resolution (CR 603.3).
pub(super) fn may_move(node: &Node) -> bool {
    use kir::Verb as V;
    node.any_along(kir::Edges::RESOLUTION, &mut |node| match node {
        Node::Do(verb) => match verb {
            V::CopyStackObject { .. }
            | V::ReturnFromLinkedExile
            | V::Draw { .. }
            | V::Destroy { .. }
            | V::Move { .. }
            | V::CreateTokens { .. }
            | V::Mill { .. }
            | V::ExileLibraryTop { .. }
            | V::Play { .. }
            | V::Discard { .. }
            | V::Sacrifice { .. }
            | V::Search { .. }
            | V::Counter { .. }
            | V::PartitionLibraryTop { .. } => true,
            // CR 702.26b, d: no zone change, but a later read treats a
            // phased-out permanent as though it doesn't exist.
            V::PhaseOut { .. } => true,
            // CR 725.1b: every spell on the stack is exiled.
            V::EndTurn {} => true,
            // CR 800.4a: a player who loses the game leaves it with every
            // object they own.
            V::GameResult { .. } => true,
            // CR 707.12: a card copy is a new object; no object moves.
            V::CopyCard { .. } => false,
            // CR 114.1: an emblem is created in the command zone; no object
            // moves.
            V::CreateEmblem { .. } => false,
            // CR 704.3: damage is acted on by state-based actions, which
            // are not checked while a spell or ability resolves.
            V::RetargetStackObject { .. }
            | V::AddPhases { .. }
            | V::AddTurns { .. }
            | V::LoseMana { .. }
            | V::Skip { .. }
            | V::ClearStatus { .. }
            | V::SetDesignation { .. }
            | V::SetDayNight { .. }
            | V::GainLife { .. }
            | V::LoseLife { .. }
            | V::SetLife { .. }
            | V::ExchangeLife { .. }
            | V::ExchangeControl { .. }
            | V::Fight { .. }
            | V::Damage { .. }
            | V::Tap { .. }
            | V::Untap { .. }
            | V::GiveCounters { .. }
            | V::RemovePlayerCounters { .. }
            | V::PutCounters { .. }
            | V::AddExistingCounters { .. }
            | V::SetClassLevel { .. }
            | V::DesignateObjects { .. }
            | V::TransferCounters { .. }
            | V::RemoveCounters { .. }
            | V::GrantPlay { .. }
            | V::AddMana { .. }
            | V::AdditionalLandPlays { .. }
            | V::Attach { .. }
            | V::Continuous { .. }
            | V::SetCombatRules { .. }
            | V::InstallReplacement { .. }
            | V::InstallRule { .. }
            | V::ChangeFace { .. }
            | V::Shuffle { .. } => false,
        },
        Node::UnlessPays { payment, .. } | Node::IfPays { payment, .. } => match payment {
            ResolutionCost::Object { .. } => true,
            ResolutionCost::Mana { .. }
            | ResolutionCost::TapSource
            | ResolutionCost::PayLife { .. }
            | ResolutionCost::RemovePlayerCounters { .. }
            | ResolutionCost::RemoveSourceCounters { .. }
            | ResolutionCost::PlaceCounters { .. }
            | ResolutionCost::RemoveChosenCounters { .. }
            | ResolutionCost::Loyalty { .. } => false,
        },
        _ => false,
    })
}

/// Whether `node`, or a step of its sequence, is a condition.
fn conditional_step(node: &Node) -> bool {
    match node.unnamed() {
        Node::If { .. } => true,
        Node::Seq(members) => members.iter().any(conditional_step),
        _ => false,
    }
}

/// CR 118.12: the fallback runs on either a decline or an impossible choice.
pub(in super::super) fn optional_or(
    id: u32,
    chooser: PlayerExpr,
    action: Node,
    fallback: Node,
) -> Result<Node, Failure> {
    let chosen = optional(chooser, Box::new(action))?;
    // A hidden-card selection can fold its may into the selection (CR 402.3).
    if !kir::records_decision(&chosen) {
        return reject("instead_choice_selection");
    }
    Ok(on_decline(id, chosen, fallback))
}

/// CR 118.12: read the actual choice, saved as `id`, in its own sequence,
/// where the decision exists even when the action was impossible.
pub(super) fn on_decline(id: u32, chosen: Node, fallback: Node) -> Node {
    let declined = Node::If {
        condition: Cond::Not {
            condition: Box::new(Cond::Past {
                of: kir::Past::Kept { id },
                is: kir::StepDecision::Accepted,
            }),
        },
        then: Box::new(fallback),
        otherwise: None,
    };
    Node::Seq(vec![chosen.keep(id), declined])
}

/// CR 608.2h, 605.3a: measure the event object's controller once,
/// before asking or activating mana abilities. The task saves the member.
pub(crate) fn with_decider(
    vars: &VarIds,
    player: PlayerExpr,
    body: impl FnOnce(PlayerExpr) -> Node,
) -> Node {
    if !matches!(
        player,
        PlayerExpr::ControllerOf {
            object: Ref::EventObject { .. }
        }
    ) {
        return body(player);
    }
    let member = vars.bind();
    let var = member.id();
    Node::ForEach {
        var,
        over: kir::Domain::Players { players: player },
        body: Box::new(body(PlayerExpr::Is {
            who: Ref::BoundVar { id: var },
        })),
    }
}

/// CR 608.2d: `chooser`'s optional `node`, or the one choice of hidden
/// cards that folds the may into its selection. The one rule for a printed
/// "may": peeled sentence control and the card moves it doesn't reach.
pub(crate) fn optional(chooser: PlayerExpr, node: Box<Node>) -> Result<Node, Failure> {
    // CR 608.2d: one named player decides; the kernel checker
    // admits who (`kir::check`, optional chooser). CR 800.4a,
    // 800.4g: a departed chooser who would search or shuffle
    // only their own library has none left, so any reassigned
    // choice performs nothing.
    if !matches!(chooser, PlayerExpr::Is { .. }) && !own_library(&node, &chooser) {
        return reject("optional_chooser");
    }
    // CR 107.1c: the empty selection declines this one offer.
    if node.tap_choice() == Some(&chooser) {
        return Ok(*node);
    }
    // CR 608.2d, 402.3: "you may put/return [cards] from your
    // hand or graveyard" is the one choice of those cards, where
    // choosing none declines. A separate yes/no question would
    // tell other seats whether a hidden card matched.
    if let Node::Do(Verb::Search { player, search }) = &*node
        && search.from != kir::SelectionZone::Library
        && chooser == *player
    {
        let mut search = search.clone();
        search.optional = true;
        return Ok(Node::Do(Verb::Search {
            player: player.clone(),
            search,
        }));
    }
    // CR 608.2d: "you may put a card from among the milled cards", or a card
    // exiled with this, is the one choice of those cards; choosing none declines. This is the only
    // "may" fold for it: selection::earlier_cards sets 0 only for "up to".
    if let Node::Choose {
        var,
        chooser: kir::ChoiceBy::Decision { player },
        domain:
            kir::ChoiceDomain::Objects {
                set: set @ (SetExpr::Past { .. } | SetExpr::LinkedExile { .. }),
                maximum,
                ..
            },
        body,
    } = &*node
        && *player == chooser
    {
        return Ok(Node::Choose {
            var: *var,
            chooser: kir::ChoiceBy::Decision {
                player: player.clone(),
            },
            domain: kir::ChoiceDomain::Objects {
                set: set.clone(),
                minimum: kir::Amount::fixed(0),
                maximum: maximum.clone(),
            },
            body: body.clone(),
        });
    }
    // A printed "may" over a condition, alone or as a step, is not
    // offered: the kernel asks an `Optional` over an `If` without
    // reading its condition, which is only the private match's
    // question (`compose::inspection`, CR 402.3), made after this.
    if conditional_step(&node) || !kir::optional_feasible(&node) {
        return reject("optional_feasibility");
    }
    Ok(Node::Optional {
        chooser,
        up_to: false,
        node,
    })
}
