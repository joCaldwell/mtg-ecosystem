use super::*;

// Flat-State oracle based on 364cbdc, before ownership groups and persistent
// audit arrays. Update its independent layout for deliberate snapshot changes
// so it still detects an accidental nesting, default or encoding change.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FlatStateReference {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    tokens: BTreeMap<CardId, tokens::TokenIdentity>,
    // Deterministic conservative charge for inputs and potential detailed
    // evidence, even in Off/Compact modes. Replay proves the counter.
    #[serde(default, skip_serializing_if = "stored_history::is_zero_charge")]
    retained_auxiliary_charge: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    typed_fault: Option<RuleFault>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    match_state: Option<MatchState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effects: Vec<ResolvedEffect>,
    #[serde(default, skip_serializing_if = "triggers::is_zero")]
    next_effect_id: u64,
    #[serde(default, skip_serializing_if = "triggers::is_zero")]
    next_damage_transaction_id: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending_triggers: Vec<PendingTrigger>,
    resolution_triggers: BTreeMap<StackId, serde_json::Value>,
    #[serde(default, skip_serializing_if = "triggers::is_zero")]
    next_trigger_id: u64,
    libraries: BTreeMap<PlayerId, Vec<CardId>>,
    graveyards: [Vec<ObjectId>; 4],
    combat: Vec<Attacker>,
    combat_declared: bool,
    damage_choices: BTreeMap<ObjectId, Vec<(ObjectId, Quantity)>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    defender_damage_choices: BTreeMap<ObjectId, (DamageRecipient, Quantity)>,
    /// CR510.4/702.7b: incarnation-bound first-step eligibility, retained even
    /// after combat departure. Empty in every historical profile.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    first_strike_participants: BTreeSet<ObjectId>,
    /// CR509.1g/506.4/511.3: blocking status is independent of the remaining
    /// attacker links and lasts until this creature leaves combat.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    blocking_creatures: BTreeSet<ObjectId>,
    cleanup_repeat: bool,
    simultaneous_losses: bool,
    losing_players: Vec<PlayerId>,
    revision: u64,
    rule_steps: u64,
    visibility: Vec<Knowledge>,
    players: Vec<Player>,
    cards: BTreeMap<CardId, Card>,
    objects: BTreeMap<CardId, Object>,
    active: Option<PlayerId>,
    turn_owner: PlayerId,
    turn: TurnState,
    original_seating: Vec<PlayerId>,
    history: history_query::HistoryLedger,
    play_permission_uses: [Vec<serde_json::Value>; 4],
    commanders: CommanderLedger,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    commander_returns: BTreeSet<ObjectId>,
    #[serde(
        default = "initial_timestamp",
        skip_serializing_if = "is_initial_timestamp"
    )]
    timestamps: u64,
    external_inputs: Vec<ExternalInput>,
    pending_concessions: Vec<PlayerId>,
    priority: PlayerId,
    passes: Vec<PlayerId>,
    next_stack_id: u32,
    stack: Vec<StackInstance>,
    frame: Frame,
    pending: Option<PendingInput>,
    journal: Vec<AcceptedInput>,
    next_batch_id: u64,
    next_event_sequence: u64,
}

fn initial_timestamp() -> u64 {
    1
}

fn is_initial_timestamp(timestamp: &u64) -> bool {
    *timestamp == initial_timestamp()
}

fn game() -> Game {
    Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()))
}

fn states() -> Vec<State> {
    let mut game = game();
    let mut states = vec![game.state.clone()];
    game.respond(
        PlayerId(0),
        0,
        game.next_test_decision()
            .activate_mana(game.object_id(CardId(0)).unwrap()),
    )
    .unwrap();
    states.push(game.state.clone());
    assert!(matches!(
        game.advance(Budget::unlimited()),
        Advance::AwaitingDecision(_)
    ));
    game.concede(PlayerId(3)).unwrap();
    states.push(game.state.clone());
    assert!(matches!(
        game.advance(Budget::unlimited()),
        Advance::AwaitingDecision(_)
    ));
    states.push(game.state.clone());
    states
}

#[test]
fn ownership_groups_preserve_the_frozen_flat_wire_contract_and_roundtrip() {
    for state in states() {
        let encoded = canonical(&state).unwrap();
        let reference: FlatStateReference = strict_read(&encoded).unwrap();
        assert_eq!(canonical(&reference).unwrap(), encoded);
        let restored: State = strict_read(&encoded).unwrap();
        assert_eq!(restored, state);
        assert_eq!(canonical(&restored).unwrap(), encoded);
        assert_eq!(
            state_digest::state_digest(&state).unwrap(),
            digest(&reference).unwrap()
        );
        let value: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        let fields = value.as_object().unwrap();
        for internal_group in ["rules", "knowledge", "audit"] {
            assert!(!fields.contains_key(internal_group));
        }
        assert!(fields["visibility"].is_array());
        assert!(fields["journal"].is_array());
        assert!(fields["external_inputs"].is_array());
    }
}

#[test]
fn flat_state_decoder_rejects_unknown_duplicate_and_missing_group_fields() {
    let state = game().committed.state;
    let encoded = canonical(&state).unwrap();
    for added in [
        "\"rules\":{}",
        "\"knowledge\":{}",
        "\"audit\":{}",
        "\"unexpected\":true",
        "\"revision\":0",
        "\"visibility\":[]",
        "\"journal\":[]",
    ] {
        let malformed = format!("{{{added},{}", &encoded[1..]);
        assert!(
            serde_json::from_str::<State>(&malformed).is_err(),
            "accepted {added}"
        );
        assert!(
            strict_read::<State>(&malformed).is_err(),
            "accepted {added}"
        );
    }
    for required in [
        "players",
        "visibility",
        "journal",
        "external_inputs",
        "resolution_triggers",
    ] {
        let mut value: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        value.as_object_mut().unwrap().remove(required);
        assert!(
            strict_read::<State>(&canonical(&value).unwrap()).is_err(),
            "missing {required}"
        );
    }
}

#[test]
fn rules_knowledge_and_audit_mutations_are_isolated_between_forks() {
    let mut original = game();
    original
        .respond(
            PlayerId(0),
            0,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        )
        .unwrap();
    let baseline = original.state.clone();
    let snapshot = original.snapshot().unwrap();
    let sibling = original.fork();
    let mut branch = original.fork();

    branch.state.rules.players[0]
        .life
        .subtract(&Quantity::from(1));
    assert_ne!(branch.state.rules, baseline.rules);
    assert_eq!(branch.state.knowledge, baseline.knowledge);
    assert_eq!(branch.state.audit, baseline.audit);

    branch.state.knowledge.visibility[0].namespace = Some("isolated-test-view".into());
    assert_ne!(branch.state.knowledge, baseline.knowledge);
    assert_eq!(branch.state.audit, baseline.audit);

    branch.state.audit.journal[0].answer = Answer::Pay {
        pay: PayAnswer::Finish {
            undo_on_failure: true,
        },
    };
    branch.state.audit.external_inputs.push(ExternalInput {
        after_decisions: 1,
        boundary: 0,
        player: PlayerId(3),
    });
    assert_ne!(branch.state.audit, baseline.audit);
    assert_eq!(original.state, baseline);
    assert_eq!(sibling.state, baseline);
    assert_eq!(original.snapshot().unwrap(), snapshot);
    assert_eq!(sibling.snapshot().unwrap(), snapshot);
}
