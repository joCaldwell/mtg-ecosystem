//! Battlefield activations pay their fixed mana and source tap costs at
//! announcement (CR 113.6, 602.2b, 601.2h) and draw for the ability's
//! controller on resolution, with a discard in the draw/discard programs
//! (CR 113.8, 121.2, 701.9, 608.2c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// Paid source-tap draw-one, or one or two draws followed by one discard.
/// Definition validation also checks the complete source and its cast program.
pub fn activated_artifact_draw_ability(ability: &ActivatedAbility) -> bool {
    let p = &ability.program;
    ability.functioning_zone == FunctioningZone::Battlefield
        && ability.cost.taps_source()
        && !ability
            .cost
            .has_source_object_cost(ChosenCostAction::Sacrifice)
        && ability.cost.chosen().is_none()
        && ability.cost.mana().is_some()
        && ability
            .cost
            .validate_terms(FunctioningZone::Battlefield, false)
        && p.functioning_zone == FunctioningZone::Stack
        && p.timing == SpellTiming::Instant
        && p.resolution == SpellResolution::Instructions
        && p.targets.is_empty()
        && draw_program(&p.instructions)
}

fn draw_program(instructions: &[Instruction]) -> bool {
    match instructions.split_last() {
        Some((last, [])) => draw_count(last) == Some(1),
        Some((first, draws))
            if first.source_block() == 0
                && matches!(first.verb(), kernel!(Discard {
                    player: you!(), amount: Some(fixed!(count)), up_to: false, random: false, what: None
                }) if *count == Quantity::from(1)) =>
        {
            match draws {
                // A two-card draw used to lower to two separate draw instructions.
                [draw] => matches!(draw_count(draw), Some(1..=2)),
                [first, second] => draw_count(first) == Some(1) && draw_count(second) == Some(1),
                _ => false,
            }
        }
        _ => false,
    }
}

fn draw_count(instruction: &Instruction) -> Option<u32> {
    match instruction.verb() {
        kernel!(Draw {
            player: you!(),
            amount: fixed!(count)
        }) if instruction.source_block() == 0 => count.to_u32(),
        _ => None,
    }
}
