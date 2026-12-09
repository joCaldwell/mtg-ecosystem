//! CR 201.2b, 608.2c, 701.23a–b, h: one private search, a legal group,
//! and one simultaneous move and shuffle.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

macro_rules! records {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const KROSAN_VERGE: &str = records!("d9a10971-f32b-4978-952d-fed0a5bc9e36");
const LOTUSLIGHT_DANCERS: &str = records!("83c8f1ca-194e-4cb6-9d5f-029133c1edbc");

fn grouped_board(raw: &str, companions: &[&str]) -> Board {
    let mut catalog = catalog(companions);
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("grouped search did not lower: {result:?}");
    };
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "grouped-search")
        .step(TurnStep::PrecombatMain)
        .seed(SEED)
}

fn search(game: &mut Game, candidates: &[u32], selected: Option<u32>) {
    let request = loop {
        let request = Driver::request(game, u64::MAX);
        if request.reason != Reason::Priority {
            break request;
        }
        let pass = request
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        game.respond(request.player, request.id, pass).unwrap();
    };
    assert_eq!(
        (request.player, &request.reason),
        (PlayerId(0), &Reason::SearchLibrary)
    );
    assert_eq!(
        request
            .candidates
            .iter()
            .map(|candidate| {
                let Candidate::Object { object } = candidate else {
                    panic!("unexpected search candidate {candidate:?}");
                };
                *object
            })
            .collect::<std::collections::BTreeSet<_>>(),
        objects(game, candidates).into_iter().collect()
    );
    let Shape::Pick { slots, .. } = &request.shape else {
        panic!("{request:?}")
    };
    assert_eq!(
        (slots[0].min, slots[0].max),
        (0, u32::from(!candidates.is_empty()))
    );
    assert_recoverable_pending(game);
    private_to(game, 0, library(game, 0).len());
    let picks = selected
        .into_iter()
        .map(|id| {
            request
                .index(&Candidate::Object {
                    object: Driver::object(game, id),
                })
                .unwrap()
        })
        .collect();
    game.respond(
        request.player,
        request.id,
        Answer::Pick { picks: vec![picks] },
    )
    .unwrap();
    assert_recoverable_pending(game);
}

fn finish(game: &mut Game) {
    for _ in 0..16 {
        let request = Driver::request(game, u64::MAX);
        assert_eq!(request.reason, Reason::Priority, "{request:?}");
        if game.state.rules.stack.is_empty() {
            assert_recoverable((&*game).into());
            assert_eq!(shuffles(game, 0), 1);
            assert_eq!(shuffles(game, 1), 0);
            return;
        }
        let pass = request
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        game.respond(request.player, request.id, pass).unwrap();
    }
    panic!("search did not finish");
}

/// The kernel offers only cards that still fit an open slot (CR 701.23b).
/// A first Forest leaves only the Plains slot open for Krosan Verge's "a
/// Forest card and a Plains card", so the second Forest is not offered;
/// Yargle and Multani (black, red, green) fills one of Lotuslight Dancers'
/// "a black card, a green card, and a blue card", so after Grizzly Bears
/// takes green, Typhoid Rats (black) is not offered and Storm Crow is.
#[test]
fn grouped_search_fills_each_quality_slot_with_a_distinct_card() {
    let prepared = grouped_board(KROSAN_VERGE, &[])
        .permanent_or_hand("Krosan Verge", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .library_card("Forest", 0)
        .library_card("Forest", 0)
        .library_card("Plains", 0)
        .library_card("Mountain", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut game = Game::new(prepared);
    let verge = Driver::object(&game, 0);
    let request = Driver::request(&mut game, u64::MAX);
    let abilities: Vec<_> = request
        .candidates
        .iter()
        .filter_map(|candidate| match candidate {
            Candidate::Action {
                action: action @ Action::ActivateAbility { object, .. },
            } if *object == verge => Some(action.clone()),
            _ => None,
        })
        .collect();
    let [activate] = abilities.as_slice() else {
        panic!("{abilities:?}")
    };
    Driver::action(&mut game, activate.clone());
    Driver::pay(&mut game, &[1, 2]);
    search(&mut game, &[3, 4, 5], Some(3));
    // Two Forests never fill both slots.
    reject_forged_search_found(&game, &[3, 4]);
    search(&mut game, &[5], Some(5));
    finish(&mut game);
    for card in [3, 5] {
        let land = game.current(Driver::object(&game, card)).unwrap();
        assert_eq!((land.zone, land.tapped), (Zone::Battlefield, true));
    }
    assert_eq!(library(&game, 0).len(), 2);
    assert!(library(&game, 0).contains(&CardId(4)));

    let mut board =
        grouped_board(LOTUSLIGHT_DANCERS, &[]).permanent_or_hand("Lotuslight Dancers", 0, 0, true);
    for land in ["Swamp", "Forest", "Island", "Forest", "Forest"] {
        board = board.permanent_or_hand(land, 0, 0, false);
    }
    let prepared = board
        .library_card("Yargle and Multani", 0)
        .library_card("Grizzly Bears", 0)
        .library_card("Typhoid Rats", 0)
        .library_card("Storm Crow", 0)
        .library_card("Mountain", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut game = Game::new(prepared);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2, 3, 4, 5]);
    search(&mut game, &[6, 7, 8, 9], Some(6));
    search(&mut game, &[7, 8, 9], Some(7));
    search(&mut game, &[9], Some(9));
    finish(&mut game);
    for card in [6, 7, 9] {
        assert_eq!(
            game.zone(Driver::object(&game, card)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
    }
    let mut rest = library(&game, 0);
    rest.sort();
    assert_eq!(rest, [CardId(8), CardId(10)]);
}

const MYRIAD_LANDSCAPE: &str =
    include_str!("../../../../../tests/fixtures/cards/2549bc57-9ffb-4053-9f10-f2a5f792b845.json");
const R7: &str = mtg_witness::CURRENT_MANIFEST;

/// Myriad Landscape: "{2}, {T}, Sacrifice this land: Search your library for
/// up to two basic land cards that share a land type, put them onto the
/// battlefield tapped, then shuffle." After a first Forest only another
/// Forest extends the group (CR 205.3i, 701.23b); a forged Forest and Island
/// pair does not restore. An Island first leaves no second land to offer.
#[test]
fn myriad_landscape_finds_basic_lands_that_share_a_land_type() {
    let result = mtg_witness::compile(R7, MYRIAD_LANDSCAPE);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen Myriad Landscape witness failed: {result:?}");
    };
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    let mut catalog = catalog(&[]);
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    for first in [3, 4] {
        let prepared = Board::new(catalog.clone(), "grouped-search")
            .step(TurnStep::PrecombatMain)
            .seed(SEED)
            .permanent_or_hand("Myriad Landscape", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .library_card("Forest", 0)
            .library_card("Island", 0)
            .library_card("Forest", 0)
            .library_card("Grizzly Bears", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut game = Game::new(prepared);
        let landscape = Driver::object(&game, 0);
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: landscape,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pay(&mut game, &[1, 2]);
        assert_eq!(
            game.zone(Driver::object(&game, 0)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
        search(&mut game, &[3, 4, 5], Some(first));
        let found: &[u32] = if first == 3 {
            reject_forged_search_found(&game, &[3, 4]);
            search(&mut game, &[5], Some(5));
            &[3, 5]
        } else {
            search(&mut game, &[], None);
            &[4]
        };
        finish(&mut game);
        for id in found {
            let land = game.current(Driver::object(&game, *id)).unwrap();
            assert_eq!(
                (land.zone, land.tapped, land.controller),
                (Zone::Battlefield, true, PlayerId(0))
            );
        }
        assert_eq!(library(&game, 0).len(), 4 - found.len());
    }
}
