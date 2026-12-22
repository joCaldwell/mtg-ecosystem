use super::*;

/// CR 614.16: whether a quantity replacement watches only events a resolving
/// spell or ability, or another replacement, produces, or any event
/// including costs and rules actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReplacementOrigin {
    Effect,
    Any,
}

/// CR 122.1: the permanents whose counters a quantity replacement watches,
/// always among those the static's controller controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CounterRecipients {
    Permanents,
    Creatures,
}

/// CR 614.1a, 614.6: how a token replacement changes the matching tokens of
/// one creation.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenChange {
    /// "twice/three times that many of those tokens"
    Multiply { factor: Quantity },
    /// "that many [recipe] are created instead": each matching token becomes
    /// one of the recipe, entering as the replaced one would (CR 614.6).
    Substitute { recipe: Box<crate::TokenRecipe> },
    /// "those tokens plus [count] [recipe] are created instead".
    Augment {
        recipe: Box<crate::TokenRecipe>,
        count: TokenAugmentCount,
    },
}

/// The number of tokens a [`TokenChange::Augment`] adds.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "count", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenAugmentCount {
    Fixed {
        amount: Quantity,
    },
    /// "that many": the number of matching tokens.
    ThatMany,
}

/// CR 400.6, 614.1a: a zone replacement reads the proposed mover's
/// current-zone type and card/token status. No choice or member is read.
fn move_subject(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Type { .. } | Atom::Token | Atom::NotToken => true,
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(move_subject)
        }
        _ => false,
    })
}

/// The replacements a static ability may state.
pub(super) fn validate_replacement(
    replacement: &Replacement,
    functioning_zone: crate::FunctioningZone,
    condition: Option<&Cond>,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> Result<bool, String> {
    use crate::QuantityModification as Q;
    let Replacement {
        event,
        change,
        then,
        uses: ReplacementUses::Each,
    } = replacement
    else {
        return Ok(false);
    };
    if let ReplacedEvent::Damage(event) = event {
        return Ok(super::damage::validate_damage_replacement(
            event,
            change,
            then.as_deref(),
            definition,
        )? && on_battlefield);
    }
    if *event == ReplacedEvent::ProduceMana
        && !matches!(
            change,
            EventChange::Amount {
                change: Q::Multiply { .. }
            }
        )
    {
        return Err("cell:static:replacement:mana-noncommuting".into());
    }
    let valid = match (event, change) {
        (
            ReplacedEvent::Move {
                object,
                from,
                to,
                cause,
            },
            EventChange::Destination {
                to:
                    instead @ Destination::Exile {
                        face_down: false, ..
                    },
            },
        ) => {
            instead.entry_counters().is_empty()
                && move_functions(object, from.as_ref(), to, *cause, functioning_zone)
        }
        (ReplacedEvent::Destroy { .. }, _) => {
            on_battlefield && replacement.static_destruction(&definition.characteristics.subtypes)
        }
        (
            ReplacedEvent::DrawCard { .. } | ReplacedEvent::ProduceMana,
            EventChange::Amount { change },
        ) => on_battlefield && change.validate().is_ok() && matches!(change, Q::Multiply { .. }),
        (ReplacedEvent::GainLife { player }, EventChange::Nothing) => {
            on_battlefield && *player == PlayerExpr::EachPlayer
        }
        (ReplacedEvent::GainLife { player }, EventChange::Amount { change }) => {
            on_battlefield
                && change.validate().is_ok()
                && !matches!(change, Q::Subtract { .. })
                && *player == PlayerExpr::static_controller()
        }
        // Counter kinds are object counters (CR 122.1).
        (ReplacedEvent::PutCounters { counter, .. }, EventChange::Amount { change }) => {
            on_battlefield
                && change.validate().is_ok()
                && counter
                    .as_ref()
                    .is_none_or(|c| c.admitted() || *c == CounterKind::Loyalty)
        }
        (ReplacedEvent::CreateTokens { tokens, .. }, EventChange::Tokens { change }) => {
            validate_token_change(change)?;
            on_battlefield
                && tokens
                    .iter()
                    .all(|atom| matches!(atom, Atom::Type { .. } | Atom::Subtype { .. }))
        }
        _ => false,
    };
    Ok(valid && condition.is_none() && then.is_none())
}

/// CR 113.6, 614.12, 702.35a: where a static move replacement functions.
fn move_functions(
    object: &Scope,
    from: Option<&ZoneExpr>,
    to: &ZoneExpr,
    cause: Option<MoveCause>,
    zone: crate::FunctioningZone,
) -> bool {
    let public = |zone: &ZoneExpr| {
        matches!(
            zone,
            ZoneExpr::Battlefield | ZoneExpr::Exile | ZoneExpr::Graveyards | ZoneExpr::Stack
        )
    };
    match (object, cause) {
        (Scope::Source, None) => {
            zone == crate::FunctioningZone::Any && from.is_none_or(public) && public(to)
        }
        // CR 702.35a: madness's discard replacement functions while the card
        // is in hand.
        (Scope::Source, Some(MoveCause::Discard)) => {
            zone == crate::FunctioningZone::Hand && from.is_none() && *to == ZoneExpr::Graveyards
        }
        (
            Scope::Matching {
                filter,
                member: None,
                zone: ZoneExpr::Battlefield,
            },
            None,
        ) => {
            zone == crate::FunctioningZone::Battlefield
                && from.is_none_or(|from| *from == ZoneExpr::Battlefield)
                && *to == ZoneExpr::Graveyards
                && move_subject(filter)
        }
        _ => false,
    }
}

/// CR 111.3-111.4, 614.16: a replacing recipe has fixed values; a non-plain
/// one is checked as a created token's abilities.
fn validate_token_change(change: &TokenChange) -> Result<(), String> {
    let invalid = |reason| Err(format!("cell:static:replacement:tokens:{reason}"));
    let recipe = match change {
        TokenChange::Multiply { factor } if *factor < Quantity::from(2) => {
            return invalid("factor");
        }
        TokenChange::Multiply { .. } => return Ok(()),
        TokenChange::Augment {
            count: TokenAugmentCount::Fixed { amount },
            ..
        } if *amount < Quantity::from(1) || amount.to_u32().is_none() => {
            return invalid("count");
        }
        TokenChange::Substitute { recipe } | TokenChange::Augment { recipe, .. } => recipe,
    };
    recipe.validate().map_err(|e| format!("cell:static:{e}"))?;
    if !recipe.evaluated() {
        return invalid("recipe");
    }
    let abilities = &recipe.abilities;
    if !(abilities.mana_abilities.is_empty()
        && abilities.activated.is_empty()
        && abilities.triggered.is_empty()
        && abilities.static_abilities.is_empty())
    {
        super::super::tiers::token_ability_tiers(&recipe.definition(String::new()))
            .map_err(|e| format!("cell:static:{e:?}"))?;
    }
    Ok(())
}
