//! CR 401.4, 608.2c-d, 701.20a, 701.20e: a choice among the cards a block
//! looked at or revealed from the top of its controller's library, then "the
//! rest", from exact current-cut source. The choice is one private question
//! for a look and one public offer at a time for a reveal; the chosen cards
//! move before the rest, and the owner orders the rest unless the card
//! prints a random order or one card is placed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "Look at the top six cards of your library. Put up to two creature cards
/// with mana value 3 or less from among them onto the battlefield. Put the
/// rest on the bottom of your library in any order."
const COLLECTED_COMPANY: &str = record!("0bbcb563-09b3-499d-a9cc-3a6d7501dd81");
/// "Whenever you tap a nonland permanent for mana, add one mana of any type
/// that permanent produced. / {5}{G}{U}: Look at the top five cards of your
/// library. You may put a non-Human creature card from among them onto the
/// battlefield. Put the rest on the bottom of your library in a random
/// order."
const KINNAN: &str = record!("8d11aa49-d4cd-48b1-aa0f-8548fa733416");
/// "Changeling (This card is every creature type.) ..."
const CHANGELING_OUTCAST: &str = record!("a61ef0cc-1da9-49f9-b0dc-01cf9f6205be");
/// "Look at the top four cards of your library. Put one of them into your
/// hand and the rest into your graveyard. ..."
const FORBIDDEN_ALCHEMY: &str = record!("66d65cda-e3d1-4a00-8ff3-c6d5ef0ab0c1");
/// "Look at the top five cards of your library. Put one of them into your
/// hand and the rest on top of your library in any order."
const DIABOLIC_VISION: &str = record!("6b7b1a71-812d-4ff5-b38b-94d1cf634143");
/// "Look at the top five cards of your library. You may reveal a creature
/// card from among them and put it into your hand. Put the rest on the
/// bottom of your library in a random order. Create a 1/1 green and white
/// Citizen creature token."
const WARM_WELCOME: &str = record!("53807ded-5bbb-44a1-9c22-ffdd4b8523e0");
/// "... When this creature enters, look at the top three cards of your
/// library, then put one of them into your hand and the rest on the bottom
/// of your library in any order. ..."
const COURT_HUSSAR: &str = record!("74fedfc4-3eb7-4845-9d3e-9d5243a0062a");

/// Four seats; `spell` in seat 0's hand with `lands` to pay for it, then
/// `cards` on top of seat 0's library, top first.
fn table(raw: &[&str], spell: &str, lands: &[&str], cards: &[&str]) -> Game {
    let mut setup = board(raw).permanent_or_hand(spell, 0, 0, true);
    for land in lands {
        setup = setup.permanent_or_hand(land, 0, 0, false);
    }
    for card in cards {
        setup = setup.library_card(card, 0);
    }
    Game::with_trace(setup.empty_libraries().prepare(), TraceMode::Detailed)
}

/// Cast seat 0's card 0, paying with every land.
fn cast(g: &mut Game, lands: usize) {
    Driver::cast(g, CardId(0));
    Driver::pay(g, &(1..=lands as u32).collect::<Vec<_>>());
}

/// The observations of seats 1-3.
fn observers(g: &Game) -> Vec<Observation> {
    (1..4).map(|seat| observation(g, seat)).collect()
}

fn zone_of(g: &Game, card: CardId) -> Option<Zone> {
    g.zone(Driver::object(g, card.0))
}

/// Answer seat 0's pending `reason` with `cards`.
fn take(g: &mut Game, reason: Reason<Rules>, cards: &[CardId]) {
    let objects = objects_of(g, cards);
    answer(g, 0, reason, &objects);
}

fn objects_of(g: &Game, cards: &[CardId]) -> Vec<ObjectId> {
    objects(g, &cards.iter().map(|card| card.0).collect::<Vec<_>>())
}

/// W1: Collected Company offers only creature cards with mana value 3 or
/// less, puts the two chosen onto the battlefield, then asks its controller
/// to order the other four on the bottom (CR 401.4).
#[test]
fn collected_company_puts_two_and_orders_the_rest_on_the_bottom() {
    let lands = ["Forest"; 4];
    let mut g = table(
        &[COLLECTED_COMPANY],
        "Collected Company",
        &lands,
        &[
            "Grizzly Bears",
            "Colossal Dreadmaw",
            "Llanowar Elves",
            "Forest",
            "Storm Crow",
            "Lightning Bolt",
            "Island",
        ],
    );
    cast(&mut g, lands.len());
    let original = library(&g, 0);
    let d = next_choice(&mut g);
    assert_eq!(
        d.candidates,
        objects_of(&g, &[original[0], original[2], original[4]])
            .into_iter()
            .map(|object| Candidate::Object { object })
            .collect::<Vec<_>>(),
        "the mana value 6 creature and the land are not offered"
    );
    inspect_private_prefix(&mut g, 6, 3, 0, 2);
    take(&mut g, Reason::ChooseInspected, &[original[0], original[4]]);
    assert_eq!(next_choice(&mut g).reason, Reason::OrderLibraryBottom);
    private_to(&mut g, 0, 4);
    assert_recoverable((&g).into());
    let bottom = [original[5], original[3], original[1], original[2]];
    take(&mut g, Reason::OrderLibraryBottom, &bottom);
    settle(&mut g);
    for card in [original[0], original[4]] {
        assert_eq!(zone_of(&g, card), Some(Zone::Battlefield));
    }
    assert_eq!(library(&g, 0), [&original[6..], &bottom[..]].concat());
}

/// Kinnan on the battlefield with seven lands to pay for its activation,
/// and `cards` on top of seat 0's library.
fn kinnan(cards: &[&str]) -> Game {
    let mut setup = board(&[KINNAN, CHANGELING_OUTCAST]).permanent_or_hand(
        "Kinnan, Bonder Prodigy",
        0,
        0,
        false,
    );
    for land in [
        "Forest", "Forest", "Forest", "Forest", "Forest", "Forest", "Island",
    ] {
        setup = setup.permanent_or_hand(land, 0, 0, false);
    }
    for card in cards {
        setup = setup.library_card(card, 0);
    }
    let mut g = Game::with_trace(setup.empty_libraries().prepare(), TraceMode::Detailed);
    let kinnan = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: kinnan,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &(1..=7).collect::<Vec<_>>());
    g
}

/// W2, W6: Kinnan's activation offers a non-Human creature card and
/// neither a Human nor a changeling (CR 702.73a), and puts the rest on the
/// bottom in one random placement with no order question.
#[test]
fn kinnan_offers_only_non_human_creatures_and_randomizes_the_rest() {
    let mut g = kinnan(&[
        "Soul's Attendant",
        "Grizzly Bears",
        "Changeling Outcast",
        "Forest",
        "Azure Mage",
        "Island",
    ]);
    let original = library(&g, 0);
    let d = next_choice(&mut g);
    assert_eq!(
        d.candidates,
        [Candidate::Object {
            object: Driver::object(&g, original[1].0)
        }]
    );
    inspect_private_prefix(&mut g, 5, 1, 0, 1);
    take(&mut g, Reason::ChooseInspected, &[original[1]]);
    // CR 401.4: a random order asks no one.
    settle(&mut g);
    assert_eq!(zone_of(&g, original[1]), Some(Zone::Battlefield));
    let after = library(&g, 0);
    assert_eq!(after[0], original[5]);
    let mut rest = after[1..].to_vec();
    rest.sort();
    let mut expected = vec![original[0], original[2], original[3], original[4]];
    expected.sort();
    assert_eq!(rest, expected);
    assert_eq!(shuffles(&g, 0), 0);
}

/// W8: Forbidden Alchemy puts the card it chose into its looker's hand and
/// the rest into the graveyard; the other seats learn the graveyard cards
/// and nothing of the hand card.
#[test]
fn forbidden_alchemy_hides_the_card_put_into_hand() {
    let mut worlds = vec![];
    for taken in [0, 1] {
        let lands = ["Island"; 3];
        let mut g = table(
            &[FORBIDDEN_ALCHEMY],
            "Forbidden Alchemy",
            &lands,
            &[
                "Grizzly Bears",
                "Grizzly Bears",
                "Lightning Bolt",
                "Forest",
                "Island",
            ],
        );
        cast(&mut g, lands.len());
        let original = library(&g, 0);
        inspect_private_prefix(&mut g, 4, 4, 1, 1);
        take(&mut g, Reason::ChooseInspected, &[original[taken]]);
        settle(&mut g);
        assert_eq!(
            zone_of(&g, original[taken]),
            Some(Zone::Hand { owner: PlayerId(0) })
        );
        for (index, card) in original[..4].iter().enumerate() {
            if index != taken {
                assert_eq!(
                    zone_of(&g, *card),
                    Some(Zone::Graveyard { owner: PlayerId(0) })
                );
            }
        }
        let seen = observers(&g);
        for o in &seen {
            assert!(o.view.known_searched_hand.is_empty());
            assert!(o.view.known_library_positions.is_empty());
        }
        worlds.push(seen);
    }
    // Both choices take a Grizzly Bears and bin the same three names.
    assert_eq!(worlds[0], worlds[1], "the chosen copy leaked");
}

/// W9: Diabolic Vision asks its controller to order the four it did not
/// take on top (CR 401.4) and honours that order; seats 1-3 cannot tell
/// two orders apart.
#[test]
fn diabolic_vision_orders_the_rest_on_top() {
    let mut worlds = vec![];
    for reverse in [false, true] {
        let mut g = table(
            &[DIABOLIC_VISION],
            "Diabolic Vision",
            &["Island", "Swamp"],
            &[
                "Forest",
                "Grizzly Bears",
                "Island",
                "Lightning Bolt",
                "Plains",
                "Swamp",
            ],
        );
        cast(&mut g, 2);
        let original = library(&g, 0);
        inspect_private_prefix(&mut g, 5, 5, 1, 1);
        take(&mut g, Reason::ChooseInspected, &[original[1]]);
        assert_eq!(next_choice(&mut g).reason, Reason::OrderLibraryTop);
        private_to(&mut g, 0, 4);
        let mut top = vec![original[0], original[2], original[3], original[4]];
        if reverse {
            top.reverse();
        }
        take(&mut g, Reason::OrderLibraryTop, &top);
        settle(&mut g);
        assert_eq!(library(&g, 0), [&top[..], &original[5..]].concat());
        worlds.push(observers(&g));
    }
    assert_eq!(worlds[0], worlds[1], "the order on top leaked");
}

/// W10, W6: Warm Welcome's revealed creature is known in hand to every
/// seat, the rest go to the bottom at random with no order question, and
/// the token sentence still resolves.
#[test]
fn warm_welcome_reveals_the_creature_it_takes_and_makes_a_citizen() {
    let lands = ["Forest"; 3];
    let mut g = table(
        &[WARM_WELCOME],
        "Warm Welcome",
        &lands,
        &[
            "Forest",
            "Grizzly Bears",
            "Island",
            "Lightning Bolt",
            "Plains",
            "Swamp",
        ],
    );
    cast(&mut g, lands.len());
    let original = library(&g, 0);
    inspect_private_prefix(&mut g, 5, 1, 0, 1);
    take(&mut g, Reason::ChooseInspected, &[original[1]]);
    settle(&mut g);
    assert_eq!(
        zone_of(&g, original[1]),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    for seat in 0..4 {
        assert_eq!(
            observation(&g, seat).view.known_searched_hand,
            [(PlayerId(0), identity("Grizzly Bears"))],
            "seat {seat}"
        );
    }
    assert_eq!(library(&g, 0)[0], original[5]);
    assert_eq!(g.state.rules.tokens.len(), 1, "one Citizen token");
}

/// Lead acceptance of Court Hussar: its controller orders the two cards it
/// put on the bottom (CR 401.4), and that order is the library's.
#[test]
fn court_hussar_asks_for_the_order_of_the_rest() {
    for reverse in [false, true] {
        let lands = ["Island"; 3];
        let mut g = table(
            &[COURT_HUSSAR],
            "Court Hussar",
            &lands,
            &["Forest", "Grizzly Bears", "Lightning Bolt", "Island"],
        );
        cast(&mut g, lands.len());
        let original = library(&g, 0);
        // Its look and its "sacrifice it unless {W} was spent" trigger
        // together; either order reaches the look.
        let d = next_choice(&mut g);
        assert_eq!(d.reason, Reason::OrderTriggers);
        let order = Answer::Order {
            order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
        };
        g.respond(d.player, d.id, order).unwrap();
        inspect_private_prefix(&mut g, 3, 3, 1, 1);
        take(&mut g, Reason::ChooseInspected, &[original[1]]);
        assert_eq!(next_choice(&mut g).reason, Reason::OrderLibraryBottom);
        let mut bottom = vec![original[0], original[2]];
        if reverse {
            bottom.reverse();
        }
        take(&mut g, Reason::OrderLibraryBottom, &bottom);
        settle(&mut g);
        assert_eq!(
            zone_of(&g, original[1]),
            Some(Zone::Hand { owner: PlayerId(0) })
        );
        assert_eq!(library(&g, 0), [&original[3..], &bottom[..]].concat());
    }
}

#[test]
fn cor14_simultaneous_grants_keep_observer_order_independent_of_physical_ids() {
    use mtg_core::ManaAbilityIdentity;

    let catalog = catalog(&[
        COLLECTED_COMPANY,
        record!("2bc3d5b2-076f-4e01-87be-28d7eb70a2db"),
        record!("2c09ca09-8e62-4fe3-9b3d-61573dd2ffbc"),
        record!("bd47398d-da35-4a09-8754-771af91b14f4"),
    ]);
    let gemhide = identity_in(&catalog, "Gemhide Sliver");
    let manaweft = identity_in(&catalog, "Manaweft Sliver");
    let run = |reverse: bool| {
        let entrants = if reverse {
            ["Manaweft Sliver", "Gemhide Sliver"]
        } else {
            ["Gemhide Sliver", "Manaweft Sliver"]
        };
        let prepared = Board::new(catalog.clone(), "cor14-grants")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Collected Company", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Dormant Sliver", 0, 0, false)
            .library_card(entrants[0], 0)
            .library_card(entrants[1], 0)
            .library_card("Island", 0)
            .library_card("Island", 0)
            .empty_libraries()
            .prepare();
        let mut config = prepared.config.clone();
        if reverse {
            config
                .initial
                .libraries
                .get_mut(&PlayerId(0))
                .unwrap()
                .swap(0, 1);
        }
        let mut game = Game::new(mtg_core::testkit::witness_scenario(catalog.clone(), config));
        let initial = (0..4)
            .map(|seat| observation(&game, seat))
            .collect::<Vec<_>>();
        cast(&mut game, 4);
        let picks = library(&game, 0)
            .into_iter()
            .filter(|card| matches!(card.0, 6 | 7))
            .collect::<Vec<_>>();
        take(&mut game, Reason::ChooseInspected, &picks);
        let bottom = next_choice(&mut game);
        assert_eq!(bottom.reason, Reason::OrderLibraryBottom);
        Driver::answer(&mut game, 1, Answer::Order { order: vec![0, 1] });
        let order = next_choice(&mut game);
        assert_eq!(order.reason, Reason::OrderTriggers);
        Driver::answer(&mut game, 1, Answer::Order { order: vec![0, 1] });
        settle(&mut game);
        let observer = observation(&game, 1);
        let grant_orders = observer
            .view
            .objects
            .iter()
            .filter(|row| row.oracle_id == gemhide || row.oracle_id == manaweft)
            .map(|row| {
                (
                    row.oracle_id.clone(),
                    row.granted_abilities
                        .iter()
                        .map(|ability| {
                            observer
                                .view
                                .objects
                                .iter()
                                .find(|grantor| Some(&grantor.handle) == ability.id.grantor())
                                .unwrap()
                                .oracle_id
                                .clone()
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        let priority = all_seats(&game);
        let mut game = restore_snapshot(&game, &game.snapshot().unwrap());
        assert_eq!(all_seats(&game), priority);
        let source = Driver::object(&game, 5);
        Driver::action(&mut game, Action::ActivateMana { object: source });
        let choice = Driver::request(&mut game, 1);
        assert!(matches!(choice.reason, Reason::ManaAbility { .. }));
        assert_eq!(choice.candidates.len(), 2);
        let offered = all_seats(&game);
        let snapshot = game.snapshot().unwrap();
        let restored = restore_snapshot(&game, &snapshot);
        assert_eq!(all_seats(&restored), offered);
        let results = choice
            .candidates
            .iter()
            .enumerate()
            .map(|(index, candidate)| {
                let Candidate::ManaAbility {
                    ability: ManaAbilityIdentity::Granted { grant },
                } = candidate
                else {
                    panic!("expected a granted mana ability");
                };
                let grantor = game
                    .handle_for(choice.player, *grant.grantor().unwrap())
                    .unwrap();
                let mut game = restored.fork();
                Driver::answer(
                    &mut game,
                    1,
                    Answer::Pick {
                        picks: vec![vec![index as u32]],
                    },
                );
                let color = Driver::request(&mut game, 1);
                let answer = color
                    .pick_one(&Candidate::Color { color: Color::G })
                    .unwrap();
                Driver::answer(&mut game, 1, answer);
                let _ = Driver::request(&mut game, 1);
                let result = all_seats(&game);
                assert_eq!(result[0].view.players[0].mana[&Color::G], Quantity::from(1));
                (grantor, result)
            })
            .collect::<Vec<_>>();
        (initial, priority, grant_orders, offered, results)
    };
    let left = run(false);
    let right = run(true);
    assert_eq!(left.2.len(), 2);
    assert!(
        left == right,
        "paired Sliver observations or mana choices differ"
    );
}

#[test]
fn cor14_effect_list_and_target_order_across_hidden_ids() {
    use mtg_core::VisibleEffect;

    const GEMHIDE: &str = "Gemhide Sliver";

    let catalog = catalog(&[
        COLLECTED_COMPANY,
        record!("2c09ca09-8e62-4fe3-9b3d-61573dd2ffbc"),
        record!("204f9afe-c20b-4933-b5cd-aa572784762a"),
    ]);
    let run = |reverse: bool, different_turns: bool| {
        let entrants = if reverse {
            ["Grizzly Bears", "Gemhide Sliver"]
        } else {
            ["Gemhide Sliver", "Grizzly Bears"]
        };
        let mut board = Board::new(catalog.clone(), "cor14-effect-list")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Collected Company", 0, 0, true);
        for _ in 0..9 {
            board = board.permanent_or_hand("Forest", 0, 0, false);
        }
        let mut board = board
            .permanent_or_hand("Overrun", 0, 0, true)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .library_card(entrants[0], 0)
            .library_card(entrants[1], 0);
        if different_turns {
            board = board
                .permanent_or_hand("Grizzly Bears", 0, 0, true)
                .libraries("Island", 2);
        }
        let prepared = board.empty_libraries().prepare();
        let mut config = prepared.config.clone();
        if reverse {
            config
                .initial
                .libraries
                .get_mut(&PlayerId(0))
                .unwrap()
                .swap(0, 1);
        }
        if different_turns {
            let library = config.initial.libraries.get_mut(&PlayerId(0)).unwrap();
            let draw = library.pop().unwrap();
            library.insert(0, draw);
        }
        let mut game = Game::new(witness_scenario(catalog.clone(), config));
        let before = all_seats(&game);
        if different_turns {
            Driver::cast(&mut game, CardId(15));
            Driver::pay(&mut game, &[1, 2]);
            settle(&mut game);
            for _ in 0..250 {
                let request = Driver::request(&mut game, 1);
                if game.state.rules.turn.number == 5
                    && game.state.rules.turn.step == TurnStep::PrecombatMain
                {
                    break;
                }
                let answer = match request.reason {
                    Reason::Priority => request
                        .pick_one(&Candidate::Action {
                            action: Action::Pass,
                        })
                        .unwrap(),
                    Reason::Attackers => request.attack(vec![]),
                    _ => panic!("unexpected turn-boundary decision: {:?}", request.reason),
                };
                game.respond(request.player, request.id, answer).unwrap();
            }
            assert_eq!(game.state.rules.turn.number, 5);
            assert_eq!(game.state.rules.turn.step, TurnStep::PrecombatMain);
        }
        cast(&mut game, 4);
        let picks = if different_turns {
            vec![CardId(if reverse { 14 } else { 13 })]
        } else {
            library(&game, 0)
        };
        take(&mut game, Reason::ChooseInspected, &picks);
        if different_turns {
            let order = next_choice(&mut game);
            assert_eq!(order.reason, Reason::OrderLibraryBottom);
            Driver::answer(&mut game, 1, Answer::Order { order: vec![0, 1] });
        }
        settle(&mut game);
        let after_entry = all_seats(&game);
        Driver::cast(&mut game, CardId(10));
        Driver::pay(&mut game, &[5, 6, 7, 8, 9]);
        settle(&mut game);
        let installed = all_seats(&game);
        let gemhide = Driver::object(&game, if reverse { 14 } else { 13 });
        assert_eq!(game.definition(gemhide.card).unwrap().name, GEMHIDE);
        Driver::cast(&mut game, CardId(11));
        Driver::pick_object(&mut game, gemhide);
        Driver::pay(&mut game, &[12]);
        settle(&mut game);
        let after = all_seats(&game);
        let restored = restore_snapshot(&game, &game.snapshot().unwrap());
        assert_eq!(all_seats(&restored), after);
        for (prior, current) in installed.iter().zip(&after) {
            assert_eq!(prior.view.effects.len(), 2);
            for (old, new) in prior.view.effects.iter().zip(&current.view.effects) {
                let (
                    VisibleEffect::Continuous { targets: old, .. },
                    VisibleEffect::Continuous { targets: new, .. },
                ) = (old, new)
                else {
                    panic!("expected continuous effects");
                };
                assert_eq!(old.len(), 2);
                let former = old
                    .iter()
                    .position(|target| {
                        prior.view.objects.iter().any(|object| {
                            Some(&object.handle) == target.current.as_ref()
                                && object.oracle_id == identity_in(&catalog, GEMHIDE)
                        })
                    })
                    .unwrap();
                for (index, (left, right)) in old.iter().zip(new).enumerate() {
                    assert_eq!(left.announced, right.announced);
                    assert_eq!(right.current.is_none(), index == former);
                }
            }
        }
        (before, after_entry, installed, after)
    };
    for different_turns in [false, true] {
        assert!(
            run(false, different_turns) == run(true, different_turns),
            "effect observations differ with different_turns={different_turns}"
        );
    }
}

fn all_seats(game: &Game) -> Vec<Observation> {
    (0..4).map(|seat| observation(game, seat)).collect()
}
