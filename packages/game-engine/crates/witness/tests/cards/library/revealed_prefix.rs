//! CR 608.2c-d, 701.20a-b: a public reveal of the controller's library
//! prefix, an optional choice from among the revealed cards and the rest,
//! from exact current-cut source. Unlike a look (CR 701.20e), every seat sees
//! the revealed cards; the cards below the prefix stay hidden from everyone.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::Instruction;
use mtg_contracts::kir::{InspectSource, InspectVisibility, Node};

/// "Reveal the top five cards of your library. You may put a creature or
/// land card from among them into your hand. Put the rest into your
/// graveyard." (an instant)
const GRISLY_SALVAGE: &str = record!("a89ebf63-63c9-42cd-98b4-ec852cd9b0a8");
/// "Reveal the top card of your library. If it's a land card, put it onto
/// the battlefield. Otherwise, put that card into your hand."
const COILING_ORACLE: &str = record!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f");

/// The revealed prefix size of the only kernel instruction that reveals one.
fn revealed_count(raw: &str) -> u32 {
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw)
    else {
        panic!("frozen reveal witness rejected");
    };
    let mut counts = vec![];
    for program in definition
        .spell_programs()
        .chain(definition.triggered.iter().map(|t| &t.program))
    {
        for Instruction::Kernel { node, .. } in &program.instructions {
            if let Node::Inspect {
                source: InspectSource::LibraryTop { count, .. },
                visibility: InspectVisibility::Public,
                ..
            } = node
            {
                counts.push(*count);
            }
        }
    }
    let [count] = counts.as_slice() else {
        panic!("{} reveals {} prefixes", definition.name, counts.len());
    };
    *count
}

/// CR 701.20a-b: the revealed library cards `seat` knows, top first, with
/// their positions.
fn known_prefix(g: &Game, seat: u8) -> Vec<(u32, String)> {
    let mut known: Vec<_> = g
        .observe_seat(seat)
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
        let d = g.next_choice();
        if d.reason != Reason::OptionalEffect {
            panic!("{d:?}");
        }
        assert_eq!(d.player, PlayerId(0));
        assert_restorable(g);
        assert_recoverable((&*g).into());
        for seat in 0..2 {
            assert_eq!(
                known_prefix(g, seat),
                prefix,
                "seat {seat} sees exactly the revealed cards"
            );
            assert_eq!(g.observe_seat(seat).decision.is_some(), seat == 0);
        }
        let accept = take == Some(offers);
        offers += 1;
        let flag = if accept { Flag::Accept } else { Flag::Decline };
        g.reply(&d, d.pick_one(&Candidate::Flag { flag }).unwrap());
        if accept || g.req().reason == Reason::Priority {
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
        let mut g = setup(
            &[GRISLY_SALVAGE],
            &format!(
                "profile=r4-library-witness; empty; 0H Grisly Salvage; 0B Swamp; 0B Forest; 0L Grizzly Bears; 0L Island; 0L Lightning Bolt; 0L Forest; 0L Sol Ring; 0L {hidden}; 1L Forest"
            ),
        );
        let original = library(&g, 0);
        exec(&mut g, "cast 0; pay 1,2");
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
        waits.push((g.observe_seat(0), g.observe_seat(1)));
        exec(&mut g, "settle");
        let moved = if take { "zone 3=H0" } else { "zone 3=G0" };
        check(&g, moved);
        check(&g, "zone 4=G0; zone 5=G0; zone 6=G0; zone 7=G0");
        assert_eq!(library(&g, 0), original[5..]);
        assert_eq!(shuffles(&g, 0), 0);
    }
    assert!(waits[0] == waits[1], "the card below the prefix leaked");
}

#[test]
fn coiling_oracle_reveals_a_land_or_nonland_or_skips_an_empty_library() {
    assert_eq!(revealed_count(COILING_ORACLE), 1);
    for (top, expected) in [
        ("; 0L Plains", "zone 3=B"),
        ("; 0L Grizzly Bears", "zone 3=H0"),
        ("", "zone 0=B; zone 1=B; zone 2=B"),
    ] {
        let mut g = setup(
            &[COILING_ORACLE],
            &format!(
                "profile=top-card-otherwise; empty; 0H Coiling Oracle; 0B Forest; 0B Island{top}; 1L Forest"
            ),
        );
        exec(&mut g, "cast 0; pay 1,2; settle");
        check(&g, expected);
        check(&g, "lib 0=0; lib 1=1");
    }
}
