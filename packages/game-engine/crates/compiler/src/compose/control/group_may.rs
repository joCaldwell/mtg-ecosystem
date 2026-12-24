//! CR 101.4, 608.2d, 608.2f: "each player/each opponent may [act]".
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Each live member of the group answers yes or no in APNAP order; the
//! members who said yes then act together, once (`ChoiceBy::Each` over a
//! `ChoiceDomain::Players` of the one member, bound as the accepted set).
use super::*;

/// The printed group that decides a resolving "may", if it is one.
pub(super) fn chooser(site: &Site<'_>, path: &str) -> Option<PlayerExpr> {
    group(site, path)
}

impl Site<'_> {
    /// CR 118.12a: the group whose every member the payment condition at
    /// `path` asks: the one the sentence's instruction acts on.
    pub(super) fn group_asked(&self, path: &str) -> Result<Option<PlayerExpr>, Failure> {
        let who = format!("{path}/who");
        let refs = self.resolution.block_refs(self.index)?;
        Ok(refs.iter().find_map(|entry| match entry {
            RefEntry::Ref(row) if row.path == who => match &*row.r#ref {
                ResolvedRef::BoundVar(member) => group(self, &member.id),
                _ => None,
            },
            _ => None,
        }))
    }
}

fn group(site: &Site<'_>, path: &str) -> Option<PlayerExpr> {
    match crate::resolution::AbilityPaths::operands(site.typed).player(path)? {
        ast::PlayerRef::EachPlayer(_) => Some(PlayerExpr::EachPlayer),
        ast::PlayerRef::EachOpponent(_) => Some(PlayerExpr::opponents(site.context)),
        _ => None,
    }
}

/// `body`, whose steps each act as `group`, performed by the members who
/// accept.
pub(super) fn lower(vars: &VarIds, group: PlayerExpr, body: Node) -> Result<Node, Failure> {
    let mut body = body;
    // CR 101.4a, 608.2d: each player's own pick of one is the whole question:
    // picking none declines, and a yes/no would tell what a hand holds.
    if let Node::Choose {
        chooser:
            kir::ChoiceBy::Each {
                players,
                decider: None,
                ..
            },
        domain: kir::ChoiceDomain::Objects {
            minimum, maximum, ..
        },
        ..
    } = &mut body
        && *players == group
    {
        if *maximum != kir::Amount::fixed(1) {
            return reject("optional_group_pick");
        }
        *minimum = kir::Amount::fixed(0);
        return Ok(body);
    }
    let (member, accepted, filter) = (vars.bind(), vars.bind(), vars.bind());
    let bound = |id| PlayerExpr::Is {
        who: Ref::BoundVar { id },
    };
    let acting = PlayerExpr::Where {
        players: Box::new(group.clone()),
        var: filter.id(),
        condition: Box::new(Cond::Among {
            player: bound(filter.id()),
            players: bound(accepted.id()),
        }),
    };
    let steps = match &mut body {
        Node::Seq(steps) => steps.as_mut_slice(),
        step => std::slice::from_mut(step),
    };
    for step in steps {
        let Node::Do(verb) = step else {
            return reject("optional_group_shape");
        };
        if !act(verb, &group, &acting) {
            return reject("optional_group_member_read");
        }
    }
    Ok(Node::Choose {
        var: accepted.id(),
        chooser: kir::ChoiceBy::Each {
            member: member.id(),
            players: group,
            decider: None,
        },
        domain: kir::ChoiceDomain::Players {
            players: bound(member.id()),
            minimum: kir::Amount::fixed(0),
            maximum: kir::Amount::fixed(1),
        },
        body: Box::new(body),
    })
}

/// Make `acting` the player who performs `verb`, which `group` performs as
/// printed. False when another player performs it, or when an operand this
/// match does not prove independent of the group could read a member: a
/// verb or field not listed here is refused, never passed through.
pub(super) fn act(verb: &mut Verb, group: &PlayerExpr, acting: &PlayerExpr) -> bool {
    let actor = match verb {
        Verb::Draw { player, amount }
        | Verb::GainLife { player, amount }
        | Verb::LoseLife { player, amount }
        | Verb::SetLife { player, amount }
        | Verb::Mill { player, amount }
            if same_for_all(amount) =>
        {
            player
        }
        Verb::Discard {
            player,
            amount,
            up_to: false,
            random: _,
            what: None,
        } if amount.as_ref().is_none_or(same_for_all) => player,
        Verb::Shuffle { player } => player,
        Verb::CreateTokens {
            controller,
            parts,
            tapped: _,
            attacking: None,
            counters,
        } if counters.is_empty()
            && parts.iter().all(|part| {
                let kir::TokenSpec::Recipe(recipe) = &part.token else {
                    return false;
                };
                [&recipe.power, &recipe.toughness]
                    .into_iter()
                    .flatten()
                    .chain([&part.count])
                    .all(same_for_all)
            }) =>
        {
            controller
        }
        Verb::Search { player, search } => {
            let kir::SearchSpec {
                filter,
                maximum,
                to,
                group: None,
                reveal: _,
            } = search
            else {
                return false;
            };
            if !filter.characteristics_only() || !same_for_all(maximum) {
                return false;
            }
            match to {
                kir::Destination::Battlefield {
                    controller,
                    tapped: _,
                    counters,
                    attacking: None,
                    face: kir::EntryFace::Front,
                    attached: None,
                    changes: _,
                } if counters.is_empty() && controller == group => *controller = acting.clone(),
                kir::Destination::OwnerHand | kir::Destination::OwnerGraveyard => {}
                _ => return false,
            }
            player
        }
        _ => return false,
    };
    let performs = actor == group;
    if performs {
        *actor = acting.clone();
    }
    performs
}

/// An amount that names no player and no earlier step, so it is one number
/// for every member.
fn same_for_all(amount: &kir::Amount) -> bool {
    matches!(
        amount,
        kir::Amount::Fixed { .. }
            | kir::Amount::Var {
                of: Ref::AnnouncedX
            }
    )
}
