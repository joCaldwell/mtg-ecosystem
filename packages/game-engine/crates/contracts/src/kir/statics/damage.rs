use super::*;

/// CR 120.2, 510.2: the damage a damage rule, prevention effect or trigger
/// watches.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DamageKindFilter {
    #[default]
    All,
    Combat,
    Noncombat,
}

impl DamageKindFilter {
    /// Whether combat damage, or damage outside combat, passes.
    pub fn admits(self, combat: bool) -> bool {
        match self {
            Self::All => true,
            Self::Combat => combat,
            Self::Noncombat => !combat,
        }
    }

    pub fn is_all(&self) -> bool {
        *self == Self::All
    }
}

/// CR 109.2, 109.2c, 120.2: what a damage trigger's filter describes. "A
/// creature" is a permanent and "a spell" is on the stack; only "a source"
/// deals its damage from any zone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DamageDealer {
    #[default]
    Permanent,
    Spell,
    Source,
}

impl DamageDealer {
    pub fn is_permanent(&self) -> bool {
        *self == Self::Permanent
    }
}

/// CR 609.7a, 615.1, 614.1a: the damage events a static damage rule watches,
/// read when the damage would be dealt. `by` matches the damage source's
/// damage-time facts, `to` the recipient and `involving` either ("dealt to
/// and dealt by"). Absent parts match every source or recipient.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DamageEvent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incoming: Option<(Cmp, Quantity)>,
    pub kind: DamageKindFilter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<EventRecipients>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub involving: Option<Scope>,
    /// CR 615.5, 615.13: what else the effect does reads the damage of each
    /// source as an event of its own. Without it and `each_recipient`, all
    /// the simultaneous damage the effect applies to is one event.
    #[serde(default, skip_serializing_if = "is_false")]
    pub each_source: bool,
    /// As `each_source`, for the damage to each recipient.
    #[serde(default, skip_serializing_if = "is_false")]
    pub each_recipient: bool,
}

impl DamageEvent {
    pub fn new(kind: DamageKindFilter) -> Self {
        Self {
            kind,
            incoming: None,
            by: None,
            to: None,
            involving: None,
            each_source: false,
            each_recipient: false,
        }
    }

    /// CR 614.6, 615.5: what else a prevention effect does, or what happens
    /// instead of the damage, read as a trigger on prevented damage would
    /// read it: one source or one recipient
    /// only when each damage it reads together has the same.
    pub(in crate::kir) fn prevented(&self) -> EventPattern {
        let facts = |scope: &Scope| match scope {
            Scope::Source => Pred::source(),
            Scope::Matching { filter, .. } => filter.clone(),
        };
        let one = |scope: &Scope| matches!(scope, Scope::Source) || scope.named().is_some();
        let source = match &self.by {
            Some(by) if self.each_source || one(by) => Some(facts(by)),
            None if self.each_source => Some(Pred::default()),
            _ => None,
        };
        let (recipient, permanent_recipient) = match &self.to {
            Some(EventRecipients {
                players: None,
                permanents: Some(to),
            }) if self.each_recipient || one(to) => (None, Some(facts(to))),
            Some(EventRecipients {
                players: Some(player),
                permanents: None,
            }) if self.each_recipient || matches!(player, PlayerExpr::Is { .. }) => {
                (Some(player.clone()), None)
            }
            _ => (None, None),
        };
        let mut one = EventAct::DamagePrevented.happens();
        one.what = source;
        one.other.player = recipient;
        one.other.thing = permanent_recipient;
        one.into()
    }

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
    /// player and a permanent its group lets it be.
    pub fn target(slot: u32, spec: &crate::TargetSpec) -> Self {
        let who = Ref::Target { slot, member: None };
        let player = spec.route() == Some(crate::TargetRoute::Entity);
        Self {
            players: player.then_some(PlayerExpr::Is { who }),
            permanents: Some(Scope::one(who)),
        }
    }

    /// The slot of the one announced recipient ([`Self::target`]).
    pub fn announced(&self) -> Option<u32> {
        let who @ Ref::Target { slot, .. } = *self.permanents.as_ref()?.named()?.0 else {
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
    UpTo { amount: Amount },
    AllBut { amount: Amount },
    Half { round_up: bool },
}

/// CR 614.9: a named destination is bound when the rule is made.
/// A relative destination is read only when the damage would happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DestinationOfHit {
    Bound(Ref),
    Object(HitRole),
    Controller(HitRole),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HitRole {
    Source,
    Recipient,
}

impl DamageEvent {
    pub(in crate::kir) fn admits_change(&self, replacement: &Replacement) -> bool {
        if self
            .incoming
            .as_ref()
            .is_some_and(|(_, n)| n.is_negative() || replacement.then.is_some())
        {
            return false;
        }
        match &replacement.change {
            EventChange::Amount { change } => {
                replacement.then.is_none() && change.validate().is_ok()
            }
            EventChange::Redirect { to } => {
                replacement.then.is_none()
                    && self.to.as_ref().is_some_and(|on| match to {
                        DestinationOfHit::Controller(HitRole::Recipient) => {
                            on.players.is_none() && on.permanents.is_some()
                        }
                        DestinationOfHit::Object(HitRole::Recipient) => false,
                        _ => true,
                    })
            }
            EventChange::Prevent { .. } => true,
            EventChange::Nothing => replacement.then.is_some() && self.each_recipient,
            _ => false,
        }
    }
}

fn damage_scope_valid(scope: &Scope, d: &crate::Definition) -> bool {
    host_bound(scope, d)
        && (scope.filter()).is_none_or(|p| Acting::Permanent.reads(&p) && answers_linked(&p, d))
}

pub(super) fn damage_event_valid(event: &DamageEvent, d: &crate::Definition) -> bool {
    let in_play = |scope: &Scope| scope.zone().is_none_or(ZoneExpr::is_battlefield);
    let recipients = event.to.as_ref().is_none_or(|to| {
        (to.players.is_some() || to.permanents.is_some())
            && (to.players.as_ref()).is_none_or(|player| player_is_affected(player, d))
            && (to.permanents.as_ref())
                .is_none_or(|scope| in_play(scope) && damage_scope_valid(scope, d))
    });
    // CR 609.7a: "a red spell" is a source only on the stack.
    let on_stack = |scope: &Scope| scope.zone() == Some(&ZoneExpr::Stack);
    let source_scope = |scope: &Option<Scope>| {
        scope
            .as_ref()
            .is_none_or(|scope| damage_scope_valid(scope, d) && (in_play(scope) || on_stack(scope)))
    };
    recipients
        && source_scope(&event.by)
        && source_scope(&event.involving)
        && (event.involving.is_none() || (event.by.is_none() && event.to.is_none()))
}

/// CR 614.1a, 614.9, 615.1: what a static ability makes of matching damage.
/// No battle is admitted, so every permanent that can be dealt damage is a
/// creature or a planeswalker (CR 120.1).
pub(super) fn validate_damage_replacement(
    replacement: &Replacement,
    event: &DamageEvent,
    zone: crate::FunctioningZone,
    definition: &crate::Definition,
) -> Result<bool, String> {
    let change = &replacement.change;
    if !damage_event_valid(event, definition)
        || !event.admits_change(replacement)
        || !match change {
            EventChange::Redirect {
                to: DestinationOfHit::Bound(to),
            } => match to {
                Ref::Source => event.to.is_some(),
                Ref::AttachedTo => {
                    event.to.is_some() && host_bound(&Scope::attached(Pred(vec![])), definition)
                }
                _ => false,
            },
            EventChange::Prevent { amount } => match amount {
                PreventionAmount::All | PreventionAmount::Half { .. } => true,
                PreventionAmount::UpTo { amount } | PreventionAmount::AllBut { amount } => {
                    Counting::cost().supplies(amount)
                }
            },
            _ => true,
        }
    {
        return Ok(false);
    }
    // CR 614.6, 615.5: only a prevention or what replaces the damage
    // entirely says what else happens, and only that reads its damage apart.
    if replacement.then.is_none() {
        return Ok(
            (!event.each_source || matches!(change, EventChange::Redirect { .. }))
                && !event.each_recipient,
        );
    }
    if !matches!(change, EventChange::Prevent { .. } | EventChange::Nothing) {
        return Ok(false);
    }
    super::super::tiers::validate_body(replacement, zone)
        .map_err(|e| format!("cell:static:replacement:body:{e}"))?;
    Ok(true)
}
