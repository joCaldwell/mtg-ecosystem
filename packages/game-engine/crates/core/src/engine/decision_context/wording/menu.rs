//! CR 602.1a: what an activated ability does, in a menu's few words. These
//! are menu labels only; an optional question keeps its own words.
use super::*;
use mtg_contracts::kir::{
    Amount, Change, ColorsValue, CombatRequirement, DestroyedInstead, FaceChange, PlayAction,
    PlayerCounterKind, PlayerExpr, PlayerResult, Ref, ReplacementRule,
};

/// CR 606.4: a loyalty cost as printed: "+1", "0", "-3".
pub(super) fn loyalty(change: &Quantity) -> String {
    if *change > Quantity::zero() {
        format!("+{change}")
    } else {
        change.to_string()
    }
}

fn yours(player: &PlayerExpr) -> bool {
    matches!(
        player,
        PlayerExpr::Is {
            who: Ref::Controller { .. }
        }
    )
}

fn and_list(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// CR 613.1f: what a grant gives, every keyword named; a chosen colour or
/// a quality reads "protection".
fn given(change: &Change) -> Option<Vec<String>> {
    Some(match change {
        Change::PowerToughness { power, toughness } => {
            vec![format!(
                "{:+}/{:+}",
                power.as_fixed()?,
                toughness.as_fixed()?
            )]
        }
        Change::AddKeywords { keywords } => keywords.iter().map(keyword_name).collect(),
        Change::ColorProtection {
            colors: ColorsValue::Listed { .. },
        } => change
            .possible_keywords()
            .iter()
            .map(keyword_name)
            .collect(),
        Change::ColorProtection { .. } | Change::QualityProtection { .. } => {
            vec!["protection".into()]
        }
        _ => return None,
    })
}

fn continuous(changes: &[Change]) -> Option<String> {
    let mut gives = Vec::new();
    for change in changes {
        gives.extend(given(change)?);
    }
    (!gives.is_empty()).then(|| format!("Give {}", and_list(&gives)))
}

/// The first change alone, for a mix with no single "Give" reading.
fn first_change(changes: &[Change]) -> Option<String> {
    let change = changes.first()?;
    Some(
        match change {
            Change::PowerToughness { .. } => "Change power and toughness",
            Change::SetPowerToughness { .. } => "Set power and toughness",
            Change::SwitchPowerToughness => "Switch power and toughness",
            Change::Controller { .. } => "Change control",
            _ if change.grants_unquoted() || matches!(change, Change::GrantAbility { .. }) => {
                "Grant ability"
            }
            Change::RemoveAllAbilities { .. }
            | Change::RemoveKeywords { .. }
            | Change::ForbidKeywords { .. } => "Remove abilities",
            Change::Copy { .. } => "Copy",
            Change::Colors { .. } => "Change color",
            _ => "Change types",
        }
        .into(),
    )
}

/// The menu words for one instruction, or `None` when no short words are
/// true of it (the menu then reads "Use effect").
pub(super) fn verb_words(verb: &Verb) -> Option<String> {
    let one = |amount: &Amount| amount.as_fixed() == Some(&Quantity::from(1));
    Some(match verb {
        Verb::CopyStackObject { .. } | Verb::CopyCard { .. } => "Copy".into(),
        Verb::RetargetStackObject { .. } => "Change targets".into(),
        Verb::ReturnFromLinkedExile => "Return from exile".into(),
        Verb::Draw { amount, .. } if one(amount) => "Draw a card".into(),
        Verb::Draw { .. } => "Draw cards".into(),
        Verb::GainLife { .. } => "Gain life".into(),
        Verb::LoseLife { player, .. } if yours(player) => "Lose life".into(),
        Verb::LoseLife { .. } => "Make a player lose life".into(),
        Verb::GameResult {
            player,
            result: PlayerResult::Wins,
        } if yours(player) => "Win the game".into(),
        Verb::GameResult {
            player,
            result: PlayerResult::Loses,
        } if !yours(player) => "Make a player lose".into(),
        Verb::CreateEmblem { .. } => "Create emblem".into(),
        Verb::AddPhases { .. } => "Add phases".into(),
        Verb::Fight { .. } => "Fight".into(),
        Verb::Damage { .. } => "Deal damage".into(),
        Verb::Destroy { .. } => "Destroy".into(),
        Verb::Move { to, .. } => super::offers::destination(to).into(),
        Verb::Tap { .. } => "Tap".into(),
        Verb::Untap { .. } => "Untap".into(),
        Verb::PhaseOut { .. } => "Phase out".into(),
        Verb::GiveCounters { counter, .. } => match counter {
            PlayerCounterKind::Poison => "Give poison counters",
            PlayerCounterKind::Energy => "Give energy",
        }
        .into(),
        Verb::PutCounters { parts } => match parts.as_slice() {
            [part] if one(&part.amount) => format!("Put a {} counter", counter_name(&part.counter)),
            [part] => format!("Put {} counters", counter_name(&part.counter)),
            _ => "Put counters".into(),
        },
        Verb::AddExistingCounters { .. } => "Add counters".into(),
        Verb::TransferCounters { amount, .. } if one(amount) => "Move a counter".into(),
        Verb::TransferCounters { .. } => "Move counters".into(),
        Verb::RemoveCounters { .. } => "Remove counters".into(),
        Verb::CreateTokens { parts, .. } if matches!(parts.as_slice(), [part] if one(&part.count)) => {
            "Create token".into()
        }
        Verb::CreateTokens { .. } => "Create tokens".into(),
        Verb::Mill { .. } => "Mill".into(),
        Verb::ExileLibraryTop { .. } => "Exile from library".into(),
        Verb::GrantPlay { action, .. } | Verb::Play { action, .. } => match action {
            PlayAction::Play => "Play",
            PlayAction::Cast => "Cast",
        }
        .into(),
        Verb::Discard { .. } => "Discard".into(),
        Verb::Sacrifice { .. } => "Sacrifice".into(),
        Verb::AddMana { .. } => "Add mana".into(),
        Verb::Search { search, .. } if search.from.is_library() => "Search library".into(),
        Verb::Search { search, .. } => super::offers::destination(&search.to).into(),
        Verb::Counter { .. } => "Counter".into(),
        Verb::AdditionalLandPlays { .. } => "Play extra lands".into(),
        Verb::Attach { .. } => "Attach".into(),
        Verb::Continuous { changes, .. } => {
            return continuous(changes).or_else(|| first_change(changes));
        }
        Verb::RestrictCombat { restriction, .. } => match restriction {
            CombatRequirement::CantAttack => "Can't attack",
            CombatRequirement::CantBlock => "Can't block",
            CombatRequirement::CantAttackOrBlock => "Can't attack or block",
            CombatRequirement::CantBeBlocked => "Can't be blocked",
            CombatRequirement::AttackEachCombat => "Must attack",
            _ => return None,
        }
        .into(),
        Verb::InstallReplacement { rule, .. } => match rule {
            ReplacementRule::Damage { .. } => "Prevent damage",
            ReplacementRule::Destroyed {
                instead: DestroyedInstead::Regenerate,
                ..
            } => "Regenerate",
            _ => return None,
        }
        .into(),
        Verb::ChangeFace { change, .. } => match change {
            FaceChange::OtherPrintedFace => "Change face",
            FaceChange::RevealFront => "Turn face up",
        }
        .into(),
        Verb::Shuffle { .. } => "Shuffle".into(),
        // No short words are true of these yet.
        Verb::SetDesignation { .. }
        | Verb::GameResult { .. }
        | Verb::DesignateObjects { .. }
        | Verb::InstallRule { .. }
        | Verb::PartitionLibraryTop { .. } => return None,
    })
}
