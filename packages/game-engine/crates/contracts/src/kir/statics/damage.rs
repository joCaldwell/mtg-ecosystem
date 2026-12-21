use super::*;

/// CR 120.2, 510.2: the damage a damage rule or prevention effect watches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DamageKindFilter {
    All,
    Combat,
    Noncombat,
}

/// CR 609.7a, 615.1, 614.1a: the damage events a static damage rule watches,
/// read when the damage would be dealt. `by` matches the damage source's
/// damage-time facts, `to` the recipient and `involving` either ("dealt to
/// and dealt by"). Absent parts match every source or recipient.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DamageEvent {
    pub kind: DamageKindFilter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<DamageRecipients>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub involving: Option<Scope>,
}

impl DamageEvent {
    pub(super) fn scopes(&self) -> impl Iterator<Item = &Scope> {
        let recipients = self.to.as_ref().and_then(|to| to.permanents.as_ref());
        [self.by.as_ref(), recipients, self.involving.as_ref()]
            .into_iter()
            .flatten()
    }
}

/// CR 120.1: the recipients a damage rule names. A player matches
/// `players`; a creature or planeswalker matches `permanents`.
/// At least one is present.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DamageRecipients {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub players: Option<PlayerExpr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permanents: Option<Scope>,
}

/// CR 615.1, 615.10: how much of one damage event a prevention prevents.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "prevent", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreventionAmount {
    All,
    UpTo { amount: Quantity },
    Half { round_up: bool },
}

/// CR 614.1a: the replaced damage amount.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum DamageModification {
    Multiply { factor: Quantity },
    Add { amount: Quantity },
}

/// CR 615.1, 615.7, 611.2a: a prevention effect a resolving spell or
/// ability creates. `to` names an announced recipient or a player set.
/// `by` names the damage
/// source; absent parts match every recipient or source. `Next` is the
/// CR 615.7 shield for exactly one recipient.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ResolvedPrevention {
    pub kind: DamageKindFilter,
    pub shield: PreventionShield,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<DamageTo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<PreventionSources>,
    /// CR 615.5: what this prevention does after it prevents damage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Box<Node>>,
}

/// CR 615.5, 615.12: the closed follow-up a prevention effect performs
/// immediately after it prevents damage in one event, as its controller
/// `you`: gain life, or put counters on one of `on`, each in the amount
/// prevented (`Ref::EventAmount`). Every step reads that amount, so a
/// follow-up of an event in which nothing was prevented does nothing.
pub fn prevention_follow_up_valid(body: &Node, you: &Ref, on: &[Ref]) -> bool {
    let prevented = |amount: &Amount| {
        *amount
            == Amount::Var {
                of: Ref::EventAmount,
            }
    };
    let step = |node: &Node| match node {
        Node::Do(Verb::GainLife {
            player: PlayerExpr::Is { who },
            amount,
        }) => who == you && prevented(amount),
        Node::Do(Verb::PutCounters { parts }) => match parts.as_slice() {
            [
                CounterPart {
                    on: SetExpr::One { object },
                    amount,
                    ..
                },
            ] => on.contains(object) && prevented(amount),
            _ => false,
        },
        _ => false,
    };
    match body {
        Node::Seq(steps) => !steps.is_empty() && steps.iter().all(step),
        node => step(node),
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "shield", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreventionShield {
    /// Prevent all matching damage until the effect expires.
    All,
    /// CR 615.7: prevent the next `amount` damage.
    Next { amount: Quantity },
}

/// CR 609.7a, 611.2c: the sources whose damage a resolved prevention
/// prevents. `One` is an announced object, bound at resolution; `Matching`
/// is read from the damage source when the damage would be dealt, since
/// prevention modifies no characteristics.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "sources", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreventionSources {
    One { object: Ref },
    Matching { filter: Pred },
}

/// CR 609.7a, 120.1: a damage source's damage-time facts carry its
/// characteristics, keywords, counters, controller, owner, tapped and combat
/// status, but no name, and no source of a damage rule chose on entry.
/// Filters read nothing else.
pub fn damage_source_pred_valid(filter: &Pred) -> bool {
    declaration_pred_valid(filter)
        && !super::super::events::any_atom(filter, &|atom| {
            matches!(
                atom,
                Atom::Named { .. }
                    | Atom::NotNamed { .. }
                    | Atom::SourceChosenColor {}
                    | Atom::SourceChosenCreatureType {}
            )
        })
}

/// CR 120.1: every matching permanent must have a supported damageable type.
pub fn damage_recipient_types_proved(filter: &Pred) -> bool {
    let supported = |kind| matches!(kind, CardKind::Creature | CardKind::Planeswalker);
    filter.0.iter().any(|atom| match atom {
        Atom::Type { kind } => supported(*kind),
        Atom::AnyType { kinds } => !kinds.is_empty() && kinds.iter().copied().all(supported),
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(damage_recipient_types_proved)
        }
        _ => false,
    })
}

fn damage_recipient_scope_valid(event: &DamageEvent) -> bool {
    event
        .to
        .as_ref()
        .and_then(|to| to.permanents.as_ref())
        .is_none_or(|scope| {
            matches!(scope, Scope::Source)
                || scope
                    .filter()
                    .is_some_and(|filter| damage_recipient_types_proved(&filter))
        })
}

fn damage_scope_valid(scope: &Scope, d: &crate::Definition) -> bool {
    host_bound(scope, d) && scope.filter().is_none_or(|p| damage_source_pred_valid(&p))
}

fn damage_event_valid(event: &DamageEvent, d: &crate::Definition) -> bool {
    let recipients = event.to.as_ref().is_none_or(|to| {
        (to.players.is_some() || to.permanents.is_some())
            && to.players.as_ref().is_none_or(player_is_bound)
            && to
                .permanents
                .as_ref()
                .is_none_or(|scope| damage_scope_valid(scope, d))
    });
    let source_scope = |scope: &Option<Scope>| {
        scope
            .as_ref()
            .is_none_or(|scope| damage_scope_valid(scope, d))
    };
    recipients
        && source_scope(&event.by)
        && source_scope(&event.involving)
        && (event.involving.is_none() || (event.by.is_none() && event.to.is_none()))
}

pub(super) fn validate_damage_rule(
    rule: &StaticRule,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> Result<bool, String> {
    let invalid = |reason| Err(format!("cell:static:{reason}"));
    Ok(match rule {
        StaticRule::RedirectDamage { event, to } => {
            if event.to.is_none() || !damage_recipient_scope_valid(event) {
                return invalid("replacement:damage_recipient:battle");
            }
            on_battlefield
                && damage_event_valid(event, definition)
                && match to {
                    Ref::Source => true,
                    Ref::AttachedTo => host_bound(&Scope::attached(Pred(vec![])), definition),
                    _ => false,
                }
        }
        StaticRule::PreventDamage {
            event,
            prevent,
            after,
        } => {
            // Preserve the existing per-event partial prevention
            // shapes, including "half" to you and your permanents.
            if *prevent == PreventionAmount::All && !damage_recipient_scope_valid(event) {
                return invalid("replacement:damage_recipient:battle");
            }
            // CR 615.5: the permanent's controller performs the
            // follow-up, which may put counters on the permanent.
            let you = Ref::Controller {
                role: ControllerRole::StaticController,
            };
            on_battlefield
                && damage_event_valid(event, definition)
                && match prevent {
                    PreventionAmount::All | PreventionAmount::Half { .. } => true,
                    PreventionAmount::UpTo { amount } => *amount > Quantity::zero(),
                }
                && after
                    .as_deref()
                    .is_none_or(|body| prevention_follow_up_valid(body, &you, &[Ref::Source]))
        }
        StaticRule::ModifyDamage { event, change } => {
            on_battlefield
                && damage_event_valid(event, definition)
                && match change {
                    DamageModification::Multiply { factor } => *factor >= Quantity::from(2),
                    DamageModification::Add { amount } => *amount > Quantity::zero(),
                }
        }
        StaticRule::DamageCantBePrevented { event } => {
            on_battlefield && damage_event_valid(event, definition)
        }
        _ => unreachable!("non-damage rule passed to validate_damage_rule"),
    })
}
