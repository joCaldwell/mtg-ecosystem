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

/// CR 614.1a, 614.6: how a token replacement changes the matching tokens of
/// one creation.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum TokenChange {
    /// "twice/three times that many of those tokens"
    Multiply { factor: Quantity },
    /// "that many [recipe] are created instead", "instead create one of
    /// each": each matching token becomes one of every recipe, entering as
    /// the replaced one would (CR 614.6).
    Substitute { recipes: Vec<crate::TokenRecipe> },
    /// "those tokens plus [count] [recipe] are created instead".
    Augment {
        recipe: Box<crate::TokenRecipe>,
        count: TokenAugmentCount,
    },
}

impl TokenChange {
    /// The recipes it creates tokens from.
    pub fn recipes(&self) -> &[crate::TokenRecipe] {
        match self {
            Self::Multiply { .. } => &[],
            Self::Substitute { recipes } => recipes,
            Self::Augment { recipe, .. } => std::slice::from_ref(recipe),
        }
    }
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
pub(in crate::kir) fn move_subject(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Type { .. } | Atom::Token => true,
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(move_subject)
        }
        Atom::Not { is } => !is.is_empty() && move_subject(is),
        _ => false,
    })
}

/// CR 111.1, 614.12: whether a replaced entry of one that wasn't cast names
/// only cards; a token's entry is its creation.
pub(in crate::kir) fn uncast_entrant(filter: &Pred) -> bool {
    filter.asks_nontoken() && move_subject(filter)
}

/// CR 111.3-111.4: a proposed token is read by its recipe's types only.
fn created_kind(atom: &Atom) -> bool {
    match atom {
        Atom::Type { .. } | Atom::Subtype { .. } => true,
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty()
                && alternatives
                    .iter()
                    .all(|kind| !kind.0.is_empty() && kind.0.iter().all(created_kind))
        }
        _ => false,
    }
}

/// The replacements a static ability may state.
pub(super) fn validate_replacement(
    replacement: &Replacement,
    functioning_zone: crate::FunctioningZone,
    condition: Option<&Cond>,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> Result<bool, String> {
    let Replacement {
        event,
        change,
        then,
        optional,
        uses: ReplacementUses::Each,
    } = replacement
    else {
        return Ok(false);
    };
    if *optional && !offered_to_controller(event) {
        return Ok(false);
    }
    if let ReplacedEvent::Damage(event) = event {
        return Ok(on_battlefield
            && super::damage::validate_damage_replacement(
                replacement,
                event,
                functioning_zone,
                definition,
            )?);
    }
    let valid = match (event, change) {
        (
            ReplacedEvent::Move {
                object,
                from,
                to,
                cause,
            },
            EventChange::Destination { to: instead, .. },
        ) => {
            let settled = match instead {
                Destination::Exile {
                    face_down: false,
                    counters,
                } => counters.is_empty(),
                Destination::OwnerHand => true,
                Destination::Library {
                    at: LibraryPlace::Top,
                    ..
                } => true,
                // CR 110.2a, 614.12: under the control of the player whose
                // hand it is in, with a stated number of counters.
                Destination::Battlefield {
                    controller,
                    tapped: false,
                    counters,
                    attacking: None,
                    face: EntryFace::Front,
                    attached: None,
                    changes,
                } => {
                    changes.is_empty()
                        && matches!(cause, Some(MoveCause::Discard { .. }))
                        && *controller == PlayerExpr::static_controller()
                        && counters
                            .iter()
                            .all(|given| given.amount.as_fixed().is_some())
                }
                _ => false,
            };
            settled
                && move_functions(
                    object,
                    from.as_ref(),
                    to.as_ref(),
                    cause.as_ref(),
                    functioning_zone,
                    definition,
                )
        }
        (
            ReplacedEvent::Destroy {
                object,
                regeneration,
            },
            EventChange::Nothing,
        ) => {
            on_battlefield
                && then.is_some()
                && (!regeneration || replacement.regenerates_only())
                && (*object == Scope::Source || action_scope_valid(object, definition))
        }
        _ => on_battlefield && counted_change(event, change)? && counted_event(event, definition),
    };
    if !valid || (condition.is_some() && !on_battlefield) {
        return Ok(false);
    }
    match (then, event, change) {
        (None, ..) => Ok(true),
        (Some(_), ReplacedEvent::Move { .. }, EventChange::Destination { .. })
        | (
            Some(_),
            ReplacedEvent::DrawCard { .. }
            | ReplacedEvent::GainLife { .. }
            | ReplacedEvent::Destroy { .. },
            EventChange::Nothing,
        ) => {
            super::super::tiers::validate_body(replacement, functioning_zone)
                .map_err(|e| format!("cell:static:replacement:body:{e}"))?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// CR 614.1a, 614.6: whether an event that has a number, or is one of many,
/// can change like this, whoever states the effect.
pub(in crate::kir) fn counted_change(
    event: &ReplacedEvent,
    change: &EventChange,
) -> Result<bool, String> {
    use crate::QuantityModification as Q;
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
    Ok(match (event, change) {
        (ReplacedEvent::GainLife { .. } | ReplacedEvent::DrawCard { .. }, EventChange::Nothing) => {
            true
        }
        (ReplacedEvent::CreateTokens { tokens, .. }, EventChange::Tokens { change }) => {
            validate_token_change(change)?;
            tokens.iter().all(created_kind)
        }
        (event, EventChange::Amount { change }) => {
            change.validate().is_ok()
                && match event {
                    ReplacedEvent::DrawCard { .. } | ReplacedEvent::ProduceMana => {
                        matches!(change, Q::Multiply { .. })
                    }
                    ReplacedEvent::GainLife { .. } => !matches!(change, Q::Subtract { .. }),
                    ReplacedEvent::LoseLife { .. } | ReplacedEvent::Mill { .. } => true,
                    // Counter kinds are object counters (CR 122.1).
                    ReplacedEvent::PutCounters { counter, .. } => counter
                        .as_ref()
                        .is_none_or(|c| c.admitted() || *c == CounterKind::Loyalty),
                    _ => false,
                }
        }
        _ => false,
    })
}

/// Whether a static can watch such a counted event.
fn counted_event(event: &ReplacedEvent, definition: &crate::Definition) -> bool {
    event.players().all(player_is_bound)
        && match event {
            ReplacedEvent::PutCounters { on, .. } => counter_recipients_valid(on, definition),
            _ => true,
        }
}

/// CR 614.12: which permanents' and players' counters a static watches. A
/// rule about its own source alone would also see that source enter, which no
/// entry reads.
fn counter_recipients_valid(on: &EventRecipients, definition: &crate::Definition) -> bool {
    (on.players.is_some() || on.permanents.is_some())
        && on.permanents.as_ref().is_none_or(|scope| {
            matches!(
                scope,
                Scope::Matching {
                    member: None,
                    zone: ZoneExpr::Battlefield,
                    ..
                }
            ) && action_scope_valid(scope, definition)
        })
}

/// CR 616.1: whether the player `event` affects is always the effect's
/// controller, who alone says whether an optional replacement applies.
fn offered_to_controller(event: &ReplacedEvent) -> bool {
    matches!(event, ReplacedEvent::DrawCard { player, .. } | ReplacedEvent::GainLife { player }
        if *player == PlayerExpr::static_controller())
}

/// CR 113.6, 614.12, 702.35a: where a static move replacement functions. It
/// replaces a move to a graveyard or an entry with a move elsewhere, so at
/// most one of them applies to a move (CR 616.1f).
fn move_functions(
    object: &Scope,
    from: Option<&ZoneExpr>,
    to: Option<&ZoneExpr>,
    cause: Option<&MoveCause>,
    zone: crate::FunctioningZone,
    definition: &crate::Definition,
) -> bool {
    let public = |zone: &ZoneExpr| {
        matches!(
            zone,
            ZoneExpr::Battlefield | ZoneExpr::Exile | ZoneExpr::Graveyards | ZoneExpr::Stack
        )
    };
    // CR 404.1: "a graveyard", or the graveyard of a player the static names.
    let graveyard = match to {
        Some(ZoneExpr::Graveyards) => true,
        Some(ZoneExpr::Graveyard { of }) => player_is_bound(of),
        // CR 603.6c: "would leave the battlefield", wherever to.
        None => from.is_some_and(ZoneExpr::is_battlefield),
        _ => false,
    };
    match (object, cause) {
        (Scope::Source, None) => {
            zone == crate::FunctioningZone::Any && from.is_none_or(public) && graveyard
        }
        // CR 702.35a: madness's discard replacement functions while the card
        // is in hand.
        (Scope::Source, Some(MoveCause::Discard { by })) => {
            zone == crate::FunctioningZone::Hand
                && from.is_none()
                && graveyard
                && by.as_ref().is_none_or(player_is_bound)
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
                && graveyard
                && match from {
                    // CR 603.10a: a permanent is read as it last existed.
                    Some(ZoneExpr::Battlefield) => {
                        object.attachment().is_none() && action_scope_valid(object, definition)
                    }
                    None => move_subject(filter),
                    Some(_) => false,
                }
        }
        (
            Scope::Matching {
                filter,
                member: None,
                zone: ZoneExpr::Battlefield,
            },
            Some(MoveCause::NotCast),
        ) => {
            zone == crate::FunctioningZone::Battlefield
                && from.is_none()
                && to == Some(&ZoneExpr::Battlefield)
                && uncast_entrant(filter)
        }
        _ => false,
    }
}

/// CR 111.3-111.4, 614.16: a replacing recipe has fixed values; a non-plain
/// one is checked as a created token's abilities.
fn validate_token_change(change: &TokenChange) -> Result<(), String> {
    let invalid = |reason| Err(format!("cell:static:replacement:tokens:{reason}"));
    match change {
        TokenChange::Multiply { factor } if *factor < Quantity::from(2) => {
            return invalid("factor");
        }
        TokenChange::Augment {
            count: TokenAugmentCount::Fixed { amount },
            ..
        } if *amount < Quantity::from(1) || amount.to_u32().is_none() => {
            return invalid("count");
        }
        TokenChange::Substitute { recipes } if recipes.is_empty() => return invalid("recipe"),
        _ => {}
    }
    for recipe in change.recipes() {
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
    }
    Ok(())
}
