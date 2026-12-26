use super::super::events;
use super::*;
use crate::resolution::printed_events::{Branch, branches, only_events, shared};
use mtg_contracts::kir::EventPlayerRole as Role;

/// CR 603.2, 608.2c: the participants the printed event actually names.
pub(super) fn trigger_player_mentions(
    paths: &AbilityPaths<'_>,
    trigger: &ast::Trigger,
    at: &str,
) -> Vec<(Participant, String)> {
    let named = match trigger {
        ast::Trigger::Phase(phase) => (phase.whose.as_deref())
            .is_some_and(names_active)
            .then(|| (format!("{at}/whose"), Role::ActivePlayer))
            .into_iter()
            .collect(),
        trigger if !only_events(trigger) => vec![],
        // CR 603.2c: one alternative occurred, so a participant every
        // branch names is one player ("whenever an opponent casts or
        // copies …, they").
        trigger => {
            let branches: Vec<_> = (branches(trigger, at).iter())
                .map(|event| event_players(paths, event))
                .collect();
            shared(&branches)
        }
    };
    (named.into_iter())
        .map(|(at, role)| {
            let who = Ok(Candidate::Named(kernel_player_ref(role)));
            let player = Participant {
                who,
                reach: Reach::Text,
            };
            (player, at)
        })
        .collect()
}

fn names_active(whose: &ast::HappenedWhenWhose) -> bool {
    use ast::{HappenedWhenWhose as Whose, PlayerRef, TurnOwner};
    match whose {
        Whose::TurnOwner(whose) => {
            matches!(whose, TurnOwner::EachPlayer | TurnOwner::EachOpponent)
        }
        Whose::PlayerRef(who) => {
            matches!(
                **who,
                PlayerRef::EnchantedPlayer(_) | PlayerRef::ChosenPlayer(_)
            ) || events::host_of(who).is_some()
        }
    }
}

/// The players one event names, each by its place in it.
fn event_players(paths: &AbilityPaths<'_>, event: &Branch<'_>) -> Vec<(String, Role)> {
    use ast::{HappenedAct as Act, HappenedThing as Thing, HappenedWho as Who, PlayerRef};
    let Branch {
        at,
        of,
        what,
        other,
        ..
    } = event;
    let named =
        |who: &PlayerRef| crate::operands::event_player(who).is_some_and(|who| !who.is_you());
    let grouped = of.together.is_some();
    let mut players = vec![];
    if let Some(Who::PlayerRef(who)) = of.who.as_deref()
        && named(who)
        && !(grouped && of.act == Act::LosesLife)
    {
        players.push((format!("{at}/who"), Role::Actor));
    }
    // CR 115.1: "an opponent controls" names the targeting player.
    if of.act == Act::BecomesTarget
        && (of.by.as_deref())
            .is_some_and(|by| by.control == Some(ast::ObjectFilterControl::Opponent))
    {
        players.push((format!("{at}/by"), Role::Actor));
    }
    if let Some((path, Thing::Player(to))) = what
        && of.act == Act::IsDealtDamage
        && named(&to.who)
        && !grouped
    {
        players.push((path.clone(), Role::Other));
    }
    if let (Some(printed), Some((path, Thing::Player(to)))) = (&of.other, other)
        && named(&to.who)
    {
        let one = printed.together.is_none();
        let alone = !matches!(*printed.thing, Thing::AnyOf(_));
        let names = match of.act {
            // CR 508.1b, 508.5: the player attacked, or whose planeswalker is
            // ("one of your opponents or a planeswalker they control").
            Act::Attacks => events::attack_player(&to.who).is_some(),
            // CR 508.3b, e: only a declaration per attacked player names one
            // destination.
            Act::DeclaresAttack => one && alone,
            Act::DealsDamage => one,
            _ => false,
        };
        if names {
            players.push((path.clone(), Role::Other));
        }
    }
    // CR 603.2, 603.10a: the event description itself can name its object's
    // controller as the event occurred.
    if let Some((path, _)) = what
        && paths.filter(&format!("{path}/filter")).is_some_and(|what| {
            what.control == Some(ast::ObjectFilterControl::Opponent)
                || matches!(
                    what.controlled_by.as_deref(),
                    Some(PlayerRef::EnchantedPlayer(_))
                )
        })
    {
        players.extend(match (of.act, grouped) {
            // CR 508.1a: one player declared all of them.
            (Act::Attacks | Act::AttacksUnblocked, true) => Some((path.clone(), Role::Actor)),
            (_, true) => None,
            _ => Some((path.clone(), Role::ControllerOfEventObject)),
        });
    }
    players
}
