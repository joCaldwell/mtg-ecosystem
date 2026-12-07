//! CR 401.4, 608.2c-d, 701.20a, 701.20e: a choice among the cards a block
//! looked at or revealed from the top of its controller's library, then "the
//! rest", from exact current-cut source. The choice is one private question
//! for a look and one public offer at a time for a reveal; the chosen cards
//! move before the rest, and the owner orders the rest unless the card
//! prints a random order or one card is placed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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
/// "Look at the top seven cards of your library. Put up to two noncreature,
/// nonland permanent cards with mana value 3 or less from among them onto
/// the battlefield. Put the rest on the bottom of your library in a random
/// order."
const UNITED_BATTLEFRONT: &str = record!("892a83a0-a3cb-4cfb-9106-4008e4e75c0f");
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
/// "When this creature enters, look at the top two cards of your library.
/// Put one of them into your hand and the other into your graveyard."
const SIBSIG_APPRAISER: &str = record!("5b51958d-533a-45e4-aac1-3c157670978b");
/// "Reveal the top four cards of your library. Put a creature card from
/// among them into your hand and the rest into your graveyard. ..."
const TRACKERS_INSTINCTS: &str = record!("1bc7c38b-9571-4395-be90-922f92816987");
/// "When this creature enters, look at the top two cards of your library.
/// Put one of them into your hand and the other on the bottom of your
/// library."
const SEA_GATE_ORACLE: &str = record!("b333c194-d285-4dfb-984c-57b7e88393af");
/// "When this creature enters, look at the top three cards of your library.
/// You may put one of those cards back on top of your library. Put the rest
/// into your graveyard."
const SAGE_OF_DAYS: &str = record!("656fc672-efa5-484a-b5e8-eac262331439");
/// "... When this creature enters, look at the top three cards of your
/// library, then put one of them into your hand and the rest on the bottom
/// of your library in any order. ..."
const COURT_HUSSAR: &str = record!("74fedfc4-3eb7-4845-9d3e-9d5243a0062a");
/// "Look at the top five cards of your library. You may reveal up to two
/// creature and/or land cards from among them, then put the rest on the
/// bottom of your library in a random order. Put all land cards revealed
/// this way onto the battlefield tapped and put all creature cards revealed
/// this way into your hand."
const ZIMONES_EXPERIMENT: &str = record!("5faa9e54-1cc4-48c0-bbfa-a495087c36d6");
/// "Stress Dream deals 5 damage to up to one target creature. Look at the
/// top two cards of your library. Put one of those cards into your hand and
/// the other on the bottom of your library."
const STRESS_DREAM: &str = record!("52124954-b0b6-492c-8d03-fe54c220facc");
/// "... Whenever this creature deals combat damage to a player, you may
/// reveal that many cards from the top of your library. Put an artifact
/// card revealed this way into your hand and the rest into your graveyard."
const GLINT_RAKER: &str = record!("e0a95a8e-5867-481b-9e85-e2d5386362b8");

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

fn hand_size(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: PlayerId(0) })
        .count()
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

/// W4: with one or two hidden matches, each declined, seats 1-3 see the
/// same choice and the same result (CR 701.20e).
#[test]
fn collected_company_hides_how_many_cards_it_could_take() {
    let mut worlds = vec![];
    for second in ["Storm Crow", "Lightning Bolt"] {
        let lands = ["Forest"; 4];
        let mut g = table(
            &[COLLECTED_COMPANY],
            "Collected Company",
            &lands,
            &[
                "Grizzly Bears",
                "Forest",
                second,
                "Island",
                "Plains",
                "Swamp",
            ],
        );
        cast(&mut g, lands.len());
        let matches = if second == "Storm Crow" { 2 } else { 1 };
        // The maximum is the printed two capped by the matches, which only
        // the chooser sees.
        let pending =
            inspect_private_prefix(&mut g, 6, matches, 0, u32::try_from(matches).unwrap());
        let original = library(&g, 0);
        answer(&mut g, 0, Reason::ChooseInspected, &[]);
        let waiting = observers(&g);
        take(&mut g, Reason::OrderLibraryBottom, &original);
        settle(&mut g);
        assert_eq!(library(&g, 0), original);
        worlds.push((pending, waiting, observers(&g)));
    }
    assert_eq!(worlds[0], worlds[1], "the number of matches leaked");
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

/// W3: seats 1-3 cannot tell a declined match from no match while Kinnan's
/// choice is pending or after it resolves, nor which prefix a taken card
/// came from until it enters the battlefield.
#[test]
fn kinnan_choice_is_private_until_the_creature_enters() {
    let mut pending = vec![];
    let mut resolved = vec![];
    for (cards, take) in [
        (
            ["Grizzly Bears", "Forest", "Island", "Plains", "Swamp"],
            false,
        ),
        (
            ["Soul's Attendant", "Forest", "Island", "Plains", "Swamp"],
            false,
        ),
        (
            ["Forest", "Island", "Plains", "Swamp", "Grizzly Bears"],
            true,
        ),
    ] {
        let mut g = kinnan(&cards);
        let original = library(&g, 0);
        let eligible = usize::from(cards.contains(&"Grizzly Bears"));
        pending.push(inspect_private_prefix(
            &mut g,
            5,
            eligible,
            0,
            u32::try_from(eligible).unwrap(),
        ));
        let chosen = if take {
            objects_of(&g, &[original[4]])
        } else {
            vec![]
        };
        answer(&mut g, 0, Reason::ChooseInspected, &chosen);
        settle(&mut g);
        resolved.push(observers(&g));
    }
    assert_eq!(pending[0], pending[1]);
    assert_eq!(pending[0], pending[2]);
    assert_eq!(resolved[0], resolved[1], "a declined match leaked");
}

/// W7: United Battlefront's chosen Aura has nothing to enchant, so it stays
/// in the library (CR 303.4g); the chosen enchantment enters, and the rest,
/// above and below the Aura, are placed on the bottom at random.
#[test]
fn united_battlefront_leaves_a_blocked_choice_in_the_library() {
    const UNITED_RECORDS: [&str; 2] = [UNITED_BATTLEFRONT, PACIFISM];
    let lands = ["Plains"; 4];
    let mut g = table(
        &UNITED_RECORDS,
        "United Battlefront",
        &lands,
        &[
            "Forest",
            "Pacifism",
            "Island",
            "Rhystic Study",
            "Plains",
            "Lightning Bolt",
            "Swamp",
            "Mountain",
        ],
    );
    cast(&mut g, lands.len());
    let original = library(&g, 0);
    inspect_private_prefix(&mut g, 7, 2, 0, 2);
    take(&mut g, Reason::ChooseInspected, &[original[1], original[3]]);
    settle(&mut g);
    assert_eq!(zone_of(&g, original[3]), Some(Zone::Battlefield));
    let after = library(&g, 0);
    assert_eq!(after[..2], [original[1], original[7]]);
    let mut rest = after[2..].to_vec();
    rest.sort();
    let mut expected = vec![
        original[0],
        original[2],
        original[4],
        original[5],
        original[6],
    ];
    expected.sort();
    assert_eq!(rest, expected);
    for seat in 1..4 {
        assert!(
            observation(&g, seat)
                .view
                .known_library_positions
                .is_empty(),
            "seat {seat} saw nothing of the library"
        );
    }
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

#[test]
fn alchemy_preserves_the_known_prefix_without_revealing_graveyard_order() {
    let make = |prefix: [&str; 4], swap_ids: bool| {
        let mut board =
            board(&[FORBIDDEN_ALCHEMY]).permanent_or_hand("Forbidden Alchemy", 0, 0, true);
        for _ in 0..3 {
            board = board.permanent_or_hand("Island", 0, 0, false);
        }
        for name in prefix {
            board = board.library_card(name, 0);
        }
        let mut prepared = board.library_card("Plains", 0).empty_libraries().prepare();
        if swap_ids {
            let mut config = prepared.config.clone();
            config
                .initial
                .libraries
                .get_mut(&PlayerId(0))
                .unwrap()
                .swap(1, 2);
            prepared = witness_scenario((*prepared.catalog).clone(), config);
        }
        let mut game = Game::new(prepared);
        cast(&mut game, 3);
        assert_eq!(next_choice(&mut game).reason, Reason::ChooseInspected);
        game
    };
    let mut left = make(
        ["Grizzly Bears", "Lightning Bolt", "Forest", "Island"],
        false,
    );
    let mut swapped_order = make(
        ["Grizzly Bears", "Forest", "Lightning Bolt", "Island"],
        false,
    );
    let mut swapped_ids = make(
        ["Grizzly Bears", "Forest", "Lightning Bolt", "Island"],
        true,
    );
    assert_eq!(observation(&left, 0), observation(&swapped_ids, 0));
    assert_ne!(observation(&left, 0), observation(&swapped_order, 0));
    assert_eq!(observers(&left), observers(&swapped_order));
    for game in [&mut left, &mut swapped_ids, &mut swapped_order] {
        take(game, Reason::ChooseInspected, &[CardId(4)]);
        settle(game);
        for card in [5, 6, 7] {
            assert_eq!(
                zone_of(game, CardId(card)),
                Some(Zone::Graveyard { owner: PlayerId(0) })
            );
        }
    }
    assert_eq!(observation(&left, 0), observation(&swapped_ids, 0));
    assert_eq!(observers(&left), observers(&swapped_order));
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

/// W11: Sibsig Appraiser's "the other" goes to the graveyard.
#[test]
fn sibsig_appraiser_puts_the_other_into_the_graveyard() {
    let lands = ["Island"; 3];
    let mut g = table(
        &[SIBSIG_APPRAISER],
        "Sibsig Appraiser",
        &lands,
        &["Forest", "Grizzly Bears", "Island"],
    );
    cast(&mut g, lands.len());
    let original = library(&g, 0);
    inspect_private_prefix(&mut g, 2, 2, 1, 1);
    take(&mut g, Reason::ChooseInspected, &[original[1]]);
    settle(&mut g);
    assert_eq!(
        zone_of(&g, original[1]),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    assert_eq!(
        zone_of(&g, original[0]),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert_eq!(library(&g, 0), [original[2]]);
}

/// W11, lead note 2: Sea Gate Oracle (Stress Dream's "one into your hand
/// and the other on the bottom", which Stress Dream's target leaf blocks)
/// places one card with no order question, and no other seat learns its
/// position.
#[test]
fn sea_gate_oracle_observer_keeps_no_position() {
    let lands = ["Island"; 3];
    let mut g = table(
        &[SEA_GATE_ORACLE],
        "Sea Gate Oracle",
        &lands,
        &["Forest", "Grizzly Bears", "Island"],
    );
    cast(&mut g, lands.len());
    let original = library(&g, 0);
    inspect_private_prefix(&mut g, 2, 2, 1, 1);
    take(&mut g, Reason::ChooseInspected, &[original[1]]);
    settle(&mut g);
    assert_eq!(library(&g, 0), [original[2], original[0]]);
    for o in observers(&g) {
        assert!(o.view.known_library_positions.is_empty());
    }
}

/// W11: Tracker's Instincts with no creature among the revealed cards puts
/// nothing into its hand and all four into the graveyard.
#[test]
fn trackers_instincts_without_a_creature_bins_all_four() {
    let lands = ["Forest"; 2];
    let mut g = table(
        &[TRACKERS_INSTINCTS],
        "Tracker's Instincts",
        &lands,
        &["Forest", "Island", "Lightning Bolt", "Plains", "Swamp"],
    );
    cast(&mut g, lands.len());
    let original = library(&g, 0);
    let hand = hand_size(&g);
    settle(&mut g);
    for card in &original[..4] {
        assert_eq!(
            zone_of(&g, *card),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
    }
    assert_eq!(hand_size(&g), hand);
    assert_eq!(library(&g, 0), [original[4]]);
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

/// Sage of Days: "you may put one of those cards back on top" is a choice
/// of at most one; the rest go to the graveyard, so declining bins all
/// three (CR 608.2d).
#[test]
fn sage_of_days_keeps_at_most_one_on_top() {
    for keep in [true, false] {
        let lands = ["Island"; 3];
        let mut g = table(
            &[SAGE_OF_DAYS],
            "Sage of Days",
            &lands,
            &["Forest", "Grizzly Bears", "Lightning Bolt", "Island"],
        );
        cast(&mut g, lands.len());
        let original = library(&g, 0);
        inspect_private_prefix(&mut g, 3, 3, 0, 1);
        let kept = if keep {
            objects_of(&g, &[original[2]])
        } else {
            vec![]
        };
        answer(&mut g, 0, Reason::ChooseInspected, &kept);
        settle(&mut g);
        let expected = if keep {
            vec![original[2], original[3]]
        } else {
            vec![original[3]]
        };
        assert_eq!(library(&g, 0), expected);
        for (index, card) in original[..3].iter().enumerate() {
            if !(keep && index == 2) {
                assert_eq!(
                    zone_of(&g, *card),
                    Some(Zone::Graveyard { owner: PlayerId(0) })
                );
            }
        }
        for o in observers(&g) {
            assert!(o.view.known_library_positions.is_empty());
        }
    }
}

/// W5: Zimone's Experiment's "all land cards revealed this way" stays
/// rejected by name.
#[test]
fn zimones_experiment_rejects_its_revealed_this_way_moves() {
    let result = mtg_witness::compile_pinned(ZIMONES_EXPERIMENT);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { reason, .. }
            if reason == "operand:target:ref_all"),
        "{result:?}"
    );
}

/// Stress Dream stops at its "up to one target creature" leaf, before its
/// library choice.
#[test]
fn stress_dream_rejects_at_its_target() {
    let result = mtg_witness::compile_pinned(STRESS_DREAM);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { reason, .. }
            if reason == "cell:target:up_to_requires_trailing_independent_object_leaves"),
        "{result:?}"
    );
}

/// W12: Glint Raker's "an artifact card revealed this way" and "the rest"
/// of a reveal counted by "that many" stay rejected by the block account.
#[test]
fn glint_raker_rest_group_stays_rejected() {
    crate::account_rejects(GLINT_RAKER, "account:rest:group");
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
                                .find(|grantor| grantor.handle == ability.id.grantor)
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
                let grantor = game.handle_for(choice.player, grant.grantor).unwrap();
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
fn cor14_simultaneous_grants_keep_priority_positions_independent_of_physical_ids() {
    use mtg_core::ActivatedAbilityIdentity;

    let catalog = catalog(&[
        UNITED_BATTLEFRONT,
        record!("792d7818-ee5c-4254-b969-7b50f475c629"),
        record!("020225db-5623-49c2-8cdf-1ec2a05b8b0a"),
    ]);
    let run = |reverse: bool, copies: bool| {
        let auras = if copies {
            ["Hermetic Study"; 2]
        } else if reverse {
            ["Compulsory Rest", "Hermetic Study"]
        } else {
            ["Hermetic Study", "Compulsory Rest"]
        };
        let mut setup = Board::new(catalog.clone(), "cor14-granted-activation")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("United Battlefront", 0, 0, true);
        for _ in 0..6 {
            setup = setup.permanent_or_hand("Plains", 0, 0, false);
        }
        let prepared = setup
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .library_card(auras[0], 0)
            .library_card(auras[1], 0)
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
        let mut game = Game::new(witness_scenario(catalog.clone(), config));
        let initial = (0..4)
            .map(|seat| observation(&game, seat))
            .collect::<Vec<_>>();
        cast(&mut game, 4);
        let picks = library(&game, 0);
        let inspected = observation(&game, 0);
        take(&mut game, Reason::ChooseInspected, &picks);
        for _ in 0..2 {
            take(&mut game, Reason::EntryAttachment, &[CardId(7)]);
        }
        settle(&mut game);
        let active = all_seats(&game);
        let mut game = restore_snapshot(&game, &game.snapshot().unwrap());
        assert_eq!(all_seats(&game), active);
        let decision = Driver::request(&mut game, u64::MAX);
        assert_eq!(decision.player, PlayerId(0));
        assert_eq!(decision.reason, Reason::Priority);
        let indexed = decision
            .candidates
            .iter()
            .enumerate()
            .filter_map(|(index, candidate)| {
                let Candidate::Action {
                    action:
                        Action::ActivateAbility {
                            ability: ActivatedAbilityIdentity::Granted { grant },
                            ..
                        },
                } = candidate
                else {
                    return None;
                };
                let source = game.definition(grant.grantor.card).unwrap();
                let handle = game.handle_for(decision.player, grant.grantor).unwrap();
                Some((index, source.name.clone(), handle))
            })
            .collect::<Vec<_>>();
        assert_eq!(indexed.len(), 2);
        let activations = indexed
            .iter()
            .filter(|(_, name, _)| name == "Hermetic Study")
            .map(|&(index, _, ref handle)| {
                let mut game = game.fork();
                Driver::answer(
                    &mut game,
                    1,
                    Answer::Pick {
                        picks: vec![vec![index as u32]],
                    },
                );
                let target = Driver::request(&mut game, 1);
                let answer = target.entity_targets(vec![mtg_core::TargetEntity::Player {
                    player: PlayerId(2),
                }]);
                Driver::answer(&mut game, 1, answer);
                let after_target = Driver::request(&mut game, 1);
                if matches!(after_target.reason, Reason::Mana { .. }) {
                    Driver::pay(&mut game, &[]);
                }
                assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
                let stacked = all_seats(&game);
                let invoked = stacked[0].view.stack[0].ability.as_ref().unwrap();
                let ActivatedAbilityIdentity::Granted { grant } = &invoked.ability else {
                    panic!("expected the selected grant on the stack");
                };
                assert_eq!(&grant.grantor, handle);
                settle(&mut game);
                assert_eq!(
                    observation(&game, 0).view.players[2].life,
                    Quantity::from(39)
                );
                (stacked, all_seats(&game))
            })
            .collect::<Vec<_>>();
        (initial, inspected, active, indexed, activations)
    };
    for copies in [false, true] {
        let left = run(false, copies);
        let right = run(true, copies);
        assert_eq!(left.4.len(), if copies { 2 } else { 1 });
        assert!(
            left == right,
            "paired Aura observations or activation results differ"
        );
    }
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

#[test]
fn cor14_same_index_orders_the_same_watchdog_trigger() {
    const WATCHDOG: &str = record!("139fb542-89fd-4b9e-87e6-ec925bcca93a");
    const SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");
    const SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
    use mtg_core::{SnapshotVerifier, TriggerEventRead};

    let card_catalog = catalog(&[
        COLLECTED_COMPANY,
        WATCHDOG,
        SCALES,
        SEASON,
        record!("a3c35742-e306-49b6-b042-db4f685c6f86"),
    ]);
    let watchdog = identity_in(&card_catalog, "Faithful Watchdog");
    let run = |reverse| {
        let prepared = Board::new(card_catalog.clone(), "cor14-watchdogs")
            .step(TurnStep::PrecombatMain)
            .seed(SEED)
            .permanent_or_hand("Collected Company", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Hardened Scales", 0, 0, false)
            .permanent_or_hand("Doubling Season", 0, 0, false)
            .permanent_or_hand("Aether Flash", 1, 1, false)
            .library_card("Faithful Watchdog", 0)
            .library_card("Faithful Watchdog", 0)
            .library_card("Forest", 0)
            .empty_libraries()
            .prepare();
        let mut verifier = SnapshotVerifier::new(prepared.clone(), TraceMode::Detailed);
        let mut game = Game::with_trace(prepared, TraceMode::Detailed);
        cast(&mut game, 4);
        take(&mut game, Reason::ChooseInspected, &[CardId(8), CardId(9)]);
        let mut observed = Vec::new();
        for choice in if reverse { [6, 5] } else { [5, 6] } {
            let decision = next_choice(&mut game);
            assert!(
                matches!(decision.reason, Reason::Replacement { .. }),
                "{decision:?}"
            );
            assert_eq!(decision.player, PlayerId(0));
            observed.push(observation(&game, 1));
            let answer = decision
                .pick_one(&Candidate::Replacement {
                    choice: ReplacementOption::Source {
                        object: Driver::object(&game, choice),
                    },
                })
                .unwrap();
            game.respond(decision.player, decision.id, answer).unwrap();
        }
        let decision = next_choice(&mut game);
        assert_eq!(decision.reason, Reason::OrderTriggers);
        assert_eq!(decision.player, PlayerId(1));
        assert_eq!(decision.candidates.len(), 2);
        let order_observation = observation(&game, 1);
        let labels = &order_observation
            .decision_context
            .as_ref()
            .unwrap()
            .candidates;
        let order_counters: Vec<_> = labels
            .iter()
            .map(|label| {
                let [
                    TriggerEventRead::Object {
                        object,
                        gone: false,
                        ..
                    },
                ] = label.event_reads.as_slice()
                else {
                    panic!("{label:?}");
                };
                let row = order_observation
                    .view
                    .objects
                    .iter()
                    .find(|row| &row.handle == object)
                    .unwrap();
                assert_eq!(row.oracle_id, watchdog);
                row.plus_one_counters.to_u32().unwrap()
            })
            .collect();
        assert!(order_counters == [7, 8] || order_counters == [8, 7]);
        game = verifier.verify(&game.snapshot().unwrap()).unwrap();
        assert_eq!(observation(&game, 1), order_observation);
        game.respond(
            decision.player,
            decision.id,
            Answer::Order { order: vec![0, 1] },
        )
        .unwrap();
        for _ in 0..4 {
            Driver::pass(&mut game);
        }
        let post = Driver::request(&mut game, 1);
        assert_eq!(post.reason, Reason::Priority);
        let view = observation(&game, 1).view;
        assert_eq!(view.stack.len(), 1);
        let mut damage = view
            .objects
            .iter()
            .filter(|o| o.oracle_id == watchdog)
            .map(|o| {
                (
                    o.plus_one_counters.to_u32().unwrap(),
                    o.marked_damage.to_u32().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        damage.sort();
        (observed, order_observation, damage)
    };
    let (before_left, order_left, damage_left) = run(false);
    let (before_right, order_right, damage_right) = run(true);
    assert_eq!(
        before_left, before_right,
        "the watcher cannot see the other seat's replacement choices"
    );
    assert_eq!(
        order_left, order_right,
        "alias-only projection makes the order choices observably equal"
    );
    assert_eq!(damage_left, damage_right);
    assert_eq!(damage_left.iter().map(|(_, damage)| damage).sum::<u32>(), 2);
}

fn all_seats(game: &Game) -> Vec<Observation> {
    (0..4).map(|seat| observation(game, seat)).collect()
}

/// The same index names the Aura on the same host after a hidden-ID swap.
#[test]
fn cor14_disenchant_index_follows_the_public_aura_host() {
    const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
    let run = |reverse| {
        let mut g = Game::new(
            board(&[UNITED_BATTLEFRONT, PACIFISM, DISENCHANT])
                .permanent_or_hand("United Battlefront", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Storm Crow", 1, 1, false)
                .library_card("Pacifism", 0)
                .library_card("Pacifism", 0)
                .permanent_or_hand("Disenchant", 1, 1, true)
                .permanent_or_hand("Plains", 1, 1, false)
                .permanent_or_hand("Plains", 1, 1, false)
                .empty_libraries()
                .prepare(),
        );
        let initial = all_seats(&g);
        cast(&mut g, 4);
        take(&mut g, Reason::ChooseInspected, &[CardId(7), CardId(8)]);
        for host in if reverse { [6, 5] } else { [5, 6] } {
            take(&mut g, Reason::EntryAttachment, &[CardId(host)]);
        }
        settle(&mut g);
        let entered = all_seats(&g);
        Driver::pass(&mut g);
        Driver::cast(&mut g, CardId(9));
        let decision = Driver::request(&mut g, 1);
        assert!(matches!(decision.reason, Reason::Targets { .. }));
        assert_eq!(decision.player, PlayerId(1));
        let pending = all_seats(&g);
        assert_eq!(decision.candidates.len(), 2);
        checked(&g);
        let answer = Answer::Pick {
            picks: vec![vec![0]],
        };
        g.respond(decision.player, decision.id, answer).unwrap();
        Driver::pay(&mut g, &[10, 11]);
        settle(&mut g);
        let after = all_seats(&g);
        let [remaining] = after[1]
            .view
            .objects
            .iter()
            .filter(|row| {
                row.oracle_id == "5f5e0b10-c8cf-450c-bfd3-bcb0528ec330"
                    && row.zone == Zone::Battlefield
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one Aura remains attached");
        };
        assert!(remaining.attached_to.is_some());
        (initial, entered, pending, after)
    };
    assert_eq!(run(false), run(true));
}

/// CR 115.1a, 611.2c: the two announced slots keep their order on a
/// resolved effect, even when the larger handle was chosen first.
#[test]
fn cor14_synchronized_strike_keeps_the_announced_slots() {
    use mtg_core::VisibleEffect;

    const STRIKE: &str = record!("59d9070c-dc60-420e-aa0e-32cfb97dfe88");
    let catalog = catalog(&[COLLECTED_COMPANY, STRIKE]);
    let run = |reverse| {
        let names = if reverse {
            ["Storm Crow", "Grizzly Bears"]
        } else {
            ["Grizzly Bears", "Storm Crow"]
        };
        let prepared = Board::new(catalog.clone(), "cor14-announced-slots")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Collected Company", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Synchronized Strike", 0, 0, true)
            .library_card(names[0], 0)
            .library_card(names[1], 0)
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
        let mut g = Game::new(witness_scenario(catalog.clone(), config));
        let prior = all_seats(&g);
        cast(&mut g, 4);
        let choices = library(&g, 0);
        take(&mut g, Reason::ChooseInspected, &choices);
        settle(&mut g);
        let entered = all_seats(&g);
        let mut targets = [9, 10].map(|id| Driver::object(&g, id));
        targets.sort_by_cached_key(|object| g.handle_for(PlayerId(0), *object).unwrap());
        targets.reverse();
        Driver::cast(&mut g, CardId(8));
        let decision = Driver::request(&mut g, 1);
        let Shape::Pick { slots, .. } = &decision.shape else {
            panic!("expected the announced target group");
        };
        let mut rows = targets
            .map(|object| decision.index(&Candidate::Object { object }).unwrap())
            .into_iter();
        let picks = slots
            .iter()
            .map(|slot| rows.by_ref().take(slot.max as usize).collect())
            .collect();
        g.respond(decision.player, decision.id, Answer::Pick { picks })
            .unwrap();
        Driver::pay(&mut g, &[5, 6, 7]);
        settle(&mut g);
        let resolved = all_seats(&g);
        for (viewer, obs) in resolved.iter().enumerate() {
            let [
                VisibleEffect::Continuous {
                    targets: actual, ..
                },
            ] = obs.view.effects.as_slice()
            else {
                panic!("one continuous effect");
            };
            let expected =
                targets.map(|object| g.handle_for(PlayerId(viewer as u8), object).unwrap());
            assert_eq!(
                actual
                    .iter()
                    .map(|target| target.announced.clone())
                    .collect::<Vec<_>>(),
                expected
            );
        }
        let restored = restore_snapshot(&g, &g.snapshot().unwrap());
        assert_eq!(all_seats(&restored), resolved);
        (prior, entered, resolved)
    };
    assert_eq!(run(false), run(true));
}

/// CR 611.2a-b: one play permission holds an unordered set of exiled objects.
#[test]
fn cor14_light_up_the_stage_orders_its_permission_per_seat() {
    use mtg_core::VisibleEffect;

    const LIGHT_UP_THE_STAGE: &str = record!("8d286376-f386-43ab-a9bd-8478fb9e2497");
    let run = |cards: [&str; 2]| {
        let mut g = table(
            &[LIGHT_UP_THE_STAGE],
            "Light Up the Stage",
            &["Mountain"; 3],
            &cards,
        );
        let before = all_seats(&g);
        cast(&mut g, 3);
        settle(&mut g);
        let after = all_seats(&g);
        for obs in &after {
            let [VisibleEffect::PlayPermission { targets, .. }] = obs.view.effects.as_slice()
            else {
                panic!("one permission over both cards");
            };
            let [first, second] = targets.as_slice() else {
                panic!("two permission members");
            };
            assert!(first.announced < second.announced);
            assert_eq!(Some(&first.announced), first.current.as_ref());
            assert_eq!(Some(&second.announced), second.current.as_ref());
        }
        assert_eq!(
            all_seats(&restore_snapshot(&g, &g.snapshot().unwrap())),
            after
        );
        (before, after)
    };
    assert_eq!(
        run(["Grizzly Bears", "Storm Crow"]),
        run(["Storm Crow", "Grizzly Bears"])
    );
}

/// The grantor and the bearer are different facts. Two equally labelled
/// triggers from one grantor identify their different bearers.
#[test]
fn cor14_granted_trigger_options_name_the_bearer() {
    use mtg_core::TriggerSourceRef;

    let catalog = catalog(&[
        COLLECTED_COMPANY,
        record!("2bc3d5b2-076f-4e01-87be-28d7eb70a2db"),
        record!("2c09ca09-8e62-4fe3-9b3d-61573dd2ffbc"),
        record!("bd47398d-da35-4a09-8754-771af91b14f4"),
    ]);
    let play = |reverse| {
        let (first, second) = if reverse {
            ("Gemhide Sliver", "Manaweft Sliver")
        } else {
            ("Manaweft Sliver", "Gemhide Sliver")
        };
        let prepared = Board::new(catalog.clone(), "cor14-granted-trigger")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Collected Company", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Dormant Sliver", 0, 0, false)
            .library_card(first, 0)
            .library_card(second, 0)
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
        let mut game = Game::new(witness_scenario(catalog.clone(), config));
        let initial = all_seats(&game);
        cast(&mut game, 4);
        let picks = library(&game, 0)
            .into_iter()
            .filter(|id| id.0 < 8)
            .collect::<Vec<_>>();
        take(&mut game, Reason::ChooseInspected, &picks);
        let order = next_choice(&mut game);
        if order.reason == Reason::OrderLibraryBottom {
            Driver::answer(&mut game, 1, Answer::Order { order: vec![0, 1] });
        }
        let order = next_choice(&mut game);
        assert_eq!(order.reason, Reason::OrderTriggers);
        assert_eq!(order.player, PlayerId(0));
        let pending = all_seats(&game);
        let grantor = game
            .handle_for(order.player, Driver::object(&game, 5))
            .unwrap();
        let labels = &pending[0].decision_context.as_ref().unwrap().candidates;
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0].text, labels[1].text);
        let bearers = labels
            .iter()
            .map(|label| {
                assert_eq!(
                    label.source.as_ref().unwrap().object.as_ref(),
                    Some(&grantor)
                );
                let Some(TriggerSourceRef {
                    object,
                    gone: false,
                }) = &label.trigger_source
                else {
                    panic!("expected the trigger's bearer");
                };
                object.clone()
            })
            .collect::<Vec<_>>();
        assert_ne!(bearers[0], bearers[1]);
        // Other seats have no pending-trigger observation or alias number
        // for this order question, even when it is restored cold.
        let snapshot = game.snapshot().unwrap();
        let state: serde_json::Value = serde_json::from_str(&snapshot).unwrap();
        assert_eq!(state["state"]["visibility"][0]["next_trigger_handle"], 2);
        for viewer in 1..4 {
            let knowledge = &state["state"]["visibility"][viewer];
            assert!(knowledge.get("next_trigger_handle").is_none());
            assert!(knowledge.get("trigger_handles").is_none());
        }
        game = restore_snapshot(&game, &snapshot);
        assert_eq!(all_seats(&game), pending);
        game.respond(order.player, order.id, Answer::Order { order: vec![0, 1] })
            .unwrap();
        let stacked = all_seats(&game);
        settle(&mut game);
        (initial, pending, stacked, all_seats(&game))
    };
    assert_eq!(play(false), play(true));
}
