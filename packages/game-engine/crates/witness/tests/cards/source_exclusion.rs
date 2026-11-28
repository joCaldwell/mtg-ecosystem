//! "Other" in a permanent's own ability excludes that exact source
//! (CR 109.1, 201.5): board sets read at resolution (CR 608.2h), a choice
//! among "another creature you control" (CR 608.2d), and "for each other
//! [creature]" counts. The pronoun "it" of a pump names the source or the
//! trigger's event object (CR 608.2c, 603.10). Every case lowers from frozen
//! R5 source; spell "other" and unproved exclusions reject by name.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{Cell, Tiers, definition_cells, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../tests/fixtures/phase1-r5/",
            $id,
            ".json"
        ))
    };
}

const MOGG: &str = record!("088a63d4-22d2-4061-8aef-2aa3fc348639");
const NOVABLAST: &str = record!("c3aa2554-1cea-45e7-8fc7-1c09bd82fadb");
const EARTHSHAKER: &str = record!("cd6250ae-9079-4a62-8a70-0d94fbac21bc");
const VONDAM: &str = record!("28225bae-2d96-4352-b256-0c2ff4ef65e9");
const WAVECRASHER: &str = record!("30868d69-2ba3-4373-9d47-4bc8978f35d1");
const SKAAB: &str = record!("8fda6c20-04dc-4b60-9313-896a032ee5cb");
const PILEDRIVER: &str = record!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9");
const MAULER: &str = record!("6ffbcaba-5437-4fb6-a2d6-e94b1e6dc1d2");
const FERVENT: &str = record!("6226db2b-d1a8-4c41-b802-67d3f65d2ca3");
const DEACON: &str = record!("123147b4-57d0-44cd-bdd5-a449ac86c1cb");
const SIGIL: &str = record!("87b5d197-4400-47ff-89a7-9aeeb7c9a0b4");
const IGNITION: &str = record!("f61680da-606e-4d16-b0a0-361aa5210901");

/// A two-seat main-phase board whose catalog adds `cards`, each lowered
/// from frozen source into `cell` with `Executes` and nothing above it.
fn board(cards: &[(&str, Cell)]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &(raw, cell) in cards {
        let result = mtg_witness::compile(mtg_witness::R5_MANIFEST, raw);
        let CompileResult::Lowered { definition } = result else {
            panic!("source exclusion witness rejected: {result:?}");
        };
        let occupied = definition_cells(&definition).unwrap();
        assert!(
            occupied.contains(&cell),
            "{}: {occupied:?}",
            definition.name
        );
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "source-exclusion")
        .step(TurnStep::PrecombatMain)
        .seats(2)
}

fn lands(mut board: Board, name: &str, count: usize) -> Board {
    for _ in 0..count {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    board
}

fn object(g: &Game, card: u32) -> ObjectId {
    Driver::object(g, card)
}

fn zone(g: &Game, card: u32) -> Zone {
    g.state.rules.objects[&CardId(card)].zone
}

fn tapped(g: &Game, card: u32) -> bool {
    g.current(object(g, card)).unwrap().tapped
}

fn pt(g: &Game, card: u32) -> (Quantity, Quantity) {
    let c = g.characteristics(object(g, card)).unwrap();
    (c.power.unwrap(), c.toughness.unwrap())
}

fn keywords(g: &Game, card: u32) -> Vec<KeywordAbility> {
    let id = object(g, card);
    g.visible_object(PlayerId(0), g.current(id).unwrap())
        .unwrap()
        .unwrap()
        .keywords
}

/// State validation, an exact snapshot round trip and journal recovery at
/// both quanta in every trace mode.
fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
    assert_recoverable(g.into());
}

/// Pass priority until the stack is empty (or a non-priority decision).
fn settle(g: &mut Game) -> Decision<Rules> {
    for _ in 0..32 {
        let d = Driver::request(g, 1);
        if d.reason != Reason::Priority || g.state.rules.stack.is_empty() {
            return d;
        }
        Driver::pass(g);
    }
    panic!("the stack did not settle");
}

/// Declare `attackers` against seat 1 and stop once every attack trigger
/// has resolved in the declare attackers step, answering any object choice
/// with `pick`.
fn attack(g: &mut Game, attackers: &[u32], mut pick: impl FnMut(&mut Game, &Decision<Rules>)) {
    let attackers: Vec<_> = attackers.iter().map(|card| object(g, *card)).collect();
    let mut declared = false;
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        match &d.reason {
            Reason::Attackers => {
                let answer = d.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect());
                g.respond(d.player, d.id, answer).unwrap();
                declared = true;
            }
            Reason::Priority if declared && g.state.rules.stack.is_empty() => {
                assert_eq!(g.state.rules.turn.step, TurnStep::DeclareAttackers);
                return;
            }
            Reason::Priority => Driver::pass(g),
            Reason::OrderTriggers => {
                let order = (0..u32::try_from(d.candidates.len()).unwrap()).collect();
                g.respond(d.player, d.id, Answer::Order { order }).unwrap();
            }
            Reason::ResolveObjectChoice => pick(g, &d),
            other => panic!("unexpected decision {other:?}"),
        }
    }
    panic!("attack triggers did not resolve");
}

fn no_choice(_: &mut Game, d: &Decision<Rules>) {
    panic!("unexpected object choice {d:?}");
}

/// Shrieking Mogg: "When this creature enters, tap all other creatures."
/// Every creature but the entering Mogg is tapped, on both sides.
#[test]
fn shrieking_mogg_taps_every_creature_but_itself() {
    let board = board(&[(MOGG, Cell::TapSet)])
        .permanent_or_hand("Shrieking Mogg", 0, 0, true)
        .permanent_or_hand("Llanowar Elves", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 1, 1, false);
    let mut g = Game::new(lands(board, "Mountain", 2).prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4]);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert!(!tapped(&g, 0));
    assert!(tapped(&g, 1));
    assert!(tapped(&g, 2));
    checked(&g);
}

/// Novablast Wurm: "Whenever this creature attacks, destroy all other
/// creatures." The attacking Wurm survives its own wipe.
#[test]
fn novablast_wurm_destroys_every_other_creature() {
    let mut g = Game::new(
        board(&[(NOVABLAST, Cell::DestroySet)])
            .permanent_or_hand("Novablast Wurm", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .prepare(),
    );
    attack(&mut g, &[0], no_choice);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 1), Zone::Graveyard { owner: PlayerId(0) });
    assert_eq!(zone(&g, 2), Zone::Graveyard { owner: PlayerId(1) });
    checked(&g);
}

/// Earthshaker Giant: "other creatures you control get +3/+3 and gain
/// trample". Both verbs read the one printed subject, excluding the Giant.
#[test]
fn earthshaker_giant_pumps_and_grants_only_its_other_creatures() {
    let board = board(&[(EARTHSHAKER, Cell::SetCharacteristics)])
        .permanent_or_hand("Earthshaker Giant", 0, 0, true)
        .permanent_or_hand("Llanowar Elves", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    let mut g = Game::new(lands(board, "Forest", 6).prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4, 5, 6, 7, 8]);
    settle(&mut g);
    assert_eq!(pt(&g, 0), (6.into(), 6.into()));
    assert_eq!(pt(&g, 1), (4.into(), 4.into()));
    assert!(keywords(&g, 1).contains(&KeywordAbility::Trample));
    assert_eq!(pt(&g, 2), (2.into(), 2.into()));
    assert!(!keywords(&g, 2).contains(&KeywordAbility::Trample));
    checked(&g);
}

/// Syr Vondam: "other creatures you control get +1/+0 and gain deathtouch"
/// on attack. Vondam itself is unchanged.
#[test]
fn syr_vondam_attack_pumps_only_its_other_creatures() {
    let mut g = Game::new(
        board(&[(VONDAM, Cell::SetCharacteristics)])
            .permanent_or_hand("Syr Vondam, the Lucent", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 1, 1, false)
            .prepare(),
    );
    attack(&mut g, &[0], no_choice);
    assert_eq!(pt(&g, 0), (4.into(), 4.into()));
    assert_eq!(pt(&g, 1), (3.into(), 2.into()));
    assert!(keywords(&g, 1).contains(&KeywordAbility::Deathtouch));
    assert_eq!(pt(&g, 2), (1.into(), 1.into()));
    assert!(!keywords(&g, 2).contains(&KeywordAbility::Deathtouch));
    checked(&g);
}

/// Yarok's Wavecrasher: "return another creature you control to its owner's
/// hand." Only the controller's other creatures are offered.
#[test]
fn yaroks_wavecrasher_offers_only_another_creature_you_control() {
    let board = board(&[(WAVECRASHER, Cell::ChooseObjectOwnerHand)])
        .permanent_or_hand("Yarok's Wavecrasher", 0, 0, true)
        .permanent_or_hand("Llanowar Elves", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 1, 1, false);
    let mut g = Game::new(lands(board, "Island", 4).prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[4, 5, 6, 7]);
    let d = settle(&mut g);
    assert_eq!(d.reason, Reason::ResolveObjectChoice);
    let offered: Vec<_> = d
        .candidates
        .iter()
        .filter_map(|c| match c {
            Candidate::Object { object } => Some(*object),
            _ => None,
        })
        .collect();
    assert_eq!(offered.len(), 2, "{offered:?}");
    assert!(offered.contains(&object(&g, 1)) && offered.contains(&object(&g, 2)));
    let pick = d
        .index(&Candidate::Object {
            object: object(&g, 1),
        })
        .unwrap();
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![pick]],
        },
    )
    .unwrap();
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 1), Zone::Hand { owner: PlayerId(0) });
    assert_eq!(zone(&g, 2), Zone::Battlefield);
    checked(&g);
}

/// Havengul Skaab: "Whenever this creature attacks, return another creature
/// you control to its owner's hand." Alone, it returns nothing (not
/// itself); beside another creature, that creature returns.
#[test]
fn havengul_skaab_never_returns_itself() {
    let alone = board(&[(SKAAB, Cell::ChooseObjectOwnerHand)])
        .permanent_or_hand("Havengul Skaab", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    let mut g = Game::new(alone.prepare());
    attack(&mut g, &[0], no_choice);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 1), Zone::Battlefield);
    checked(&g);

    let paired = board(&[(SKAAB, Cell::ChooseObjectOwnerHand)])
        .permanent_or_hand("Havengul Skaab", 0, 0, false)
        .permanent_or_hand("Llanowar Elves", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    let mut g = Game::new(paired.prepare());
    let elves = object(&g, 1);
    attack(&mut g, &[0], |g, d| {
        assert_eq!(d.candidates, vec![Candidate::Object { object: elves }]);
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        )
        .unwrap();
    });
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 1), Zone::Hand { owner: PlayerId(0) });
    checked(&g);
}

/// Goblin Piledriver: "it gets +2/+0 until end of turn for each other
/// attacking Goblin." Two attack together: each counts only the other.
#[test]
fn goblin_piledriver_counts_only_other_attacking_goblins() {
    let cards = [(PILEDRIVER, Cell::SetCharacteristics)];
    let mut g = Game::new(
        board(&cards)
            .permanent_or_hand("Goblin Piledriver", 0, 0, false)
            .permanent_or_hand("Goblin Piledriver", 0, 0, false)
            .prepare(),
    );
    attack(&mut g, &[0, 1], no_choice);
    assert_eq!(pt(&g, 0), (3.into(), 2.into()));
    assert_eq!(pt(&g, 1), (3.into(), 2.into()));
    checked(&g);

    let mut alone = Game::new(
        board(&cards)
            .permanent_or_hand("Goblin Piledriver", 0, 0, false)
            .permanent_or_hand("Goblin Piledriver", 0, 0, false)
            .prepare(),
    );
    attack(&mut alone, &[0], no_choice);
    assert_eq!(pt(&alone, 0), (1.into(), 2.into()));
    checked(&alone);
}

/// Kavu Mauler: "it gets +1/+1 until end of turn for each other attacking
/// Kavu." A non-attacking Mauler is not counted.
#[test]
fn kavu_mauler_counts_only_other_attacking_kavu() {
    let mut g = Game::new(
        board(&[(MAULER, Cell::SetCharacteristics)])
            .permanent_or_hand("Kavu Mauler", 0, 0, false)
            .permanent_or_hand("Kavu Mauler", 0, 0, false)
            .permanent_or_hand("Kavu Mauler", 0, 0, false)
            .prepare(),
    );
    attack(&mut g, &[0, 1], no_choice);
    assert_eq!(pt(&g, 0), (5.into(), 5.into()));
    assert_eq!(pt(&g, 1), (5.into(), 5.into()));
    assert_eq!(pt(&g, 2), (4.into(), 4.into()));
    checked(&g);
}

/// Fervent Charge: "Whenever a creature you control attacks, it gets +2/+2
/// until end of turn." "It" is each attack's own creature, not the
/// enchantment and not a creature that stayed home.
#[test]
fn fervent_charge_pumps_each_attacking_creature_it_names() {
    let mut g = Game::new(
        board(&[(FERVENT, Cell::SetCharacteristics)])
            .permanent_or_hand("Fervent Charge", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, false)
            .prepare(),
    );
    attack(&mut g, &[1, 2], no_choice);
    assert_eq!(pt(&g, 1), (3.into(), 3.into()));
    assert_eq!(pt(&g, 2), (4.into(), 4.into()));
    assert_eq!(pt(&g, 3), (2.into(), 2.into()));
    checked(&g);
}

/// Vile Deacon: "it gets +X/+X until end of turn, where X is the number of
/// Clerics on the battlefield." X counts every Cleric, itself included.
#[test]
fn vile_deacon_pumps_itself_by_every_cleric() {
    let mut g = Game::new(
        board(&[(DEACON, Cell::SetCharacteristics)])
            .permanent_or_hand("Vile Deacon", 0, 0, false)
            .permanent_or_hand("Soul's Attendant", 0, 0, false)
            .permanent_or_hand("Soul's Attendant", 1, 1, false)
            .prepare(),
    );
    attack(&mut g, &[0], no_choice);
    assert_eq!(pt(&g, 0), (5.into(), 5.into()));
    assert_eq!(pt(&g, 1), (1.into(), 1.into()));
    checked(&g);
}

/// A spell's "other" names its announced target, which no board set
/// excludes; it stays a located rejection, as does a nested spell "other".
#[test]
fn spell_other_rejects_by_name() {
    for (raw, code) in [(SIGIL, "filter"), (IGNITION, "ref:other:unproved:spell")] {
        let result = mtg_witness::compile(mtg_witness::R5_MANIFEST, raw);
        let CompileResult::Unsupported { path, reason } = &result else {
            panic!("spell other lowered: {result:?}");
        };
        assert!(format!("{path} {reason}").contains(code), "{path} {reason}");
    }
}
