use super::*;

/// CR 611.2c: a rules restriction can name one exact object or apply to a
/// live class of creatures. It does not grant or remove an ability. A
/// class is every creature its filter takes at each declaration, "you"
/// being the player who controlled the spell or ability (CR 109.5). With
/// `of`, that player controls it; it is never the object `except`. As in
/// [`super::CombatRule`], `P` and `O` name them as printed or as bound.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum CombatScope<T, P = PlayerExpr, O = Ref> {
    Target {
        target: T,
    },
    Matching {
        filter: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<P>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        except: Option<O>,
    },
}

impl<T, P, O> CombatScope<T, P, O> {
    /// CR 611.2a, 514.2, 800.4m: the durations a resolving combat
    /// restriction is admitted with: until combat ends, until cleanup or
    /// until its controller's next turn begins (detain, CR 701.35a), and for
    /// a named object also for as long as that object has counters (CR
    /// 611.2b). The checker, the stored-effect invariant and restore read
    /// this one predicate.
    pub fn admits_until(&self, until: &Until) -> bool {
        match until {
            Until::EndOfCombat | Until::EndOfTurn | Until::ControllerNextTurn => true,
            Until::AsLongAs { cond } => {
                matches!(self, Self::Target { .. }) && cond.reads_recipient_counters()
            }
            Until::EndOfControllerNextTurn
            | Until::ControllerNextStep { .. }
            | Until::Indefinite => false,
        }
    }

    /// CR 508.1a, 509.1a: whether the scope takes in either every creature
    /// a player could declare or none of them.
    pub(in crate::kir) fn whole_declaration(&self) -> bool {
        matches!(self, Self::Matching { filter, except: None, .. } if filter.whole_declaration())
    }
}

/// How long a continuous effect lasts (CR 611.2a-b).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Until {
    /// CR 514.2: until the cleanup step of the turn it was created in.
    EndOfTurn,
    EndOfCombat,
    /// Until the controller's next turn begins.
    ControllerNextTurn,
    /// CR 514.2, 611.2a: through the cleanup step of the controller's next
    /// turn ("until the end of your next turn").
    EndOfControllerNextTurn,
    /// CR 500.4: until `step` next begins in a turn of the controller ("until
    /// your next end step", "until the beginning of your next upkeep"). The
    /// turn is its owner's even after they leave the game (CR 800.4j); if
    /// the controller left before that turn began, it ends where that turn
    /// would have begun (CR 800.4m).
    ControllerNextStep {
        step: crate::BeginningStep,
    },
    /// CR 611.2b: for as long as `cond` holds, read by
    /// [`super::check_cond`] at [`super::CondSite::Duration`]. It ends the
    /// first time `cond` is false and never starts again; if `cond` is false
    /// as the effect is created, it starts only if `cond` becomes true
    /// before its spell or ability finishes resolving.
    AsLongAs {
        cond: Cond,
    },
    /// No stated duration or the rest of the game (CR 611.2a).
    Indefinite,
}

/// CR 613.1: how a resolving continuous effect groups its changes. Each kind
/// has one rule for what it may last ([`Self::admits_until`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContinuousKind {
    /// CR 613.1b: control alone.
    Control,
    /// CR 613.4c-d: one signed power/toughness change or switch alone.
    Pump,
    /// CR 613.1f: one keyword grant, quoted ability grants, or both.
    Grant,
    /// CR 613.1d-f, 613.4b: fixed characteristic values over layers 4-7b.
    Setter,
    /// CR 608.2c, 701.47a: each member of a bound pool (Amass's Army) gains
    /// creature subtypes for as long as it remains.
    PoolSubtypes,
}

impl ContinuousKind {
    /// A grant to a counted pool follows the grant's duration. Only a
    /// subtype change uses the bound pool's indefinite duration.
    pub fn of(what: &SetExpr, changes: &[Change]) -> Self {
        if Self::grants(changes) {
            return Self::Grant;
        }
        if let SetExpr::Pool {
            pool: Ref::BoundVar { .. },
        } = what
        {
            return Self::PoolSubtypes;
        }
        match changes {
            [Change::Controller { .. }] => Self::Control,
            [Change::PowerToughness { .. } | Change::SwitchPowerToughness] => Self::Pump,
            _ => Self::Setter,
        }
    }

    /// CR 113.10a, 613.1f: keywords first, if any, then quoted abilities.
    pub fn grants(changes: &[Change]) -> bool {
        let keywords = changes.iter().take_while(|c| c.grants_unquoted()).count();
        let quotes = &changes[keywords..];
        !changes.is_empty()
            && quotes
                .iter()
                .all(|c| matches!(c, Change::GrantAbility { .. }))
    }

    /// CR 611.2a-b, 514.2, 800.4m: the durations each kind is admitted with.
    /// An "as long as" bound is admitted here and then read by the checker
    /// at [`super::CondSite::Duration`]. [`Self::duration_refusal`] reads
    /// it.
    pub fn admits_until(self, until: &Until) -> bool {
        use Until as U;
        match self {
            Self::Control => matches!(
                until,
                U::EndOfTurn | U::EndOfControllerNextTurn | U::Indefinite | U::AsLongAs { .. }
            ),
            // CR 500.5a, 511.2: "until end of combat" (Murk Dwellers).
            Self::Pump => matches!(until, U::EndOfTurn | U::ControllerNextTurn | U::EndOfCombat),
            Self::Grant => matches!(
                until,
                U::EndOfTurn
                    | U::ControllerNextTurn
                    | U::EndOfControllerNextTurn
                    | U::AsLongAs { .. }
            ),
            // CR 611.2a, 400.7: with no stated duration a setter lasts
            // while its recipient remains the same object. CR 500.5a:
            // "until end of combat" (Jade Statue).
            Self::Setter => matches!(
                until,
                U::EndOfTurn
                    | U::ControllerNextTurn
                    | U::EndOfCombat
                    | U::AsLongAs { .. }
                    | U::Indefinite
            ),
            Self::PoolSubtypes => *until == U::Indefinite,
        }
    }

    /// CR 611.2a-b: the named reason a continuous effect's duration is
    /// refused, or `None` when it is admitted. The checker, the stored-effect
    /// invariant and restore read this one rule.
    pub fn duration_refusal(
        what: &SetExpr,
        changes: &[Change],
        until: &Until,
    ) -> Option<&'static str> {
        let kind = Self::of(what, changes);
        // CR 611.2a, 400.7: a grant with no stated duration stays
        // with the captured card until it leaves exile.
        if kind == Self::Grant
            && matches!(
                what,
                SetExpr::LiveResult {
                    zone: crate::kir::ResultZone::Exile,
                    ..
                }
            )
        {
            return (*until != Until::Indefinite).then_some("exile grant duration");
        }
        // CR 611.2a, 611.3d: what a play permission gives stays with the
        // spell or land played.
        if kind == Self::Grant
            && *until == Until::Indefinite
            && matches!(what, SetExpr::Captured {})
        {
            return None;
        }
        // CR 611.2a: an unbounded keyword grant follows the actual result objects.
        if kind == Self::Grant
            && *until == Until::Indefinite
            && matches!(
                what,
                SetExpr::LiveResult {
                    zone: crate::kir::ResultZone::Battlefield,
                    ..
                } | SetExpr::Pool {
                    pool: Ref::StepResult {
                        role: StepRole::Objects,
                        ..
                    }
                }
            )
            && matches!(changes, [change] if change.grants_unquoted())
        {
            return None;
        }
        // CR 613.4d, 514.2: a switch is printed only "until end of turn".
        if changes.contains(&Change::SwitchPowerToughness) && *until != Until::EndOfTurn {
            return Some("power and toughness switch duration");
        }
        if !kind.admits_until(until) {
            return Some(match kind {
                Self::Control => "gain control duration",
                Self::Pump => "pump duration",
                Self::Grant => "keyword grant duration",
                Self::Setter => "characteristic setter values or duration",
                Self::PoolSubtypes => "bound characteristic setter type or duration",
            });
        }
        // CR 205.3d, 611.2a, 613.1d,f: resolving creature subtypes alone,
        // ability loss and ability prohibition require a printed duration.
        if kind == Self::Setter && *until == Until::Indefinite {
            if !changes.is_empty()
                && changes
                    .iter()
                    .all(|c| matches!(c, Change::Subtypes { .. } | Change::AllCreatureTypes))
            {
                return Some("creature subtypes duration");
            }
            if changes.iter().any(|c| {
                matches!(
                    c,
                    Change::RemoveAllAbilities { .. }
                        | Change::RemoveKeywords { .. }
                        | Change::ForbidKeywords { .. }
                )
            }) {
                return Some("ability loss duration");
            }
        }
        None
    }
}
