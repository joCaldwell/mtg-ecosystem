//! CR 400.7, 608.2b, 608.2h: a resolving condition on an announced target
//! reads it as it is now while it stays in its expected public zone, and
//! otherwise as it last existed there, from exact current-cut source on
//! private boards:
//! - "if it was ..." reads the target wherever it went.
//! - "if it's ..." is read only after an earlier instruction of the same
//!   ability moved the target to a hidden zone; any other present-tense read
//!   keeps its located rejection.
//! - CR 608.2c: a sentence's condition is checked before its own later
//!   instruction, so that instruction does not hide the condition's object.
//! - CR 400.7: a move of one named or chosen object hides only that object;
//!   an action on another referent still finds it, or finds nothing if the
//!   two were the same object.
//!
//! Every resolving board is replayed in all trace modes at quanta 1 and
//! u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::LibraryPartitionDestination;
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

/// "Return target creature to its owner's hand. If its mana value was 3 or
/// less, scry 1."
const FADING_HOPE: &str = record!("64883ef2-c536-42e2-b52f-cfd1984fcdfd");
/// "Exile target creature. If it had mana value 3 or less, surveil 2."
const CONSUMING_ASHES: &str = record!("9ef676f0-53c5-4efe-9341-e960d00dbc69");
/// "{T}: Put this creature and each creature it's blocking on top of their
/// owners' libraries, then those players shuffle."
const GOMAZOA: &str = record!("0c82ae16-f995-4ac3-adb4-a5cc93a6e6f2");
/// "Whenever Xira attacks, put an egg counter on another target creature
/// without an egg counter on it. When that creature dies, if it has an egg
/// counter on it, draw a card and create a 1/1 black Insect creature token
/// with flying."
const XIRA: &str = record!("18d0e6e1-3824-465d-9245-21e0174f551f");
/// "When this creature enters, return up to one other target creature to
/// its owner's hand. If you controlled it, investigate."
const HOTSHOT_INVESTIGATORS: &str = record!("288fcf5c-f5aa-4f62-9dd8-ba295df48f7a");

/// "When a player casts a spell, sacrifice this enchantment and counter that
/// spell."
const HESITATION: &str = record!("11eb31d9-cbcb-4ec5-abab-dfa646addbba");
/// "When an opponent casts a spell, sacrifice this enchantment and counter
/// that spell."
const LUNAR_FORCE: &str = record!("31b18e10-c74d-4384-a0e2-def0b3ec4799");
/// "When a nonblack creature enters, sacrifice this enchantment. If you do,
/// destroy that creature."
const GRAVE_PERIL: &str = record!("f5a74cee-6b17-4ed4-bc05-94fac53f87d7");
/// "When another creature enters, sacrifice this creature. If you do, this
/// creature deals 4 damage to that creature."
const FLAME_KIN_WAR_SCOUT: &str = record!("b00171b4-d1be-47e9-9293-ea57092f196b");
/// "Whenever another creature you control enters, you may discard a card. If
/// you do, put a +1/+1 counter on that creature, it gains haste until end of
/// turn, and it becomes a Vampire in addition to its other types."
const OLIVIA_MOBILIZED_FOR_WAR: &str = record!("1f8d387e-e4bb-4e76-a173-f46f7b107b95");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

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
/// at `quantum`. Every library partition (scry, surveil) keeps its cards on
/// top in the order offered. Returns each partition's destination and size,
/// in order.
fn cast_and_resolve(
    g: &mut Game,
    card: u32,
    target: ObjectId,
    lands: &[u32],
    quantum: u64,
) -> Vec<(LibraryPartitionDestination, usize)> {
    let mut partitions = vec![];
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
                return partitions;
            }
            Reason::Priority => {
                let answer = mtg_witness::temporary::pass(&d);
                g.respond(d.player, d.id, answer).unwrap();
            }
            Reason::LibraryPartition { destination } => {
                assert_eq!(d.player, P0);
                partitions.push((*destination, d.candidates.len()));
                let keep = Answer::Pick {
                    picks: vec![vec![]],
                };
                g.respond(d.player, d.id, keep).unwrap();
            }
            Reason::OrderLibraryTop | Reason::OrderTriggers => {
                let order = (0..u32::try_from(d.candidates.len()).unwrap()).collect();
                g.respond(d.player, d.id, Answer::Order { order }).unwrap();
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

/// CR 608.2c: a sentence's condition is checked before its own instruction
/// runs, so the scry that follows "If its mana value was 3 or less" does
/// not hide the returned creature from the read. Fading Hope reads the
/// creature by its last known information once it is in its owner's hidden
/// hand (CR 608.2h). The interaction case is an opponent's Grizzly Bears:
/// it returns to the opponent's hand and the caster still scries.
#[test]
fn fading_hope_scries_after_returning_a_small_creature() {
    for quantum in [1, u64::MAX] {
        for (name, seat, scries) in [
            ("Grizzly Bears", 0, true),
            ("Grizzly Bears", 1, true),
            ("Colossal Dreadmaw", 0, false),
        ] {
            let mut g = Game::new(
                board(&[FADING_HOPE])
                    .permanent_or_hand("Fading Hope", 0, 0, true)
                    .permanent_or_hand(name, seat, seat, false)
                    .permanent_or_hand("Island", 0, 0, false)
                    .libraries("Island", 10)
                    .prepare(),
            );
            let creature = Driver::object(&g, 1);
            let partitions = cast_and_resolve(&mut g, 0, creature, &[2], quantum);
            let owner = PlayerId(seat);
            assert_eq!(zone(&g, 1), Some(Zone::Hand { owner }), "{name}");
            let expected = if scries {
                vec![(LibraryPartitionDestination::Bottom, 1)]
            } else {
                vec![]
            };
            assert_eq!(partitions, expected, "{name} seat {seat}");
        }
    }
}

/// Consuming Ashes exiles a creature and surveils 2 only if the creature had
/// mana value 3 or less, read from its last known information after the
/// exile (CR 608.2h). Grizzly Bears surveils; Colossal Dreadmaw does not.
#[test]
fn consuming_ashes_surveils_after_exiling_a_small_creature() {
    for quantum in [1, u64::MAX] {
        for (name, surveils) in [("Grizzly Bears", true), ("Colossal Dreadmaw", false)] {
            let mut b = board(&[CONSUMING_ASHES])
                .permanent_or_hand("Consuming Ashes", 0, 0, true)
                .permanent_or_hand(name, 1, 1, false);
            for _ in 0..4 {
                b = b.permanent_or_hand("Swamp", 0, 0, false);
            }
            let mut g = Game::new(b.libraries("Island", 10).prepare());
            let creature = Driver::object(&g, 1);
            let partitions = cast_and_resolve(&mut g, 0, creature, &[2, 3, 4, 5], quantum);
            assert_eq!(zone(&g, 1), Some(Zone::Exile), "{name}");
            let expected = if surveils {
                vec![(LibraryPartitionDestination::Graveyard, 2)]
            } else {
                vec![]
            };
            assert_eq!(partitions, expected, "{name}");
        }
    }
}

/// Negative neighbours of the order rule, each still located:
/// - Gomazoa reads the creature it is blocking in the same instruction that
///   puts it on top of its owner's library (CR 608.2h).
/// - Xira's delayed trigger's "if it has an egg counter on it" names that
///   trigger's own event object (CR 603.4, 603.7c), which the account does
///   not model.
/// - Hotshot Investigators' "If you controlled it" stops at the condition
///   lowering, so a zero-target "up to one" never reaches a read.
#[test]
fn moved_and_delayed_reads_outside_the_order_rule_stay_located() {
    for (raw, path, reason) in [
        (GOMAZOA, "account", "account:ref:moved"),
        (XIRA, "account", "account:ref:unrepresented"),
        (
            HOTSHOT_INVESTIGATORS,
            "compose.control",
            "condition:control",
        ),
    ] {
        match mtg_witness::compile_pinned(raw) {
            mtg_compiler::CompileResult::Unsupported { path: p, reason: r } => {
                assert_eq!((p.as_str(), r.as_str()), (path, reason));
            }
            other => panic!("expected a located rejection: {other:?}"),
        }
    }
}

/// CR 400.7: sacrificing one named object (the trigger's own enchantment)
/// moves only that object, so "counter that spell" still acts on the cast
/// spell. Lightning Bolt cast at the opponent's Grizzly Bears:
/// - Hesitation (the caster's) or Lunar Force (the opponent's) is
///   sacrificed and counters it; the Bears survive.
/// - Both on the board, and two Hesitations: each triggers on the one cast.
///   The first to resolve counters the spell; the second is still
///   sacrificed, and its "counter that spell" names an object that has left
///   the stack, finds nothing and does nothing (CR 400.7, 701.6a).
#[test]
fn a_sacrificed_trigger_source_still_counters_the_cast_spell() {
    let boards: [&[(&str, u8)]; 4] = [
        &[("Hesitation", 0)],
        &[("Lunar Force", 1)],
        &[("Hesitation", 0), ("Lunar Force", 1)],
        &[("Hesitation", 0), ("Hesitation", 0)],
    ];
    for quantum in [1, u64::MAX] {
        for counters in boards {
            let mut b = board(&[HESITATION, LUNAR_FORCE])
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Mountain", 0, 0, false);
            for (name, seat) in counters {
                b = b.permanent_or_hand(name, *seat, *seat, false);
            }
            let mut g = Game::new(b.libraries("Island", 10).prepare());
            let bears = Driver::object(&g, 1);
            cast_and_resolve(&mut g, 0, bears, &[2], quantum);
            let label = format!("{counters:?}");
            assert_eq!(zone(&g, 0), Some(Zone::Graveyard { owner: P0 }), "{label}");
            assert_eq!(zone(&g, 1), Some(Zone::Battlefield), "{label}");
            for (index, (_, seat)) in counters.iter().enumerate() {
                let owner = PlayerId(*seat);
                let card = 3 + u32::try_from(index).unwrap();
                assert_eq!(zone(&g, card), Some(Zone::Graveyard { owner }), "{label}");
            }
            assert_eq!(hand(&g, P1), 0);
        }
    }
}

/// Negative neighbours of the disjoint-referent rule, each still located:
/// - Grave Peril and Flame-Kin War Scout pass the account (the sacrificed
///   source is not "that creature"), but destroy and damage on the event's
///   object stop at their own lowering codes, which are not this rule's.
/// - Olivia's "it gains haste" means "that creature", the entered creature,
///   but the account binds it to the discarded card, the move's own result.
///   That mis-binding predates this rule and only rejects (`ref:moved`); a
///   fix that binds it correctly is not a regression of this pin.
#[test]
fn actions_after_a_disjoint_move_outside_this_rule_stay_located() {
    for (raw, path, reason) in [
        (GRAVE_PERIL, "operand", "operand:target:ref_that"),
        (FLAME_KIN_WAR_SCOUT, "compose.control", "payment_sacrifice"),
        (OLIVIA_MOBILIZED_FOR_WAR, "account", "account:ref:moved"),
    ] {
        match mtg_witness::compile_pinned(raw) {
            mtg_compiler::CompileResult::Unsupported { path: p, reason: r } => {
                assert_eq!((p.as_str(), r.as_str()), (path, reason));
            }
            other => panic!("expected a located rejection: {other:?}"),
        }
    }
}
