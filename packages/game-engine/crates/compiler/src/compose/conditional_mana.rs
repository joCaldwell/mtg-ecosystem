//! CR 614.15, 605.3b, 106.6–7: an activated ability can replace its own
//! mana production. This family admits one tap symbol, one complete
//! production per branch, and a controller-relative board or land-play test.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use serde_json::{Map, Value, json};

pub(super) fn reject() -> Failure {
    unsupported(
        "compose.mana-replacement",
        "unsupported complete conditional mana production",
    )
}

pub(super) fn lower(
    effects: &[Value],
    costs: &[SourceCost],
    kind: CardKind,
    block: usize,
    line: &str,
    player: &activation_restrictions::PlayerAt<'_>,
) -> Result<Option<ManaAbility>, Failure> {
    let [sentence] = effects else { return Ok(None) };
    let Some([step]) = sentence["steps"].as_array().map(Vec::as_slice) else {
        return Ok(None);
    };
    if step["effect"] != "self-replacement" || step["original"]["effect"] != "add-mana" {
        return Ok(None);
    }
    let Some([instead]) = step["instead"].as_array().map(Vec::as_slice) else {
        return Err(reject());
    };
    if sentence.as_object().map(Map::len) != Some(1)
        || step.as_object().map(Map::len) != Some(5)
        || step["targetPolicy"] != "retain-original"
        || !matches!(costs, [SourceCost::TapSelf {}])
    {
        return Err(reject());
    }
    let production = |leaf: &Value| {
        if leaf.as_object().map(Map::len) != Some(3)
            || leaf["effect"] != "add-mana"
            || leaf["who"] != json!({"player":"you"})
        {
            return Err(reject());
        }
        let parts = parts(&[json!({"steps":[leaf]})]).map_err(|_| reject())?;
        let [Part::Typed(sentence)] = parts.as_slice() else {
            return Err(reject());
        };
        lower_mana_ability(
            costs,
            std::slice::from_ref(sentence),
            None,
            block,
            kind,
            &|_| false,
        )
        .map_err(|_| reject())?
        .ok_or_else(reject)
    };
    let mut ability = production(&step["original"])?;
    let replacement = production(instead)?.production;
    let mut printed = activation_restrictions::Printed(line);
    printed.expect("{T}: Add ").map_err(|_| reject())?;
    production_text(&mut printed, &ability.production)?;
    printed.expect(". If ").map_err(|_| reject())?;
    let test = &step["condition"];
    let path = "/effects/0/steps/0/condition";
    for recipient in [
        "/effects/0/steps/0/original/who",
        "/effects/0/steps/0/instead/0/who",
    ] {
        if player(recipient)? != Some(PlayerExpr::you(Context::Activated)) {
            return Err(reject());
        }
    }
    let condition = if *test
        == json!({
            "condition":"player-action-history", "who":{"player":"you"}, "action":{"action":"play-land"},
            "comparison":{"op":"ge","value":{"amount":"fixed","value":1}}, "during":"this-turn"
        })
        && player(&format!("{path}/who"))? == Some(PlayerExpr::you(Context::Activated))
    {
        printed
            .expect("you played a land this turn")
            .map_err(|_| reject())?;
        ManaReplacementCondition::LandPlayedThisTurn
    } else {
        let clause = typed(test, "condition").map_err(|_| reject())?;
        let condition = activation_restrictions::condition(path, &clause, player, &mut printed)
            .map_err(|_| reject())?;
        ManaReplacementCondition::Controlled { condition }
    };
    printed.expect(", add ").map_err(|_| reject())?;
    production_text(&mut printed, &replacement)?;
    printed.expect(" instead.").map_err(|_| reject())?;
    printed.finish().map_err(|_| reject())?;
    ability.production = ManaProduction::Instead {
        condition,
        original: Box::new(ability.production),
        replacement: Box::new(replacement),
    };
    Ok(Some(ability))
}

fn production_text(
    printed: &mut activation_restrictions::Printed<'_>,
    production: &ManaProduction,
) -> Result<(), Failure> {
    match production {
        ManaProduction::Fixed { symbols } => {
            for symbol in symbols {
                printed
                    .expect(match symbol {
                        Color::W => "{W}",
                        Color::U => "{U}",
                        Color::B => "{B}",
                        Color::R => "{R}",
                        Color::G => "{G}",
                        Color::C => "{C}",
                    })
                    .map_err(|_| reject())?;
            }
            Ok(())
        }
        ManaProduction::AnyColor => printed
            .expect("one mana of any color")
            .map_err(|_| reject()),
        ManaProduction::Choose { colors, amount }
            if colors == &[Color::W, Color::U, Color::B, Color::R, Color::G] =>
        {
            printed
                .number_is(amount.clone(), false)
                .map_err(|_| reject())?;
            printed
                .expect(" mana of any one color")
                .map_err(|_| reject())
        }
        _ => Err(reject()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditional_mana_rejects_an_extra_production_and_a_changed_condition() {
        let row: Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/phase1-r5/55eb9310-f24b-410b-850b-a7d0d5117946.json"
        ))
        .unwrap();
        let result = &row["faces"][0]["result"];
        let line = result["lines"][0]["text"].as_str().unwrap();
        let effects = result["abilities"][0]["effects"].as_array().unwrap();
        let attempt = |effects| {
            lower(
                effects,
                &[SourceCost::TapSelf {}],
                CardKind::Creature,
                0,
                line,
                &|_| Ok(Some(PlayerExpr::you(Context::Activated))),
            )
        };
        assert!(attempt(effects).unwrap().is_some());

        let mut changed = effects.clone();
        changed[0]["steps"][0]["condition"]["comparison"]["value"]["value"] = json!(3);
        assert!(attempt(&changed).is_err());

        let mut extra = effects.clone();
        let branches = extra[0]["steps"][0]["instead"].as_array_mut().unwrap();
        branches.push(branches[0].clone());
        assert!(attempt(&extra).is_err());
    }
}
