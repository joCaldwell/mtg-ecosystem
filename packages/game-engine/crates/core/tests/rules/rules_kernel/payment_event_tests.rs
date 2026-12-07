use super::*;

fn game() -> Game {
    Game::new(FixtureCatalog::Base.admit(ScenarioConfig::stack_response()))
}

fn cause() -> BatchCause {
    BatchCause::CastReversal {
        stack_id: StackId(0),
        player: PlayerId(0),
    }
}

fn credit(game: &mut Game, source: ObjectId) -> ManaActivationReceipt {
    let player = PlayerId(0);
    let before = game.object_before(source).unwrap();
    let bucket = ManaBucket {
        color: Color::U,
        amount: Quantity::from(1),
        restriction: None,
    };
    let absent = (!game.state.rules.players[0].mana.contains_key(&Color::U))
        .then_some(Color::U)
        .into_iter()
        .collect();
    let batch = game
        .commit_batch(
            cause(),
            EventGroup::Ordered {
                children: vec![
                    EventGroup::Occurrence {
                        proposed: ProposedEvent::Tap { object: source },
                    },
                    EventGroup::Occurrence {
                        proposed: ProposedEvent::AddMana {
                            player,
                            source,
                            buckets: vec![bucket.clone()],
                            activation: None,
                        },
                    },
                ],
            },
        )
        .unwrap();
    let tap = EventId {
        occurrence: batch.occurrences[0].id.clone(),
        member: 0,
    };
    ManaActivationReceipt {
        player,
        source: before,
        ability_use: None,
        previously_used: false,
        condition: None,
        credits: vec![ManaCredit {
            occurrence: batch.occurrences[1].id.clone(),
            player,
            buckets: vec![bucket],
            absent,
            child: None,
        }],
        pending_triggers: vec![],
        child_uses: Default::default(),
        own_tap: Some(tap.clone()),
        own_tap_facts: Some(Box::new(game.object_before(source).unwrap())),
        spent: Default::default(),
        spent_restricted: vec![],
        sacrificed: false,
        sacrifice_handles: None,
        chosen_sacrifice: None,
        written_taps: vec![],
        counter_removal: None,
        ability: ManaAbilityIdentity::Intrinsic { color: Color::U },
        cost_events: vec![tap],
        kept: false,
        ledger: Default::default(),
    }
}

fn reversal(receipt: &ManaActivationReceipt) -> ProposedEvent {
    ProposedEvent::ReverseManaActivation {
        receipt: Box::new(receipt.clone()),
    }
}

#[test]
fn ordered_reversal_restores_sources_and_exact_pool_shape() {
    let mut game = game();
    let first = Driver::object(&game, 0);
    let second = Driver::object(&game, 3);
    let first_credit = credit(&mut game, first);
    let second_credit = credit(&mut game, second);
    let batch = game
        .commit_batch(
            cause(),
            EventGroup::Ordered {
                children: [&second_credit, &first_credit]
                    .map(|receipt| EventGroup::Occurrence {
                        proposed: reversal(receipt),
                    })
                    .to_vec(),
            },
        )
        .unwrap();
    assert_eq!(batch.rules, ["733.1", "733.2"]);
    assert_eq!(batch.before.objects.len(), 2);
    assert_eq!(batch.before.players[0].mana[&Color::U], Quantity::from(2));
    assert_eq!(
        batch.occurrences[1].before.players[0].mana[&Color::U],
        Quantity::from(1)
    );
    assert!(game.state.rules.players[0].mana.is_empty());
    assert!(!game.current(first).unwrap().tapped);
    assert!(!game.current(second).unwrap().tapped);
    assert_eq!(game.current(second).unwrap().controller, PlayerId(1));

    // A zero-valued key predating activation must survive reversal.
    game.state.rules.players[0]
        .mana
        .insert(Color::U, Quantity::zero());
    let receipt = credit(&mut game, first);
    game.commit(reversal(&receipt), cause()).unwrap();
    assert_eq!(
        game.state.rules.players[0].mana[&Color::U],
        Quantity::zero()
    );
}

#[test]
fn absent_source_reversal_never_resurrects_departed_owned_objects() {
    let mut game = game();
    let source = Driver::object(&game, 3);
    let receipt = credit(&mut game, source);
    game.state.rules.players[1].status = PlayerStatus::Left;
    game.state.rules.objects.remove(&source.card);
    let batch = game
        .commit_batch(
            cause(),
            EventGroup::Occurrence {
                proposed: reversal(&receipt),
            },
        )
        .unwrap();
    assert!(batch.before.objects.is_empty());
    assert_eq!(batch.before.players.len(), 1);
    assert!(!game.state.rules.objects.contains_key(&source.card));
    assert!(game.state.rules.players[0].mana.is_empty());
}

#[test]
fn invalid_reversal_or_conflicting_group_preserves_state_trace_and_tokens() {
    let mut initial = game();
    let land = Driver::object(&initial, 0);
    let receipt = credit(&mut initial, land);
    let mut invalid = [-1, 0, 2]
        .map(|amount| {
            let mut receipt = receipt.clone();
            receipt.credits[0].buckets[0].amount = Quantity::from(amount);
            reversal(&receipt)
        })
        .to_vec();
    let mut stale = receipt.clone();
    stale.source.object.incarnation += 1;
    invalid.push(reversal(&stale));
    let mut wrong_source = receipt.clone();
    wrong_source.source = initial.object_before(Driver::object(&initial, 2)).unwrap();
    invalid.push(reversal(&wrong_source));
    let groups = invalid
        .into_iter()
        .map(|proposed| EventGroup::Occurrence { proposed })
        .chain([
            EventGroup::Ordered {
                children: (0..2)
                    .map(|_| EventGroup::Occurrence {
                        proposed: reversal(&receipt),
                    })
                    .collect(),
            },
            EventGroup::Simultaneous {
                occurrences: vec![reversal(&receipt), reversal(&receipt)],
            },
        ]);
    for group in groups {
        let mut game = initial.fork();
        let token = game.state_token.clone();
        assert!(game.commit_batch(cause(), group).is_err());
        assert_eq!(game.state, initial.state);
        assert_eq!(game.trace, initial.trace);
        assert!(Arc::ptr_eq(&token, &game.state_token));
    }

    for unavailable in ["untapped", "wrong_zone", "departed"] {
        let mut game = initial.fork();
        match unavailable {
            "untapped" => game.state.rules.objects.get_mut(&land.card).unwrap().tapped = false,
            "wrong_zone" => {
                game.state.rules.objects.get_mut(&land.card).unwrap().zone = Zone::Exile
            }
            "departed" => game.state.rules.players[0].status = PlayerStatus::Left,
            _ => unreachable!(),
        }
        let state = game.state.clone();
        let trace = game.trace.clone();
        assert!(game.commit(reversal(&receipt), cause()).is_err());
        assert_eq!(game.state, state);
        assert_eq!(game.trace, trace);
    }
}
