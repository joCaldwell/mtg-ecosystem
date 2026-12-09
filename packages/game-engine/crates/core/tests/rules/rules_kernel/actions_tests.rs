use super::*;

fn cast_edict(g: &mut Game, target: u8) {
    let d = g.req();
    g.reply(&d, d.cast(CardId(4)));
    let d = g.req();
    assert!(matches!(
        d,
        Decision {
            player: PlayerId(0),
            reason: Reason::Targets { .. },
            ..
        }
    ));
    g.reply(&d, d.player_targets(vec![PlayerId(target)]));
    for card in [2, 3] {
        let d = g.req();
        g.reply(&d, d.activate_mana(g.obj(card)));
    }
    let d = g.req();
    g.reply(
        &d,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    let d = g.req();
    g.reply(
        &d,
        Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: BTreeMap::from([(Color::B, 1.into()), (Color::G, 1.into())]),
            },
        },
    );
    g.req();
}
fn pass_round(g: &mut Game) {
    for _ in 0..g.live_players().len() {
        Driver::pass(g);
    }
    g.req();
}

#[test]
fn opponent_announcement_and_resolution_sacrifice_have_distinct_choosers() {
    let mut g = Game::new(FixtureCatalog::Action.admit(ScenarioConfig::actions()));
    cast_edict(&mut g, 1);

    assert_eq!(g.top().unwrap().player_targets, vec![PlayerId(1)]);
    assert!(g.top().unwrap().targets.is_empty());
    assert_eq!(
        g.observe_seat(0).view.stack[0].player_targets,
        vec![PlayerId(1)]
    );
    pass_round(&mut g);
    let found @ Decision {
        reason: Reason::Sacrifice,
        ..
    } = g.req()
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
    assert!(g.observe_seat(0).decision.is_none());
    assert!(g.observe_seat(1).view.priority.is_none());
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
    g.reply(&found, found.pick_object(candidates[1]));
    g.req();

    assert_eq!(
        g.state.rules.objects[&CardId(1)].zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_eq!(
        g.state.rules.objects[&CardId(4)].zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
}
