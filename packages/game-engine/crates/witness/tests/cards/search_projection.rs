//! Search reconstruction witnesses using pinned cards outside the live search profile.
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const LIBRARY_SIZE: usize = 92;

fn board(raw: &str, name: &str, in_hand: bool) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen search witness rejected: {result:?}");
    };
    assert_eq!(definition.name, name);
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Game::new(
        Board::new(catalog, "search-projection-witness")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand(name, 0, 0, in_hand)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .libraries("Forest", LIBRARY_SIZE)
            .prepare(),
    )
}

fn proposal(capture: &SearchCapture, forest: &str) -> WorldProposal {
    WorldProposal {
        proposal_version: formats::PROPOSAL_VERSION,
        context_id: capture.context_id().into(),
        sampler_version: SEARCH_SAMPLER.into(),
        world_index: 0,
        seats: std::array::from_fn(|seat| SeatHypothesis {
            hidden_hand: vec![],
            ordered_library: (0..LIBRARY_SIZE)
                .map(|index| HypotheticalCard {
                    symbol: format!("forest-{seat}-{index}"),
                    oracle_id: forest.into(),
                })
                .collect(),
        }),
        future_seed: [27; 32],
    }
}

fn observation(sample: &SampledGame) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(value)) =
        sample.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("sample observation")
    };
    value
}

#[test]
fn sampled_mill_roots_preserve_the_public_graveyard_join() {
    let record = record!("d569d969-ce39-4314-b5f0-76b45f5c4c7f");
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(record)
    else {
        panic!("Dream Twist must lower");
    };
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut game = Game::new(
        Board::new(catalog, "sampled-mill")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Dream Twist", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .library_card("Grizzly Bears", 1)
            .library_card("Sol Ring", 1)
            .library_card("Lightning Bolt", 1)
            .library_card("Island", 2)
            .libraries("Forest", LIBRARY_SIZE)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(0));
    let targets = Driver::request(&mut game, 1);
    let choice = targets
        .pick_one(&Candidate::Player {
            player: PlayerId(1),
        })
        .unwrap();
    game.respond(targets.player, targets.id, choice).unwrap();
    Driver::pay(&mut game, &[1]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    assert!(game.state.rules.stack.is_empty());
    assert_recoverable((&game).into());
    let witness = SearchWorldWitness::new(&game);
    let budget = Budget::unlimited();
    let capture = witness.capture(PlayerId(0), budget).unwrap();
    let mut first = proposal(&capture, &oracle_id(&game.prepared.catalog, "Forest"));
    first.seats[2].ordered_library.push(HypotheticalCard {
        symbol: "island-2".into(),
        oracle_id: oracle_id(&game.prepared.catalog, "Island").into(),
    });
    let mut second = first.clone();
    second.seats[2].ordered_library.reverse();
    assert_ne!(
        first.assignment_digest().unwrap(),
        second.assignment_digest().unwrap()
    );
    for proposed in [first, second] {
        let (game, root_map) = match witness.build(&capture, proposed, budget) {
            SampleBuildOutcome::Complete { game, root_map } => (game, root_map),
            SampleBuildOutcome::Rejected(reason) => panic!("sample rejected: {reason:?}"),
            SampleBuildOutcome::Incomplete { .. } => panic!("unlimited sample did not finish"),
        };
        let sample = observation(&game);
        let mapped = root_map.mapped_observation(&sample).unwrap();
        assert_eq!(mapped, capture.data().context.observation);
        let pass = Candidate::Action {
            action: Action::Pass,
        };
        let captured = root_map.captured_decision().unwrap();
        let answer = captured.pick_one(&pass).unwrap();
        let local = sample.decision.as_ref().unwrap();
        assert_eq!(root_map.token(&captured.id).unwrap(), local.id);
        assert_eq!(
            root_map.answer(&answer).unwrap(),
            local.pick_one(&pass).unwrap()
        );
        let pile = mapped
            .view
            .objects
            .iter()
            .filter(|row| row.zone == Zone::Graveyard { owner: PlayerId(1) })
            .collect::<Vec<_>>();
        assert_eq!(pile.len(), 3);
        assert!(pile.iter().all(|row| root_map.object(&row.handle).is_ok()));
    }
}

fn witness_root(game: &mut Game, verify: impl Fn(&Observation)) {
    assert_eq!(Driver::request(game, u64::MAX).reason, Reason::Priority);
    game.validate_state().unwrap();
    assert_recoverable((&*game).into());
    assert!(matches!(
        game.capture_search(PlayerId(0), Budget::unlimited()),
        CaptureOutcome::Rejected(SearchRejection::UnsupportedRoot(_))
    ));
    let witness = SearchWorldWitness::new(game);
    let forest = oracle_id(&game.prepared.catalog, "Forest");
    let mut expected = None;
    for quantum in [1, u64::MAX] {
        let budget = Budget::new(quantum);
        let capture = witness.capture(PlayerId(0), budget).unwrap();
        let mut built = witness.build(&capture, proposal(&capture, forest), budget);
        let (mut sample, root_map) = loop {
            match built {
                SampleBuildOutcome::Complete { game, root_map } => break (game, root_map),
                SampleBuildOutcome::Incomplete { work, .. } => built = work.resume(budget),
                SampleBuildOutcome::Rejected(reason) => panic!("sample build: {reason:?}"),
            }
        };
        let root = observation(&sample);
        assert_eq!(
            root_map.mapped_observation(&root).unwrap(),
            capture.data().context.observation
        );
        verify(&root);
        let decision = root.decision.unwrap();
        let answer = decision
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        let mut response = sample.check_player_response(PlayerId(0), decision.id, answer, budget);
        loop {
            match response {
                QueryResult::Complete(QueryValue::Validated(receipt)) => {
                    sample.submit_validated(receipt).unwrap();
                    break;
                }
                QueryResult::Incomplete { work, .. } => response = sample.resume_work(work, budget),
                _ => panic!("sample pass response"),
            }
        }
        loop {
            match sample.advance(budget) {
                Advance::Suspended { .. } => {}
                Advance::AwaitingDecision(next) => {
                    assert_eq!(next.player, PlayerId(1));
                    break;
                }
                other => panic!("sample advance: {other:?}"),
            }
        }
        let snapshot = sample.snapshot().unwrap();
        let mut outcome = witness.restore(&capture, &snapshot, budget);
        loop {
            match outcome {
                SampleRestoreOutcome::Complete(restored) => {
                    assert_eq!(restored.snapshot().unwrap(), snapshot);
                    break;
                }
                SampleRestoreOutcome::Incomplete { work, .. } => outcome = work.resume(budget),
                SampleRestoreOutcome::Rejected(reason) => panic!("sample restore: {reason:?}"),
            }
        }
        match &expected {
            Some((digest, wire)) => {
                assert_eq!(capture.context_id(), digest);
                assert_eq!(&snapshot, wire);
            }
            None => expected = Some((capture.context_id().to_owned(), snapshot)),
        }
    }
}

#[test]
fn sampled_counter_timestamps_follow_recorded_land_entry() {
    for (raw, name, count) in [
        (
            record!("9e006a4b-8dde-4416-8cb4-8401562d0fd5"),
            "Tendo Ice Bridge",
            1,
        ),
        (
            record!("b7a68899-c0d3-49e0-854b-19268ae9b89d"),
            "Vivid Grove",
            2,
        ),
    ] {
        let mut game = board(raw, name, true);
        let oracle = oracle_id(&game.prepared.catalog, name).to_owned();
        let object = Driver::object(&game, 0);
        Driver::action(&mut game, Action::PlayLand { object });
        witness_root(&mut game, |root| {
            let land = root
                .view
                .objects
                .iter()
                .find(|o| o.oracle_id == oracle)
                .unwrap();
            assert!(land.entered_this_turn);
            assert_eq!(land.counters.len(), 1);
            assert_eq!(land.counters[0].count, count.into());
        });
    }
}

#[test]
fn sampled_equipment_links_follow_mapped_incarnations() {
    for (raw, name, protection) in [
        (
            record!("ca204b66-8d0c-431a-8d34-282f7c2d17da"),
            "Lightning Greaves",
            KeywordAbility::Shroud,
        ),
        (
            record!("c8b143ad-43ec-4e0d-a440-e348daa31391"),
            "Swiftfoot Boots",
            KeywordAbility::Hexproof,
        ),
    ] {
        let mut game = board(raw, name, false);
        let oracle = oracle_id(&game.prepared.catalog, name).to_owned();
        let bear = oracle_id(&game.prepared.catalog, "Grizzly Bears").to_owned();
        let object = Driver::object(&game, 0);
        let target = Driver::object(&game, 1);
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        mtg_witness::equipped::pay_and_resolve(
            &mut game,
            u64::MAX,
            vec![TargetEntity::Object { object: target }],
        );
        witness_root(&mut game, |root| {
            let gear = root
                .view
                .objects
                .iter()
                .find(|o| o.oracle_id == oracle)
                .unwrap();
            let host = root
                .view
                .objects
                .iter()
                .find(|o| o.oracle_id == bear)
                .unwrap();
            assert_eq!(gear.attached_to.as_ref(), Some(&host.handle));
            assert_eq!(
                host.attachments.as_slice(),
                std::slice::from_ref(&gear.handle)
            );
            assert!(host.keywords.contains(&protection));
        });
    }
}

#[test]
fn sampled_mana_preserves_exact_payment_permissions() {
    for (raw, name, chosen, restriction) in [
        (
            record!("215fd0b4-5817-4335-a0ed-1694e44bde41"),
            "Omen Hawker",
            None,
            ManaUnitRule::new(
                vec![ManaSpendPermit::Activation {
                    source: mtg_contracts::kir::Pred::default(),
                    battlefield: false,
                }],
                None,
            ),
        ),
        (
            record!("0baabe39-72ae-47bd-a095-cbf7eb8a6361"),
            "Ancient Ziggurat",
            Some(Color::G),
            ManaUnitRule::new(
                vec![ManaSpendPermit::Spell {
                    filter: mtg_contracts::kir::Pred(vec![mtg_contracts::kir::Atom::Type {
                        kind: CardKind::Creature,
                    }]),
                }],
                None,
            ),
        ),
    ] {
        let mut game = board(raw, name, false);
        let object = Driver::object(&game, 0);
        Driver::action(&mut game, Action::ActivateMana { object });
        if let Some(color) = chosen {
            let decision = Driver::request(&mut game, u64::MAX);
            assert!(matches!(decision.reason, Reason::ManaColor { .. }));
            let answer = decision.pick_one(&Candidate::Color { color }).unwrap();
            game.respond(decision.player, decision.id, answer).unwrap();
        }
        witness_root(&mut game, |root| {
            let pool = &root.view.players[0].restricted_mana;
            assert_eq!(pool.len(), if chosen.is_some() { 1 } else { 2 });
            assert!(root.view.players[0].mana.is_empty());
            assert!(
                pool.iter()
                    .all(|unit| unit.restriction == restriction && unit.amount == 1.into())
            );
        });
    }
}

/// A sampled root publishes a granted mana ability under the sample's own
/// grantor handle, which the root map renames to the captured one.
#[test]
fn sampled_granted_mana_names_the_mapped_grantor() {
    let mut game = board(
        record!("043f869d-b11c-4c0d-9591-2bf0df7bde55"),
        "Cryptolith Rite",
        false,
    );
    let rite = oracle_id(&game.prepared.catalog, "Cryptolith Rite").to_owned();
    let bear = oracle_id(&game.prepared.catalog, "Grizzly Bears").to_owned();
    witness_root(&mut game, |root| {
        let find = |oracle: &str| {
            root.view
                .objects
                .iter()
                .find(|o| o.oracle_id == oracle)
                .unwrap()
        };
        let (grantor, host) = (find(&rite), find(&bear));
        let [granted] = &host.granted_abilities[..] else {
            panic!("one granted ability: {:?}", host.granted_abilities);
        };
        assert_eq!(granted.id.grantor, grantor.handle);
        let action = Action::ActivateMana {
            object: host.handle.clone(),
        };
        assert!(
            root.decision
                .as_ref()
                .unwrap()
                .candidates
                .contains(&Candidate::Action { action })
        );
    });
}
