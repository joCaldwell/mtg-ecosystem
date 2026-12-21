use super::*;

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
        keywords,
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
    // CR 702.73a: a token with changeling is every creature type.
    let changeling = |keyword: &ast::KeywordInstance| {
        keyword.keyword == "changeling" && crate::compose::keywords::bare(keyword)
    };
    let all_creature_types = match keywords.iter().filter(|k| changeling(k)).count() {
        0 => false,
        1 => true,
        _ => {
            return Err(unsupported("effects.token.keywords", "repeated changeling"));
        }
    };
    // CR 702.16a, 702.14c: a token's fixed-colour protection and basic
    // landwalk lower through the printed creature's mappings.
    let keywords = keywords
        .iter()
        .filter(|k| !changeling(k))
        .map(|k| {
            if k.keyword == "landwalk" {
                return crate::compose::keywords::landwalk(kind, k).map(|w| vec![w]);
            }
            if k.keyword == "protection" && crate::compose::keywords::parameters(k) == ["from"] {
                let p = crate::compose::keywords::protection(k.from.as_deref().unwrap_or_default())
                    .map_err(|why| {
                        unsupported("effects.token.keywords", format!("protection:{why}"))
                    })?;
                if !p.qualities.is_empty() || p.dynamic.is_some() {
                    return Err(unsupported("effects.token.keywords", "protection:quality"));
                }
                return Ok(p.keywords);
            }
            if !crate::compose::keywords::bare(k) {
                return Err(unsupported(
                    "effects.token.keywords",
                    "parameterized keyword",
                ));
            }
            KeywordAbility::deserialize(
                serde::de::value::StrDeserializer::<serde::de::value::Error>::new(&k.keyword),
            )
            .map(|k| vec![k])
            .map_err(|_| unsupported("effects.token.keywords", "unsupported keyword"))
        })
        .collect::<Result<Vec<_>, _>>()?
        .concat();
    let mut printed = PrintedAbilities {
        keywords,
        ..PrintedAbilities::default()
    };
    // CR 111.4, 702.147a: the token has this trigger intrinsically.
    if printed.keywords.contains(&KeywordAbility::Decayed) {
        printed
            .triggered
            .push(mtg_contracts::TriggeredAbility::decayed(0));
    }
    // CR 113.10a, 605.1a: a quoted ability lowers in the resolving quoted
    // frame, its source the token; a mana ability stays one, and a static
    // lowers as a printed static does (CR 111.4).
    for grant in abilities.iter().flatten() {
        let ast::GainedAbility::Quoted(quoted) = grant else {
            return Err(operand("token", "abilities:unquoted"));
        };
        match crate::compose::resolving_quoted(&quoted.ability)? {
            QuotedAbility::Mana(ability) => printed.mana_abilities.push(ability),
            QuotedAbility::Activated(ability) => printed.activated.push(ability),
            QuotedAbility::Triggered(ability) => printed.triggered.push(ability),
            QuotedAbility::Static(lowered) => printed.static_abilities.extend(lowered),
        }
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
        labels: crate::compose::token_labels(abilities.as_deref().unwrap_or_default()),
        abilities: printed,
    };
    recipe
        .validate()
        .map_err(|e| unsupported("effects.token", e))?;
    Ok(recipe)
}
