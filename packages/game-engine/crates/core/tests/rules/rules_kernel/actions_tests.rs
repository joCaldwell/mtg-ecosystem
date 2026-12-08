use super::*;

fn view(g: &Game, player: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(PlayerId(player), Budget::unlimited())
    else {
        panic!("observation")
    };
    view
}
fn activate_land(g: &mut Game, card: u32) {
    Driver::answer(
        g,
        u64::MAX,
        g.next_test_decision()
            .activate_mana(g.object_id(CardId(card)).unwrap()),
    );
}
fn cast_edict(g: &mut Game, target: u8) {
    Driver::answer(g, u64::MAX, g.next_test_decision().cast(CardId(4)));
    assert!(matches!(
        Driver::request(g, u64::MAX),
        Decision {
            player: PlayerId(0),
            reason: Reason::Targets { .. },
            ..
        }
    ));
    Driver::answer(
        g,
        u64::MAX,
        g.next_test_decision()
            .player_targets(vec![PlayerId(target)]),
    );
    activate_land(g, 2);
    activate_land(g, 3);
    Driver::answer(
        g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    Driver::answer(
        g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: BTreeMap::from([
                    (Color::B, Quantity::from(1)),
                    (Color::G, Quantity::from(1)),
                ]),
            },
        },
    );
    Driver::request(g, u64::MAX);
}
fn pass_round(g: &mut Game) {
    for _ in 0..g.live_players().len() {
        Driver::answer(
            g,
            u64::MAX,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
    Driver::request(g, u64::MAX);
}

#[test]
fn opponent_announcement_and_resolution_sacrifice_have_distinct_choosers() {
    let mut g = Game::new(FixtureCatalog::Action.admit(ScenarioConfig::actions()));
    cast_edict(&mut g, 1);

    assert_eq!(g.top().unwrap().player_targets, vec![PlayerId(1)]);
    assert!(g.top().unwrap().targets.is_empty());
    assert_eq!(view(&g, 0).view.stack[0].player_targets, vec![PlayerId(1)]);
    pass_round(&mut g);
    let found @ Decision {
        reason: Reason::Sacrifice,
        ..
    } = Driver::request(&mut g, u64::MAX)
    else {
        panic!("sacrifice")
    };
    let player = found.player;
    let candidates = found.objects_offered();
    assert_eq!(player, PlayerId(1));
    assert_eq!(
        candidates
            .iter()
            .map(|object| object.card)
            .collect::<Vec<_>>(),
        vec![CardId(0), CardId(1), CardId(5)]
    );
    assert!(view(&g, 0).decision.is_none());
    assert!(view(&g, 1).view.priority.is_none());
    let before = g.snapshot().unwrap();
    assert!(
        g.respond(
            PlayerId(0),
            g.state.rules.revision,
            g.next_test_decision().pick_object(candidates[1])
        )
        .is_err()
    );
    assert_eq!(g.snapshot().unwrap(), before);
    {
        let selected_answer = g.next_test_decision().pick_object(candidates[1]);
        Driver::answer(&mut g, u64::MAX, selected_answer)
    };
    Driver::request(&mut g, u64::MAX);

    assert_eq!(
        g.state.rules.objects[&CardId(1)].zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_eq!(
        g.state.rules.objects[&CardId(4)].zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
}
