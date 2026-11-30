//! CR 400.7, 608.2c, 701.23a: a pronoun after an instruction that moved an
//! object names the cards a later search found, never the object the earlier
//! instruction sacrificed, returned or discarded; "them" names the found
//! group and not a single sacrificed land.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const R7: &str = include_str!(
    "../../../../../tests/fixtures/archive-manifest-r7-candidate-33f7fe92d707c0e03fa5106b6db110bcedfd3446cd7bcb4e3e26944bee90d453.json"
);

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/phase1-r7/33f7fe92d707c0e03fa5106b6db110bcedfd3446cd7bcb4e3e26944bee90d453/",
            $id,
            ".json"
        ))
    };
}

const ROILING_REGROWTH: &str = r7!("65d63518-3261-40b5-87b8-19c152b29ee3");
const PROCTORS_GAZE: &str = r7!("a7fe7621-9bb1-4d0d-8b50-c179c685d79d");
const BEHOLD_THE_BEYOND: &str = r7!("b2402ac0-8ab8-413c-bac4-9f4ba2163c58");
const BIRTHING_RITUAL: &str = r7!("37a5ab64-12e4-4aad-9a09-46a26fe9953b");
const NECROMANTIC_SELECTION: &str = r7!("b48a149c-aead-43b2-a99e-c964d6d28aa0");

const TRACE_MODES: [TraceMode; 4] = [
    TraceMode::Off,
    TraceMode::Compact,
    TraceMode::Stream,
    TraceMode::Detailed,
];

fn pinned_board(card: &str) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let result = mtg_witness::compile_pinned(card);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen pronoun witness failed: {result:?}");
    };
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "pronoun-antecedents")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed(SEED)
}

fn sorted(mut objects: Vec<ObjectId>) -> Vec<ObjectId> {
    objects.sort();
    objects
}

/// Roiling Regrowth: "Sacrifice a land. Search your library for up to two
/// basic land cards, put them onto the battlefield tapped, then shuffle."
/// "Them" is the found group (one or two lands), never the single land
/// sacrificed first.
#[test]
fn roiling_regrowth_puts_the_found_lands_not_the_sacrificed_one_onto_the_battlefield() {
    for (mode, quantum, both) in TRACE_MODES
        .into_iter()
        .flat_map(|mode| [1, u64::MAX].map(|quantum| (mode, quantum)))
        .flat_map(|(mode, quantum)| [true, false].map(|both| (mode, quantum, both)))
    {
        let prepared = pinned_board(ROILING_REGROWTH)
            .permanent_or_hand("Roiling Regrowth", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .library_card("Island", 0)
            .library_card("Grizzly Bears", 0)
            .library_card("Plains", 0)
            .library_card("Forest", 1)
            .prepare();
        let mut g = Game::with_trace(prepared, mode);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        let d = pending(&mut g, quantum);
        assert_eq!((d.player, &d.reason), (PlayerId(0), &Reason::Sacrifice));
        assert_eq!(sorted(offered(&d)), objects(&g, &[1, 2, 3, 4]));
        assert_recoverable((&g).into());
        let chosen = objects(&g, &[4]);
        pick(&mut g, &d, &chosen);
        assert_recoverable((&g).into());
        let d = pending(&mut g, quantum);
        assert_eq!((d.player, &d.reason), (PlayerId(0), &Reason::SearchLibrary));
        assert_eq!(sorted(offered(&d)), objects(&g, &[5, 7]));
        private_to(&mut g, 0, 3);
        let found: &[u32] = if both { &[5, 7] } else { &[7] };
        let chosen = objects(&g, found);
        pick(&mut g, &d, &chosen);
        assert_recoverable((&g).into());
        settle(&mut g);
        assert_eq!(
            g.zone(Driver::object(&g, 4)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
        for &card in found {
            let land = g.current(Driver::object(&g, card)).unwrap();
            assert_eq!(
                (land.zone, land.tapped, land.controller),
                (Zone::Battlefield, true, PlayerId(0))
            );
        }
        let mut remaining = library(&g, 0);
        remaining.sort();
        let expected: Vec<_> = [5, 6, 7]
            .into_iter()
            .filter(|id| !found.contains(id))
            .map(CardId)
            .collect();
        assert_eq!(remaining, expected);
        assert_eq!((shuffles(&g, 0), shuffles(&g, 1)), (1, 0));
    }
}

/// Proctor's Gaze: "Return up to one target nonland permanent to its
/// owner's hand. Search your library for a basic land card, put it onto
/// the battlefield tapped, then shuffle." "It" is the found land; the
/// returned permanent stays in its owner's hand.
#[test]
fn proctors_gaze_puts_the_found_land_not_the_returned_permanent_onto_the_battlefield() {
    for (mode, quantum) in TRACE_MODES
        .into_iter()
        .flat_map(|mode| [1, u64::MAX].map(|quantum| (mode, quantum)))
    {
        let prepared = pinned_board(PROCTORS_GAZE)
            .permanent_or_hand("Proctor's Gaze", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .library_card("Island", 0)
            .library_card("Grizzly Bears", 0)
            .library_card("Forest", 1)
            .prepare();
        let mut g = Game::with_trace(prepared, mode);
        let bears = Driver::object(&g, 5);
        Driver::cast(&mut g, CardId(0));
        Driver::pick_object(&mut g, bears);
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        let d = pending(&mut g, quantum);
        assert_eq!((d.player, &d.reason), (PlayerId(0), &Reason::SearchLibrary));
        assert_eq!(offered(&d), objects(&g, &[6]));
        assert_eq!(
            g.zone(Driver::object(&g, 5)),
            Some(Zone::Hand { owner: PlayerId(1) })
        );
        private_to(&mut g, 0, 2);
        assert_recoverable((&g).into());
        let chosen = objects(&g, &[6]);
        pick(&mut g, &d, &chosen);
        assert_recoverable((&g).into());
        settle(&mut g);
        let island = g.current(Driver::object(&g, 6)).unwrap();
        assert_eq!(
            (island.zone, island.tapped, island.controller),
            (Zone::Battlefield, true, PlayerId(0))
        );
        assert_eq!(
            g.zone(Driver::object(&g, 5)),
            Some(Zone::Hand { owner: PlayerId(1) })
        );
        assert_eq!(library(&g, 0), [CardId(7)]);
        assert_eq!((shuffles(&g, 0), shuffles(&g, 1)), (1, 0));
    }
}

/// Behold the Beyond: "Discard your hand. Search your library for three
/// cards, put them into your hand, then shuffle." The discarded hand and
/// the found cards meet in one instruction sequence: the found cards go to
/// the hand the first instruction emptied, and the discarded cards stay in
/// the graveyard.
#[test]
fn behold_the_beyond_puts_the_found_cards_into_the_hand_it_discarded() {
    for (mode, quantum) in TRACE_MODES
        .into_iter()
        .flat_map(|mode| [1, u64::MAX].map(|quantum| (mode, quantum)))
    {
        let mut board =
            pinned_board(BEHOLD_THE_BEYOND).permanent_or_hand("Behold the Beyond", 0, 0, true);
        for _ in 0..7 {
            board = board.permanent_or_hand("Swamp", 0, 0, false);
        }
        let prepared = board
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, true)
            .library_card("Forest", 0)
            .library_card("Grizzly Bears", 0)
            .library_card("Plains", 0)
            .library_card("Swamp", 0)
            .library_card("Forest", 1)
            .prepare();
        let mut g = Game::with_trace(prepared, mode);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6, 7]);
        let d = pending(&mut g, quantum);
        assert_eq!((d.player, &d.reason), (PlayerId(0), &Reason::SearchLibrary));
        assert_eq!(sorted(offered(&d)), objects(&g, &[10, 11, 12, 13]));
        for card in [8, 9] {
            assert_eq!(
                g.zone(Driver::object(&g, card)),
                Some(Zone::Graveyard { owner: PlayerId(0) })
            );
        }
        private_to(&mut g, 0, 4);
        assert_recoverable((&g).into());
        let chosen = objects(&g, &[10, 11, 12]);
        pick(&mut g, &d, &chosen);
        assert_recoverable((&g).into());
        settle(&mut g);
        for card in [10, 11, 12] {
            assert_eq!(
                g.zone(Driver::object(&g, card)),
                Some(Zone::Hand { owner: PlayerId(0) })
            );
        }
        for card in [8, 9] {
            assert_eq!(
                g.zone(Driver::object(&g, card)),
                Some(Zone::Graveyard { owner: PlayerId(0) })
            );
        }
        assert_eq!(library(&g, 0), [CardId(13)]);
        assert_eq!((shuffles(&g, 0), shuffles(&g, 1)), (1, 0));
    }
}

/// Neighbours. Birthing Ritual's "those cards" names cards looked at before
/// its sacrifice, which that move could have named, so the account still
/// declines. Necromantic Selection's "It" agrees in number only with the
/// creature card returned this way, not "all creatures"; the account admits
/// that antecedent and the lowerer rejects the characteristic change on a
/// moved permanent.
#[test]
fn antecedents_a_move_may_have_named_or_a_lowering_lacks_still_reject() {
    crate::account_rejects_in(R7, BIRTHING_RITUAL, "account:pronoun:after-move");
    crate::rejects_at(
        R7,
        NECROMANTIC_SELECTION,
        "resolution",
        "ref:step-result:objects:spell",
    );
}
