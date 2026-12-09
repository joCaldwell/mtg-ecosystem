//! Counted and specified token creation from exact current-cut source on
//! private boards (CR 111.1-111.4, 111.10, 608.2h, 614.1c): predefined
//! Treasures from a reviewed trigger, a count read as the ability resolves,
//! "a token for each [filter]", keywords and tokens entering tapped. Tokens
//! one instruction creates enter in one event, so each sees the others
//! enter (CR 603.2c). Every board is checked for state validity, a snapshot
//! round trip and journal replay at every quantum.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Amount, Verb};
use mtg_core::testkit::*;
mod predefined;

use mtg_witness::record;

const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const GOBLIN_PIKER: &str = record!("50608184-90d3-43d2-a221-deb186c78323");
const KRENKO_MOB_BOSS: &str = record!("68418069-f615-40ef-ae0d-764192acae00");
const SECURE_THE_WASTES: &str = record!("b2347910-d6c6-4681-8316-7ef27056485c");
const OVERSEER_OF_THE_DAMNED: &str = record!("c1f085ce-5b52-45b3-aef0-f77f36b3da36");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn board(records: &[&str]) -> Board {
    let catalog = mtg_witness::catalog(records);
    Board::from_catalog(catalog, "r5-token-creation-witness")
}

/// Libraries come after the numbered cards, so card ids follow the board.
fn game(b: Board) -> Game {
    b.libraries("Island", 6)
        .seed([7; 32])
        .game(TraceMode::Detailed)
}

/// The battlefield tokens `player` controls named `name`.
fn tokens(g: &Game, player: PlayerId, name: &str) -> Vec<Object> {
    g.tokens(player.0, Some(name))
        .into_iter()
        .map(|id| g.current(id).unwrap().clone())
        .collect()
}

/// Rapacious Dragon: "When this creature enters, create two Treasure
/// tokens." The two Treasures come from one reviewed enters trigger
/// (CR 111.10a); one then pays for Lightning Bolt and is sacrificed.
#[test]
fn rapacious_dragon_creates_two_treasures_and_one_pays_for_a_spell() {
    let b = board(&[RAPACIOUS_DRAGON])
        .hand(0, "Rapacious Dragon")
        .hand(0, "Lightning Bolt")
        .battlefield_n(0, "Mountain", 5);
    let mut g = game(b.battlefield(1, "Grizzly Bears"));
    g.play_spell(0).pay(&[2, 3, 4, 5, 6]).to_priority();
    g.settle_and_recover();
    let treasures = tokens(&g, P0, "Treasure Token");
    assert_eq!(treasures.len(), 2);
    assert!(treasures.iter().all(|t| !t.tapped));
    let c = g.characteristics(treasures[0].id).unwrap();
    assert_eq!(c.kind, CardKind::Artifact);
    assert_eq!(c.subtypes, vec!["Treasure".to_string()]);
    let bear = g.obj(7);
    Driver::cast(&mut g, CardId(1));
    Driver::pick_object(&mut g, bear);
    // CR 111.10a: "{T}, Sacrifice this token: Add one mana of any color."
    let d = g.req();
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana {
                object: treasures[0].id,
            },
        })
        .unwrap();
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
    let d = g.req();
    assert!(matches!(d.reason, Reason::ManaColor { .. }), "{d:?}");
    let red = d.pick_one(&Candidate::Color { color: Color::R }).unwrap();
    g.reply(&d, red);
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    g.complete_test_mana();
    g.settle_and_recover();
    assert!(g.object_id(treasures[0].id.card).is_none());
    assert_eq!(tokens(&g, P0, "Treasure Token").len(), 1);
    assert_eq!(
        g.state.rules.objects[&bear.card].zone,
        Zone::Graveyard { owner: P1 }
    );
}

/// Krenko, Mob Boss: "{T}: Create X 1/1 red Goblin creature tokens, where
/// X is the number of Goblins you control." X is read as the ability
/// resolves (CR 608.2h): a Goblin bolted in response is not counted. The
/// tokens enter in one event, so Soul's Attendant triggers once for each
/// (CR 603.2c).
#[test]
fn krenko_counts_goblins_as_the_ability_resolves() {
    for respond in [false, true] {
        let mut g = game(
            board(&[KRENKO_MOB_BOSS, GOBLIN_PIKER])
                .hand(0, "Lightning Bolt")
                .permanent_or_hand("Krenko, Mob Boss", 1, 0, false)
                .battlefield(0, "Goblin Piker")
                .battlefield(0, "Mountain")
                .battlefield(0, "Soul's Attendant")
                .commander(CardId(1)),
        );
        assert!(crate::has_verb(
            g.copiable_definition(g.obj(1)).unwrap(),
            |verb| matches!(
                verb,
                Verb::CreateTokens {
                    count: Amount::Count { .. },
                    ..
                }
            ),
        ));
        let krenko = g.obj(1);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: krenko,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        if respond {
            let piker = g.obj(2);
            g.play_spell(0).target_obj(piker).pay(&[3]).to_priority();
        }
        // Resolve the bolt (if any) and Krenko's ability, stopping when the
        // Goblins have entered. Two simultaneous entries put two Soul's
        // Attendant triggers up for ordering; one goes straight to the stack.
        let expected = if respond { 1 } else { 2 };
        let mut triggered = 0;
        for _ in 0..16 {
            let d = g.req();
            if d.reason == Reason::OrderTriggers {
                triggered = d.candidates.len();
                break;
            }
            assert_eq!(d.reason, Reason::Priority, "{d:?}");
            if !tokens(&g, P0, "Goblin Token").is_empty() {
                triggered = g.state.rules.stack.len();
                break;
            }
            Driver::pass(&mut g);
        }
        assert_eq!(triggered, expected, "one trigger per token");
        let goblins = tokens(&g, P0, "Goblin Token");
        assert_eq!(goblins.len(), expected, "respond {respond}");
        // CR 111.2, 903.3: the borrowed commander's controller creates
        // and owns the tokens. Commander designation stays with the card.
        assert_eq!(g.state.rules.cards[&krenko.card].owner, P1);
        assert!(g.commander_ledger().history(krenko.card).is_some());
        for goblin in &goblins {
            assert_eq!(g.state.rules.cards[&goblin.id.card].owner, P0);
            assert!(g.commander_ledger().history(goblin.id.card).is_none());
        }
        let created = g
            .trace
            .records
            .iter()
            .find_map(|record| {
                let EvidenceRecord::Batch { batch } = &record.record else {
                    return None;
                };
                batch.occurrences.iter().find_map(|occurrence| {
                    if let EventFacts {
                        creation: Some(TokenCreation { objects, .. }),
                        ..
                    } = &occurrence.actual
                    {
                        Some(objects)
                    } else {
                        None
                    }
                })
            })
            .unwrap();
        assert_eq!(
            created,
            &goblins.iter().map(|goblin| goblin.id).collect::<Vec<_>>()
        );
        let c = g.characteristics(goblins[0].id).unwrap();
        assert_eq!((c.power, c.toughness), (Some(1.into()), Some(1.into())));
        assert_eq!(c.colors, vec![Color::R]);
        assert_eq!(c.subtypes, vec!["Goblin".to_string()]);
        g.checked_recoverable();
    }
}

/// Overseer of the Damned: "Whenever a nontoken creature an opponent
/// controls dies, create a tapped 2/2 black Zombie creature token." The
/// token enters tapped (CR 614.1c).
#[test]
fn overseer_of_the_damned_creates_a_tapped_zombie() {
    let mut g = game(
        board(&[OVERSEER_OF_THE_DAMNED])
            .hand(0, "Lightning Bolt")
            .battlefield(0, "Overseer of the Damned")
            .battlefield(0, "Mountain")
            .battlefield(1, "Grizzly Bears"),
    );
    let bear = g.obj(3);
    g.play_spell(0).target_obj(bear).pay(&[2]).to_priority();
    g.settle_and_recover();
    let zombies = tokens(&g, P0, "Zombie Token");
    assert_eq!(zombies.len(), 1);
    assert!(zombies[0].tapped);
    let c = g.characteristics(zombies[0].id).unwrap();
    assert_eq!((c.power, c.toughness), (Some(2.into()), Some(2.into())));
    assert_eq!(c.colors, vec![Color::B]);
}

/// Secure the Wastes: "Create X 1/1 white Warrior creature tokens." The
/// announced X opens the counted token cell; no fixed count is printed.
#[test]
fn secure_the_wastes_reads_the_announced_x() {
    let b = board(&[SECURE_THE_WASTES])
        .hand(0, "Secure the Wastes")
        .battlefield_n(0, "Plains", 3);
    let mut g = game(b);
    Driver::cast(&mut g, CardId(0));
    let decision = g.req();
    assert_eq!(decision.reason, Reason::AnnounceX);
    g.respond(
        decision.player,
        decision.id,
        Answer::Number { value: 2.into() },
    )
    .unwrap();
    Driver::pay(&mut g, &[1, 2, 3]);
    g.settle_and_recover();
    assert_eq!(tokens(&g, P0, "Warrior Token").len(), 2);
}

/// Krenko, Mob Boss beside 256 Goblin Pikers, ready in a precombat main phase,
/// asks for 257 Goblins, past the engine's 256 live-token capacity. That
/// capacity is a finite engine resource, not a rule, so a driven game ends as a
/// typed resource truncation, never a rules fault. The 41-turn Krenko mirror
/// that reaches the same fault from an opening is the slow-tier `mtg-sim`
/// witness; these boards prove the same claims per PR.
fn krenko_capacity_board() -> (Catalog, Prepared) {
    let catalog = mtg_witness::catalog(&[KRENKO_MOB_BOSS, GOBLIN_PIKER]);
    let board = Board::from_catalog(catalog.clone(), "r5-token-capacity-witness")
        .battlefield(0, "Krenko, Mob Boss")
        .battlefield_n(0, "Goblin Piker", 256);
    let prepared = board.libraries("Mountain", 2).seed([7; 32]).prepare();
    (catalog, prepared)
}

const CAPACITY_FAULT: &str = "token capacity exceeded";

/// The capacity board's match evidence and the live journal records it wrote
/// (a header, the accepted inputs and a footer), driven once per test binary.
struct CapacityMatch {
    prepared: Prepared,
    evidence: mtg_sim::play::Evidence<()>,
    records: Vec<serde_json::Value>,
}

fn krenko_capacity_match() -> &'static CapacityMatch {
    use mtg_sim::{play::run_prepared, policy::Policy};
    static MATCH: std::sync::OnceLock<CapacityMatch> = std::sync::OnceLock::new();
    MATCH.get_or_init(|| {
        let (catalog, prepared) = krenko_capacity_board();
        let mut live = Vec::new();
        let evidence = run_prepared(
            *mtg_sim::SIM_BUILD,
            &catalog,
            prepared.clone(),
            (),
            P0,
            false,
            Policy::Develop,
            [0; 4],
            1024,
            None,
            |record| {
                serde_json::to_writer(&mut live, record).map_err(|e| e.to_string())?;
                live.push(b'\n');
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            evidence.outcome,
            format!("resource_truncation: {CAPACITY_FAULT}")
        );
        assert_eq!((evidence.turns, evidence.winner), (1, None));
        let records = live
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect();
        CapacityMatch {
            prepared,
            evidence,
            records,
        }
    })
}

/// Verify a live journal of `inputs` closed by `footer`.
fn replay_capacity_live(
    prepared: &Prepared,
    inputs: &[serde_json::Value],
    footer: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut bytes = Vec::new();
    for record in inputs.iter().chain([footer]) {
        serde_json::to_writer(&mut bytes, record).unwrap();
        bytes.push(b'\n');
    }
    mtg_sim::play::replay_live_admitted(
        *mtg_sim::SIM_BUILD,
        std::io::Cursor::new(bytes),
        |(): ()| Ok(prepared.clone()),
    )
}

/// Both match verifiers reject `claim`, a (live footer field, evidence
/// field, value) forgery of the truncation, from the same accepted inputs.
fn assert_capacity_claim_rejected(claim: (&str, &str, serde_json::Value)) {
    let CapacityMatch {
        prepared,
        evidence,
        records,
    } = krenko_capacity_match();
    let (footer_field, evidence_field, value) = claim;
    let mut claimed = serde_json::to_value(evidence).unwrap();
    claimed[evidence_field] = value.clone();
    let claimed: mtg_sim::play::Evidence<()> = serde_json::from_value(claimed).unwrap();
    assert!(mtg_sim::play::verify_prepared(prepared.clone(), &claimed).is_err());
    let (footer, inputs) = records.split_last().unwrap();
    let mut forged = footer.clone();
    forged[footer_field] = value;
    assert!(replay_capacity_live(prepared, inputs, &forged).is_err());
}

/// Both match verifiers reproduce the typed fault from the accepted inputs at
/// the recorded boundary, reject forged claims, and verify host stops.
#[test]
fn krenko_past_token_capacity_is_a_verified_typed_truncation() {
    let CapacityMatch {
        prepared,
        evidence,
        records,
    } = krenko_capacity_match();
    let verified = mtg_sim::play::verify_prepared(prepared.clone(), evidence).unwrap();
    let fault = serde_json::to_value(&verified.resource_fault).unwrap();
    assert_eq!(
        fault,
        serde_json::json!({"fault":"token_capacity_exceeded","capacity":256,"created":0,"requested":257})
    );
    assert_eq!(
        verified.report(&evidence.final_state_sha256),
        serde_json::json!({
            "status": "match_replay_verified",
            "state_sha256": evidence.final_state_sha256,
            "outcome_verification": "resource_truncation",
            "resource_fault": fault,
            "losses": [],
        })
    );
    let (footer, inputs) = records.split_last().unwrap();
    let report = replay_capacity_live(prepared, inputs, footer).unwrap();
    assert_eq!(report["status"], "live_journal_footer_verified");
    assert_eq!(report["outcome_verification"], "resource_truncation");
    assert_eq!(report["diagnostic_stop_reason_verified"], true);
    assert_eq!(report["resource_fault"], fault);
    assert_eq!(report["accepted_inputs"], evidence.decisions);
    assert_eq!(report["rule_boundary"], evidence.rule_steps);
    assert_eq!(report["state_sha256"], evidence.final_state_sha256);

    assert_capacity_claim_rejected((
        "outcome",
        "outcome",
        serde_json::json!(format!("fault: {CAPACITY_FAULT}")),
    ));

    let (_, prefix) = inputs.split_last().unwrap();
    let mut journal = evidence.journal.clone();
    journal.decisions.pop();
    let stopped = Game::replay_with_trace(prepared.clone(), &journal, TraceMode::Off).unwrap();
    let mut host_footer = footer.clone();
    host_footer["outcome"] = "host_limit".into();
    host_footer["state_sha256"] = stopped.state_digest().unwrap().into();
    host_footer["rule_boundary"] = stopped.rule_boundary().into();
    let report = replay_capacity_live(prepared, prefix, &host_footer).unwrap();
    assert_eq!(report["outcome_verification"], "nonterminal_stop_only");
    assert_eq!(report["diagnostic_stop_reason_verified"], false);
    assert_eq!(report["resource_fault"], serde_json::Value::Null);
    assert_eq!(report["accepted_inputs"], evidence.decisions - 1);
    host_footer["outcome"] = format!("resource_truncation: {CAPACITY_FAULT}").into();
    assert!(replay_capacity_live(prepared, prefix, &host_footer).is_err());
}

/// The sampled-pod proof and shared end classifier verify the typed fault at
/// the recorded boundary and reject other claims.
#[test]
fn krenko_capacity_truncation_proves_its_typed_fault_through_pods() {
    use mtg_sim::{play::OutcomeClass, pods::testkit};
    let (catalog, prepared) = krenko_capacity_board();
    let truncated = testkit::truncate(&catalog, prepared);
    let game = truncated.game();
    assert_eq!(truncated.detail(), CAPACITY_FAULT);
    assert_eq!(
        game.state_digest().unwrap(),
        krenko_capacity_match().evidence.final_state_sha256
    );
    let fault = game.typed_fault().unwrap();
    truncated.prove(&catalog, fault, CAPACITY_FAULT).unwrap();
    let mut moved = serde_json::to_value(fault).unwrap();
    moved["requested"] = 63.into();
    let moved: RuleFault = serde_json::from_value(moved).unwrap();
    assert_eq!(
        truncated.prove(&catalog, &moved, CAPACITY_FAULT),
        Err("replayed resource fault diverged".into())
    );
    assert_eq!(
        truncated.prove(&catalog, fault, "stack capacity exceeded"),
        Err("replayed resource truncation diverged".into())
    );

    let CapacityMatch {
        prepared, evidence, ..
    } = krenko_capacity_match();
    let replay_to = |boundary| {
        Game::replay_to_boundary(
            prepared.clone(),
            &evidence.journal,
            boundary,
            TraceMode::Off,
        )
        .unwrap()
    };
    let truncation = format!("resource_truncation: {CAPACITY_FAULT}");
    let short = replay_to(evidence.rule_steps - 1);
    assert_eq!(
        testkit::verify_claim(&mut short.fork(), &truncation, None),
        None
    );
    let base = replay_to(evidence.rule_steps);
    let mut end = base.fork();
    assert_eq!(
        testkit::verify_claim(&mut end, &truncation, None),
        Some(OutcomeClass::ResourceTruncation)
    );
    assert_eq!(end.state_digest().unwrap(), evidence.final_state_sha256);
    for (outcome, winner) in [
        (format!("fault: {CAPACITY_FAULT}"), None),
        ("resource_truncation: stack capacity exceeded".into(), None),
        ("host_limit".into(), None),
        ("advance_limit".into(), None),
        ("draw".into(), None),
        ("finished".into(), Some(P0)),
        (truncation, Some(P0)),
    ] {
        assert_eq!(
            testkit::verify_claim(&mut base.fork(), &outcome, winner),
            None,
            "{outcome} {winner:?}"
        );
    }
}
