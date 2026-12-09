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
    assert_eq!(batch.rules, ["734.1", "734.2"]);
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
