use super::*;

fn catalog() -> Catalog {
    FixtureCatalog::Match.get().clone()
}
fn game() -> Game {
    let mut catalog = catalog();
    let config = ScenarioConfig::damage_life();
    for (card, amount) in [(0, 1), (14, 3)] {
        let definition = catalog
            .definitions
            .iter_mut()
            .find(|d| d.oracle_id == config.cards[card].oracle_id)
            .unwrap();
        Driver::add_damage_activation(definition, amount.into());
    }
    Game::new(witness_scenario(catalog, config))
}

fn hit(g: &mut Game, source: u32, recipient: DamageRecipient) -> ProposedEvent {
    let source = Driver::object(g, source);
    let ability = (g.definition(source.card).unwrap().activated.len() - 1) as u32;
    Driver::prepare_damage_activation(
        g,
        source,
        ActivatedAbilityIdentity::Printed { index: ability },
        recipient,
    );
    ProposedEvent::Damage {
        group: Box::new(g.pending_damage().unwrap().clone()),
    }
}

fn leaf(proposed: ProposedEvent) -> EventGroup {
    EventGroup::Occurrence { proposed }
}

#[test]
fn damage_event_captures_consumed_source_and_actual_creature_marks() {
    let mut g = game();
    let target = g.object_id(CardId(15)).unwrap();
    hit(&mut g, 0, DamageRecipient::Permanent { object: target });
    let damage = g.pending_damage().unwrap().entries[0].clone();
    let receipt = g.commit_prepared_damage().unwrap();
    assert_eq!(
        receipt.before.damage_sources.as_slice(),
        std::slice::from_ref(&damage.source)
    );
    let before = receipt
        .before
        .objects
        .iter()
        .find(|fact| fact.object == target)
        .unwrap();
    assert_eq!(before.object, target);
    assert_eq!(before.marked_damage, Quantity::zero());
    let Some(EventFacts {
        damage:
            Some(DamageSettlement {
                hits: actual,
                results,
                ..
            }),
        ..
    }) = receipt.result(&[])
    else {
        panic!("missing typed damage outcome")
    };
    assert_eq!(
        actual,
        &[ActualDamage {
            id: damage.id,
            source: damage.source,
            controller: damage.controller,
            recipient: damage.recipient,
            amount: damage.amount,
        }]
    );
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].recipient, damage.recipient);
    assert_eq!(results[0].previous, Quantity::zero());
    assert_eq!(results[0].current, 1.into());
    assert_eq!(g.current(target).unwrap().marked_damage, 1.into());
    assert_eq!(g.state.rules.players[1].life, 40.into());
}

#[test]
fn ordered_life_events_measure_zero_then_recover_before_state_based_actions() {
    let mut g = Game::new(witness_scenario(
        catalog(),
        ScenarioConfig::damage_life_low(),
    ));
    let receipt = g
        .commit_batch(
            BatchCause::Fixture,
            EventGroup::Ordered {
                children: vec![
                    leaf(ProposedEvent::LoseLife {
                        player: PlayerId(0),
                        amount: 4.into(),
                    }),
                    leaf(ProposedEvent::GainLife {
                        player: PlayerId(0),
                        amount: 4.into(),
                    }),
                ],
            },
        )
        .unwrap();
    assert_eq!(
        receipt.occurrences[1].before.players[0].life,
        Quantity::zero()
    );
    assert!(
        matches!(receipt.result(&[0]),Some(EventFacts { life: Some(LifeChange { current, .. }), .. }) if *current==Quantity::zero())
    );
    assert!(
        matches!(receipt.result(&[1]),Some(EventFacts { life: Some(LifeChange { previous,current, .. }), .. }) if *previous==Quantity::zero() && *current==4.into())
    );
    assert_eq!(g.state.rules.players[0].life, 4.into());
    assert!(g.is_live(PlayerId(0)));
}

#[test]
fn invalid_damage_life_quantities_recipients_and_source_metadata_are_atomic() {
    let mut g = game();
    let recipient = DamageRecipient::Player {
        player: PlayerId(1),
    };
    hit(&mut g, 0, recipient);
    let bad_recipients = [
        DamageRecipient::Player {
            player: PlayerId(4),
        },
        DamageRecipient::Permanent {
            object: g.object_id(CardId(1)).unwrap(),
        },
        DamageRecipient::Permanent {
            object: ObjectId {
                face: Default::default(),
                card: CardId(15),
                incarnation: 99,
            },
        },
    ];
    let mutations: [fn(&mut PreparedDamage); 10] = [
        |damage| damage.amount = 0.into(),
        |damage| damage.amount = (-1).into(),
        |damage| damage.source.tapped = !damage.source.tapped,
        |damage| damage.source.controller = PlayerId(1),
        |damage| damage.source.owner = PlayerId(2),
        |damage| damage.source.object.incarnation = 99,
        |damage| damage.controller = PlayerId(4),
        |damage| damage.source.zone = Zone::Hand { owner: PlayerId(0) },
        |damage| damage.source.default_controller = PlayerId(1),
        |damage| damage.source.object.card = CardId(999),
    ];
    for mutate in mutations {
        let mut branch = g.fork();
        mutate(prepared_member(&mut branch));
        assert_unchanged(&mut branch, |g| g.commit_prepared_damage());
    }
    for recipient in bad_recipients {
        let mut branch = g.fork();
        prepared_member(&mut branch).recipient = recipient;
        assert_unchanged(&mut branch, |g| g.commit_prepared_damage());
    }

    // Layered characteristics can legitimately change between preparation
    // and commit. Replay authenticates power at the capture boundary.
    let prepared = g.prepared.as_ref().clone();
    let valid = g.snapshot().unwrap();
    assert!(Game::restore(prepared.clone(), &valid).is_ok());
    let mut forged = g.fork();
    prepared_member(&mut forged).source.characteristics.power = Some(100.into());
    let forged_snapshot = forged.snapshot().unwrap();
    assert!(Game::restore(prepared, &forged_snapshot).is_err());

    let mut initial = game();
    for player in [PlayerId(0), PlayerId(4)] {
        for amount in [0, -1] {
            for event in [
                ProposedEvent::GainLife {
                    player,
                    amount: amount.into(),
                },
                ProposedEvent::LoseLife {
                    player,
                    amount: amount.into(),
                },
            ] {
                assert_unchanged(&mut initial, |g| {
                    g.commit_batch(BatchCause::Fixture, leaf(event))
                });
            }
        }
    }
    assert_unchanged(&mut initial, |g| {
        g.commit_batch(
            BatchCause::Fixture,
            leaf(ProposedEvent::GainLife {
                player: PlayerId(4),
                amount: 1.into(),
            }),
        )
    });
}

fn prepared_member(g: &mut Game) -> &mut PreparedDamage {
    let Frame::SettleBatch { batch } = &mut g.state.rules.frame else {
        panic!("missing damage transaction")
    };
    &mut batch.damage_mut().unwrap().entries[0]
}

fn assert_unchanged(
    g: &mut Game,
    rejected: impl FnOnce(&mut Game) -> Result<CommittedBatch, String>,
) {
    let before = g.state.clone();
    let trace = g.trace.clone();
    let token = g.state_token.clone();
    assert!(rejected(g).is_err());
    assert_eq!(g.state, before);
    assert_eq!(g.trace, trace);
    assert!(Arc::ptr_eq(&token, &g.state_token));
}
