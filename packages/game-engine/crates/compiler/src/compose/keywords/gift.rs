//! CR 702.174: gift.
use super::*;

/// CR 702.174a-b, d-i: "Gift a [something]": the choice of an opponent as an
/// additional cost, and
/// what the gift gives them.
pub(in crate::compose) fn gift(
    keyword: &ast::KeywordInstance,
    text: &str,
) -> Result<(CastOption, kir::Node), Failure> {
    use ast::KeywordInstanceGift as Gift;
    let refuse = |why: &str| unsupported("keyword", format!("keyword:gift:{why}"));
    let chosen = PlayerExpr::Is {
        who: Ref::ChosenOpponent,
    };
    let creature = |subtype: &str, size: i64| {
        TokenRecipe::creature(
            vec![Color::U],
            vec![subtype.into()],
            Quantity::from(size),
            Quantity::from(size),
        )
    };
    let (printed, token) = match keyword.gift.ok_or_else(|| refuse("missing"))? {
        Gift::Card => ("Gift a card", None),
        Gift::TappedFish => ("Gift a tapped Fish", Some((creature("Fish", 1), true))),
        Gift::Treasure => (
            "Gift a Treasure",
            Some((PredefinedToken::Treasure.recipe().clone(), false)),
        ),
        Gift::Food => (
            "Gift a Food",
            Some((PredefinedToken::Food.recipe().clone(), false)),
        ),
        Gift::Octopus => ("Gift an Octopus", Some((creature("Octopus", 8), false))),
        Gift::ExtraTurn => return Err(refuse("extra-turn")),
    };
    if text != printed {
        return Err(refuse("printed"));
    }
    let given = match token {
        None => Verb::Draw {
            player: chosen,
            amount: Amount::fixed(1),
        },
        Some((recipe, tapped)) => Verb::CreateTokens {
            controller: chosen,
            parts: vec![kir::TokenPart {
                count: Amount::fixed(1),
                token: kir::TokenSpec::Recipe(recipe),
            }],
            tapped,
            counters: vec![],
            attacking: None,
            attached: None,
        },
    };
    let mut option = CastOption::new(
        Some(CastKeyword::Gift),
        CastRole::Extra {
            required: false,
            repeat: false,
        },
    );
    option.label = printed.into();
    option.opponent = true;
    Ok((option, kir::Node::Do(given)))
}

/// CR 702.174b: the ability of a permanent whose gift was promised.
pub(in crate::compose) fn gift_trigger(given: kir::Node, block: u32) -> TriggeredAbility {
    trigger_on_if(
        EventPattern::self_enters(),
        Some(was_paid(CastKeyword::Gift)),
        SpellProgram::instructions(SpellTiming::Instant).with_instructions([kernel(given, block)]),
    )
}
