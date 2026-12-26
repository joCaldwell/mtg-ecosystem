//! Structural reference reads used by the compiler's antecedent proof.
//! Only operands of verbs that move the object between zones count (CR 400.7).

use super::*;

/// An exact reference anywhere in the action's operands is enough to
/// make a later pronoun unsafe (CR 608.2c, 701.6a, 701.8a, 701.21a).
pub(super) fn names(verb: &Verb, named: Ref) -> bool {
    match verb {
        Verb::Move { what, to } => {
            set_names(what, named)
                || matches!(to, Destination::Battlefield { controller, .. }
                    if player_names(controller, named))
        }
        Verb::Destroy { what, .. } => set_names(what, named),
        Verb::Counter { what, .. } => *what == named,
        Verb::Sacrifice {
            player,
            count,
            what,
            ..
        } => {
            player_names(player, named)
                || count
                    .as_ref()
                    .is_some_and(|count| amount_names(count, named))
                || set_names(what, named)
        }
        _ => false,
    }
}

fn player_names(player: &PlayerExpr, named: Ref) -> bool {
    match player {
        PlayerExpr::Is { who }
        | PlayerExpr::ControllerOf { object: who }
        | PlayerExpr::OwnerOf { object: who } => *who == named,
        PlayerExpr::OpponentsOf { player }
        | PlayerExpr::Where {
            players: player, ..
        } => player_names(player, named),
        PlayerExpr::Union { members } => members.iter().any(|player| player_names(player, named)),
        PlayerExpr::Targets { slot } => named == Ref::target(*slot),
        PlayerExpr::EachPlayer => false,
    }
}

fn zone_names(zone: &ZoneExpr, named: Ref) -> bool {
    match zone {
        ZoneExpr::Graveyard { of }
        | ZoneExpr::Hand { of }
        | ZoneExpr::Library { of }
        | ZoneExpr::Command { of } => player_names(of, named),
        ZoneExpr::Anywhere
        | ZoneExpr::Battlefield
        | ZoneExpr::Graveyards
        | ZoneExpr::Exile
        | ZoneExpr::Stack
        | ZoneExpr::NotBattlefield => false,
    }
}

fn set_names(set: &SetExpr, named: Ref) -> bool {
    match set {
        SetExpr::One { object } | SetExpr::Pool { pool: object } => *object == named,
        SetExpr::Matching { zone, filter } => zone_names(zone, named) || pred_names(filter, named),
        SetExpr::DamageSources { filter } => pred_names(filter, named),
        SetExpr::Without { from, less } => {
            set_names(from, named) || less.iter().any(|set| set_names(set, named))
        }
        SetExpr::Past {
            filter, reached, ..
        } => {
            pred_names(filter, named)
                || reached.as_ref().is_some_and(|zone| zone_names(zone, named))
        }
        SetExpr::Union { parts } => parts.iter().any(|part| set_names(part, named)),
        // The compact indices carry no explicit Ref operand.
        SetExpr::Targets { .. } | SetExpr::TappedFor { .. } => false,
    }
}

fn pred_names(pred: &Pred, named: Ref) -> bool {
    pred.0.iter().any(|atom| match atom {
        Atom::ControlledBy { player } | Atom::OwnedBy { player } | Atom::CommanderOf { player } => {
            player_names(player, named)
        }
        Atom::SharesValue { set, .. } => set_names(set, named),
        Atom::Power { value, .. }
        | Atom::Toughness { value, .. }
        | Atom::ManaValue { value, .. } => amount_names(value, named),
        Atom::Related { source, .. } => source.as_ref() == Some(&named),
        Atom::Is { object } | Atom::IsNot { object } | Atom::AttachedTo { host: object } => {
            *object == named
        }
        Atom::AnyOf { alternatives } => alternatives.iter().any(|pred| pred_names(pred, named)),
        Atom::Not { is } | Atom::Attached { to: is } => pred_names(is, named),
        Atom::Targets { things, .. } => things.iter().any(|kind| pred_names(&kind.is, named)),
        Atom::From { source } => pred_names(source, named),
        Atom::Type { .. }
        | Atom::AnyType { .. }
        | Atom::Subtype { .. }
        | Atom::Supertype { .. }
        | Atom::ManaCostX {}
        | Atom::Layout { .. }
        | Atom::Named { .. }
        | Atom::Color { .. }
        | Atom::Chosen { .. }
        | Atom::Parity { .. }
        | Atom::History { .. }
        | Atom::Marked { .. }
        | Atom::Tapped
        | Atom::Untapped
        | Atom::FaceUp
        | Atom::FaceDown
        | Atom::Attacking { .. }
        | Atom::Unblocked
        | Atom::Blocking { .. }
        | Atom::Blocked { .. }
        | Atom::Token
        | Atom::Keyword { .. }
        | Atom::Counters { .. }
        | Atom::Equipped
        | Atom::Enchanted
        | Atom::BackFaceUp
        | Atom::Has { .. }
        | Atom::Modified => false,
    })
}

fn amount_names(amount: &Amount, named: Ref) -> bool {
    match amount {
        Amount::Var { of }
        | Amount::StatOf { object: of, .. }
        | Amount::CountersOn { object: of, .. }
        | Amount::BlockersOf { object: of, .. } => *of == named,
        Amount::Count { set }
        | Amount::Distinct { set, .. }
        | Amount::MostAlike { set, .. }
        | Amount::Total { set, .. } => set_names(set, named),
        // CR 608.2h: the set read and the value read of each member.
        Amount::Greatest { over, of, .. } | Amount::Least { over, of, .. } => {
            matches!(over, Domain::Objects { set } if set_names(set, named))
                || amount_names(of, named)
        }
        Amount::Times { of, .. } | Amount::Fraction { of, .. } => amount_names(of, named),
        Amount::Sum { terms } | Amount::GreaterOf { terms } => {
            terms.iter().any(|term| amount_names(term, named))
        }
        Amount::Difference {
            minuend,
            subtrahend,
        } => amount_names(minuend, named) || amount_names(subtrahend, named),
        Amount::Devotion { player, .. }
        | Amount::LifeOf { player }
        | Amount::Party { player }
        | Amount::StartingLife { player }
        | Amount::CommanderIdentityColors { player }
        | Amount::PlayerMark { player, .. }
        | Amount::PlayerCounters { player, .. } => player_names(player, named),
        Amount::UpkeepsInControl { object, player } => {
            *object == named || player_names(player, named)
        }
        Amount::CostPayments { .. }
        | Amount::Mutations {}
        | Amount::Fixed { .. }
        | Amount::SpellTargets { .. }
        | Amount::History { .. }
        | Amount::CountPlayers { .. }
        | Amount::Votes { .. }
        | Amount::AbilityUses { .. }
        | Amount::Share { .. } => false,
    }
}
