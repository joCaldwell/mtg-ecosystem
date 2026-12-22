use super::*;

/// CR 120.2, 510.2: the damage a damage rule or prevention effect watches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DamageEvent {
    pub kind: DamageKindFilter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<EventRecipients>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub involving: Option<Scope>,
}

impl DamageEvent {
    pub(in crate::kir) fn scopes(&self) -> impl Iterator<Item = &Scope> {
        let recipients = self.to.as_ref().and_then(|to| to.permanents.as_ref());
        [self.by.as_ref(), recipients, self.involving.as_ref()]
            .into_iter()
            .flatten()
    }
}

/// CR 120.1, 122.1: the recipients a rule about damage or counters names. A
/// player matches `players` and a permanent `permanents`. At least one is
/// present.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventRecipients {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub players: Option<PlayerExpr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permanents: Option<Scope>,
}

impl EventRecipients {
    /// CR 115.4, 120.1: the recipient announced for `slot`, whichever of a
    /// player and a permanent its `domain` lets it be.
    pub fn target(slot: u32, domain: &crate::TargetDomain) -> Self {
        let who = Ref::Target { slot };
        let player = matches!(
            domain,
            crate::TargetDomain::AnyDamageTarget | crate::TargetDomain::PlayerOrPlaneswalker
        );
        Self {
            players: player.then_some(PlayerExpr::Is { who }),
            permanents: Some(Scope::one(who)),
        }
    }

    /// The slot of the one announced recipient ([`Self::target`]).
    pub fn announced(&self) -> Option<u32> {
        let who @ Ref::Target { slot } = *self.permanents.as_ref()?.named()?.0 else {
            return None;
        };
        let same = self.permanents == Some(Scope::one(who))
            && self
                .players
                .as_ref()
                .is_none_or(|player| *player == PlayerExpr::Is { who });
        same.then_some(slot)
    }
}

/// CR 615.1, 615.10: how much of one damage event a prevention prevents.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "prevent", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreventionAmount {
    All,
    UpTo { amount: Quantity },
    Half { round_up: bool },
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

pub(super) fn damage_event_valid(event: &DamageEvent, d: &crate::Definition) -> bool {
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

/// CR 614.1a, 614.9, 615.1: what a static ability makes of matching damage.
pub(super) fn validate_damage_replacement(
    event: &DamageEvent,
    change: &EventChange,
    then: Option<&Node>,
    definition: &crate::Definition,
) -> Result<bool, String> {
    // CR 120.1: a redirect names what is damaged, and a whole-event change
    // reaches only damageable types. The per-event partial prevention
    // shapes, including "half" to you and your permanents, keep theirs.
    let recipient = match change {
        EventChange::Redirect { .. } => event.to.is_some() && damage_recipient_scope_valid(event),
        EventChange::Prevent {
            amount: PreventionAmount::All,
        } => damage_recipient_scope_valid(event),
        _ => true,
    };
    if !recipient {
        return Err("cell:static:replacement:damage_recipient:battle".into());
    }
    // CR 615.5: the permanent's controller performs the follow-up, which may
    // put counters on the permanent.
    let you = Ref::Controller {
        role: ControllerRole::StaticController,
    };
    Ok(damage_event_valid(event, definition)
        && match change {
            EventChange::Redirect { to } => match to {
                Ref::Source => true,
                Ref::AttachedTo => host_bound(&Scope::attached(Pred(vec![])), definition),
                _ => false,
            },
            EventChange::Prevent { amount } => match amount {
                PreventionAmount::All | PreventionAmount::Half { .. } => true,
                PreventionAmount::UpTo { amount } => *amount > Quantity::zero(),
            },
            EventChange::Amount { change } => {
                !matches!(change, crate::QuantityModification::Subtract { .. })
                    && change.validate().is_ok()
            }
            _ => false,
        }
        && then.is_none_or(|body| {
            matches!(change, EventChange::Prevent { .. })
                && prevention_follow_up_valid(body, &you, &[Ref::Source])
        }))
}
