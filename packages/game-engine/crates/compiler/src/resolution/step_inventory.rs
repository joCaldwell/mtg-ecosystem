//! The account's instruction order and scopes (CR 603.7, 603.12, 608.2c,
//! 614.15, 700.2). Paths start at the ability and include nested lists,
//! including the spending riders whose references are proved separately.
use super::vocabulary::{
    InstructionStep, StepEntry, StepEntryEvent, StepEntryEventAstEffect, StepEntryScope,
    StructuralScope,
};
use super::*;
use serde::de::value::StrDeserializer;

pub(super) fn scope(effect: &ast::Effect) -> Option<StructuralScope> {
    use ast::Effect::*;
    Some(match effect {
        CreateDelayedTrigger(_) | CreateReflexiveTrigger(_) => StructuralScope::NestedAbility,
        CreateReplacement(_) | SelfReplacement(_) => StructuralScope::Replacement,
        ForEach(_) => StructuralScope::Iteration,
        Modal(_) | OptionalGroup(_) | Simultaneous(_) => StructuralScope::MemberSteps,
        ModifyCharacteristics(_) => StructuralScope::ContinuousEffect,
        _ => return None,
    })
}

pub(crate) fn entries(ability: &ast::Ability) -> Result<Vec<StepEntry>, Failure> {
    let mut entries = Vec::new();
    let mut failure = None;
    ability.visit_steps(|path, effect| {
        if failure.is_none() {
            match entry(path, effect) {
                Ok(entry) => entries.push(entry),
                Err(error) => failure = Some(error),
            }
        }
    });
    failure.map_or(Ok(entries), Err)
}

fn entry(path: &str, effect: &ast::Effect) -> Result<StepEntry, Failure> {
    let tag = effect.tag();
    let invalid_step = |error: serde::de::value::Error| {
        invalid("compose.block_account", format!("{path}: {error}"))
    };
    // The decoder's discriminant must still fit the account's closed event
    // vocabulary. Structural entries only need a known AST effect.
    let ast_effect =
        StepEntryEventAstEffect::deserialize(StrDeserializer::new(tag)).map_err(invalid_step)?;
    Ok(if let Some(scope) = scope(effect) {
        StepEntry::Scope(Box::new(StepEntryScope {
            path: path.to_owned(),
            ast_effect,
            scope,
        }))
    } else {
        let event =
            InstructionStep::deserialize(StrDeserializer::new(tag)).map_err(invalid_step)?;
        StepEntry::Event(Box::new(StepEntryEvent {
            path: path.to_owned(),
            ast_effect,
            event,
        }))
    })
}
