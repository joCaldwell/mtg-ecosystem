use super::*;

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
