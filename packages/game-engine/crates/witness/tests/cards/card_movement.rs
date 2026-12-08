//! current-cut card movement, discard and private library procedures.
//! CR 101.4, 102.2, 400.2, 400.7, 601.2c, 608.2b-d, 701.9, 701.20, 701.23, 701.24b, 806.1, 903.2:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const BURGLAR_RAT: &str = record!("2f807301-37df-4724-871a-08e3512b07b3");
const CALAMITYS_WAKE: &str = record!("a6436330-f35a-4d31-9230-03e0c62f9e7e");
const CAREFUL_STUDY: &str = record!("32e9aa23-fc0a-4b82-82f9-1659c304428c");
const ETERNAL_WITNESS: &str = record!("30b24e8e-3b0e-4d8e-90f3-f66eb7c1858c");
const FLOOD_OF_RECOLLECTION: &str = record!("02393093-e970-40a0-848b-9cd758450cbb");
const GORGING_VULTURE: &str = record!("67330f45-d08c-4fe2-8ae3-8d18939c512a");
const HYMN: &str = record!("992d9a72-d34d-47d7-96fb-37f0efb515ef");
const SMALLPOX: &str = record!("7bd22c98-0782-447f-a5fa-4281585a3eab");
const TREASURED_FIND: &str = record!("e99d6c5c-b029-4cd1-bd7a-6f8ea91eb4a7");

fn board(cards: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &raw in cards {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen movement witness failed: {result:?}");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "r4-card-movement")
        .step(TurnStep::PrecombatMain)
        .seed([29; 32])
}

fn checked(g: &Game) {
    assert_restorable(g);
}

fn view(g: &Game, seat: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        g.observe(PlayerId(seat), Budget::unlimited())
    else {
        panic!("expected observation");
    };
    observation
}

fn next_choice(g: &mut Game) -> Decision<Rules> {
    for _ in 0..24 {
        let d = Driver::request(g, 1);
        if d.reason != Reason::Priority {
            checked(g);
            return d;
        }
        assert!(
            !g.state.rules.stack.is_empty(),
            "resolution finished before a choice"
        );
        Driver::pass(g);
    }
    panic!("no resolution choice");
}

fn settle(g: &mut Game) {
    for _ in 0..24 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            checked(g);
            assert_recoverable((&*g).into());
            return;
        }
        Driver::pass(g);
    }
    panic!("no empty-stack priority");
}

fn objects(d: &Decision<Rules>) -> Vec<ObjectId> {
    d.candidates
        .iter()
        .filter_map(|candidate| match candidate {
            Candidate::Object { object } => Some(*object),
            _ => None,
        })
        .collect()
}

fn order(g: &mut Game, d: &Decision<Rules>, order: Vec<u32>) {
    g.respond(d.player, d.id, Answer::Order { order }).unwrap();
}

fn assert_hidden(g: &Game, viewer: u8, zone: Zone) {
    let observed = view(g, viewer);
    assert!(observed.decision.is_none());
    assert!(!observed.view.objects.iter().any(|row| row.zone == zone));
}

#[test]
fn careful_study_draws_before_the_controller_discards() {
    let you = PlayerId(0);
    let hand = Zone::Hand { owner: you };
    let graveyard = Zone::Graveyard { owner: you };
    let mut g = Game::new(
        board(&[CAREFUL_STUDY])
            .card("Careful Study", 0, 0, hand)
            .card("Island", 0, 0, Zone::Battlefield)
            .library_card("Forest", 0)
            .library_card("Swamp", 0)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1]);
    let d = next_choice(&mut g);
    assert_eq!((d.player, &d.reason), (you, &Reason::ResolveDiscard));
    assert_eq!(objects(&d), [Driver::object(&g, 2), Driver::object(&g, 3)]);
    assert_hidden(&g, 1, hand);
    assert_recoverable((&g).into());
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![0, 1]],
        },
    )
    .unwrap();
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 2)), Some(graveyard));
    assert_eq!(g.zone(Driver::object(&g, 3)), Some(graveyard));
}

#[test]
fn burglar_rat_keeps_apnap_discard_choices_private_until_the_group_moves() {
    let hand = |seat| Zone::Hand {
        owner: PlayerId(seat),
    };
    let mut first = Game::new(
        board(&[BURGLAR_RAT])
            .card("Burglar Rat", 0, 0, hand(0))
            .card("Swamp", 0, 0, Zone::Battlefield)
            .card("Swamp", 0, 0, Zone::Battlefield)
            .card("Forest", 1, 1, hand(1))
            .card("Plains", 1, 1, hand(1))
            .card("Island", 2, 2, hand(2))
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut first, CardId(0));
    Driver::pay(&mut first, &[1, 2]);
    let choice = next_choice(&mut first);
    assert_eq!(
        (choice.player, &choice.reason),
        (PlayerId(1), &Reason::ResolveDiscard)
    );
    let mut second = first.fork();
    let forest = Driver::object(&first, 3);
    let plains = Driver::object(&second, 4);
    Driver::pick_object(&mut first, forest);
    Driver::pick_object(&mut second, plains);
    let left = next_choice(&mut first);
    let right = next_choice(&mut second);
    assert_eq!(
        (left.player, &left.reason),
        (PlayerId(2), &Reason::ResolveDiscard)
    );
    assert_eq!(
        (right.player, &right.reason),
        (PlayerId(2), &Reason::ResolveDiscard)
    );
    for seat in [0, 2, 3] {
        assert_eq!(view(&first, seat), view(&second, seat));
    }
    assert_eq!(first.zone(forest), Some(hand(1)));
    assert_eq!(second.zone(plains), Some(hand(1)));
    assert_hidden(&first, 3, hand(1));
    for game in [&mut first, &mut second] {
        assert_recoverable((&*game).into());
        let island = Driver::object(game, 5);
        Driver::pick_object(game, island);
        // Seat 3 has an empty hand. It receives no choice and the other picks
        // still commit simultaneously.
        settle(game);
        assert_eq!(
            game.zone(Driver::object(game, 5)),
            Some(Zone::Graveyard { owner: PlayerId(2) })
        );
    }
    assert_eq!(
        first.zone(Driver::object(&first, 3)),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
    assert_eq!(
        second.zone(Driver::object(&second, 4)),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
}

/// CR 101.4 and 608.2e–f: complete each round of choices before
/// committing that action across the table and starting the next one.
#[test]
fn smallpox_finishes_each_group_action_before_the_next_one() {
    let mut board = board(&[SMALLPOX])
        .permanent_or_hand("Smallpox", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false);
    for seat in 0..4 {
        board = board
            .permanent_or_hand("Forest", seat, seat, true)
            .permanent_or_hand("Grizzly Bears", seat, seat, false)
            .permanent_or_hand("Island", seat, seat, false);
    }
    let mut g = Game::new(board.empty_libraries().prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);

    for action in 0..3 {
        for seat in 0..4 {
            let choice = next_choice(&mut g);
            assert_eq!(choice.player, PlayerId(seat));
            match (action, &choice.reason) {
                (0, Reason::ResolveDiscard) => {}
                (1 | 2, Reason::ForcedSacrifice { previous }) => {
                    assert_eq!(previous.len(), seat as usize);
                }
                _ => panic!("unexpected choice {choice:?} for action {action}"),
            }
            for checked_seat in 0..4 {
                let discard = Driver::object(&g, 3 + u32::from(checked_seat) * 3);
                assert_eq!(
                    g.zone(discard),
                    Some(if action == 0 {
                        Zone::Hand {
                            owner: PlayerId(checked_seat),
                        }
                    } else {
                        Zone::Graveyard {
                            owner: PlayerId(checked_seat),
                        }
                    }),
                );
                let creature = Driver::object(&g, discard.card.0 + 1);
                assert_eq!(
                    g.zone(creature),
                    Some(if action < 2 {
                        Zone::Battlefield
                    } else {
                        Zone::Graveyard {
                            owner: PlayerId(checked_seat),
                        }
                    }),
                );
            }
            assert_recoverable_pending(&g);
            let pick = Driver::object(&g, 3 + u32::from(seat) * 3 + action);
            Driver::pick_object(&mut g, pick);
        }
    }
    settle(&mut g);
    for seat in 0..4 {
        assert_eq!(
            g.zone(Driver::object(&g, 5 + u32::from(seat) * 3)),
            Some(Zone::Graveyard {
                owner: PlayerId(seat)
            }),
        );
    }
}

#[test]
fn hymn_discards_two_random_distinct_cards_and_replays() {
    let opponent = PlayerId(1);
    let hand = Zone::Hand { owner: opponent };
    let graveyard = Zone::Graveyard { owner: opponent };
    let mut g = Game::new(
        board(&[HYMN])
            .permanent_or_hand("Hymn to Tourach", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .card("Forest", 1, 1, hand)
            .card("Island", 1, 1, hand)
            .card("Plains", 1, 1, hand)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    let targets = Driver::request(&mut g, 1);
    let answer = targets
        .pick_one(&Candidate::Player { player: opponent })
        .unwrap();
    g.respond(targets.player, targets.id, answer).unwrap();
    Driver::pay(&mut g, &[1, 2]);
    let mut duplicate = g.fork();
    settle(&mut duplicate);
    settle(&mut g);
    let zones: Vec<_> = (3..6).map(|id| g.zone(Driver::object(&g, id))).collect();
    assert_eq!(zones.iter().filter(|z| **z == Some(graveyard)).count(), 2);
    assert_eq!(zones.iter().filter(|z| **z == Some(hand)).count(), 1);
    assert_eq!(
        zones,
        (3..6)
            .map(|id| duplicate.zone(Driver::object(&duplicate, id)))
            .collect::<Vec<_>>()
    );
}

#[test]
fn gorging_vulture_counts_creatures_actually_milled_from_a_short_library() {
    let graveyard = Zone::Graveyard { owner: PlayerId(0) };
    let mut g = Game::new(
        board(&[GORGING_VULTURE])
            .permanent_or_hand("Gorging Vulture", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .library_card("Forest", 0)
            .library_card("Grizzly Bears", 0)
            .empty_libraries()
            .prepare(),
    );
    let life = g.state.rules.players[0].life.clone();
    g.actual_journal = Some(Box::default());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 4)), Some(graveyard));
    assert_eq!(g.zone(Driver::object(&g, 5)), Some(graveyard));
    let mut expected = life.clone();
    expected.add(&1.into());
    assert_eq!(g.state.rules.players[0].life, expected);
    let journal = g.actual_journal.take().unwrap();
    let (member, _) = journal
        .actuals
        .iter()
        .find_map(|member| match member.facet(FacetKind::Mill) {
            Some(Facet::Mill {
                player: PlayerId(0),
                count: 2,
            }) => Some((member, ())),
            _ => None,
        })
        .expect("one successful mill action");
    assert_eq!(
        journal
            .actuals
            .iter()
            .filter(|other| { other.group == member.group && other.zone_change().is_some() })
            .count(),
        2
    );
    assert!(journal.actuals.iter().any(|member| {
        matches!(member.facet(FacetKind::Life),
            Some(Facet::Life(change)) if change.player == PlayerId(0)
                && change.previous == life && change.current == expected)
    }));
    assert_recoverable((&g).into());
}

#[test]
fn eternal_witness_announces_one_target_then_offers_the_return() {
    let you = PlayerId(0);
    let graveyard = Zone::Graveyard { owner: you };
    let hand = Zone::Hand { owner: you };
    let prepared = board(&[ETERNAL_WITNESS])
        .card("Eternal Witness", 0, 0, hand)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .card("Grizzly Bears", 0, 0, graveyard)
        .card("Island", 1, 1, Zone::Graveyard { owner: PlayerId(1) })
        .empty_libraries()
        .prepare();
    for flag in [Flag::Decline, Flag::Accept] {
        let mut g = Game::new(prepared.clone());
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        let targets = next_choice(&mut g);
        let target = Driver::object(&g, 4);
        assert!(matches!(targets.reason, Reason::Targets { .. }));
        assert_eq!(objects(&targets), [target]);
        Driver::pick_object(&mut g, target);
        let d = next_choice(&mut g);
        assert_eq!((d.player, &d.reason), (you, &Reason::OptionalEffect));
        let answer = d.pick_one(&Candidate::Flag { flag }).unwrap();
        g.respond(d.player, d.id, answer).unwrap();
        settle(&mut g);
        let current = Driver::object(&g, 4);
        if flag == Flag::Accept {
            assert_ne!(current, target);
            assert_eq!(g.zone(current), Some(hand));
        } else {
            assert_eq!(current, target);
            assert_eq!(g.zone(current), Some(graveyard));
        }
    }
}

/// CR 608.2n: "Exile [this spell]" as a spell's last instruction puts the
/// resolving spell in exile instead of its owner's graveyard. A spell whose
/// only target became illegal does not resolve, so it goes to the graveyard
/// (CR 608.2b): Calamity's Wake, cast in response, exiles Treasured Find's
/// target.
#[test]
fn a_resolving_spell_exiles_itself_as_its_last_instruction() {
    const FIND: u32 = 0;
    const WAKE: u32 = 3;
    const FLOOD: u32 = 6;
    const BOLT: u32 = 9;
    const BEARS: u32 = 10;
    let you = PlayerId(0);
    let hand = Zone::Hand { owner: you };
    let graveyard = Zone::Graveyard { owner: you };
    let prepared = board(&[TREASURED_FIND, CALAMITYS_WAKE, FLOOD_OF_RECOLLECTION])
        .permanent_or_hand("Treasured Find", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Calamity's Wake", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Flood of Recollection", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .card("Lightning Bolt", 0, 0, graveyard)
        .card(
            "Grizzly Bears",
            1,
            1,
            Zone::Graveyard { owner: PlayerId(1) },
        )
        .empty_libraries()
        .prepare();
    // Each cast: (card, target, lands); then the zones once the stack is empty.
    type Cast = (u32, Option<u32>, &'static [u32]);
    type Row<'a> = (&'a [Cast], &'a [(u32, Zone)]);
    let rows: [Row<'_>; 4] = [
        (
            &[(FIND, Some(BOLT), &[1, 2])],
            &[(FIND, Zone::Exile), (BOLT, hand)],
        ),
        (
            &[(FLOOD, Some(BOLT), &[7, 8])],
            &[(FLOOD, Zone::Exile), (BOLT, hand)],
        ),
        (
            &[(WAKE, None, &[4, 5])],
            &[
                (WAKE, Zone::Exile),
                (BOLT, Zone::Exile),
                (BEARS, Zone::Exile),
            ],
        ),
        (
            &[(FIND, Some(BOLT), &[1, 2]), (WAKE, None, &[4, 5])],
            &[(WAKE, Zone::Exile), (BOLT, Zone::Exile), (FIND, graveyard)],
        ),
    ];
    for (casts, zones) in rows {
        let mut g = Game::new(prepared.clone());
        for &(card, target, lands) in casts {
            Driver::cast(&mut g, CardId(card));
            if let Some(target) = target {
                let target = Driver::object(&g, target);
                Driver::pick_object(&mut g, target);
            }
            Driver::pay(&mut g, lands);
        }
        settle(&mut g);
        for &(card, zone) in zones {
            assert_eq!(g.zone(Driver::object(&g, card)), Some(zone), "card {card}");
        }
    }
}

/// CR 401.4, 701.20e: Ponder's owner orders the three cards it looked at
/// back on top, unseen by the other seat; declining the shuffle draws the
/// card put first.
#[test]
fn ponder_orders_its_top_cards_before_the_optional_shuffle() {
    let ponder = record!("02090581-61aa-4348-ad57-451be8ee91c2");
    let mut g = Game::new(
        board(&[ponder])
            .permanent_or_hand("Ponder", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .library_card("Plains", 0)
            .library_card("Forest", 0)
            .library_card("Swamp", 0)
            .library_card("Island", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1]);
    let decision = next_choice(&mut g);
    assert_eq!(decision.reason, Reason::OrderLibraryTop);
    assert_hidden(&g, 1, Zone::Library { owner: PlayerId(0) });
    assert_recoverable((&g).into());
    order(&mut g, &decision, vec![2, 0, 1]);
    let shuffle = next_choice(&mut g);
    assert_eq!(shuffle.reason, Reason::OptionalEffect);
    let decline = shuffle
        .pick_one(&Candidate::Flag {
            flag: Flag::Decline,
        })
        .unwrap();
    g.respond(shuffle.player, shuffle.id, decline).unwrap();
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 4)),
        Some(Zone::Hand { owner: PlayerId(0) }),
    );
}
