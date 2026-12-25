use super::*;

/// Whether a price is paid with objects.
fn gives_things(pay: &kir::Pay) -> bool {
    (pay.price.0.iter())
        .flat_map(|cost| cost.terms.iter())
        .any(|term| matches!(term, kir::CostTerm::Things(_) | kir::CostTerm::The { .. }))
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
            | V::LetLook { .. }
            | V::Permit { .. }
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
        Node::Pay(pay) => gives_things(pay),
        _ => false,
    })
}

/// CR 118.12: the fallback runs on either a decline or an impossible choice.
pub(crate) fn optional_or(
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
                of: kir::Past::Step { id },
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
        over: kir::Domain::players(player),
        body: Box::new(body(PlayerExpr::Is {
            who: Ref::BoundVar { id: var },
        })),
    }
}

/// CR 608.2d: whether `step`'s printed "may" is part of its own question: a
/// payment, a card to play, new targets, a choice of none, or the sentences
/// that lower as one with it (CR 701.20a).
pub(crate) fn asks_itself(step: &ast::Effect) -> bool {
    use ast::Effect as E;
    match step {
        E::PayCost(_)
        | E::PlayCard(_)
        | E::ChooseNewTargets(_)
        | E::ChooseObject(_)
        | E::ScanLibrary(_)
        | E::GrantPlayPermission(_) => true,
        // CR 107.1c: "may draw up to two cards" is the one question how many.
        E::Draw(draw) => {
            matches!(&*draw.amount, ast::Amount::Chosen(_))
                && (draw.decided_by.as_ref()).is_none_or(|by| *by == draw.who)
        }
        E::PutCounters(put) => crate::rules::member_placement(put).is_some(),
        _ => crate::references::is_payment(step),
    }
}

/// CR 608.2d: `chooser` may do `node`: the one question of a printed "may".
/// CR 101.4: each member of a group answers before anything happens.
pub(crate) fn offer(vars: &VarIds, chooser: PlayerExpr, node: Node) -> Result<Node, Failure> {
    if chooser.is_group() {
        return group_may::lower(vars, chooser, node);
    }
    let mut asked = Ok(());
    let offered = with_decider(vars, chooser.clone(), |decider| {
        let mut node = node;
        if decider != chooser {
            group_may::act(&mut node, &chooser, &decider);
        }
        optional(decider, Box::new(node)).unwrap_or_else(|failure| {
            asked = Err(failure);
            Node::Seq(vec![])
        })
    });
    asked.map(|()| offered)
}

/// CR 608.2d: `chooser`'s optional `node`, or the one choice of hidden
/// cards that folds the may into its selection. The one rule for a printed
/// "may": peeled sentence control and the card moves it doesn't reach.
pub(crate) fn optional(chooser: PlayerExpr, node: Box<Node>) -> Result<Node, Failure> {
    // Several players answer one by one ([`offer`]).
    if chooser.is_group() {
        return reject("optional_chooser");
    }
    // The one who may do it is the one who picks what it is done to, unless
    // the text names another.
    if let Node::Choose {
        chooser: kir::ChoiceBy::Decision { player, .. },
        ..
    } = &*node
        && player.is_you()
        && *player != chooser
        && node.fixed_battlefield_choice().is_none()
    {
        return reject("optional_picker");
    }
    // CR 107.1c: "any number of" and "up to" already take none.
    if matches!(node.verb(), Some(
        kir::Verb::Sacrifice { player, up_to: true, .. }
        | kir::Verb::Discard { player, up_to: true, .. }
    ) if *player == chooser)
    {
        return Ok(*node);
    }
    // CR 107.1c: the empty selection declines this one offer.
    if node.free_choice() == Some(&chooser) {
        return Ok(*node);
    }
    // CR 608.2d: "you may put a card from your hand", your graveyard, among
    // the milled cards or those exiled with this is the one choice of those
    // cards; choosing none declines. A separate yes/no question would tell
    // other seats whether a hidden card matched (CR 402.3). This is the only
    // "may" fold for it: the picks themselves set 0 only for "up to".
    if let Node::Choose {
        var,
        chooser: kir::ChoiceBy::Decision { player, .. },
        domain:
            kir::ChoiceDomain::Objects {
                set:
                    set @ (SetExpr::Past {
                        of:
                            kir::Past::Step { .. } | kir::Past::Linked { .. } | kir::Past::Event { .. },
                        ..
                    }
                    | SetExpr::Matching {
                        zone:
                            kir::ZoneExpr::Hand { .. }
                            | kir::ZoneExpr::Graveyard { .. }
                            | kir::ZoneExpr::Graveyards,
                        ..
                    }),
                minimum,
                maximum,
                together,
            },
        body,
        keep: None,
    } = &*node
        && *player == chooser
    {
        // CR 118.3, 118.12: declining must not allow partial payment.
        // Only a single required pick can become a range starting at zero.
        if *minimum != kir::Amount::fixed(0) && *maximum != kir::Amount::fixed(1) {
            return reject("optional_pick_count");
        }
        return Ok(Node::Choose {
            var: *var,
            chooser: kir::ChoiceBy::decision(player.clone()),
            domain: kir::ChoiceDomain::Objects {
                set: set.clone(),
                minimum: kir::Amount::fixed(0),
                maximum: maximum.clone(),
                together: together.clone(),
            },
            body: body.clone(),
            keep: None,
        });
    }
    // "From your hand or graveyard": the pick from either place declines.
    let picks = |node: &Node| {
        matches!(
            node,
            Node::Choose {
                domain: kir::ChoiceDomain::Objects {
                    set: SetExpr::Matching {
                        zone: kir::ZoneExpr::Hand { .. } | kir::ZoneExpr::Graveyard { .. },
                        ..
                    },
                    ..
                },
                ..
            }
        )
    };
    if let Node::Choose {
        domain: kir::ChoiceDomain::Instructions { options, .. },
        ..
    } = &*node
        && options.iter().all(picks)
    {
        let mut node = *node;
        if let Node::Choose {
            domain:
                kir::ChoiceDomain::Instructions {
                    options,
                    may_be_impossible,
                },
            ..
        } = &mut node
        {
            *may_be_impossible = true;
            for option in options {
                *option = optional(chooser.clone(), Box::new(option.clone()))?;
            }
        }
        return Ok(node);
    }
    Ok(Node::Optional {
        chooser,
        up_to: false,
        node,
    })
}
