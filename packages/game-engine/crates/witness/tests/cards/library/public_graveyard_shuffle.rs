//! CR 608.2b–c, 608.2n, 701.24a–c, 903.9b: the announced player's
//! graveyard moves before that player shuffles their library.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const REMINISCE: &str =
    include_str!("../../../../../tests/fixtures/cards/296c4d2b-e41c-416b-807e-5b4db638ec57.json");
const CLEAR_THE_MIND: &str =
    include_str!("../../../../../tests/fixtures/cards/141c33be-7a25-4981-b62c-efee8e8ec91d.json");
const CASTER: PlayerId = PlayerId(0);
const TARGET: PlayerId = PlayerId(1);

fn setup(record: &str, spell: &str) -> Board {
    board(&[record])
        .permanent_or_hand(spell, 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
}

fn cast(g: &mut Game, target: PlayerId) {
    Driver::cast(g, CardId(0));
    let d = Driver::request(g, 1);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let answer = d.pick_one(&Candidate::Player { player: target }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(g, &[1, 2, 3]);
}

#[test]
fn reminisce_shuffles_only_the_announced_players_whole_graveyard() {
    for graveyard in [false, true] {
        let mut setup = setup(REMINISCE, "Reminisce");
        let moved = if graveyard {
            setup = setup
                .card("Sol Ring", 1, 1, Zone::Graveyard { owner: TARGET })
                .card("Grizzly Bears", 1, 1, Zone::Graveyard { owner: TARGET });
            vec![CardId(4), CardId(5)]
        } else {
            vec![]
        };
        let mut g = Game::new(setup.libraries("Forest", 3).prepare());
        let initial_caster_library = library(&g, CASTER.0);
        let initial_target_library = library(&g, TARGET.0);
        cast(&mut g, TARGET);
        settle(&mut g);
        assert_eq!(library(&g, CASTER.0), initial_caster_library);
        assert_eq!(shuffles(&g, CASTER.0), 0);
        assert_eq!(shuffles(&g, PlayerId(2).0), 0);
        assert_eq!(shuffles(&g, TARGET.0), 1);
        let mut expected = initial_target_library;
        expected.extend(moved);
        expected.sort();
        let mut actual = library(&g, TARGET.0);
        actual.sort();
        assert_eq!(actual, expected);
    }
}

#[test]
fn reminisce_shuffles_once_when_the_graveyards_only_card_goes_to_command() {
    for quantum in [1, u64::MAX] {
        let prepared = setup(REMINISCE, "Reminisce")
            .card(
                "Isamaru, Hound of Konda",
                1,
                1,
                Zone::Graveyard { owner: TARGET },
            )
            .commander(CardId(4))
            .libraries("Forest", 3)
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        cast(&mut g, TARGET);
        let d = loop {
            let decision = Driver::request(&mut g, quantum);
            if decision.reason != Reason::Priority {
                break decision;
            }
            assert!(!g.state.rules.stack.is_empty(), "missing commander choice");
            g.respond(
                decision.player,
                decision.id,
                mtg_witness::temporary::pass(&decision),
            )
            .unwrap();
        };
        assert_eq!(d.player, TARGET);
        assert!(matches!(
            d.reason,
            Reason::CommanderReturn {
                object: Some(object),
                destination: Zone::Library { owner: TARGET },
                ..
            } if object.card == CardId(4)
        ));
        assert_eq!(shuffles(&g, TARGET.0), 0);
        assert_recoverable((&g).into());
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag {
                flag: Flag::CommandZone,
            })
            .unwrap(),
        )
        .unwrap();
        settle(&mut g);
        assert_eq!(
            g.zone(Driver::object(&g, 4)),
            Some(Zone::Command { owner: TARGET })
        );
        assert_eq!(library(&g, TARGET.0).len(), 3);
        assert_eq!(shuffles(&g, TARGET.0), 1);
        assert_eq!(shuffles(&g, CASTER.0), 0);
    }
}

#[test]
fn clear_the_mind_draws_after_a_self_target_shuffle_and_leaves_the_stack_last() {
    let prepared = setup(CLEAR_THE_MIND, "Clear the Mind")
        .card("Sol Ring", 0, 0, Zone::Graveyard { owner: CASTER })
        .library_card("Forest", 1)
        .library_card("Forest", 2)
        .empty_libraries()
        .prepare();
    let mut g = Game::new(prepared);
    cast(&mut g, CASTER);
    settle(&mut g);
    assert_eq!(shuffles(&g, CASTER.0), 1);
    // The only draw comes from the graveyard, which was shuffled first.
    assert_eq!(
        g.zone(Driver::object(&g, 4)),
        Some(Zone::Hand { owner: CASTER })
    );
    assert_eq!(
        g.zone(Driver::object(&g, 0)),
        Some(Zone::Graveyard { owner: CASTER })
    );
    assert!(library(&g, CASTER.0).is_empty());
}

#[test]
fn clear_the_mind_with_a_departed_sole_target_neither_shuffles_nor_draws() {
    let prepared = setup(CLEAR_THE_MIND, "Clear the Mind")
        .card("Sol Ring", 1, 1, Zone::Graveyard { owner: TARGET })
        .libraries("Forest", 3)
        .prepare();
    let mut g = Game::new(prepared);
    let original_library = library(&g, CASTER.0);
    cast(&mut g, TARGET);
    g.concede(TARGET).unwrap();
    settle(&mut g);
    assert_eq!(library(&g, CASTER.0), original_library);
    assert_eq!(
        g.zone(Driver::object(&g, 0)),
        Some(Zone::Graveyard { owner: CASTER })
    );
    assert_eq!(shuffles(&g, CASTER.0), 0);
    assert_eq!(shuffles(&g, TARGET.0), 0);
}
