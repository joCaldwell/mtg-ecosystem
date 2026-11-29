//! CR 608.2c-d, 701.20a-b: a public reveal of the controller's library
//! prefix, an optional choice from among the revealed cards and the rest,
//! from exact frozen R5 source. Unlike a look (CR 701.20e), every seat sees
//! the revealed cards; the cards below the prefix stay hidden from everyone.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::Instruction;
use mtg_contracts::kir::{Node, Verb};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/phase1-r5/",
            $id,
            ".json"
        ))
    };
}

/// "Reveal the top five cards of your library. You may put a creature or
/// land card from among them into your hand. Put the rest into your
/// graveyard." (an instant)
const GRISLY_SALVAGE: &str = record!("a89ebf63-63c9-42cd-98b4-ec852cd9b0a8");
/// "When this creature enters, reveal the top four cards of your library.
/// You may put a land card from among them into your hand. Put the rest
/// into your graveyard."
const SATYR_WAYFINDER: &str = record!("ead4c01a-e2ae-49c9-95d9-651d81005907");
/// "Shuffle target permanent into its owner's library. ... reveals the top
/// card of their library. If it's a permanent card, they put it onto the
/// battlefield."
const CHAOS_WARP: &str = record!("07a0cba9-8768-4fd9-a3d5-b0f83b4bf8e8");
/// "Reveal the top card of your library. If it's a land card, put it onto
/// the battlefield. Otherwise, put that card into your hand."
const COILING_ORACLE: &str = record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f");
/// "Whenever you cast your first spell each turn, reveal the top card of
/// your library. If its mana value is less than that spell's, you may cast
/// it without paying its mana cost. If you don't cast the revealed card,
/// put it into your hand."
const RASHMI: &str = record!("01a79429-7d57-4a51-9815-a20905ed4707");

/// The revealed prefix size of the only kernel instruction that reveals one.
fn revealed_count(raw: &str) -> u32 {
    let mtg_compiler::CompileResult::Lowered { definition } =
        mtg_witness::compile(mtg_witness::R5_MANIFEST, raw)
    else {
        panic!("frozen reveal witness rejected");
    };
    let mut counts = vec![];
    for program in definition
        .spell_programs()
        .chain(definition.triggered.iter().map(|t| &t.program))
    {
        for Instruction::Kernel { node, .. } in &program.instructions {
            if let Node::RevealTop { count, .. } = node {
                counts.push(*count);
            }
        }
    }
    assert!(!crate::has_verb(&definition, |v| matches!(
        v,
        Verb::LookChooseHand { .. }
    )));
    let [count] = counts.as_slice() else {
        panic!("{} reveals {} prefixes", definition.name, counts.len());
    };
    *count
}

/// CR 701.20a-b: the revealed library cards `seat` knows, top first, with
/// their positions.
fn known_prefix(g: &Game, seat: u8) -> Vec<(u32, String)> {
    let mut known: Vec<_> = observation(g, seat)
        .view
        .known_library_positions
        .into_iter()
        .map(|p| {
            assert_eq!(p.library_owner, PlayerId(0));
            (p.position, p.oracle_id)
        })
        .collect();
    known.sort();
    known
}

/// CR 608.2d: the optional choice offers the matching revealed cards one at
/// a time, top first, until one is taken. At every offer both seats see
/// exactly the revealed prefix, only the controller decides, and the state
/// replays at every quantum and trace mode. Returns the number of offers.
fn public_choice(g: &mut Game, revealed: &[&str], take: Option<usize>) -> usize {
    let prefix: Vec<_> = (1..)
        .zip(revealed.iter().map(|name| identity(name)))
        .collect();
    let mut offers = 0;
    loop {
        let d = next_choice(g);
        if d.reason != Reason::OptionalEffect {
            panic!("{d:?}");
        }
        assert_eq!(d.player, PlayerId(0));
        checked(g);
        assert_recoverable((&*g).into());
        for seat in 0..2 {
            assert_eq!(
                known_prefix(g, seat),
                prefix,
                "seat {seat} sees exactly the revealed cards"
            );
            assert_eq!(observation(g, seat).decision.is_some(), seat == 0);
        }
        let accept = take == Some(offers);
        offers += 1;
        let flag = if accept { Flag::Accept } else { Flag::Decline };
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
        if accept || Driver::request(g, u64::MAX).reason == Reason::Priority {
            return offers;
        }
    }
}

/// CR 608.2c-d, 701.20a-b: Grisly Salvage reveals the top five cards to
/// every seat; its controller may take one creature or land card from among
/// them, and every other revealed card, the chosen one excepted, goes to the
/// graveyard. The sixth card stays hidden: worlds that differ only there
/// look the same to both seats.
#[test]
fn grisly_salvage_reveals_publicly_and_mills_the_rest() {
    assert_eq!(revealed_count(GRISLY_SALVAGE), 5);
    let mut waits = vec![];
    for (hidden, take) in [
        ("Lightning Bolt", true),
        ("Plains", true),
        ("Lightning Bolt", false),
    ] {
        let prepared = board(&[GRISLY_SALVAGE])
            .permanent_or_hand("Grisly Salvage", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .library_card("Grizzly Bears", 0)
            .library_card("Island", 0)
            .library_card("Lightning Bolt", 0)
            .library_card("Forest", 0)
            .library_card("Sol Ring", 0)
            .library_card(hidden, 0)
            .library_card("Forest", 1)
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let original = library(&g, 0);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2]);
        // Grizzly Bears, Island and Forest match; Lightning Bolt and Sol
        // Ring are revealed but not offered.
        let revealed = [
            "Grizzly Bears",
            "Island",
            "Lightning Bolt",
            "Forest",
            "Sol Ring",
        ];
        let offers = public_choice(&mut g, &revealed, take.then_some(0));
        assert_eq!(offers, if take { 1 } else { 3 });
        waits.push((observation(&g, 0), observation(&g, 1)));
        settle(&mut g);
        let in_zone = |zone: Zone| {
            original[..5]
                .iter()
                .filter(|c| g.zone(Driver::object(&g, c.0)) == Some(zone))
                .count()
        };
        assert_eq!(
            in_zone(Zone::Hand { owner: PlayerId(0) }),
            usize::from(take)
        );
        assert_eq!(
            in_zone(Zone::Graveyard { owner: PlayerId(0) }),
            5 - usize::from(take)
        );
        if take {
            assert_eq!(
                g.zone(Driver::object(&g, original[0].0)),
                Some(Zone::Hand { owner: PlayerId(0) })
            );
        }
        assert_eq!(library(&g, 0), original[5..]);
        assert_eq!(shuffles(&g, 0), 0);
    }
    assert!(waits[0] == waits[1], "the card below the prefix leaked");
}

/// CR 603.3, 701.20a: Satyr Wayfinder's enters trigger reveals four cards
/// publicly; only a land card can be taken, and a creature among them is
/// milled with the rest.
#[test]
fn satyr_wayfinder_trigger_takes_a_land_from_the_public_prefix() {
    assert_eq!(revealed_count(SATYR_WAYFINDER), 4);
    let prepared = board(&[SATYR_WAYFINDER])
        .permanent_or_hand("Satyr Wayfinder", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .library_card("Grizzly Bears", 0)
        .library_card("Island", 0)
        .library_card("Lightning Bolt", 0)
        .library_card("Plains", 0)
        .library_card("Swamp", 0)
        .library_card("Forest", 1)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let original = library(&g, 0);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    // Island is offered first and declined; Plains is taken.
    let revealed = ["Grizzly Bears", "Island", "Lightning Bolt", "Plains"];
    assert_eq!(public_choice(&mut g, &revealed, Some(1)), 2);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, original[3].0)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    for card in [original[0], original[1], original[2]] {
        assert_eq!(
            g.zone(Driver::object(&g, card.0)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
    }
    assert_eq!(library(&g, 0), original[4..]);
}

/// A reveal after an owner shuffle and a single revealed card tested by a
/// printed "otherwise" are outside the public prefix row; both cards reject
/// whole at the block account.
#[test]
fn other_revealed_prefixes_reject_at_the_account() {
    crate::account_rejects(CHAOS_WARP, "account:pronoun:not-direct");
    crate::account_rejects(COILING_ORACLE, "account:vocabulary:otherwise");
    crate::account_rejects(RASHMI, "account:vocabulary:effect=play-card");
}
