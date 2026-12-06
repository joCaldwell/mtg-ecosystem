//! The block account's discourse lookup picks one referent per anaphor
//! (CR 608.2c): an object an earlier instruction acted on outranks the
//! trigger's subject, a spell's own source is only a fallback under a
//! demonstrative, and an instruction's operand names its own sentence's
//! object. Each witness pins the picked referent in the lowered KIR from
//! pinned Oracle text. Destructive Revelry also resolves: "that permanent's
//! controller" reads the destroyed permanent's last-known controller (CR
//! 608.2h), replayed in all trace modes at quanta 1 and u64::MAX. So does
//! Llanowar Empath: a keyword action prints no noun for the cards it looks
//! at (CR 207.2a, 701.22a), so after "scry 2, then reveal the top card",
//! "it" is the revealed card.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;
use serde_json::{Value, json};

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Landfall — Whenever a land you control enters, tap target creature an
/// opponent controls and put a stun counter on it."
const GRAPPLING_KRAKEN: &str = r7!("1ba99ade-df8d-4654-882a-a5f4256ada3d");
/// "Destroy target artifact or enchantment. Destructive Revelry deals 2
/// damage to that permanent's controller."
const DESTRUCTIVE_REVELRY: &str = r7!("7165fade-ea96-4026-bc80-620729b8f70c");
/// "Counter target spell. Look at the top four cards of your library, then
/// put them back in any order."
const DISCOMBOBULATE: &str = r7!("b58d7a20-4bcd-4c33-8cda-955362525f48");
/// "When this creature enters, scry 2, then reveal the top card of your
/// library. If it's a creature card, put it into your hand."
const LLANOWAR_EMPATH: &str = r7!("0f71416c-e244-48b4-acbe-2a8ef540db0f");

fn lowered(raw: &str) -> mtg_contracts::Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("reference witness failed to lower: {result:?}");
    };
    *definition
}

fn instructions(raw: &str, program: &[&str]) -> Vec<Value> {
    let mut value = serde_json::to_value(lowered(raw)).unwrap();
    for key in program {
        value = match key.parse::<usize>() {
            Ok(index) => value[index].take(),
            Err(_) => value[*key].take(),
        };
    }
    value["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["node"]["do"].clone())
        .collect()
}

fn target() -> Value {
    json!({"object": {"ref": "target", "slot": 0}, "set": "one"})
}

/// Acted outranks Subject: "it" is the creature the tap acted on, not the
/// land whose entry triggered the ability.
#[test]
fn an_acted_on_target_outranks_the_trigger_subject() {
    let steps = instructions(GRAPPLING_KRAKEN, &["triggered", "0", "program"]);
    assert_eq!(steps[0]["verb"], "tap");
    assert_eq!(steps[0]["what"], target());
    assert_eq!(steps[1]["verb"], "put_counters");
    assert_eq!(steps[1]["parts"][0]["counter"]["counter"], "stun");
    assert_eq!(steps[1]["parts"][0]["on"], target());
}

/// A demonstrative names the target, not the spell's own source: the 2
/// damage goes to the destroyed target's controller.
#[test]
fn a_demonstrative_names_the_target_not_the_spell() {
    let steps = instructions(DESTRUCTIVE_REVELRY, &["spell"]);
    assert_eq!(steps[0]["verb"], "destroy");
    assert_eq!(steps[1]["verb"], "damage");
    assert_eq!(steps[1]["source"], json!({"ref": "source"}));
    assert_eq!(
        steps[1]["hits"][0]["to"],
        json!([{"to": "players", "players": {
            "player": "controller_of",
            "object": {"ref": "target", "slot": 0}
        }}])
    );
}

/// An operand names its own sentence's object: "put them back" puts the four
/// cards looked at back on top, not the countered spell.
#[test]
fn an_operand_names_its_own_sentences_object() {
    let steps = instructions(DISCOMBOBULATE, &["spell"]);
    assert_eq!(steps[0]["verb"], "counter");
    let mut program = serde_json::to_value(lowered(DISCOMBOBULATE)).unwrap();
    let inspect = program["spell"]["instructions"][1]["node"]["inspect"].take();
    assert_eq!(inspect["source"]["count"], 4);
    assert_eq!(
        inspect["body"]["seq"][0]["do"],
        json!({"verb": "move", "to": {"to": "owner_library_top"},
            "what": {"set": "revealed", "var": inspect["var"], "filter": []}})
    );
}

/// CR 608.2h, 400.3: the artifact goes to its owner's graveyard and its
/// last-known controller, not its owner, is dealt the damage.
#[test]
fn revelry_damages_the_destroyed_permanents_last_controller() {
    for quantum in [1, u64::MAX] {
        let mut catalog = FixtureCatalog::Witness.get().clone();
        catalog.definitions.push(lowered(DESTRUCTIVE_REVELRY));
        catalog
            .definitions
            .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        let mut g = Game::new(
            Board::new(catalog, "ref-salience")
                .step(TurnStep::PrecombatMain)
                .seats(3)
                .seed([7; 32])
                .permanent_or_hand("Destructive Revelry", 0, 0, true)
                .permanent_or_hand("Sol Ring", 1, 2, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .prepare(),
        );
        let life = |g: &Game| -> Vec<Quantity> {
            g.state
                .rules
                .players
                .iter()
                .map(|p| p.life.clone())
                .collect()
        };
        let mut expected = life(&g);
        expected[2].subtract(&Quantity::from(2));
        Driver::cast(&mut g, CardId(0));
        let artifact = Driver::object(&g, 1);
        Driver::pick_object(&mut g, artifact);
        Driver::pay(&mut g, &[2, 3]);
        for _ in 0..24 {
            let d = Driver::request(&mut g, quantum);
            assert_eq!(d.reason, Reason::Priority, "{d:?}");
            if g.state.rules.stack.is_empty() {
                break;
            }
            Driver::pass(&mut g);
        }
        assert!(g.state.rules.stack.is_empty());
        assert_eq!(
            g.zone(Driver::object(&g, 1)),
            Some(Zone::Graveyard { owner: PlayerId(1) })
        );
        assert_eq!(life(&g), expected);
        g.validate_state().unwrap();
        assert_recoverable((&g).into());
    }
}

/// CR 608.2c, 701.22a: Llanowar Empath's trigger scries 2 (keeping both
/// cards on top), reveals the top card and puts it into its owner's hand
/// only if it is a creature card. A Grizzly Bears on top goes to the hand;
/// an Island stays on top of the library.
#[test]
fn empath_puts_the_revealed_creature_card_into_its_hand() {
    for quantum in [1, u64::MAX] {
        for (top, to_hand) in [("Grizzly Bears", true), ("Island", false)] {
            let mut catalog = FixtureCatalog::Witness.get().clone();
            catalog.definitions.push(lowered(LLANOWAR_EMPATH));
            catalog
                .definitions
                .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
            let mut board = Board::new(catalog, "ref-salience")
                .step(TurnStep::PrecombatMain)
                .seats(2)
                .seed([7; 32])
                .permanent_or_hand("Llanowar Empath", 0, 0, true);
            for _ in 0..4 {
                board = board.permanent_or_hand("Forest", 0, 0, false);
            }
            // Cards 5 and 6 are the top two of P0's library.
            let mut g = Game::new(
                board
                    .library_card(top, 0)
                    .library_card(top, 0)
                    .libraries("Island", 5)
                    .prepare(),
            );
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &[1, 2, 3, 4]);
            let mut partitions = 0;
            for _ in 0..32 {
                let d = Driver::request(&mut g, quantum);
                match &d.reason {
                    Reason::Priority if g.state.rules.stack.is_empty() => break,
                    Reason::Priority => Driver::pass(&mut g),
                    Reason::LibraryPartition { .. } => {
                        partitions += 1;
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
            assert!(g.state.rules.stack.is_empty());
            assert!(partitions > 0, "{top}: the scry asked nothing");
            assert_eq!(g.zone(Driver::object(&g, 0)), Some(Zone::Battlefield));
            let zones: Vec<_> = [5, 6]
                .iter()
                .map(|&card| g.zone(Driver::object(&g, card)))
                .collect();
            let hand = Some(Zone::Hand { owner: PlayerId(0) });
            let library = Some(Zone::Library { owner: PlayerId(0) });
            assert_eq!(
                zones.iter().filter(|z| **z == hand).count(),
                usize::from(to_hand),
                "{top}: {zones:?}"
            );
            assert_eq!(
                zones.iter().filter(|z| **z == library).count(),
                2 - usize::from(to_hand),
                "{top}: {zones:?}"
            );
            g.validate_state().unwrap();
            assert_recoverable((&g).into());
        }
    }
}
