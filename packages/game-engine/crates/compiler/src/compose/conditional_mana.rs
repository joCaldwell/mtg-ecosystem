//! CR 614.15, 605.3b, 106.6–7: an activated ability can replace its own
//! mana production. This family admits one tap symbol, one complete
//! production per branch, and a controller-relative board or land-play test.
//! The block account proves the printed sentence; this module lowers its
//! typed reading.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

pub(super) fn reject() -> Failure {
    unsupported(
        "compose.mana-replacement",
        "unsupported complete conditional mana production",
    )
}

pub(super) fn lower(
    effects: &[serde_json::Value],
    costs: &[ast::Cost],
    kind: CardKind,
    block: usize,
    player: &activation_restrictions::PlayerAt<'_>,
) -> Result<Option<ManaAbility>, Failure> {
    let [sentence] = effects else { return Ok(None) };
    // A sentence that does not decode is not this family; the shared
    // lowering rejects it by its own reason.
    let Ok(sentence) = decode_sentence(sentence) else {
        return Ok(None);
    };
    let [ast::Effect::SelfReplacement(step)] = sentence.steps.as_slice() else {
        return Ok(None);
    };
    let ast::EffectSelfReplacement {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        original,
        condition,
        instead,
        target_policy,
        replacement_choice,
        ability_word,
    } = step.as_ref();
    let ast::EffectSelfReplacementOriginal::Effect(original) = original.as_ref() else {
        return Ok(None);
    };
    if !matches!(original.as_ref(), ast::Effect::AddMana(_)) {
        return Ok(None);
    }
    let ast::EffectSelfReplacementInstead::Array(instead) = instead.as_ref() else {
        return Err(reject());
    };
    let [instead] = instead.as_slice() else {
        return Err(reject());
    };
    if sentence.condition.is_some()
        || sentence.condition_kind.is_some()
        || !sentence.bindings.is_empty()
        || optional.is_some()
        || decided_by.is_some()
        || starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
        || replacement_choice.is_some()
        || ability_word.is_some()
        || *target_policy != ast::EffectSelfReplacementTargetPolicy::RetainOriginal
        || !matches!(costs, [ast::Cost::TapSelf(_)])
    {
        return Err(reject());
    }
    // Each branch is one complete "add" by the activator; it takes the
    // replacing step's readings.
    let production = |leaf: &ast::Effect| {
        let ast::Effect::AddMana(add) = leaf else {
            return Err(reject());
        };
        let ast::EffectAddMana {
            optional: None,
            decided_by: None,
            starting_with: None,
            for_each: None,
            for_each_beyond: None,
            for_each_vote: None,
            duration: None,
            who,
            mana: _,
            restriction: None,
            riders: None,
            kept_until: None,
        } = add.as_ref()
        else {
            return Err(reject());
        };
        if !matches!(who.as_ref(), ast::PlayerRef::You(_)) {
            return Err(reject());
        }
        let branch = Sentence {
            condition: None,
            condition_kind: None,
            bindings: vec![],
            steps: vec![leaf.clone()],
            reads_x: sentence.reads_x.clone(),
            introduces: sentence.introduces.clone(),
        };
        lower_mana_ability(
            costs,
            std::slice::from_ref(&branch),
            None,
            block,
            kind,
            &|_| false,
        )
        .map_err(|_| reject())?
        .ok_or_else(reject)
    };
    let mut ability = production(original)?;
    let replacement = production(instead)?.production;
    let path = "/effects/0/steps/0/condition";
    for recipient in [
        "/effects/0/steps/0/original/who",
        "/effects/0/steps/0/instead/0/who",
    ] {
        if player(recipient)? != Some(PlayerExpr::you(Context::Activated)) {
            return Err(reject());
        }
    }
    let condition = if land_played(condition) {
        // CR 305.1: "if you played a land this turn".
        if player(&format!("{path}/who"))? != Some(PlayerExpr::you(Context::Activated)) {
            return Err(reject());
        }
        ManaReplacementCondition::LandPlayedThisTurn
    } else {
        let condition =
            activation_restrictions::condition(path, condition, player).map_err(|_| reject())?;
        ManaReplacementCondition::Controlled { condition }
    };
    ability.production = ManaProduction::Instead {
        condition,
        original: Box::new(ability.production),
        replacement: Box::new(replacement),
    };
    Ok(Some(ability))
}

/// "if you played a land this turn": at least one land play by the
/// activator this turn.
fn land_played(condition: &ast::Condition) -> bool {
    let ast::Condition::PlayerActionHistory(history) = condition else {
        return false;
    };
    let ast::ConditionPlayerActionHistory {
        who,
        action,
        comparison,
        during,
    } = history.as_ref();
    matches!(who.as_ref(), ast::PlayerRef::You(_))
        && matches!(
            action.as_ref(),
            ast::PlayerHistoryAction::Variant2(action)
                if action.action == ast::PlayerHistoryActionVariant2Action::PlayLand
        )
        && comparison.op == ast::ComparisonOp::Ge
        && matches!(comparison.value.as_ref(), ast::Amount::Fixed(n) if n.value == 1)
        && *during == ast::ConditionLifeChangeDuring::ThisTurn
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn conditional_mana_rejects_an_extra_production_and_an_unread_condition() {
        let row: Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/phase1-r5/55eb9310-f24b-410b-850b-a7d0d5117946.json"
        ))
        .unwrap();
        let result = &row["faces"][0]["result"];
        let effects = result["abilities"][0]["effects"].as_array().unwrap();
        let attempt = |effects| {
            lower(
                effects,
                &[ast::Cost::TapSelf(Box::new(ast::CostTapSelf {}))],
                CardKind::Creature,
                0,
                &|_| Ok(Some(PlayerExpr::you(Context::Activated))),
            )
        };
        assert!(attempt(effects).unwrap().is_some());

        let mut changed = effects.clone();
        changed[0]["steps"][0]["condition"]["comparison"]["value"] = json!({"amount": "x"});
        assert!(attempt(&changed).is_err());

        let mut extra = effects.clone();
        let branches = extra[0]["steps"][0]["instead"].as_array_mut().unwrap();
        branches.push(branches[0].clone());
        assert!(attempt(&extra).is_err());
    }
}
