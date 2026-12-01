//! CR 400.7, 608.2b, 608.2h: a resolving condition on an announced target
//! reads it as it is now while it stays in its expected public zone, and
//! otherwise as it last existed there, from exact current-cut source on
//! private boards:
//! - "if it was ..." reads the target wherever it went.
//! - "if it's ..." is read only after an earlier instruction of the same
//!   ability moved the target to a hidden zone; any other present-tense read
//!   keeps its located rejection.
//!
//! Every resolving board is replayed in all trace modes at quanta 1 and
//! u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Return target creature card from your graveyard to your hand. If it's a
/// Zombie card, draw a card."
const CEMETERY_RECRUITMENT: &str = record!("07792d72-d5db-41b9-871c-e720e12ce659");
/// "Destroy target creature or planeswalker. If its mana value was 3 or
/// less, you gain 3 life."
const EXTINGUISH_THE_LIGHT: &str = record!("6dbef43d-40d3-4894-86a5-d31a5026604e");
/// "Target creature gets +3/+2 until end of turn. If it's legendary, it also
/// gains trample until end of turn."
const GIMLIS_FURY: &str = record!("1b550c27-14b0-45fb-b17e-fcb061dc6ad0");
/// A Zombie creature card ("Whenever a creature dies, this creature gets
/// +2/+2 until end of turn.").
const GRISTLE_GRINNER: &str = record!("419f4648-2ace-4bd4-9ae4-8d456688c089");

const P0: PlayerId = PlayerId(0);

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("moved-condition witness failed to lower: {result:?}");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "e1-moved-conditions")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([13; 32])
}

/// State validation, an exact snapshot round trip, and replay from the
/// journal in every trace mode.
fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
    assert_recoverable(g.into());
}

/// Cast `card` at `target`, pay with `lands`, and resolve to an empty stack
/// at `quantum`.
fn cast_and_resolve(g: &mut Game, card: u32, target: ObjectId, lands: &[u32], quantum: u64) {
    Driver::cast(g, CardId(card));
    let d = Driver::request(g, u64::MAX);
    let answer = d.pick_one(&Candidate::Object { object: target }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(g, lands);
    for _ in 0..32 {
        let d = Driver::request(g, quantum);
        match &d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => {
                checked(g);
                return;
            }
            Reason::Priority => {
                let answer = mtg_witness::temporary::pass(&d);
                g.respond(d.player, d.id, answer).unwrap();
            }
            reason => panic!("unexpected decision {reason:?}"),
        }
    }
    panic!("no empty-stack priority");
}

fn zone(g: &Game, card: u32) -> Option<Zone> {
    g.zone(Driver::object(g, card))
}

fn hand(g: &Game, seat: PlayerId) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: seat })
        .count()
}

/// Cemetery Recruitment returns a creature card from its caster's graveyard
/// and draws only for a Zombie card. The move took the card to a hidden
/// zone, so "it's" reads it as it last existed in the graveyard
/// (CR 608.2h, 400.2): Gristle Grinner draws a card, Grizzly Bears does not.
#[test]
fn cemetery_recruitment_draws_for_a_returned_zombie_card() {
    for quantum in [1, u64::MAX] {
        for (name, draws) in [("Gristle Grinner", 1), ("Grizzly Bears", 0)] {
            let mut g = Game::new(
                board(&[CEMETERY_RECRUITMENT, GRISTLE_GRINNER])
                    .permanent_or_hand("Cemetery Recruitment", 0, 0, true)
                    .card(name, 0, 0, Zone::Graveyard { owner: P0 })
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .libraries("Island", 10)
                    .prepare(),
            );
            let before = hand(&g, P0);
            let card = Driver::object(&g, 1);
            cast_and_resolve(&mut g, 0, card, &[2, 3], quantum);
            assert_eq!(zone(&g, 1), Some(Zone::Hand { owner: P0 }), "{name}");
            // The spell left the hand; the card returned and maybe a draw.
            assert_eq!(hand(&g, P0), before - 1 + 1 + draws, "{name}");
        }
    }
}

/// Extinguish the Light destroys a creature and its caster gains 3 life
/// only if the creature's mana value was 3 or less. Grizzly Bears is
/// destroyed and read as it last existed on the battlefield; Colossal
/// Dreadmaw is too, and gains nothing. Indestructible Darksteel Myr stays on
/// the battlefield, so the read is of the Myr as it is now (CR 608.2h,
/// 702.12b).
#[test]
fn extinguish_the_light_reads_the_destroyed_creatures_mana_value() {
    for quantum in [1, u64::MAX] {
        for (name, destroyed, gain) in [
            ("Grizzly Bears", true, 3),
            ("Colossal Dreadmaw", true, 0),
            ("Darksteel Myr", false, 3),
        ] {
            let mut b = board(&[EXTINGUISH_THE_LIGHT])
                .permanent_or_hand("Extinguish the Light", 0, 0, true)
                .permanent_or_hand(name, 1, 1, false);
            for _ in 0..4 {
                b = b.permanent_or_hand("Swamp", 0, 0, false);
            }
            let mut g = Game::new(b.libraries("Island", 10).prepare());
            assert_eq!(g.state.rules.players[0].life, Quantity::from(40));
            let creature = Driver::object(&g, 1);
            cast_and_resolve(&mut g, 0, creature, &[2, 3, 4, 5], quantum);
            let expected = if destroyed {
                Zone::Graveyard { owner: PlayerId(1) }
            } else {
                Zone::Battlefield
            };
            assert_eq!(zone(&g, 1), Some(expected), "{name}");
            assert_eq!(
                g.state.rules.players[0].life,
                Quantity::from(40 + gain),
                "{name}"
            );
        }
    }
}

/// A present-tense read of a target no instruction moved keeps its located
/// rejection: "if it's legendary" after a pump.
#[test]
fn a_present_tense_read_without_a_hidden_move_stays_located() {
    match mtg_witness::compile_pinned(GIMLIS_FURY) {
        mtg_compiler::CompileResult::Unsupported { path, reason } => {
            assert_eq!(
                (path.as_str(), reason.as_str()),
                ("compose.control", "condition:object_now")
            );
        }
        other => panic!("expected a located rejection: {other:?}"),
    }
}
