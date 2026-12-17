//! CR 601.2g–h, 605.3 and 611.3a. Shared predicates over printed effects
//! for payment plans and the funding proof. No access to hidden game state.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{
    ActivationProhibition, Amount, Atom, Change, EventPattern, GrantedAbility, PlayerAction,
    PlayerExpr, PlayerRestriction, Pred, QuantityEvent, Ref, Scope, StaticRule,
};
use mtg_contracts::{KeywordAbility, StaticEffect};

/// Whether a static can change production during payment. The caller
/// supplies its work budget and whether the source itself can produce.
pub(crate) fn static_interference(
    effect: &StaticEffect,
    own: bool,
    mut charge: impl FnMut(usize) -> Option<()>,
) -> Option<bool> {
    Some(match effect {
        StaticEffect::Continuous {
            affects,
            changes,
            condition,
        } => {
            charge(changes.len())?;
            // CR 611.3a: a static keeps testing its recipients. A fixed
            // bonus on a group whose membership survives taps is already
            // reflected in the offer. Mana-tap triggers still need checking.
            let reaches_source = match affects {
                Scope::Source => own,
                Scope::Matching { filter, .. } => {
                    charge(filter.0.len())?;
                    condition.is_some()
                        || !tap_stable(filter)
                        || !changes.iter().all(stable_amounts)
                }
            };
            for change in changes {
                let interferes = match change {
                    Change::GrantAbility { ability } => match ability {
                        // CR 613.1f: a tap can change which recipients qualify.
                        GrantedAbility::Triggered(ability) => {
                            mana_tap(ability.condition.pattern(), &mut charge)?
                        }
                        GrantedAbility::Mana(mana) => {
                            reaches_source
                                || matches!(
                                    mana.production,
                                    mtg_contracts::ManaProduction::EachColorAmong { .. }
                                )
                        }
                        GrantedAbility::Activated(_) => false,
                    },
                    Change::RemoveAllAbilities { .. }
                    | Change::Subtypes { .. }
                    | Change::Colors { .. }
                    | Change::AddTypes { .. }
                    | Change::AddSupertype { .. }
                    | Change::SetCardTypes { .. }
                    | Change::RemoveCardTypes { .. }
                    | Change::AllCreatureTypes
                    | Change::Controller { .. }
                    | Change::Copy { .. }
                    | Change::PowerToughness { .. }
                    | Change::SwitchPowerToughness
                    | Change::SetPowerToughness { .. } => reaches_source,
                    // CR 702.16: protection never changes what a tap can do.
                    Change::ColorProtection { .. } | Change::QualityProtection { .. } => false,
                    Change::AddKeywords { keywords }
                    | Change::RemoveKeywords { keywords }
                    | Change::ForbidKeywords { keywords } => {
                        charge(keywords.len())?;
                        reaches_source && keywords.contains(&KeywordAbility::Haste)
                    }
                };
                if interferes {
                    return Some(true);
                }
            }
            false
        }
        StaticEffect::Rule { rule, condition } => match rule {
            StaticRule::ModifyQuantity { event, .. } => match event {
                QuantityEvent::ProduceMana => true,
                QuantityEvent::DrawCards { .. }
                | QuantityEvent::DrawFromEmptyLibrary
                | QuantityEvent::DrawCard { .. }
                | QuantityEvent::GainLife { .. }
                | QuantityEvent::PutCounters { .. } => false,
            },
            StaticRule::ModifyTokens { .. } => false,
            // CR 602.5: each source's ban is published on it
            // (`VisibleObject::activation_ban`); the plan relies on that
            // proof only while the ban's reach can't change as sources tap.
            // A conditional ban may switch on mid-sequence, so it interferes.
            // Only statics are enumerated here: a resolved ban
            // (`ResolvedEffectKind::ActivationProhibition`, CR 701.35a) is
            // fixed to one incarnation and doesn't change as sources tap, so
            // the published `activation_ban` already covers it.
            StaticRule::ActivationProhibition(ActivationProhibition { affects, .. }) => {
                condition.is_some()
                    || match affects {
                        Scope::Source => false,
                        Scope::Matching { filter, .. } => {
                            charge(filter.0.len())?;
                            !tap_stable(filter)
                        }
                    }
            }
            // CR 101.2, 119.8: a player rule reads no object state a tap
            // changes, so only a condition can switch it on mid-sequence.
            // Each life payment it forbids is already unoffered. CR 602.5,
            // 109.2: a ban on activating abilities of described permanents
            // reads them as the activation begins, so its description must
            // read only what a tap can't change.
            StaticRule::PlayerRestriction(PlayerRestriction { action, .. }) => {
                condition.is_some()
                    || match action {
                        PlayerAction::Activate {
                            sources: Some(filter),
                            ..
                        } => {
                            charge(filter.0.len())?;
                            !tap_stable(filter)
                        }
                        _ => false,
                    }
            }
            // CR 605.1a: a change to what mana abilities cost reaches the
            // sources' prices, which this plan reads as printed.
            StaticRule::ActivationCost { abilities, .. } => abilities.covers(true),
            StaticRule::CostContribution { .. }
            | StaticRule::Combat { .. }
            | StaticRule::CantBeCountered { .. }
            | StaticRule::RestrictStackActions
            | StaticRule::Replacement { .. }
            | StaticRule::SpellCost { .. }
            | StaticRule::MaximumHandSize { .. }
            | StaticRule::AdditionalLandPlays { .. }
            | StaticRule::SkipStep { .. }
            | StaticRule::AdditionalTriggers { .. }
            | StaticRule::LookPermission { .. }
            | StaticRule::LinkedExileLook
            | StaticRule::RevealAsDrawn
            | StaticRule::PlayPermission { .. }
            | StaticRule::CastAsThoughFlash { .. }
            | StaticRule::Block { .. }
            | StaticRule::AttackRestriction { .. }
            | StaticRule::DeclarationCost { .. }
            | StaticRule::DeclarationLimit { .. }
            | StaticRule::PreventDamage { .. }
            | StaticRule::RedirectDamage { .. }
            | StaticRule::ModifyDamage { .. }
            | StaticRule::DamageCantBePrevented { .. }
            | StaticRule::PlayerKeywords { .. }
            | StaticRule::SpellAbility(_) => false,
            // CR 502.3: read only as the untap step builds its set, never
            // while a mana sequence is open.
            StaticRule::UntapStep { .. } => false,
        },
        StaticEffect::ChooseOnEntry { .. }
        | StaticEffect::EnterAsCopy { .. }
        | StaticEffect::EntersTapped { .. }
        | StaticEffect::PayLifeOrEnterTapped { .. }
        | StaticEffect::RevealOrEnterTapped { .. }
        | StaticEffect::EntersWithCounters { .. }
        | StaticEffect::EntersWithAnnouncedXCounters { .. } => false,
        StaticEffect::DefinePowerToughness { .. } => own,
    })
}

fn stable_amounts(change: &Change) -> bool {
    let stable = |amount: &Amount| matches!(amount, Amount::Fixed { .. } | Amount::History { .. });
    match change {
        Change::PowerToughness { power, toughness } => stable(power) && stable(toughness),
        Change::SetPowerToughness { power, toughness } => power.iter().chain(toughness).all(stable),
        _ => true,
    }
}

/// CR 601.2g–h, 611.3a: these tests keep their answers as sources tap.
/// A changing type, control or colour effect is itself screened above.
/// Unknown predicates cannot establish that group membership is stable.
pub(crate) fn tap_stable(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::AnyType { .. }
        | Atom::Subtype { .. }
        | Atom::NotSubtype { .. }
        | Atom::Token
        | Atom::NotToken
        | Atom::Basic
        | Atom::NotBasic
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::Color { .. }
        | Atom::NotColor { .. }
        | Atom::IsNot {
            object: Ref::Source,
        }
        | Atom::Is {
            object: Ref::AttachedTo,
        } => true,
        // A filtered player set can read life totals that mana abilities change.
        Atom::ControlledBy { player } | Atom::OwnedBy { player } => {
            matches!(player, PlayerExpr::Is { .. } | PlayerExpr::EachPlayer)
                || player.is_opponents_of_you()
        }
        Atom::AnyOf { alternatives } => alternatives.iter().all(tap_stable),
        _ => false,
    })
}

pub(crate) fn mana_tap(
    event: &EventPattern,
    charge: &mut impl FnMut(usize) -> Option<()>,
) -> Option<bool> {
    charge(1)?;
    Some(match event {
        EventPattern::BecomesTapped { activator, .. } => activator.is_some(),
        EventPattern::AnyOf { first, second } => {
            mana_tap(first, charge)? || mana_tap(second, charge)?
        }
        EventPattern::Grouped { pattern, .. } => mana_tap(pattern, charge)?,
        EventPattern::CounterThreshold { .. }
        | EventPattern::CountersPlaced { .. }
        | EventPattern::Enters { .. }
        | EventPattern::Dies { .. }
        | EventPattern::BecomesStatus { .. }
        | EventPattern::Attacks { .. }
        | EventPattern::AttackDeclaration { .. }
        | EventPattern::AttacksAlone { .. }
        | EventPattern::AttacksWithGreaterPower { .. }
        | EventPattern::AttacksUnblocked { .. }
        | EventPattern::Copy { .. }
        | EventPattern::Activates { .. }
        | EventPattern::Cast { .. }
        | EventPattern::ManaSpent { .. }
        | EventPattern::BecomesTarget { .. }
        | EventPattern::Draws { .. }
        | EventPattern::GainsLife { .. }
        | EventPattern::Sacrifices { .. }
        | EventPattern::Discards { .. }
        | EventPattern::Mills { .. }
        | EventPattern::CoinFlip { .. }
        | EventPattern::LinkedStaticApplied { .. }
        | EventPattern::KeywordAction { .. }
        | EventPattern::LandPlayed { .. }
        | EventPattern::Moves { .. }
        | EventPattern::LeavesBattlefield { .. }
        | EventPattern::Blocks { .. }
        | EventPattern::BecomesBlocked { .. }
        | EventPattern::BlockingPair { .. }
        | EventPattern::IsDealtDamage { .. }
        | EventPattern::StepBegins { .. }
        | EventPattern::DealsDamage { .. } => false,
    })
}
