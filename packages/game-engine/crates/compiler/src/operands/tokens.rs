use super::*;
use crate::compose::{TokenText, keywords};

/// How many mana, activated, triggered and static abilities `printed` has.
fn ability_counts(printed: &PrintedAbilities) -> [usize; 4] {
    [
        printed.mana_abilities.len(),
        printed.activated.len(),
        printed.triggered.len(),
        printed.static_abilities.len(),
    ]
}

fn given_since(before: [usize; 4], printed: &PrintedAbilities) -> [usize; 4] {
    let now = ability_counts(printed);
    std::array::from_fn(|i| now[i] - before[i])
}

/// CR 111.3-111.4: a specified token's recipe, with exactly its printed
/// name, supertypes, types, colours, subtypes, power and toughness and
/// abilities. Every printed field is lowered or rejected by name. A fixed
/// power or toughness is a constant; any other ("X/X ... where X is ...")
/// lowers through `amount`, the step's shared amount lowering (CR 608.2h).
pub(crate) fn lower_token_recipe(
    token: &ast::TokenSpecSpecifiedTokenSpec,
    amount: &mut dyn FnMut(&ast::Amount) -> Result<kir::Amount, Failure>,
) -> Result<TokenRecipe, Failure> {
    let ast::TokenSpecSpecifiedTokenSpec {
        name,
        power,
        toughness,
        colors,
        supertypes,
        types,
        subtypes,
        keywords: listed,
        abilities,
        // The token's entry, not its characteristics (`rules::verbs::tokens`).
        tapped: _,
        attacking: _,
        attacking_defender: _,
        or_planeswalker_they_control: _,
        blocking: _,
    } = token;
    let mut stat = |value: &ast::Amount| match value {
        ast::Amount::Fixed(n) => u32::try_from(n.value)
            .map(|n| kir::Amount::fixed(i64::from(n)))
            .map_err(|_| operand("token_stat", "fixed:range")),
        other => amount(other),
    };
    let (mut legendary, mut snow) = (false, false);
    for supertype in supertypes {
        match supertype.as_str() {
            "legendary" => legendary = true,
            "snow" => snow = true,
            other => return Err(operand("token", format!("supertype:{other}"))),
        }
    }
    let kind_of = |name: &str| match name {
        "creature" => Ok(CardKind::Creature),
        "artifact" => Ok(CardKind::Artifact),
        "enchantment" => Ok(CardKind::Enchantment),
        other => Err(operand("token", format!("type:{other}"))),
    };
    let mut kinds = types
        .iter()
        .map(|t| kind_of(t))
        .collect::<Result<Vec<_>, _>>()?;
    // The creature type leads a multi-type recipe (`TokenRecipe::kind`).
    if let Some(at) = kinds.iter().position(|k| *k == CardKind::Creature) {
        kinds[..=at].rotate_right(1);
    }
    let Some((&kind, additional_types)) = kinds.split_first() else {
        return Err(operand("token", "type:none"));
    };
    let (power, toughness) = match (power, toughness) {
        (Some(power), Some(toughness)) => (Some(stat(power)?), Some(stat(toughness)?)),
        (None, None) => (None, None),
        _ => return Err(operand("token_stat", "missing_power_or_toughness")),
    };
    let colors = colors.iter().map(color).collect();
    // CR 111.3: a token has each keyword as a printed card does. CR 702.73a:
    // one with changeling is every creature type.
    let mut printed = PrintedAbilities::default();
    let mut parts = vec![];
    let mut all_creature_types = false;
    let holder = keywords::Holder {
        creature: kind == CardKind::Creature || subtypes.iter().any(|s| s == "Vehicle"),
        permanent: true,
    };
    for keyword in listed {
        let recipe = keywords::expand(&keywords::Instance {
            keyword,
            holder,
            block: 0,
            line: None,
            mana_value: None,
        })?;
        if keyword.keyword == "changeling" && !all_creature_types {
            all_creature_types = true;
            continue;
        }
        let before = ability_counts(&printed);
        recipe.on_token(&mut printed)?;
        let given = given_since(before, &printed);
        if given != [0; 4] {
            parts.push((TokenText::Keyword(keyword), given));
        }
    }
    // CR 113.10a, 605.1a: a quoted ability lowers in the resolving quoted
    // frame, its source the token; a mana ability stays one, and a static
    // lowers as a printed static does (CR 111.4).
    for grant in abilities.iter().flatten() {
        let ast::GainedAbility::Quoted(quoted) = grant else {
            return Err(operand("token", "abilities:unquoted"));
        };
        let before = ability_counts(&printed);
        for ability in crate::compose::resolving_quoted(&quoted.ability)? {
            match ability {
                kir::GrantedAbility::Mana(ability) => printed.mana_abilities.push(ability),
                kir::GrantedAbility::Activated(ability) => printed.activated.push(ability),
                kir::GrantedAbility::Triggered(ability) => printed.triggered.push(ability),
                kir::GrantedAbility::Static(ability) => printed.static_abilities.push(ability),
            }
        }
        let given = given_since(before, &printed);
        parts.push((TokenText::Quote(&quoted.ability), given));
    }
    // CR 604.3a, 208.2a: the creating effect may grant one
    // characteristic-defining ability, which defines both stats the recipe
    // leaves unprinted, as a printed star (0) is defined.
    let mut defined = printed
        .static_abilities
        .iter()
        .filter_map(|a| match &a.effect {
            kir::StaticEffect::DefinePowerToughness { power, toughness } => {
                Some((power, toughness))
            }
            _ => None,
        });
    let (power, toughness) = match (defined.next(), defined.next(), power, toughness) {
        (None, _, power, toughness) => (power, toughness),
        (Some((Some(_), Some(_))), None, None, None) => {
            (Some(kir::Amount::fixed(0)), Some(kir::Amount::fixed(0)))
        }
        _ => return Err(operand("token_stat", "characteristic_defined")),
    };
    let recipe = TokenRecipe {
        name: name.clone(),
        legendary,
        snow,
        kind,
        additional_types: additional_types.to_vec(),
        subtypes: subtypes.clone(),
        all_creature_types,
        colors,
        power,
        toughness,
        labels: crate::compose::token_labels(&parts),
        enchant: None,
        abilities: printed,
        back: None,
    };
    recipe
        .validate()
        .map_err(|e| unsupported("effects.token", e))?;
    Ok(recipe)
}
