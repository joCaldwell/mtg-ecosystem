//! Shared trusted-input primitives. Public-API witnesses have a separate permitted-input driver.
use super::*;
use std::{cell::Cell, sync::Arc};

/// Shared trusted-input decision driver for white-box engine tests.
pub struct Driver;
impl Driver {
    /// Advance `game` in `quantum`-sized budgets until a non-suspended boundary.
    pub fn settle(game: &mut Game, quantum: u64) -> Advance {
        assert!(quantum > 0);
        for _ in 0..2_000 {
            let result = game.advance(Budget::new(quantum));
            game.drain_trace(&mut |_| {});
            if !matches!(result, Advance::Suspended { .. }) {
                return result;
            }
        }
        panic!("no boundary within 2000 advances")
    }

    /// Advance `game` at `quantum` until it awaits a rules decision and return it.
    /// Its player's view must build: a real game stops when one doesn't.
    pub fn request(game: &mut Game, quantum: u64) -> Decision<Rules> {
        match Self::settle(game, quantum) {
            Advance::AwaitingDecision(request) => {
                game.observe_seat(request.player.0);
                request
            }
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn answer(game: &mut Game, quantum: u64, answer: Answer) {
        let request = Self::request(game, quantum);
        game.respond(request.player, request.id, answer).unwrap();
    }

    /// Return the current `ObjectId` for `CardId(id)`.
    pub fn object(game: &Game, id: u32) -> ObjectId {
        game.object_id(CardId(id)).unwrap()
    }

    /// Submit priority action `action` to the pending decision.
    pub fn action(game: &mut Game, action: Action<Rules>) {
        let decision = Self::request(game, u64::MAX);
        let answer = decision.pick_one(&Candidate::Action { action }).unwrap();
        game.respond(decision.player, decision.id, answer).unwrap();
    }

    /// Pick `object` at the pending object-choice decision.
    pub fn pick_object(game: &mut Game, object: ObjectId) {
        let decision = Self::request(game, u64::MAX);
        let answer = decision.pick_one(&Candidate::Object { object }).unwrap();
        game.respond(decision.player, decision.id, answer).unwrap();
    }

    /// Announce casting `card` at the pending priority decision.
    pub fn cast(game: &mut Game, card: CardId) {
        let object = game.object_id(card).unwrap();
        Self::action(game, Action::Cast { card: object });
    }

    /// Install a private fixture ability on a permanent whose identity the
    /// test needs to keep as the damage source.
    pub fn add_damage_activation(definition: &mut Definition, amount: Quantity) {
        definition.activated.push(ActivatedAbility {
            keyword: None,
            name: None,
            functioning_zone: FunctioningZone::Battlefield,
            x_mana: 0,
            spend_only: None,
            tap_generic: false,
            hybrid_mana: vec![],
            restriction: None,
            cost: ActivationCost(vec![CostTerm::TapSource]),
            program: SpellProgram {
                timing: SpellTiming::Instant,
                resolution: SpellResolution::Instructions,
                functioning_zone: FunctioningZone::Stack,
                variable_target_count: None,
                division: None,
                targets: vec![TargetSpec {
                    slot: 0,
                    selection_id: "line:0:1".into(),
                    chooser: Chooser::Controller,
                    stage: EvaluationStage::Announcement,
                    domain: TargetDomain::AnyDamageTarget,
                    announcement: Default::default(),
                    filter: None,
                    mode: None,
                }],
                instructions: vec![Instruction::act(
                    mtg_contracts::kir::Verb::damage(
                        mtg_contracts::kir::Ref::Source,
                        mtg_contracts::kir::DamageTo::Ref {
                            who: mtg_contracts::kir::Ref::Target { slot: 0 },
                        },
                        Amount::Fixed { value: amount },
                    ),
                    0,
                )],
            },
            modal: None,
            cost_changes: vec![],
        });
        definition.source_labels = None;
        definition.capabilities = definition.requirements();
    }

    /// Drive a targeted damage activation to its pre-commit boundary.
    pub fn prepare_damage_activation(
        game: &mut Game,
        source: ObjectId,
        ability: ActivatedAbilityIdentity<ObjectId, crate::EffectKey>,
        recipient: DamageRecipient,
    ) {
        Self::action(
            game,
            Action::ActivateAbility {
                object: source,
                ability,
            },
        );
        let request = Self::request(game, u64::MAX);
        game.respond(
            request.player,
            request.id,
            request.entity_targets(vec![match recipient {
                DamageRecipient::Player { player } => TargetEntity::Player { player },
                DamageRecipient::Permanent { object } => TargetEntity::Object { object },
            }]),
        )
        .unwrap();
        for _ in 0..game.live_players().len() {
            Self::pass(game);
        }
        for _ in 0..64 {
            if game.pending_damage().is_ok() {
                return;
            }
            assert_eq!(
                game.advance(Budget::new(1)),
                Advance::Suspended {
                    required_minimum: 1
                }
            );
        }
        panic!("no prepared activation damage");
    }

    /// Tap `lands` in order, finish the mana window, and complete unrestricted spending.
    pub fn pay(game: &mut Game, lands: &[u32]) {
        for id in lands {
            let object = Self::object(game, *id);
            let decision = Self::request(game, u64::MAX);
            let source = decision
                .index(&Candidate::Action {
                    action: Action::ActivateMana { object },
                })
                .unwrap();
            Self::answer(
                game,
                u64::MAX,
                Answer::Pay {
                    pay: PayAnswer::activate(source),
                },
            );
        }
        Self::answer(
            game,
            u64::MAX,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
        );
        game.complete_test_mana();
    }

    /// Pass priority at the pending priority decision.
    pub fn pass(game: &mut Game) {
        Self::action(game, Action::Pass);
    }
}

/// A replay journal alone cannot distinguish a pending response from its
/// consumption. Retain the exact boundary and independently reached state.
pub struct JournalCase {
    prepared: Arc<Prepared>,
    inputs: ReplayJournal,
    boundary: u64,
    digest: String,
}
impl From<&Game> for JournalCase {
    fn from(game: &Game) -> Self {
        Self {
            prepared: Arc::clone(&game.prepared),
            inputs: game.replay_journal(),
            boundary: game.rule_boundary(),
            digest: game.state_digest().unwrap(),
        }
    }
}

impl JournalCase {
    fn extends(&self, prefix: &Self) -> bool {
        Arc::ptr_eq(&self.prepared, &prefix.prepared)
            && self.boundary >= prefix.boundary
            && self.inputs.decisions.starts_with(&prefix.inputs.decisions)
            && self
                .inputs
                .concessions
                .starts_with(&prefix.inputs.concessions)
            && self
                .inputs
                .concessions
                .get(prefix.inputs.concessions.len())
                .is_none_or(|input| {
                    input.boundary >= prefix.boundary
                        && input.after_decisions >= prefix.inputs.decisions.len() as u64
                })
    }
}

fn advance_to(game: &mut Game, boundary: u64, quantum: u64) {
    while game.rule_boundary() < boundary {
        let before = game.rule_boundary();
        game.advance(Budget::new(quantum.min(boundary - before)));
        game.drain_trace(&mut |_| {});
        assert!(game.rule_boundary() > before);
    }
    assert_eq!(game.rule_boundary(), boundary);
}

fn recover_journal(
    case: &JournalCase,
    game: &mut Game,
    from_decisions: usize,
    from_concessions: usize,
    quantum: u64,
) {
    game.replay_in_room(case.inputs.room).unwrap();
    let mut concessions = case.inputs.concessions[from_concessions..]
        .iter()
        .peekable();
    for ordinal in from_decisions..=case.inputs.decisions.len() {
        while let Some(input) = concessions.next_if(|c| c.after_decisions == ordinal as u64) {
            advance_to(game, input.boundary, quantum);
            game.concede(input.player).unwrap();
        }
        if let Some(input) = case.inputs.decisions.get(ordinal) {
            let request = Driver::request(game, quantum);
            assert_eq!(
                (request.player, request.id),
                (input.player, input.decision_id)
            );
            game.respond(input.player, input.decision_id, input.answer.clone())
                .unwrap();
        }
    }
    assert!(concessions.next().is_none());
    advance_to(game, case.boundary, quantum);
}

/// Whether `MTG_RECOVERY=full` selects the full recovery matrix, and the full
/// step counts of trimmed recovery tests. Any other value is rejected, so a
/// mistyped request never silently runs the default.
pub(super) fn full_recovery() -> bool {
    static FULL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FULL.get_or_init(|| match std::env::var("MTG_RECOVERY") {
        Ok(value) if value == "full" => true,
        Ok(value) if value.is_empty() => false,
        Ok(value) => panic!("MTG_RECOVERY must be unset or \"full\", not {value:?}"),
        Err(std::env::VarError::NotPresent) => false,
        Err(error) => panic!("MTG_RECOVERY: {error}"),
    })
}

/// Prove that the case's recorded inputs recover its exact state across trace
/// modes and step budgets. Called directly by the `recovery` corpus and under
/// `MTG_RECOVERY=full` (`npm run check:engine:slow`).
///
/// By default this replays to the boundary in Off, drives the journal in
/// Detailed at quantum 1 through the same decision ids, and restores and forks
/// that game. `MTG_RECOVERY=full` replays every trace mode at quanta 1 and
/// `u64::MAX` (docs/game-engine-development.md#choose-focused-checks).
pub fn assert_recoverable(case: JournalCase) {
    if full_recovery() {
        return assert_recoverable_matrix(case);
    }
    let off = Game::replay_to_verified(
        case.prepared.as_ref().clone(),
        &case.inputs,
        Some(case.boundary),
        TraceMode::Off,
    )
    .unwrap();
    assert_eq!(off.state_digest().unwrap(), case.digest);
    assert!(off.trace.verification.is_none());
    let mut game = Game::for_verified_replay(case.prepared.as_ref().clone(), TraceMode::Detailed);
    recover_journal(&case, &mut game, 0, 0, 1);
    assert_eq!(game.state_digest().unwrap(), case.digest);
    assert!(game.trace.verification.is_some());
    assert_restores_and_forks(&game);
}

/// A recovery checkpoint at a pending decision inside a scenario. Per PR only
/// the first such checkpoint in each test (libtest runs each test on its own
/// thread) is proven; the scenario's end keeps `assert_restorable`.
/// `MTG_RECOVERY=full` proves every one with the full matrix.
pub fn assert_recoverable_pending(game: &Game) {
    thread_local!(static PROVEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if full_recovery() || !PROVEN.with(|proven| proven.replace(true)) {
        assert_recoverable(game.into());
    }
}

const TRACE_MODES: [TraceMode; 4] = [
    TraceMode::Off,
    TraceMode::Compact,
    TraceMode::Stream,
    TraceMode::Detailed,
];

struct RecoveryPrefix {
    case: JournalCase,
    // One independent replay per trace mode and quantum, in matrix order.
    games: Vec<Game>,
}

fn assert_recoverable_matrix(case: JournalCase) {
    // Libtest runs each test on its own thread. Only keep the last proved
    // checkpoint; another scenario or a divergent branch starts from admission.
    thread_local! {
        static PREFIX: Cell<Option<RecoveryPrefix>> = const { Cell::new(None) };
    }
    let previous = PREFIX
        .take()
        .filter(|previous| case.extends(&previous.case));
    let (from_decisions, from_concessions, mut replays) = match previous {
        Some(prefix) => (
            prefix.case.inputs.decisions.len(),
            prefix.case.inputs.concessions.len(),
            prefix.games.into_iter(),
        ),
        None => (0, 0, Vec::new().into_iter()),
    };
    let mut games = Vec::with_capacity(TRACE_MODES.len() * 2);
    let mut verification = None;
    for mode in TRACE_MODES {
        let replay = Game::replay_to_verified(
            case.prepared.as_ref().clone(),
            &case.inputs,
            Some(case.boundary),
            mode,
        )
        .unwrap();
        assert_eq!(replay.state_digest().unwrap(), case.digest);
        match mode {
            TraceMode::Off => assert!(replay.trace.verification.is_none()),
            TraceMode::Compact => {
                verification = replay.trace.verification.clone();
                assert!(verification.is_some());
            }
            TraceMode::Stream | TraceMode::Detailed => {
                assert!(replay.trace.verification.is_some());
                if verification.is_some() {
                    assert_eq!(verification, replay.trace.verification);
                }
            }
        }
        for quantum in [1, u64::MAX] {
            let mut game = replays
                .next()
                .unwrap_or_else(|| Game::for_verified_replay(case.prepared.as_ref().clone(), mode));
            recover_journal(&case, &mut game, from_decisions, from_concessions, quantum);
            // Compare even reused prefixes against a fresh full replay at each checkpoint.
            assert_eq!(game.state, replay.state);
            assert_eq!(game.trace(), replay.trace());
            assert_restores_and_forks(&game);
            games.push(game);
        }
    }
    PREFIX.set(Some(RecoveryPrefix { case, games }));
}

fn assert_restores_and_forks(game: &Game) {
    let restored = restore_snapshot(game, &game.snapshot().unwrap());
    assert_eq!(restored.state, game.state);
    assert_eq!(restored.trace(), game.trace());
    let fork = restored.fork();
    assert_eq!(fork.state, game.state);
    assert_eq!(fork.trace(), game.trace());
}

/// Restore `snapshot` of `game` with every check of `Game::restore`: strict
/// decode, identity and hash, state invariants, and an independent replay of
/// its accepted inputs compared in state and trace. Per PR, successive
/// snapshots of one run in a test share that trace mode's `SnapshotVerifier`,
/// so each proof replays only the inputs after the previous one; core's
/// `sequence_verification_matches_standalone_restore` proves the two agree.
/// A snapshot of another run (or any sequence error) restarts its mode from a
/// fresh verifier, whose verdict stands. `MTG_RECOVERY=full` always restores
/// standalone.
pub fn restore_snapshot(game: &Game, snapshot: &str) -> Game {
    thread_local!(static VERIFIERS: std::cell::RefCell<Vec<(TraceMode, SnapshotVerifier)>> =
        const { std::cell::RefCell::new(Vec::new()) });
    let mode = game.trace.mode;
    let fresh = || SnapshotVerifier::for_verified_replay_shared(Arc::clone(&game.prepared), mode);
    if full_recovery() {
        return fresh().verify(snapshot).unwrap();
    }
    VERIFIERS.with_borrow_mut(|verifiers| {
        let shared = verifiers
            .iter_mut()
            .find(|(m, v)| *m == mode && v.matches_prepared(&game.prepared));
        if let Some(restored) = shared.and_then(|(_, v)| v.verify(snapshot).ok()) {
            return restored;
        }
        let mut verifier = fresh();
        let restored = verifier.verify(snapshot).unwrap();
        verifiers.retain(|(m, _)| *m != mode);
        verifiers.push((mode, verifier));
        restored
    })
}

/// A checkpoint inside a scenario: the state validates, and its snapshot
/// restores (`restore_snapshot`) and re-encodes to the same bytes.
pub fn assert_restorable(game: &Game) {
    if !game.is_committed_valid() {
        game.validate_state().unwrap();
    }
    let snapshot = game.snapshot().unwrap();
    assert_eq!(
        restore_snapshot(game, &snapshot).snapshot().unwrap(),
        snapshot
    );
}

impl Game {
    /// Select an intent for a driver which first settles the current step.
    pub fn next_test_decision(&self) -> Decision<Rules> {
        self.pending_decision()
            .unwrap()
            .unwrap_or_else(|| Driver::request(&mut self.fork(), u64::MAX))
    }
    /// Settle a fork of `self` and return its pending viewer decision.
    pub fn next_test_viewer_decision(&self) -> Decision<Viewer> {
        let d = self.next_test_decision();
        let mut game = self.fork();
        Driver::request(&mut game, u64::MAX);
        let QueryResult::Complete(QueryValue::Decision(Some(d))) =
            game.player_decision_for(d.player, Budget::unlimited())
        else {
            panic!("missing viewer decision")
        };
        d
    }
}
