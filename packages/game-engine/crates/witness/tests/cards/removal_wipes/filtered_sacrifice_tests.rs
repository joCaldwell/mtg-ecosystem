//! CR 101.4, 603.10a, 701.21a and 903.9a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const TRIBUTE: &str = mtg_witness::record!("ba0fc2ca-7084-454a-9d4e-5cbca945a7ca");

fn compile(raw: &str) -> mtg_compiler::CompileResult {
    mtg_witness::compile(mtg_witness::CURRENT_MANIFEST, raw)
}

fn add(catalog: &mut Catalog, raw: &str) {
    let result = compile(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("complete sacrifice source must lower: {result:?}");
    };
    if catalog
        .definition_by_oracle_id(&definition.oracle_id)
        .is_none()
    {
        catalog.definitions.push(*definition);
    }
}

#[test]
fn filtered_sacrifice_apnap_suspends_before_any_move() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    add(&mut catalog, TRIBUTE);
    add(
        &mut catalog,
        mtg_witness::record!("f90fe86c-5cca-483b-93c2-6e856fa01c88"),
    );
    add(
        &mut catalog,
        mtg_witness::record!("037e7fc9-3aa6-484c-a2c8-43009e45f1d8"),
    );
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let prepared = Board::from_catalog(catalog, "filtered-sacrifice-apnap")
        .hand(0, "Tribute to the Wild")
        .battlefield_n(0, "Forest", 2)
        .battlefield(1, "Darksteel Myr")
        .battlefield(1, "Grizzly Bears")
        .permanent_or_hand("Sharuum the Hegemon", 2, 3, false)
        .commander(CardId(5))
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::new(prepared.clone());
    cast_and_pass(&mut game, &[1, 2], Color::G);
    let first = game.req();
    let first_object = game.obj(3);
    assert_eq!(first.player, PlayerId(1));
    assert!(matches!(&first.reason, Reason::ForcedSacrifice { previous } if previous.is_empty()));
    assert_eq!(first.objects_offered(), vec![first_object]);
    Driver::answer(&mut game, u64::MAX, first.pick_object(first_object));
    let second = game.req();
    let second_object = game.obj(5);
    assert_eq!(second.player, PlayerId(3));
    assert!(
        matches!(&second.reason, Reason::ForcedSacrifice { previous } if previous == &vec![(PlayerId(1), first_object)])
    );
    assert_eq!(second.objects_offered(), vec![second_object]);
    assert_eq!(game.current(first_object).unwrap().zone, Zone::Battlefield);
    let mut restored = Game::restore(prepared, &game.snapshot().unwrap()).unwrap();
    assert_eq!(restored.req(), second);
    Driver::answer(&mut restored, u64::MAX, second.pick_object(second_object));
    let command = restored.req();
    assert_eq!(command.player, PlayerId(2));
    assert!(matches!(command.reason, Reason::CommanderReturn { .. }));
    for (card, owner) in [(3, 1), (5, 2)] {
        let current = restored.obj(card);
        assert_eq!(
            restored.current(current).unwrap().zone,
            Zone::Graveyard {
                owner: PlayerId(owner)
            }
        );
    }
    Driver::answer(
        &mut restored,
        u64::MAX,
        command.select(Candidate::Flag {
            flag: Flag::CommandZone,
        }),
    );
    restored.req();
    assert!(matches!(
        restored.current(restored.obj(5)).unwrap().zone,
        Zone::Command { .. }
    ));
}

fn cast_and_pass(game: &mut Game, lands: &[u32], color: Color) {
    let mana_sources = lands.iter().map(|&land| (land, color)).collect::<Vec<_>>();
    cast_and_pass_with_mana(game, &mana_sources);
}

fn cast_and_pass_with_mana(game: &mut Game, mana_sources: &[(u32, Color)]) {
    let cast = game.req().cast(CardId(0));
    Driver::answer(game, u64::MAX, cast);
    pay_and_pass(game, mana_sources);
}

fn pay_and_pass(game: &mut Game, mana_sources: &[(u32, Color)]) {
    let mut mana = BTreeMap::<Color, Quantity>::new();
    for &(land, color) in mana_sources {
        mana.entry(color).or_default().add(&1.into());
        let object = game.obj(land);
        let activate = game.req().activate_mana(object);
        Driver::answer(game, u64::MAX, activate);
    }
    Driver::answer(
        game,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: false,
            },
        },
    );
    Driver::answer(
        game,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Spend { unrestricted: mana },
        },
    );
    for _ in 0..4 {
        Driver::answer(
            game,
            u64::MAX,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
}

#[test]
fn each_player_chooses_their_fixed_count_before_the_batch() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    add(
        &mut catalog,
        mtg_witness::record!("9167998d-5cac-47d7-99f2-f38122f7b8e7"),
    );
    add(
        &mut catalog,
        mtg_witness::record!("9ae669dd-7e60-4649-b96e-35da28be641a"),
    );
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board =
        Board::from_catalog(catalog, "apnap-fixed-sacrifice").hand(0, "Barter in Blood");
    board = board.battlefield_n(0, "Swamp", 4);
    for (name, player) in [
        ("Grizzly Bears", 0),
        ("Kalastria Highborn", 1),
        ("Vampire Nighthawk", 1),
        ("Grizzly Bears", 1),
        ("Grizzly Bears", 3),
        ("Korvold, Fae-Cursed King", 1),
    ] {
        board = board.battlefield(player, name);
    }
    let prepared = board.libraries("Forest", 4).prepare();
    let mut game = Game::new(prepared.clone());
    cast_and_pass(&mut game, &[1, 2, 3, 4], Color::B);
    let a = game.req();
    assert_eq!(a.player, PlayerId(0));
    assert_eq!(a.required_count(), 1);
    let first = game.obj(5);
    assert_eq!(a.objects_offered(), vec![first]);
    Driver::answer(&mut game, u64::MAX, a.pick_object(first));
    let b = game.req();
    assert_eq!(b.player, PlayerId(1));
    assert_eq!(b.required_count(), 2);
    let offers = [6, 7, 8, 10].map(|card| game.obj(card));
    assert_eq!(b.objects_offered(), offers);
    Driver::answer(&mut game, u64::MAX, b.pick_objects(offers[..2].to_vec()));
    let c = game.req();
    let last = game.obj(9);
    assert_eq!(c.player, PlayerId(3));
    assert_eq!(c.objects_offered(), vec![last]);
    let previous = [
        (PlayerId(0), first),
        (PlayerId(1), offers[0]),
        (PlayerId(1), offers[1]),
    ];
    assert!(
        matches!(&c.reason, Reason::ForcedSacrifice { previous: earlier } if earlier == &previous)
    );
    assert_recoverable((&game).into());
    let mut restored = Game::restore(prepared, &game.snapshot().unwrap()).unwrap();
    assert_eq!(restored.req(), c);
    for (_, object) in previous {
        assert_eq!(restored.current(object).unwrap().zone, Zone::Battlefield);
    }
    Driver::answer(&mut restored, u64::MAX, c.pick_object(last));
    // CR 603.10a: the Highborn sees both deaths, and Korvold sees both sacrifices.
    let triggers = restored.req();
    assert_eq!(
        (triggers.player, &triggers.reason),
        (PlayerId(1), &Reason::OrderTriggers)
    );
    assert_eq!(triggers.required_count(), 4);
    let mut witnessed = restored
        .state
        .rules
        .pending_triggers
        .iter()
        .map(|trigger| match &trigger.witness {
            TriggerEventWitness::ZoneChange {
                change: movement, ..
            } => (trigger.source.unwrap().card, movement.previous),
            TriggerEventWitness::Sacrificed { object, .. } => {
                (trigger.source.unwrap().card, object.object)
            }
            other => panic!("unexpected sacrifice-batch trigger {other:?}"),
        })
        .collect::<Vec<_>>();
    witnessed.sort();
    assert_eq!(
        witnessed,
        vec![
            (CardId(6), offers[0]),
            (CardId(6), offers[1]),
            (CardId(10), offers[0]),
            (CardId(10), offers[1]),
        ]
    );
    for (player, object) in previous.into_iter().chain([(PlayerId(3), last)]) {
        let current = restored.obj(object.card.0);
        assert_eq!(
            restored.current(current).unwrap().zone,
            Zone::Graveyard { owner: player }
        );
    }
    assert_eq!(restored.current(offers[2]).unwrap().zone, Zone::Battlefield);
}

/// CR 101.4, 701.21a: compare each opponent's own creatures, then move
/// the chosen creatures together after both opponents have chosen.
#[test]
fn crackling_doom_reads_each_opponents_greatest_power() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    add(
        &mut catalog,
        mtg_witness::record!("ee81f37b-2a81-46d7-8d2f-9091123846c4"),
    );
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let prepared = Board::from_catalog(catalog, "member-greatest-power")
        .hand(0, "Crackling Doom")
        .battlefield(0, "Mountain")
        .battlefield(0, "Plains")
        .battlefield(0, "Swamp")
        .battlefield(1, "Grizzly Bears")
        .battlefield(1, "Llanowar Elves")
        .battlefield(2, "Llanowar Elves")
        .battlefield(3, "Sol Ring")
        .libraries("Forest", 4)
        .prepare();
    let mut game = Game::new(prepared);
    cast_and_pass_with_mana(&mut game, &[(1, Color::R), (2, Color::W), (3, Color::B)]);
    let [bear, elf] = [4, 6].map(|id| game.obj(id));
    let first = Driver::request(&mut game, 1);
    assert_eq!(first.player, PlayerId(1));
    assert_eq!(first.objects_offered(), [bear]);
    Driver::answer(&mut game, 1, first.pick_object(bear));
    let second = Driver::request(&mut game, 1);
    assert_eq!(second.player, PlayerId(2));
    assert_eq!(second.objects_offered(), [elf]);
    assert_eq!(game.zone(bear), Some(Zone::Battlefield));
    assert_recoverable((&game).into());
    Driver::answer(&mut game, 1, second.pick_object(elf));
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    for (card, owner) in [(4, PlayerId(1)), (6, PlayerId(2))] {
        assert_eq!(game.zone(game.obj(card)), Some(Zone::Graveyard { owner }));
    }
    for card in [5, 7] {
        assert_eq!(game.zone(game.obj(card)), Some(Zone::Battlefield));
    }
}
