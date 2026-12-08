//! CR 202.3e, 601.2i, 700.6, 702.37c, 708.5: match a committed cast
//! using its stack appearance and announced mana value. CR 603.2c, 707.10:
//! a copy of a spell is matched once per copy, and never as a cast.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::{canonical, digest, strict_read};
use mtg_core::{HistoryId, Snapshot};

const PROWLER: &str = record!("d9c0e089-92ca-4fbd-9ddd-1802ac3553c9");
const SNAPPER: &str = record!("f826ac35-7dde-414c-94ec-0bdfe04327b4");
const GADWICK: &str = record!("c7530ecd-e22f-41e7-a76b-de32809901c8");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const LEGENDARY_ARTIFACT: &str = record!("2ffb38ec-5852-4e91-85a5-cfccd1f23556");

const DISCIPLE: &str = record!("0f052d9f-5a40-4eb9-9d8a-e01dec1db191");
const JHOIRA: &str = record!("c803b788-4213-4fab-b841-7e5bbf66088e");
const FIREBOLT: &str = record!("7aa31280-12c3-479d-a6dd-f1c669043083");
const WASTES: &str = record!("05d24b0c-904a-46b6-b42a-96a4d91a0dd4");
const CHATTERSTORM: &str = record!("7e6c7b57-bd6a-4ac8-bcab-c3a879f479c2");
const PYROMANCER: &str = record!("5fac139a-07d3-4e6c-98e3-d98b199f7a6f");
const VEGA: &str = record!("95e66851-7aff-4559-91b4-6b8a95c6e1f8");
const SECRETS: &str = record!("b9720c63-5aa7-4fb8-8d71-8f55d8b1337b");
const ASH_ZEALOT: &str = record!("ab9f03b4-eb67-4709-904d-abf4d491f0ee");
const FLARING_PAIN: &str = record!("cad19ad2-3ea9-43f5-bb5a-b0793402fab0");
const MAGECRAFT: [&str; 5] = [
    record!("8305d576-21d8-4ce7-8eda-a7cd9793aca5"),
    record!("696f554d-0485-48a5-9273-3f6fb7d16a5d"),
    record!("a145ff8c-5812-4bcb-bd16-9839dc25121d"),
    record!("e3d2df4d-8c79-4391-bc4e-69325958a5be"),
    record!("6b071146-2f83-4fda-a55a-46fcb74e6f28"),
];
const OPUS: [&str; 8] = [
    record!("2e80d632-cf84-4562-8c93-5850cceb5bec"),
    record!("31f3d37f-e613-427f-b34c-cc87611ea078"),
    record!("416c70ab-f136-43e0-b5d5-9af8d4211c01"),
    record!("43b5794a-4ed6-471d-bc45-22fac486895d"),
    record!("47ee6837-2e2f-4344-ab9f-6b8887874f77"),
    record!("6a6b19db-cdeb-4922-8642-5d872f90e7a1"),
    record!("d32c9439-4c97-412b-83cc-6d9acb48be3c"),
    record!("f1812d69-c016-4bc3-b899-ed47f5e893e5"),
];

fn stacked_triggers(game: &Game) -> usize {
    game.state
        .rules
        .stack
        .iter()
        .filter(|entry| matches!(entry.kind, StackKind::Triggered { .. }))
        .count()
}

#[test]
fn cast_predicates_use_announced_x_and_survive_countering_the_spell() {
    for x in [0, 1, 2] {
        let mut setup = board(
            &[PROWLER, SNAPPER, GADWICK, COUNTERSPELL],
            TurnStep::PrecombatMain,
        )
        .permanent_or_hand("Stormkeld Prowler", 0, 0, false)
        .permanent_or_hand("Thunderous Snapper", 0, 0, false)
        .permanent_or_hand("Gadwick, the Wizened", 0, 0, true)
        .permanent_or_hand("Counterspell", 1, 1, true);
        for player in [0, 0, 0, 0, 0, 1, 1] {
            setup = setup.permanent_or_hand("Island", player, player, false);
        }
        let mut game = Game::new(prepare(setup));
        Driver::cast(&mut game, CardId(2));
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::AnnounceX);
        Driver::answer(
            &mut game,
            1,
            Answer::Number {
                value: i64::from(x).into(),
            },
        );
        Driver::pay(&mut game, &(4..7 + x).collect::<Vec<_>>());

        let decision = Driver::request(&mut game, 1);
        if x < 2 {
            assert_eq!(decision.reason, Reason::Priority);
            assert_eq!(stacked_triggers(&game), 0);
            assert_recoverable((&game).into());
            continue;
        }

        assert_eq!(decision.reason, Reason::OrderTriggers);
        assert_eq!(decision.candidates.len(), 2);
        assert_recoverable((&game).into());
        Driver::answer(&mut game, 1, Answer::Order { order: vec![0, 1] });
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        assert_eq!(stacked_triggers(&game), 2);
        assert_recoverable((&game).into());

        let spell = game.state.rules.stack[0].id;
        Driver::pass(&mut game);
        Driver::cast(&mut game, CardId(3));
        let decision = Driver::request(&mut game, 1);
        let answer = decision
            .pick_one(&Candidate::Stack { stack: spell })
            .unwrap();
        game.respond(decision.player, decision.id, answer).unwrap();
        Driver::pay(&mut game, &[9, 10]);
        drive(&mut game, &[], |game| {
            game.zone(Driver::object(game, 2)) == Some(Zone::Graveyard { owner: PlayerId(0) })
        });
        assert_eq!(stacked_triggers(&game), 2);
        assert_recoverable((&game).into());

        let mut forged: Snapshot = strict_read(&game.snapshot().unwrap()).unwrap();
        let row = forged
            .state
            .rules
            .history
            .records
            .iter_mut()
            .find(|row| row.id == HistoryId::Cast(spell))
            .unwrap();
        let HistoryFact::Cast { cast } = &mut row.fact else {
            panic!("cast receipt");
        };
        assert_eq!(cast.mana_value, 5.into());
        cast.mana_value = 4.into();
        forged.state_sha256 = digest(&forged.state).unwrap();
        let error = Game::restore(game.prepared.as_ref().clone(), &canonical(&forged).unwrap())
            .err()
            .expect("restored trigger from a cast below its threshold");
        assert!(
            error.contains("snapshot trigger event witness invariant"),
            "{error}"
        );

        settle(&mut game);
        assert_eq!(hand(&game, 0), 1);
        let prowler = game.characteristics(Driver::object(&game, 0)).unwrap();
        assert_eq!(prowler.power, Some(4.into()));
    }
}

#[test]
fn cast_predicates_handle_the_historic_union_once_per_ability() {
    for (card, lands, expected) in [
        ("Grizzly Bears", &[3, 4][..], 0),
        ("Sol Ring", &[5][..], 2),
        ("Tarrian's Soulcleaver", &[5][..], 2),
        ("The Birth of Meletis", &[5, 6][..], 2),
    ] {
        let mut game = Game::new(prepare(
            board(
                &[DISCIPLE, JHOIRA, LEGENDARY_ARTIFACT],
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Serra Disciple", 0, 0, false)
            .permanent_or_hand("Jhoira, Weatherlight Captain", 0, 0, false)
            .permanent_or_hand(card, 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false),
        ));
        Driver::cast(&mut game, CardId(2));
        Driver::pay(&mut game, lands);
        let choice = Driver::request(&mut game, 1);
        if expected == 0 {
            assert_eq!(choice.reason, Reason::Priority);
            assert_eq!(stacked_triggers(&game), 0);
        } else {
            assert_eq!(choice.reason, Reason::OrderTriggers);
            assert_eq!(choice.candidates.len(), expected);
        }
        assert_recoverable((&game).into());
    }
}

/// Answer each decision until seat 0 has priority (with an empty stack
/// when `empty`): pass priority, aim every target at seat 1, discard the
/// first allowed card, keep the offered trigger order.
fn answer_until(g: &mut Game, empty: bool) {
    answer_while(g, |g, d| {
        d.reason == Reason::Priority
            && d.player == PlayerId(0)
            && (!empty || g.state.rules.stack.is_empty())
    });
}

/// Answer every decision until `done` holds for the next one.
fn answer_while(g: &mut Game, done: impl Fn(&Game, &Decision<Rules>) -> bool) {
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        if done(g, &d) {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Targets { .. } => d.entity_targets(vec![TargetEntity::Player {
                player: PlayerId(1),
            }]),
            Reason::ResolveDiscard => {
                let object = d.allowed_objects()[0];
                d.pick_one(&Candidate::Object { object }).unwrap()
            }
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("seat 0 never regained priority");
}

/// The Opus cast triggers read the total mana spent on their event spell
/// at resolution (CR 601.2h, 608.2c, 608.2h). Firebolt ({R}; flashback
/// {4}{R}, CR 702.34a) is cast from hand for one mana, then by flashback paid with red
/// and colorless mana, a second receipt for the same card; the flashback
/// spell is countered while the trigger waits and its receipt still reads
/// five. Each row reads its card's result after the hand cast and after the
/// flashback cast.
#[test]
fn opus_triggers_read_the_mana_spent_on_their_spell() {
    type Read = fn(&Game, ObjectId) -> Vec<u32>;
    fn power(g: &Game, o: ObjectId) -> u32 {
        g.characteristics(o)
            .unwrap()
            .power
            .unwrap()
            .to_u32()
            .unwrap()
    }
    let rows: [(&str, Read, [Vec<u32>; 3]); 8] = [
        (
            "Tackle Artist",
            |g, o| vec![power(g, o)],
            [vec![4], vec![5], vec![7]],
        ),
        (
            "Muse Seeker",
            |g, _| vec![hand(g, 0) as u32],
            [vec![1], vec![0], vec![1]],
        ),
        (
            "Deluge Virtuoso",
            |g, o| vec![power(g, o)],
            [vec![2], vec![3], vec![5]],
        ),
        (
            "Thunderdrum Soloist",
            |g, _| vec![life(g, 2).to_u32().unwrap()],
            [vec![40], vec![39], vec![36]],
        ),
        (
            "Colorstorm Stallion",
            |g, o| {
                let creatures = g.state.rules.objects.values().filter(|x| {
                    x.zone == Zone::Battlefield && g.characteristics(x.id).unwrap().power.is_some()
                });
                vec![power(g, o), creatures.count() as u32]
            },
            [vec![3, 1], vec![4, 1], vec![5, 2]],
        ),
        (
            "Spectacular Skywhale",
            |g, o| vec![power(g, o)],
            [vec![1], vec![4], vec![7]],
        ),
        (
            "Exhibition Tidecaller",
            |g, _| vec![g.state.rules.libraries[&PlayerId(1)].len() as u32],
            [vec![20], vec![17], vec![7]],
        ),
        (
            "Expressive Firedancer",
            |g, o| {
                let seen = g
                    .visible_object(PlayerId(0), g.current(o).unwrap())
                    .unwrap()
                    .unwrap();
                vec![
                    power(g, o),
                    u32::from(seen.keywords.contains(&KeywordAbility::DoubleStrike)),
                ]
            },
            [vec![2, 0], vec![3, 0], vec![4, 1]],
        ),
    ];
    for (card, read, [before, from_hand, flashback]) in rows {
        let mut cards = OPUS.to_vec();
        cards.extend([FIREBOLT, COUNTERSPELL]);
        let mut definitions = compiled(&cards, true);
        definitions.extend(compiled(&[WASTES], false));
        let mut setup = board_with(definitions, TurnStep::PrecombatMain)
            .permanent_or_hand(card, 0, 0, false)
            .permanent_or_hand("Firebolt", 0, 0, true)
            .permanent_or_hand("Counterspell", 1, 1, true);
        for land in [
            "Mountain", "Mountain", "Mountain", "Mountain", "Wastes", "Wastes",
        ] {
            setup = setup.permanent_or_hand(land, 0, 0, false);
        }
        for _ in 0..2 {
            setup = setup.permanent_or_hand("Island", 1, 1, false);
        }
        let mut g = Game::new(setup.libraries("Island", 20).prepare());
        let source = Driver::object(&g, 0);
        assert_eq!(read(&g, source), before, "{card}");

        Driver::cast(&mut g, CardId(1));
        let d = Driver::request(&mut g, u64::MAX);
        let seat = TargetEntity::Player {
            player: PlayerId(1),
        };
        g.respond(d.player, d.id, d.entity_targets(vec![seat]))
            .unwrap();
        Driver::pay(&mut g, &[3]);
        answer_until(&mut g, true);
        assert_eq!(read(&g, source), from_hand, "{card} from hand");

        Driver::cast(&mut g, CardId(1));
        let d = Driver::request(&mut g, u64::MAX);
        let seat = TargetEntity::Player {
            player: PlayerId(1),
        };
        g.respond(d.player, d.id, d.entity_targets(vec![seat]))
            .unwrap();
        Driver::pay(&mut g, &[4, 5, 6, 7, 8]);
        answer_until(&mut g, false);
        let spell = g.state.rules.stack[0].id;
        assert_eq!(stacked_triggers(&g), 1);
        Driver::pass(&mut g);
        Driver::cast(&mut g, CardId(2));
        let d = Driver::request(&mut g, u64::MAX);
        let answer = d.pick_one(&Candidate::Stack { stack: spell }).unwrap();
        g.respond(d.player, d.id, answer).unwrap();
        Driver::pay(&mut g, &[9, 10]);
        answer_until(&mut g, true);
        assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile), "{card}");
        assert_eq!(read(&g, source), flashback, "{card} by flashback");
        checked(&g);
    }
}

/// "Whenever you cast or copy an instant or sorcery spell" triggers once
/// per cast and once per copy (CR 603.2c, 707.10), above the copies; a cast
/// trigger sees no copy. The first player casts two Lightning Bolts, then
/// Chatterstorm, whose storm puts two copies onto the stack in one effect
/// (CR 702.40a). Mage Hunter's opponent is the caster and copier ("they").
/// Young Pyromancer makes an Elemental per cast. Each row reads its effect after one, two and all three casts.
#[test]
fn cast_or_copy_triggers_once_per_copy() {
    type Read = fn(&Game) -> Vec<u32>;
    fn tokens(g: &Game, name: &str) -> Vec<ObjectId> {
        let rules = &g.state.rules;
        rules
            .objects
            .values()
            .filter(|o| {
                o.zone == Zone::Battlefield
                    && rules
                        .tokens
                        .get(&o.id.card)
                        .is_some_and(|t| t.definition.name.starts_with(name))
            })
            .map(|o| o.id)
            .collect()
    }
    let rows: [(&str, u8, Read, [Vec<u32>; 3]); 5] = [
        (
            "Archmage Emeritus",
            0,
            |g| vec![hand(g, 0) as u32],
            [vec![3], vec![3], vec![5]],
        ),
        (
            "Witherbloom Apprentice",
            0,
            |g| vec![life(g, 0).to_u32().unwrap()],
            [vec![41], vec![42], vec![45]],
        ),
        (
            "Storm-Kiln Artist",
            0,
            |g| vec![tokens(g, "Treasure").len() as u32],
            [vec![1], vec![2], vec![5]],
        ),
        (
            "Mage Hunter",
            1,
            |g| vec![life(g, 0).to_u32().unwrap()],
            [vec![39], vec![38], vec![35]],
        ),
        (
            // CR 202.3e, 707.10: each copy of Chatterstorm has mana value 2.
            "Deekah, Fractal Theorist",
            0,
            |g| {
                let fractals = tokens(g, "Fractal");
                let power = fractals.iter().map(|&o| {
                    let power = g.characteristics(o).unwrap().power.unwrap();
                    power.to_u32().unwrap()
                });
                vec![fractals.len() as u32, power.sum()]
            },
            [vec![1, 1], vec![2, 2], vec![5, 8]],
        ),
    ];
    for (card, seat, read, [one, two, three]) in rows {
        let mut cards = MAGECRAFT.to_vec();
        cards.extend([CHATTERSTORM, PYROMANCER]);
        let mut setup = board(&cards, TurnStep::PrecombatMain)
            .permanent_or_hand(card, seat, seat, false)
            .permanent_or_hand("Young Pyromancer", 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Chatterstorm", 0, 0, true);
        for land in ["Mountain", "Mountain", "Forest", "Forest"] {
            setup = setup.permanent_or_hand(land, 0, 0, false);
        }
        let mut g = Game::new(setup.libraries("Island", 8).prepare());
        let elementals = |g: &Game| tokens(g, "Elemental").len();
        for (bolt, land, after) in [(2, 5, &one), (3, 6, &two)] {
            Driver::cast(&mut g, CardId(bolt));
            let d = Driver::request(&mut g, u64::MAX);
            let seat = TargetEntity::Player {
                player: PlayerId(1),
            };
            g.respond(d.player, d.id, d.entity_targets(vec![seat]))
                .unwrap();
            Driver::pay(&mut g, &[land]);
            answer_until(&mut g, true);
            assert_eq!(read(&g), *after, "{card} after Bolt {bolt}");
        }
        assert_eq!(elementals(&g), 2, "{card}");

        Driver::cast(&mut g, CardId(4));
        Driver::pay(&mut g, &[7, 8]);
        // CR 603.3b: the copy triggers wait until a player would receive
        // priority, so they go on the stack above both copies.
        answer_while(&mut g, |g, d| {
            d.reason == Reason::Priority
                && g.state
                    .rules
                    .stack
                    .iter()
                    .any(|e| e.kind.is_spell() && e.paid.is_none())
        });
        let stack = &g.state.rules.stack;
        let copies = stack
            .iter()
            .filter(|e| e.kind.is_spell() && e.paid.is_none());
        assert_eq!(copies.count(), 2, "{card}");
        let above = stack.iter().rev().take_while(|e| !e.kind.is_spell());
        assert_eq!(above.count(), 2, "{card}");
        checked(&g);
        answer_until(&mut g, true);
        assert_eq!(read(&g), three, "{card} after Chatterstorm");
        assert_eq!(elementals(&g), 3, "{card}");
        checked(&g);
    }
}

/// A cast trigger reads the zone its spell was cast from (CR 601.2a), "your"
/// zones read for the trigger's controller. Seat 0 casts Lightning Bolt
/// from hand, its commander Isamaru from the command zone and Flaring Pain
/// by flashback ({R}, CR 702.34a) from its graveyard; then seat 1 casts its
/// own Flaring Pain from its graveyard. Each row reads seat 0's hand and
/// both seats' life after each cast resolves. Untested here: a player
/// casting from another player's graveyard, which no lowered card allows.
#[test]
fn cast_triggers_read_the_zone_the_spell_was_cast_from() {
    let rows: [(&str, [[u32; 3]; 4]); 3] = [
        // "From anywhere other than your hand."
        (
            "Vega, the Watcher",
            [[0, 40, 37], [1, 40, 37], [2, 40, 37], [2, 40, 37]],
        ),
        // "You cast a spell from your graveyard."
        (
            "Secrets of the Dead",
            [[0, 40, 37], [0, 40, 37], [1, 40, 37], [1, 40, 37]],
        ),
        // "A player casts a spell from a graveyard … to that player."
        (
            "Ash Zealot",
            [[0, 40, 37], [0, 40, 37], [0, 37, 37], [0, 37, 34]],
        ),
    ];
    for (card, [bolt, commander, own, theirs]) in rows {
        let mut definitions = compiled(&[VEGA, SECRETS, ASH_ZEALOT], true);
        definitions.extend(compiled(&[FLARING_PAIN], false));
        let setup = board_with(definitions, TurnStep::PrecombatMain)
            .permanent_or_hand(card, 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .card(
                "Isamaru, Hound of Konda",
                0,
                0,
                Zone::Command { owner: PlayerId(0) },
            )
            .commander(CardId(2))
            .card("Flaring Pain", 0, 0, Zone::Graveyard { owner: PlayerId(0) })
            .card("Flaring Pain", 1, 1, Zone::Graveyard { owner: PlayerId(1) });
        let setup = ["Mountain", "Plains", "Mountain"]
            .into_iter()
            .fold(setup, |s, land| s.permanent_or_hand(land, 0, 0, false))
            .permanent_or_hand("Mountain", 1, 1, false);
        let mut g = Game::new(setup.libraries("Island", 6).prepare());
        let read = |g: &Game| {
            [
                hand(g, 0) as u32,
                life(g, 0).to_u32().unwrap(),
                life(g, 1).to_u32().unwrap(),
            ]
        };
        Driver::cast(&mut g, CardId(1));
        let d = Driver::request(&mut g, u64::MAX);
        let seat = TargetEntity::Player {
            player: PlayerId(1),
        };
        g.respond(d.player, d.id, d.entity_targets(vec![seat]))
            .unwrap();
        Driver::pay(&mut g, &[5]);
        answer_until(&mut g, true);
        assert_eq!(read(&g), bolt, "{card} after a cast from hand");
        for (spell, land, after, what) in [
            (2, 6, commander, "from the command zone"),
            (3, 7, own, "from your graveyard"),
        ] {
            Driver::cast(&mut g, CardId(spell));
            Driver::pay(&mut g, &[land]);
            answer_until(&mut g, true);
            assert_eq!(read(&g), after, "{card} after a cast {what}");
        }
        checked(&g);
        Driver::pass(&mut g);
        Driver::cast(&mut g, CardId(4));
        Driver::pay(&mut g, &[8]);
        answer_until(&mut g, true);
        assert_eq!(
            read(&g),
            theirs,
            "{card} after seat 1 casts from its graveyard"
        );
        checked(&g);
    }
}
