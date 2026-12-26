//! CR 401.4, 502.3, 508.1f, 605.3a, 701.24a, 701.26a-b: the table log tells every seat which end
//! of a library a card went to, what was placed there, each shuffle and each effect's taps.
//! CR 110.2, 615.1a, 701.8, 701.22a: and each scry's count, prevented hit, permanent kept from
//! destruction and control change, in its cause's batch.
//! CR 605.1b, 608.2: so is the mana a trigger or a resolution added.
//! CR 119.5: a life change says when an effect set the total.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

/// One seat's library and tap beats, with handles reduced to counts.
#[derive(Clone, Debug, PartialEq)]
enum Told {
    End(Option<LibraryEnd>),
    /// CR 401.7: the place counted from the top.
    Nth(u32),
    Placed(LibraryEnd, u32, Vec<String>),
    /// The shuffling player, and the batch that carries it.
    Shuffled(u8, char),
    Tap(usize, bool),
    /// Who chose to keep how many permanents tapped.
    Stayed(u8, usize),
    Scry(u32),
    /// CR 701.1: the words of an action without a line of its own.
    Did(String),
    /// The new life total, and whether an effect set it.
    Life(Quantity, bool),
    /// The amount, and whether it was combat damage.
    Prevented(Quantity, bool),
    /// What kept it, and whether an Aura was named.
    Kept(&'static str, bool),
    /// Previous and new controller, and the batch that carries it.
    Control(u8, u8, char),
    /// Who got it, who controls its source, that card, the mana and the batch
    /// that carries it.
    Mana(u8, u8, Option<String>, Vec<(Color, Quantity)>, char),
    /// Who chose what as an effect resolved, and whether in secret.
    Chose(bool, Vec<(u8, VisibleAnswer)>),
    /// A created token's name.
    Token(Option<String>),
}

/// Cards, board, script, state check and what every seat is told.
type Row = (
    &'static [&'static str],
    String,
    &'static str,
    &'static str,
    Vec<Told>,
);

fn told(events: Vec<VisibleTableEvent>) -> Vec<Told> {
    use VisibleTableEvent as E;
    let mut under = '-';
    let told = |e| match e {
        E::Batch { cause } => {
            under = match cause {
                VisibleBatchCause::Resolution { .. } => 'r',
                VisibleBatchCause::Turn => 't',
                VisibleBatchCause::Combat => 'c',
                _ => 'o',
            };
            None
        }
        E::Moved {
            to: Zone::Library { .. },
            position,
            depth,
            ..
        } => Some(depth.map_or(Told::End(position), Told::Nth)),
        E::LibraryPlaced {
            end, count, cards, ..
        } => Some(Told::Placed(end, count, cards)),
        E::Shuffled { player } => Some(Told::Shuffled(player.0, under)),
        E::TapChanged { objects, tapped } => Some(Told::Tap(objects.len(), tapped)),
        E::ChoicesMade { secretly, choices } => Some(Told::Chose(
            secretly,
            (choices.into_iter())
                .map(|row| (row.player.0, row.answer))
                .collect(),
        )),
        E::TokenCreated { name, .. } => Some(Told::Token(name)),
        E::KeptTapped { player, objects } => Some(Told::Stayed(player.0, objects.len())),
        E::Did {
            act: mtg_contracts::kir::EventAct::Scries,
            count: Some(looked),
            ..
        } => Some(Told::Scry(looked)),
        E::Did { words, .. } => Some(Told::Did(words)),
        E::LifeChanged { current, set, .. } => Some(Told::Life(current, set)),
        E::DamagePrevented { amount, combat, .. } => Some(Told::Prevented(amount, combat)),
        E::DestructionReplaced { by, .. } => Some(match by {
            VisibleDestructionBy::Regenerated => Told::Kept("regenerated", false),
            VisibleDestructionBy::ShieldCounter => Told::Kept("shield counter", false),
            VisibleDestructionBy::Indestructible => Told::Kept("indestructible", false),
            VisibleDestructionBy::Effect { source } => Told::Kept("effect", source.is_some()),
        }),
        E::ControlChanged {
            previous,
            controller,
            ..
        } => Some(Told::Control(previous.0, controller.0, under)),
        E::ManaAdded {
            player,
            controller,
            source,
            oracle_id,
            mana,
        } => Some(Told::Mana(
            player.0,
            controller.0,
            source.and(oracle_id),
            mana.into_iter().map(|m| (m.color, m.amount)).collect(),
            under,
        )),
        _ => None,
    };
    events.into_iter().filter_map(told).collect()
}

#[test]
fn library_ends_shuffles_and_effect_taps_reach_every_seat() {
    const ETHER_WELL: &str = record!("a2b6faca-3321-45d2-a027-ff3a8ae61f10");
    const LOST_TO_LEGEND: &str = record!("a92edf30-6c7f-481c-855e-2a7dc4963ea7");
    let well = "0H Ether Well; 0B Island*4; 1L Island; 1B";
    let named = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    let plains = "bc71ebf6-2056-41f7-be35-b2e5c34afa99";
    let rest = named(&[
        "4163aa30-7e3d-424f-b003-f4a300f0071e",
        "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6",
    ]);
    let rows: [Row; 21] = [
        // Tidal Visionary's color is chosen in the open as its ability resolves.
        (&[record!("8fc72080-8d4d-427d-ae30-065bc8ee9a28")], "any; 0B Tidal Visionary; 1B Grizzly Bears".into(), "act 0; t 1; choice; col U; settle",
            "col 1=U", vec![Told::Tap(1, true), Told::Chose(false, vec![(0, VisibleAnswer::Color { color: Color::U })])]),
        // Ether Well: a red creature may go to the bottom instead of the top.
        (&[ETHER_WELL], format!("{well} Kamahl, Pit Fighter"), "play 0 t=6 pay=1..=4 prio; to_choice; recover; flag y; settle",
            "lib_order 1=5,6", vec![Told::End(Some(LibraryEnd::Bottom))]),
        (&[ETHER_WELL], format!("{well} Kamahl, Pit Fighter"), "play 0 t=6 pay=1..=4 prio; to_choice; recover; flag n; settle",
            "lib_order 1=6,5", vec![Told::End(Some(LibraryEnd::Top))]),
        (&[ETHER_WELL], format!("{well} Grizzly Bears"), "play 0 t=6 pay=1..=4 prio; settle",
            "lib_order 1=6,5", vec![Told::End(Some(LibraryEnd::Top))]),
        // Chaos Warp shuffles the creature in: no end is told, the shuffle is.
        (&[record!(witness_only "07a0cba9-8768-4fd9-a3d5-b0f83b4bf8e8")],
            "any; 0H Chaos Warp; 0B Mountain*3; 1>2B Grizzly Bears; 1L Lightning Bolt".into(), "play 0 t=4 pay=1..=3 prio; settle_stack",
            "shuffles 1=1", vec![Told::End(None), Told::Shuffled(1, 'r')]),
        // Lurking Predators: the revealed land goes to the bottom, named to every seat.
        (&[record!(witness_only "15fbb7b1-c62d-4f82-9f35-2c10299779f4")],
            "any; 0H Grizzly Bears; 0B Forest*2; 1B Lurking Predators; 1L Plains; 1L Island".into(),
            "play 0 pay=1,2 prio; to_choice; recover; flag y; settle_stack",
            "lib_order 1=5,4", vec![Told::Placed(LibraryEnd::Bottom, 1, named(&[plains]))]),
        // Heirloom Blade: the rest go to the bottom in a random order; names come sorted.
        (&[record!(witness_only "7c3a8766-e440-48c5-a561-197490efdba5"), record!("d185c829-ef12-403a-a071-7520a0293d4a"),
            record!("938b4e2c-88d9-4637-bc00-e228920c9a78"), record!("4163aa30-7e3d-424f-b003-f4a300f0071e"),
            record!("2572add6-c0b1-44bd-8713-1e94e3fe69d6")],
            "any; 0B Heirloom Blade; 0B Grizzly Bears; 0H Demonic Embrace; 0H Murder; 0B Swamp*7; \
             0L Forest; 0L Elvish Vanguard; 0L Pestilence Demon; 0L Island".into(),
            "play 2 t=1 pay=4..=6; use 0 t=1 pay=7; play 3 t=1 pay=8..=10 prio; choice; recover; opt y; settle",
            "zone 13=H0; lib 0=3", vec![Told::Placed(LibraryEnd::Bottom, 2, rest)]),
        // Oreskos Explorer shuffles even with nothing found; Devoted Druid's mana {T} is silent, its untap is not.
        (&[record!("a3055ae8-990d-495a-9cb5-971407990cfa"), record!("cb814e16-acf7-41d5-a357-1323dcc369f3")],
            "any; empty; 0H Oreskos Explorer; 0B Plains*2; 1B Island*2; 0L Plains*3; 0B Devoted Druid".into(),
            "play 0 pay=1,2 prio; choice; pickc -; settle; mana 8; req; act 8; req; settle",
            "hand 0=0; lib 0=3; shuffles 0=1; tap 8=n", vec![Told::Shuffled(0, 'r'), Told::Tap(1, false)]),
        // Opt: the count looked at, never the card kept on top.
        (&[record!("713332c1-5bd8-400f-bfff-c1ca0697a043")],
            "profile=r4-library-witness; unstarted; empty; 0H Opt; 0B Island; 0L Grizzly Bears; 0L Island; 0L Swamp; 1L Forest".into(),
            "cast 0; pay 1; choice; recover; pickc -; settle", "zone 2=H0; lib_order 0=3,4", vec![Told::Scry(1)]),
        // Contentious Plan proliferates though nothing has a counter.
        (&[record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c")], "any; 0H Contentious Plan; 0B Island*2; libs Forest*4".into(),
            "play 0 pay=1,2 check", "hand 0=1", vec![Told::Did(" proliferated".into())]),
        // Fog: each attacker's whole hit is prevented.
        (&[record!("27e9db49-7af7-4bef-ad4c-bf5dfb92030d")], "0H Fog; 0B Forest; 0B Grizzly Bears*2; libs Forest*6".into(),
            "play 0 pay=1 check; atk 2->1,3->1; blk -; to Main2", "life 1=40", vec![Told::Prevented(2.into(), true); 2]),
        // Blessed Wind sets a total; Lightning Bolt's loss after it is only a loss.
        (&[record!("93da4a35-d2d8-476c-ad03-318101c0118b")],
            "any; life 1=33; 0H Blessed Wind; 0H Lightning Bolt; 0B Plains*9; 0B Mountain; libs Forest*4".into(),
            "play 0 t=p1 pay=2..=10 check; play 1 t=p1 pay=11 check", "life 1=17", vec![Told::Life(20.into(), true), Told::Life(17.into(), false)]),
        // Mossbridge Troll regenerates, then is tapped by it.
        (&[record!("87aa466e-7985-40ff-bef6-dcae35fe0106")], "0B Mossbridge Troll; 0H Murder; 0B Swamp*3; libs Forest*4".into(),
            "play 1 t=0 pay=2..=4", "zone 0=B; tap 0=y", vec![Told::Kept("regenerated", false), Told::Tap(1, true)]),
        // Darksteel Myr outlives lethal damage, told once for that damage.
        (&[record!("f90fe86c-5cca-483b-93c2-6e856fa01c88")], "0H Lightning Bolt; 0B Mountain; 1B Darksteel Myr; libs Forest*6".into(),
            "play 0 t=2 pay=1 check; next_turn", "zone 2=B", vec![Told::Kept("indestructible", false)]),
        // Hyena Umbra is named though Gaze of Granite destroys it anyway.
        (&[record!("354affb3-1be7-4a9e-91da-2989eb54f62d"), record!("103d9ad0-d655-4bd5-a899-e9f8869e333d")],
            "0B Grizzly Bears; 0H Hyena Umbra; 0H Gaze of Granite; 0B Plains; 0B Swamp*4; 0B Forest; libs Forest*4".into(),
            "play 1 t=0 pay=3; play 2 x=2 pay=4..=8", "zone 0=B; zone 1=G0", vec![Told::Kept("effect", true)]),
        // Act of Treason: stolen as it resolves, returned in the cleanup step.
        (&[record!("9d08af23-9f4a-4097-9abc-3b17475ab744")], "0H Act of Treason; 0B Mountain*3; 1B Grizzly Bears; libs Forest*6".into(),
            "play 0 t=4 pay=1..=3 check; next_turn", "ctrl 4=1", vec![Told::Control(1, 0, 'r'), Told::Control(0, 1, 't')]),
        // Rubinia Soulsinger keeps the creature it stole by staying tapped.
        (&[record!("bd3eeaba-964b-49ea-bb11-5875a78b8a4c")], "any; 0B Rubinia Soulsinger; 1B Grizzly Bears; libs Forest*6".into(),
            "use 0 t=1 check; to_choice; recover; pickc 0; to_main 0", "tap 0=y; ctrl 1=0",
            vec![Told::Tap(1, true), Told::Control(1, 0, 'r'), Told::Stayed(0, 1)]),
        // Lost to Legend: fourth from the top, or the bottom of a library with fewer than three cards.
        (&[LOST_TO_LEGEND], "0H Lost to Legend; 1B Sol Ring; 0B Plains*2; libs Island*5".into(), "play 0 t=1 pay=2,3 check",
            "lib_order 1=9,10,11,1,12,13", vec![Told::Nth(4)]),
        (&[LOST_TO_LEGEND], "0H Lost to Legend; 1B Sol Ring; 0B Plains*2; libs Island*2".into(), "play 0 t=1 pay=2,3 check",
            "lib_order 1=6,7,1", vec![Told::End(Some(LibraryEnd::Bottom))]),
        // Fractal Summoning for no X: the 0/0 is gone before any view shows it.
        (&[record!("ce690421-db1d-4177-a2db-338f29aab623")], "0H Fractal Summoning; 0B Forest*2; libs Forest*4".into(),
            "cast 0; x 0; hyb G,G; pay 1,2; settle", "tok 0=0", vec![Told::Token(Some("Fractal Token".into()))]),
        // Gauntlet of Power's extra {G} goes to the opponent who tapped the Forest; no land's own mana is told.
        (&[record!("1182591d-8660-4a2e-8d77-2fc544b02b66"), record!("53f7c868-b03e-4fc2-8dcf-a75bbfa3272b")],
            "any; profile=mana-production; 0H Gauntlet of Power; 0H Dark Ritual; 0B Plains*5; 0B Swamp; 1B Forest; libs Forest*4".into(),
            "cast 0; pay 2..=6; choice; col G; settle; play 1 pay=7 prio; pass 4; to_main 1; mana 8; req", "mana 1=G:2", vec![
                Told::Mana(0, 0, Some("53f7c868-b03e-4fc2-8dcf-a75bbfa3272b".into()), vec![(Color::B, 3.into())], 'r'),
                Told::Mana(1, 0, Some("1182591d-8660-4a2e-8d77-2fc544b02b66".into()), vec![(Color::G, 1.into())], 'o')]),
    ];
    for (cards, board, script, state, want) in rows {
        let mut g = setup(cards, &board);
        let seats = g.capture_table_events(|g| exec(g, script));
        check(&g, state);
        assert_eq!(seats.map(told), [(); 4].map(|()| want.clone()), "{board}");
    }
}

/// CR 731.3a: only its owner knows the order a merged permanent's cards take
/// in the library.
#[test]
fn no_opponent_is_told_a_merged_permanents_library_order() {
    const HERON: &str = record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
    const TIME_EBB: &str = record!("30cc8f7b-3c28-40f5-8f8f-157e8212280b");
    const RIDER: &str = record!("1080c5b5-6651-4c6a-93e6-099fbe389e26");
    const MERGE: &str = "cast 0; add_cost mutate; t 2; pay 3..=6; choice; inst 0; settle_order";
    for (card, cards, more) in [
        (TIME_EBB, "0H Time Ebb; 0B Grizzly Bears", ""),
        (
            RIDER,
            "0H Murder; 0B Murderous Rider",
            "; order 0,1; choice",
        ),
    ] {
        let told = ["0,1", "1,0"].map(|order| {
            let board =
                format!("any; 0H Dreamtail Heron; {cards}; 0B Island*5; 0B Swamp*2; libs Forest*3");
            let mut g = setup(&[HERON, card], &board);
            exec(
                &mut g,
                &format!("{MERGE}; cast 1; t 2; pay 7..=9; choice{more}"),
            );
            g.capture_table_events(|g| exec(g, &format!("order {order}; settle")))
        });
        assert_eq!(told[0][1..], told[1][1..]);
    }
}

/// CR 401.4, 402.3, 701.20e: every seat is told of the act; only the owner who
/// chose an order gets it, and only the player who looks gets the cards. A card
/// found for a hand is named only by a search that showed it (CR 701.20a).
#[test]
fn an_order_and_a_look_reach_only_the_seat_that_may_know_them() {
    use VisibleTableEvent as E;
    let told = |cards: &[&str], board: &str, script: &str| {
        let mut g = setup(cards, board);
        g.capture_table_events(|g| exec(g, script)).map(|events| {
            let kept = |e: &E| matches!(e, E::LibraryPlaced { .. } | E::LookedAt { .. });
            let looked = |e: &E| matches!(e, E::Revealed { looked: true, .. });
            let events = events.into_iter().filter(|e| kept(e) || looked(e));
            events.collect::<Vec<_>>()
        })
    };
    let ids = |names: &[&str]| -> Vec<String> {
        let id = |name| oracle_id(FixtureCatalog::Witness.get(), name).to_owned();
        names.iter().map(|name| id(name)).collect()
    };
    // Goblin Ringleader shows four cards to all; its controller arranges them.
    let seats = told(
        &[record!("4100e486-0d27-436c-8429-76bc2c1a26ab")],
        "any; empty; 0H Goblin Ringleader; 0B Mountain*4; 0L Swamp; 0L Forest; 0L Island; 0L Plains",
        "play 0 pay=1..=4 prio; to_choice; orderc 8,5,7,6; settle",
    );
    let (owner, others) = seats.split_first().unwrap();
    let placed = |count, cards, ordered| {
        vec![E::LibraryPlaced {
            owner: PlayerId(0),
            end: LibraryEnd::Bottom,
            count,
            cards,
            ordered,
            actor: None,
        }]
    };
    let mut cards = ids(&["Plains", "Swamp", "Island", "Forest"]);
    assert_eq!(*owner, placed(4, cards.clone(), true));
    cards.sort();
    assert_eq!(others, [(); 3].map(|()| placed(4, cards.clone(), false)));
    let ebb = record!("30cc8f7b-3c28-40f5-8f8f-157e8212280b");
    // CR 701.22a: knowing the old top does not reveal the scry selection.
    let scry = record!("ac641490-ca14-48d7-8cc4-b69ce984befa");
    let board =
        "any; empty; 0H Preordain; 0H Time Ebb; 0B Island*4; 0B Grizzly Bears; 0L Forest; 0L Swamp";
    for (bottom, name) in [(6, "Grizzly Bears"), (7, "Forest")] {
        let script = format!("play 1 t=6 pay=2..=4; cast 0; pay 5; choice; pickc {bottom}; settle");
        let seats = told(&[scry, ebb], board, &script);
        assert_eq!(seats[0], placed(1, ids(&[name]), false));
        assert_eq!(seats[1..], [(); 3].map(|()| placed(1, vec![], false)));
    }
    // CR 401.4: Portent reorders the entire known pair, hiding only the order.
    let portent = record!("e744dbb6-2d56-462a-8d49-d79c73944048");
    for owner in [0, 1] {
        let board = format!(
            "any; empty; 0H Portent; 0H Time Ebb*2; 0B Island*7; {owner}B Grizzly Bears; {owner}B Colossal Dreadmaw"
        );
        let script = format!(
            "play 1 t=10 pay=3..=5; play 2 t=11 pay=6..=8; play 0 t=p{owner} pay=9 prio; choice; orderc 10,11; choice"
        );
        let seats = told(&[portent, ebb], &board, &script);
        let placed = |e: &E| matches!(e, E::LibraryPlaced { cards, ordered, .. } if cards.len() == 2 && *ordered == (owner == 0));
        assert!(seats[owner].iter().any(placed));
    }
    // Cards picked from a private look are revealed without the order they lay in.
    let revealed = [
        "Grizzly Bears; 0L Colossal Dreadmaw",
        "Colossal Dreadmaw; 0L Grizzly Bears",
    ];
    let revealed = revealed.map(|library| {
        let mut g = setup(
            &[record!("ea91be73-40f5-461a-bb39-d60216829a53")],
            &format!("any; empty; 0H Lead the Stampede; 0B Forest*3; 0L {library}"),
        );
        let script = "cast 0; pay 1..=3; choice; pickc 4,5; settle";
        let seats = g.capture_table_events(|g| exec(g, script));
        let shown = |e: &E| match e {
            E::Revealed {
                looked: false,
                cards,
                ..
            } => Some(cards.clone()),
            _ => None,
        };
        seats[1].iter().find_map(shown).expect("a reveal")
    });
    assert_eq!(revealed[0], revealed[1]);
    // Extortion's controller looks at a hand.
    let seats = told(
        &[record!("8841fdb9-0565-4ef5-814c-293c14242741")],
        "empty; 0H Extortion; 0B Swamp*5; 1H Forest",
        "cast 0; t p1; pay 1..=5; choice",
    );
    let (looker, others) = seats.split_first().unwrap();
    let from = Zone::Hand { owner: PlayerId(1) };
    assert!(matches!(&looker[..], [E::Revealed { cards, .. }] if *cards == ids(&["Forest"])));
    let act = E::LookedAt {
        viewer: PlayerId(0),
        player: PlayerId(1),
        from,
    };
    assert_eq!(others, [(); 3].map(|()| vec![act.clone()]));
    for (card, name, play, named) in [
        (
            record!("8b755881-a72d-4e21-a369-d2924eb4585a"),
            "Cultivate",
            "pickc 5,6; choice; pickc 6; settle",
            &["Island"][..],
        ),
        (
            record!("82004860-e589-4e38-8d61-8c0210e4ea39"),
            "Demonic Tutor",
            "pickc 5; settle",
            &[],
        ),
    ] {
        let board = format!(
            "any; empty; 0H {name}; 0B Forest*2; 0B Swamp*2; 0L Island; 0L Plains; 0L Swamp"
        );
        let mut g = setup(&[card], &board);
        let script = format!(
            "cast 0; pay {}; choice; {play}",
            if named.is_empty() { "3,4" } else { "1..=3" }
        );
        let seats = g.capture_table_events(|g| exec(g, &script));
        let others = seats.into_iter().skip(1);
        let to_hand = |e| match e {
            E::Moved {
                from: Zone::Library { .. },
                to: Zone::Hand { .. },
                oracle_id,
                ..
            } => Some(oracle_id.expect("a hidden card")),
            _ => None,
        };
        let told: Vec<_> = (others)
            .map(|events| events.into_iter().filter_map(to_hand).collect::<Vec<_>>())
            .collect();
        assert_eq!(told, [(); 3].map(|()| ids(named)), "{name}");
    }
}
