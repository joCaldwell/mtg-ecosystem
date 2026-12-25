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
    /// What a duration of these rules may ask about ([`Until::admits`]).
    pub fn hold(&self) -> CombatHold {
        match self {
            Self::Target { .. } => CombatHold::Named,
            Self::Matching { of, .. } => CombatHold::Class {
                of_player: of.is_some(),
            },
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
    /// CR 611.2a: during the next turn of the one player the effect names:
    /// the first of theirs to begin after it was created. It does nothing
    /// before that turn and ends with it, after its cleanup step (CR 514.2
    /// ends only "until end of turn" and "this turn" there). If the player
    /// left first, it never starts (CR 800.4m).
    DuringNextTurn,
    /// CR 611.2b: for as long as `cond` holds, read by
    /// [`super::Asker::lasting`]. It ends the
    /// first time `cond` is false and never starts again; if `cond` is false
    /// as the effect is created, it starts only if `cond` becomes true
    /// before its spell or ability finishes resolving.
    AsLongAs {
        cond: Cond,
    },
    /// CR 607.2a, 611.2a: until an ability of the effect's source next exiles
    /// a card linked to it ("until you exile another card with [this]"). If
    /// the source is gone first, it never ends.
    NextLinkedExile,
    /// No stated duration or the rest of the game (CR 611.2a).
    Indefinite,
}
