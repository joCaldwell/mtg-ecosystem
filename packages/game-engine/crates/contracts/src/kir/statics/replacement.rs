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

/// The event a quantity replacement watches (CR 111.1, 121.2a, 122.6, 614.1a).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum QuantityEvent {
    /// The number of cards the controller is instructed to draw. The hand
    /// limit, when present, is checked before the individual draws.
    DrawCards {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_hand_size: Option<u32>,
    },
    /// CR 121.6, 614.11: one draw, including a child of a replaced draw.
    DrawCard { except_first_in_draw_step: bool },
    /// One draw the controller would attempt when their library is empty.
    DrawFromEmptyLibrary,
    /// CR 119.10: positive life one source would cause the player to gain.
    GainLife { player: PlayerExpr },
    /// Counters put on a controlled permanent: one kind, or any kind when
    /// `counter` is absent. An entering permanent's counters count (CR 122.6).
    PutCounters {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        counter: Option<CounterKind>,
        recipients: CounterRecipients,
        origin: ReplacementOrigin,
    },
    /// Mana produced when the static's controller taps a permanent for mana
    /// (CR 106.12a–b). A resolving mana effect or triggered child has no tap.
    ProduceMana,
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

pub(super) fn validate_replacement_rule(
    rule: &StaticRule,
    functioning_zone: crate::FunctioningZone,
    condition: Option<&Cond>,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> Result<bool, String> {
    let invalid = |reason| Err(format!("cell:static:{reason}"));
    Ok(match rule {
        StaticRule::Replacement { effect } => {
            let public = |zone: &ZoneExpr| {
                matches!(
                    zone,
                    ZoneExpr::Battlefield
                        | ZoneExpr::Exile
                        | ZoneExpr::Graveyards
                        | ZoneExpr::Stack
                )
            };
            condition.is_none()
                && !matches!(effect, ReplacementRule::Move { instead, .. } if !instead.entry_counters().is_empty())
                && match effect {
                    ReplacementRule::Move {
                        affects: Scope::Source,
                        from,
                        to,
                        instead:
                            Destination::Exile {
                                face_down: false, ..
                            },
                        cause: None,
                    } => {
                        functioning_zone == crate::FunctioningZone::Any
                            && from.as_ref().is_none_or(public)
                            && public(to)
                    }
                    // CR 702.35a: madness's discard replacement
                    // functions while the card is in hand.
                    ReplacementRule::Move {
                        affects: Scope::Source,
                        from: None,
                        to: ZoneExpr::Graveyards,
                        instead:
                            Destination::Exile {
                                face_down: false, ..
                            },
                        cause: Some(crate::kir::MoveCause::Discard),
                    } => functioning_zone == crate::FunctioningZone::Hand,
                    ReplacementRule::Move {
                        affects:
                            Scope::Matching {
                                filter,
                                member: None,
                                zone: ZoneExpr::Battlefield,
                            },
                        from: None | Some(ZoneExpr::Battlefield),
                        to: ZoneExpr::Graveyards,
                        instead:
                            Destination::Exile {
                                face_down: false, ..
                            },
                        cause: None,
                    } => on_battlefield && move_subject(filter),
                    ReplacementRule::Destroyed { .. } => {
                        on_battlefield
                            && effect.static_destruction(&definition.characteristics.subtypes)
                    }
                    _ => false,
                }
        }
        // CR 614.1a: tokens only multiply in the first tranche;
        // counter kinds are object counters (CR 122.1).
        StaticRule::ModifyQuantity { event, change } => {
            if matches!(event, QuantityEvent::ProduceMana)
                && !matches!(change, crate::QuantityModification::Multiply { .. })
            {
                return invalid("replacement:mana-noncommuting");
            }
            on_battlefield
                && condition.is_none()
                && change.validate().is_ok()
                && match event {
                    QuantityEvent::DrawCards { .. } => {
                        matches!(change, crate::QuantityModification::Add { .. })
                    }
                    QuantityEvent::DrawFromEmptyLibrary => {
                        matches!(change, crate::QuantityModification::Skip)
                    }
                    QuantityEvent::DrawCard { .. } => {
                        matches!(change, crate::QuantityModification::Multiply { .. })
                    }
                    QuantityEvent::GainLife { player } => match change {
                        crate::QuantityModification::Skip => *player == PlayerExpr::EachPlayer,
                        crate::QuantityModification::Multiply { .. }
                        | crate::QuantityModification::Add { .. } => {
                            *player == PlayerExpr::static_controller()
                        }
                        crate::QuantityModification::Subtract { .. } => false,
                    },
                    QuantityEvent::ProduceMana => {
                        matches!(change, crate::QuantityModification::Multiply { .. })
                    }
                    QuantityEvent::PutCounters { counter, .. } => {
                        !matches!(change, crate::QuantityModification::Skip)
                            && counter
                                .as_ref()
                                .is_none_or(|c| c.admitted() || *c == CounterKind::Loyalty)
                    }
                }
        }
        // CR 111.3-111.4: a replacing recipe has fixed values; a
        // non-plain one is checked as a created token's abilities.
        StaticRule::ModifyTokens { tokens, change, .. } => {
            let recipe = match change {
                TokenChange::Multiply { factor } => {
                    if *factor < Quantity::from(2) {
                        return invalid("replacement:tokens:factor");
                    }
                    None
                }
                TokenChange::Substitute { recipe } => Some(recipe),
                TokenChange::Augment { recipe, count } => {
                    if matches!(count, TokenAugmentCount::Fixed { amount }
                        if *amount < Quantity::from(1) || amount.to_u32().is_none())
                    {
                        return invalid("replacement:tokens:count");
                    }
                    Some(recipe)
                }
            };
            if let Some(recipe) = recipe {
                recipe.validate().map_err(|e| format!("cell:static:{e}"))?;
                if !recipe.evaluated() {
                    return invalid("replacement:tokens:recipe");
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
            }
            on_battlefield
                && condition.is_none()
                && tokens
                    .iter()
                    .all(|atom| matches!(atom, Atom::Type { .. } | Atom::Subtype { .. }))
        }
        _ => unreachable!("non-replacement rule passed to validate_replacement_rule"),
    })
}
