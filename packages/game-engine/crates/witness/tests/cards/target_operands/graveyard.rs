//! current-cut announcement, resolution and entry decisions (CR 115.3,
//! 303.4f, 400.7, 601.2c, 608.2b-c, 608.2h and 614.12).
use super::*;

const TITAN: &str = record!("b2e950fb-cb7e-40a0-a311-5bbdd0477b29");
const OOZE: &str = record!("1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const TEMPLE_GARDEN: &str = record!("f413a83d-a40d-434c-b20a-4c707c0527fa");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");

fn grave(owner: u8) -> Zone {
    Zone::Graveyard {
        owner: PlayerId(owner),
    }
}

#[test]
fn graveyard_target_order_uses_viewer_handles_in_both_hidden_worlds() {
    let viewer = PlayerId(1);
    let games = [
        (["Giant Growth", "Unsummon", "Island"], [0, 1]),
        (["Unsummon", "Forest", "Giant Growth"], [2, 0]),
    ]
    .map(|(hand, spells)| {
        let mut b = board(&[(CREMATE, Tiers::EXECUTES)]);
        for name in hand {
            b = b.permanent_or_hand(name, 0, 0, true);
        }
        let mut game = Game::new(
            b.permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Cremate", 1, 1, true)
                .permanent_or_hand("Swamp", 1, 1, false)
                .empty_libraries()
                .prepare(),
        );
        let bear = Driver::object(&game, 3);
        // Cast the same spells in the same visible sequence from different
        // physical slots, leaving a different unseen card in seat 0's hand.
        for (spell, land) in spells.into_iter().zip([4, 5]) {
            Driver::cast(&mut game, CardId(spell));
            Driver::pick_object(&mut game, bear);
            Driver::pay(&mut game, &[land]);
            settle(&mut game);
        }
        Driver::pass(&mut game);
        Driver::cast(&mut game, CardId(6));
        let targets = Driver::request(&mut game, u64::MAX);
        assert_eq!(targets.player, viewer);
        assert!(matches!(targets.reason, Reason::Targets { .. }));
        assert_eq!(targets.candidates.len(), 2);
        assert_recoverable((&game).into());
        game
    });
    assert_ne!(
        games[0].state_digest().unwrap(),
        games[1].state_digest().unwrap()
    );
    let observations = games.each_ref().map(|game| {
        let QueryResult::Complete(QueryValue::Observation(o)) =
            game.observe(viewer, Budget::unlimited())
        else {
            panic!("missing permitted graveyard decision");
        };
        o
    });
    assert_eq!(observations[0], observations[1]);
    let candidates = &observations[0].decision.as_ref().unwrap().candidates;
    let [
        Candidate::Object { object: first },
        Candidate::Object { object: second },
    ] = candidates.as_slice()
    else {
        panic!("expected two object candidates");
    };
    assert!(
        first.0 < second.0,
        "same-zone targets follow issued handle order"
    );
}

#[test]
fn sun_titan_rechecks_own_permanent_and_resumes_its_entry_choice() {
    for aura in [false, true] {
        let mut b = board(&[
            (TITAN, Tiers::EXECUTES),
            (PACIFISM, Tiers::EXECUTES),
            (TEMPLE_GARDEN, Tiers::EXECUTES),
        ])
        .permanent_or_hand("Sun Titan", 0, 0, true);
        for _ in 0..6 {
            b = b.permanent_or_hand("Plains", 0, 0, false);
        }
        let prepared = b
            .card("Pacifism", 0, 0, grave(0))
            .card("Temple Garden", 0, 0, grave(0))
            .card("Colossal Dreadmaw", 0, 0, grave(0))
            .card("Grizzly Bears", 1, 1, grave(1))
            .card("Giant Growth", 0, 0, grave(0))
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
        let d = pass_until_choice(&mut g);
        let (pacifism, land) = (Driver::object(&g, 7), Driver::object(&g, 8));
        assert!(matches!(d.reason, Reason::Targets { .. }));
        assert_eq!(
            d.candidates,
            [
                Candidate::Object { object: pacifism },
                Candidate::Object { object: land }
            ]
        );
        let entrant = if aura { pacifism } else { land };
        answer_targets(&mut g, &d, &[entrant]);
        let may = pass_until_choice(&mut g);
        assert_eq!(may.reason, Reason::OptionalEffect);
        g.respond(
            may.player,
            may.id,
            may.pick_one(&Candidate::Flag { flag: Flag::Accept })
                .unwrap(),
        )
        .unwrap();
        let choice = Driver::request(&mut g, 1);
        let titan = Driver::object(&g, 0);
        assert_recoverable((&g).into());
        if aura {
            assert_eq!(choice.reason, Reason::EntryAttachment);
            Driver::pick_object(&mut g, titan);
        } else {
            assert_eq!(choice.reason, Reason::OptionalEffect);
            g.respond(
                choice.player,
                choice.id,
                choice
                    .pick_one(&Candidate::Flag { flag: Flag::Accept })
                    .unwrap(),
            )
            .unwrap();
        }
        settle(&mut g);
        let object = g.current(Driver::object(&g, entrant.card.0)).unwrap();
        assert_ne!(object.id, entrant);
        assert_eq!(object.zone, Zone::Battlefield);
        assert_eq!(
            object.attached_to,
            aura.then_some(AttachmentHost::Object(titan))
        );
        assert!(!object.tapped);
        if !aura {
            assert_eq!(g.state.rules.players[0].life, Quantity::from(38));
        }
    }
}

#[test]
fn ooze_reads_the_exiled_incarnation_and_cremate_fizzles() {
    for (name, creature) in [("Forest", false), ("Grizzly Bears", true)] {
        let prepared = board(&[(OOZE, Tiers::EXECUTES), (CREMATE, Tiers::EXECUTES)])
            .permanent_or_hand("Scavenging Ooze", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Cremate", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .card(name, 1, 1, grave(1))
            .library_card("Island", 0)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let card = Driver::object(&g, 4);
        Driver::cast(&mut g, CardId(2));
        Driver::pick_object(&mut g, card);
        Driver::pay(&mut g, &[3]);
        activate(&mut g, 0, 0);
        Driver::pick_object(&mut g, card);
        Driver::pay(&mut g, &[1]);
        settle(&mut g);
        assert_eq!(zone(&g, 4), Zone::Exile);
        assert_eq!(zone(&g, 5), Zone::Library { owner: PlayerId(0) });
        assert_eq!(
            g.current(Driver::object(&g, 0)).unwrap().plus_one_counters,
            Quantity::from(i64::from(creature))
        );
        assert_eq!(
            g.state.rules.players[0].life,
            Quantity::from(40 + i64::from(creature))
        );
    }
}

const ASHEN_POWDER: &str = record!("d906965a-0f33-4d75-8abe-66f2cf4817b8");

#[test]
fn ashen_powder_returns_an_opponents_creature_under_the_spell_controllers_control() {
    let mut b =
        board(&[(ASHEN_POWDER, Tiers::EXECUTES)]).permanent_or_hand("Ashen Powder", 0, 0, true);
    for _ in 0..4 {
        b = b.permanent_or_hand("Swamp", 0, 0, false);
    }
    let prepared = b
        .card("Grizzly Bears", 0, 0, grave(0))
        .card("Grizzly Bears", 1, 1, grave(1))
        .card("Forest", 1, 1, grave(1))
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    let target = Driver::object(&g, 6);
    let decision = targets(&mut g);
    assert_eq!(decision.candidates, [Candidate::Object { object: target }]);
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    assert_recoverable((&g).into());
    settle(&mut g);

    let successor = Driver::object(&g, 6);
    assert_ne!(successor, target);
    let permanent = g.current(successor).unwrap();
    assert_eq!(permanent.zone, Zone::Battlefield);
    assert_eq!(permanent.controller, PlayerId(0));
    assert_eq!(g.state.rules.cards[&successor.card].owner, PlayerId(1));
    assert_eq!(zone(&g, 5), grave(0));
    assert_eq!(zone(&g, 7), grave(1));
    assert_recoverable((&g).into());

    Driver::cast(&mut g, CardId(8));
    let d = targets(&mut g);
    answer_targets(&mut g, &d, &[successor]);
    Driver::pay(&mut g, &[9]);
    settle(&mut g);
    assert_eq!(zone(&g, 6), grave(1));
    assert_ne!(Driver::object(&g, 6), successor);
}

const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");

#[test]
fn reanimate_uses_the_selected_graveyard_cards_mana_value() {
    let prepared = board(&[(REANIMATE, Tiers::EXECUTES)])
        .permanent_or_hand("Reanimate", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .card("Grizzly Bears", 0, 0, grave(0))
        .card("Colossal Dreadmaw", 1, 1, grave(1))
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    let d = targets(&mut g);
    let target = Driver::object(&g, 3);
    assert_eq!(
        d.candidates,
        [
            Candidate::Object {
                object: Driver::object(&g, 2)
            },
            Candidate::Object { object: target },
        ]
    );
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[1]);
    settle(&mut g);
    assert_eq!(zone(&g, 3), Zone::Battlefield);
    assert_eq!(
        g.current(Driver::object(&g, 3)).unwrap().controller,
        PlayerId(0)
    );
    assert_eq!(g.state.rules.players[0].life, Quantity::from(34));
}
