use super::super::events;
use super::*;

/// CR 603.2, 608.2c: the participants the printed event actually names.
pub(super) fn trigger_player_mentions(
    paths: &AbilityPaths<'_>,
    trigger: &ast::Trigger,
    at: &str,
) -> Vec<(Participant, String)> {
    use ast::{PlayerRef, Trigger, TriggerDealsDamageTo, TriggerVariant37Whose, TurnOwner};
    use mtg_contracts::kir::EventPlayerRole as Role;
    let named = |who: &PlayerRef| {
        matches!(
            who,
            PlayerRef::APlayer(_)
                | PlayerRef::AnOpponent(_)
                | PlayerRef::EnchantedPlayer(_)
                | PlayerRef::ChosenPlayer(_)
        )
    };
    if let Trigger::EventGated(gated) = trigger {
        return trigger_player_mentions(paths, &gated.event, &format!("{at}/event"));
    }
    // CR 603.2c: one alternative occurred, so a participant every branch
    // names is one player ("whenever an opponent casts or copies …, they").
    // Each branch's mention names it, and a participant only some branches
    // name is no mention.
    if let Trigger::AnyOf(any) = trigger {
        if any.grouping.is_some() {
            return Vec::new();
        }
        let branches: Vec<_> = any
            .events
            .iter()
            .enumerate()
            .map(|(index, event)| {
                trigger_player_mentions(paths, event, &format!("{at}/events/{index}"))
            })
            .collect();
        let common = |named: &Result<Candidate, &'static str>| {
            named.is_ok()
                && branches
                    .iter()
                    .all(|branch| branch.iter().any(|(player, _)| player.who == *named))
        };
        return branches
            .iter()
            .flatten()
            .filter(|(player, _)| common(&player.who))
            .cloned()
            .collect();
    }
    let participant = match trigger {
        Trigger::TapsForMana(tap) if tap.who.as_deref().is_some_and(named) => {
            Some(("who", Role::ActivatingPlayer))
        }
        Trigger::Cast(cast) if named(&cast.who) => Some(("who", Role::Caster)),
        Trigger::Copy(copy) if named(&copy.who) => Some(("who", Role::Caster)),
        // CR 116.2a: the player who played the land.
        Trigger::Plays(plays) if named(&plays.who) => Some(("who", Role::Caster)),
        Trigger::Draws(draws) if named(&draws.who) => Some(("who", Role::DrawingPlayer)),
        Trigger::Activate(activated) if named(&activated.who) => {
            Some(("who", Role::ActivatingPlayer))
        }
        Trigger::Discards(event) if named(&event.who) => Some(("who", Role::ActingPlayer)),
        Trigger::Cycle(event) if named(&event.who) => Some(("who", Role::ActingPlayer)),
        Trigger::Sacrifices(event) if named(&event.who) => Some(("who", Role::ActingPlayer)),
        Trigger::CoinFlip(event) if named(&event.who) => Some(("who", Role::ActingPlayer)),
        Trigger::GainsLife(event) if named(&event.who) => Some(("who", Role::ActingPlayer)),
        Trigger::LosesLife(event) if named(&event.who) && event.grouping.is_none() => {
            Some(("who", Role::ActingPlayer))
        }
        Trigger::PlayerDealtDamage(event) if named(&event.who) && event.grouping.is_none() => {
            Some(("who", Role::DamagedPlayer))
        }
        event if events::acting_player(event).is_some_and(named) => {
            Some(("who", Role::ActingPlayer))
        }
        Trigger::Mills(event) if event.who.as_deref().is_some_and(named) => {
            Some(("who", Role::ActingPlayer))
        }
        // CR 115.1: "an opponent controls" names the targeting player.
        Trigger::BecomesTarget(targeted)
            if targeted.of.control == Some(ast::ObjectFilterControl::Opponent) =>
        {
            Some(("of", Role::TargetingPlayer))
        }
        Trigger::PlayerBecomesTarget(targeted)
            if targeted.of.control == Some(ast::ObjectFilterControl::Opponent) =>
        {
            Some(("of", Role::TargetingPlayer))
        }
        Trigger::PlayerAttacks(attack)
            if named(&attack.who) || events::another_player(&attack.who) =>
        {
            Some(("who", Role::AttackingPlayer))
        }
        // CR 508.1b, 508.5: the player attacked, or whose planeswalker is
        // ("one of your opponents or a planeswalker they control").
        Trigger::Attacks(attack)
            if matches!(attack.whom.as_deref(), Some([ast::AmountCounterCountOn::PlayerRef(who), ..])
                if named(who) && events::attack_player(who).is_some()) =>
        {
            Some(("whom/0", Role::DefendingPlayer))
        }
        Trigger::DealsDamage(damage)
            if events::damage_to_opponent(damage)
                || matches!(damage.to.as_deref(), Some(TriggerDealsDamageTo::PlayerRef(who)) if matches!(**who, PlayerRef::EnchantedPlayer(_)))
                || (damage.recipients.is_none()
                    && damage.to.as_deref() == Some(&TriggerDealsDamageTo::Any)) =>
        {
            Some(("to", Role::DamagedPlayer))
        }
        Trigger::Variant37(phase)
            if matches!(
                &*phase.whose,
                TriggerVariant37Whose::TurnOwner(TurnOwner::EachPlayer | TurnOwner::EachOpponent)
            ) || matches!(&*phase.whose, TriggerVariant37Whose::PlayerRef(who)
                if matches!(**who, PlayerRef::EnchantedPlayer(_) | PlayerRef::ChosenPlayer(_)) || events::host_of(who).is_some()) =>
        {
            Some(("whose", Role::ActivePlayer))
        }
        _ => None,
    };
    // CR 508.3e: only a declaration per attacked player names one
    // destination. Keep both mentions when the attacker is also named.
    let attacked = match trigger {
        Trigger::PlayerAttacks(attack)
            if attack.per == ast::TriggerPlayerAttacksPer::Declaration
                && attack.whom_grouping.is_none()
                && attack.whom_permanents.is_none()
                && attack.whom.as_deref().is_some_and(named) =>
        {
            Some(("whom", Role::DefendingPlayer))
        }
        _ => None,
    };
    // CR 603.2, 603.10a: the event description itself can name its
    // object's controller as the event occurred.
    let controller = (paths
        .filter(&format!("{at}/what/filter"))
        .is_some_and(|filter| {
            filter.control == Some(ast::ObjectFilterControl::Opponent)
                || matches!(
                    filter.controlled_by.as_deref(),
                    Some(PlayerRef::EnchantedPlayer(_))
                )
        }))
    .then_some(())
    .and_then(|()| match trigger {
        // CR 508.1a: one player declared all of them.
        Trigger::Attacks(_) | Trigger::AttacksAndIsntBlocked(_) if trigger.grouped() => {
            Some(("what", Role::AttackingPlayer))
        }
        _ => (!trigger.grouped()).then_some(("what", Role::ControllerOfEventObject)),
    });
    participant
        .into_iter()
        .chain(attacked)
        .chain(controller)
        .map(|(field, role)| {
            let who = Ok(Candidate::Named(kernel_player_ref(role)));
            let player = Participant {
                who,
                reach: Reach::Text,
            };
            (player, format!("{at}/{field}"))
        })
        .collect()
}
