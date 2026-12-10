use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FlatStateReference {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    tokens: BTreeMap<CardId, tokens::TokenIdentity>,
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
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    first_strike_participants: BTreeSet<ObjectId>,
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
    #[serde(default = "ts1", skip_serializing_if = "is_ts1")]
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
fn ts1() -> u64 {
    1
}
fn is_ts1(t: &u64) -> bool {
    *t == 1
}

#[test]
fn ownership_groups_preserve_the_frozen_flat_wire_contract_and_roundtrip() {
    let mut g = Game::new(land_return());
    let mut out = vec![g.state.clone()];
    let land = g.obj(0);
    g.respond(PlayerId(0), 0, g.next_test_decision().activate_mana(land))
        .unwrap();
    out.push(g.state.clone());
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::AwaitingDecision(_)
    ));
    g.concede(PlayerId(3)).unwrap();
    out.push(g.state.clone());
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::AwaitingDecision(_)
    ));
    out.push(g.state.clone());
    for st in out {
        let enc = canonical(&st).unwrap();
        let r: FlatStateReference = strict_read(&enc).unwrap();
        assert_eq!(canonical(&r).unwrap(), enc);
        let rest: State = strict_read(&enc).unwrap();
        assert_eq!((&rest, canonical(&rest).unwrap()), (&st, enc.clone()));
        assert_eq!(
            state_digest::state_digest(&st).unwrap(),
            digest(&r).unwrap()
        );
        let val: serde_json::Value = j(&enc);
        let m = val.as_object().unwrap();
        for k in ["rules", "knowledge", "audit"] {
            assert!(!m.contains_key(k));
        }
        assert!(
            m["visibility"].is_array()
                && m["journal"].is_array()
                && m["external_inputs"].is_array()
        );
    }
}

#[test]
fn flat_state_decoder_rejects_unknown_duplicate_and_missing_group_fields() {
    let enc = canonical(&Game::new(land_return()).committed.state).unwrap();
    let bads = [
        "\"rules\":{}",
        "\"knowledge\":{}",
        "\"audit\":{}",
        "\"unexpected\":true",
        "\"revision\":0",
        "\"visibility\":[]",
        "\"journal\":[]",
    ];
    for add in bads {
        let bad = format!("{{{add},{}", &enc[1..]);
        assert!(
            serde_json::from_str::<State>(&bad).is_err() && strict_read::<State>(&bad).is_err(),
            "{add}"
        );
    }
    for req in [
        "players",
        "visibility",
        "journal",
        "external_inputs",
        "resolution_triggers",
    ] {
        let mut v: serde_json::Value = j(&enc);
        v.as_object_mut().unwrap().remove(req);
        assert!(
            strict_read::<State>(&canonical(&v).unwrap()).is_err(),
            "{req}"
        );
    }
}

#[test]
fn rules_knowledge_and_audit_mutations_are_isolated_between_forks() {
    let mut orig = Game::new(land_return());
    orig.respond(PlayerId(0), 0, pass_pick()).unwrap();
    let (base, snap, sib, mut br) = (
        orig.state.clone(),
        orig.snapshot().unwrap(),
        orig.fork(),
        orig.fork(),
    );
    br.state.rules.players[0].life.subtract(&1.into());
    assert!(
        br.state.rules != base.rules
            && (&br.state.knowledge, &br.state.audit) == (&base.knowledge, &base.audit)
    );
    br.state.knowledge.visibility[0].namespace = Some("isolated-test-view".into());
    assert!(br.state.knowledge != base.knowledge && br.state.audit == base.audit);
    br.state.audit.journal[0].answer = finish_pay(true);
    br.state.audit.external_inputs.push(ExternalInput {
        after_decisions: 1,
        boundary: 0,
        player: PlayerId(3),
    });
    assert!(br.state.audit != base.audit && (&orig.state, &sib.state) == (&base, &base));
    assert_eq!(
        (orig.snapshot().unwrap(), sib.snapshot().unwrap()),
        (snap.clone(), snap)
    );
}
