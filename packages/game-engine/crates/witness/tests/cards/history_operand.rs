//! CR 120.4, 500.7, 506.1, 601.2c/i, 603.4 and 714.2: history uses
//! the settled appearance, selected time window and exact invocation.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{HistoryAggregate, HistoryEvent, HistoryPlayer, HistoryWindow};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const BLITZBALL: &str = record!("75719f87-ce1a-40d6-ac5a-5ebf0c936c84");
const DRAGSTER: &str = record!("6aa96a6e-9a88-4662-aa26-b4c16c0ef650");
const DESECRATE_REALITY: &str = record!("c9cd57f6-1f69-4ea1-9672-ca944759c7e8");
const MONDRONEN_SHAMAN: &str = record!("f94cb722-7e46-4569-b474-9654ecf7ec14");
const ELDEST_REBORN: &str = record!("44ed4c0c-a012-4895-a547-b04150553bba");

#[track_caller]
fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let CompileResult::Lowered { definition } = result else {
        panic!("frozen history witness did not lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

fn board(definition: Definition) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let name = definition.name.clone();
    catalog.definitions.push(definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, &name).step(TurnStep::PrecombatMain)
}

fn pass_until(game: &mut Game, attack: Option<ObjectId>, done: impl Fn(&Game) -> bool) {
    for _ in 0..160 {
        let decision = Driver::request(game, 1);
        let answer = match decision.reason {
            Reason::Priority if done(game) => return,
            Reason::Priority => mtg_witness::temporary::pass(&decision),
            Reason::Attackers => decision.attack(
                attack
                    .into_iter()
                    .map(|object| (object, PlayerId(1)))
                    .collect(),
            ),
            Reason::Blockers => decision.block(vec![]),
            _ => panic!("unexpected decision: {decision:?}"),
        };
        game.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("expected priority window at {:?}", game.turn());
}

fn resolve(game: &mut Game) {
    pass_until(game, None, |game| game.state.rules.stack.is_empty());
}

#[test]
fn blitzball_reads_the_damage_appearance_after_the_source_and_recipient_leave() {
    let definition = lowered(BLITZBALL);
    for (attacker, eligible) in [("Grizzly Bears", false), ("Kamahl, Pit Fighter", true)] {
        let mut game = Game::new(
            board(definition.clone())
                .seats(3)
                .permanent_or_hand("Blitzball", 0, 0, false)
                .permanent_or_hand(attacker, 0, 0, false)
                .permanent_or_hand("Unsummon", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Island", 6)
                .prepare(),
        );
        let ball = Driver::object(&game, 0);
        let source = Driver::object(&game, 1);
        let ability = Candidate::Action {
            action: Action::ActivateAbility {
                object: ball,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        };
        assert!(Driver::request(&mut game, 1).index(&ability).is_none());
        pass_until(&mut game, Some(source), |game| {
            game.turn().step == TurnStep::PostcombatMain
        });
        Driver::cast(&mut game, CardId(2));
        Driver::pick_object(&mut game, source);
        Driver::pay(&mut game, &[3]);
        resolve(&mut game);
        assert_eq!(
            game.zone(Driver::object(&game, 1)),
            Some(Zone::Hand { owner: PlayerId(0) })
        );
        game.concede(PlayerId(1)).unwrap();
        assert_eq!(
            Driver::request(&mut game, 1).index(&ability).is_some(),
            eligible
        );
        if eligible {
            Driver::action(
                &mut game,
                Action::ActivateAbility {
                    object: ball,
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            resolve(&mut game);
            assert_eq!(
                game.zone(Driver::object(&game, 0)),
                Some(Zone::Graveyard { owner: PlayerId(0) })
            );
        }
        assert_recoverable((&game).into());
    }
}

#[test]
fn shaman_reads_each_players_casts_in_the_previous_turn() {
    let definition = lowered(MONDRONEN_SHAMAN);
    for (face, aggregate) in [
        (&definition, HistoryAggregate::Count {}),
        (
            definition.face(CardFace::Back).unwrap(),
            HistoryAggregate::MaxCountPerPlayer {},
        ),
    ] {
        assert!(face.triggered.iter().any(|ability| {
            ability
                .condition
                .intervening_if()
                .and_then(mtg_contracts::kir::HistoryQuery::compared)
                .is_some_and(|(query, _, _)| {
                    query.window == HistoryWindow::PreviousTurn
                        && query.player == HistoryPlayer::Any
                        && matches!(query.event, HistoryEvent::Cast { .. })
                        && query.aggregate == aggregate
                })
        }));
    }
    for casts in [1, 2] {
        let mut game = Game::new(
            board(definition.clone())
                .seats(2)
                .permanent_or_hand("Mondronen Shaman", 0, 0, false)
                .permanent_or_hand("Sol Ring", 1, 1, true)
                .permanent_or_hand("Sol Ring", 1, 1, true)
                .permanent_or_hand("Forest", 1, 1, false)
                .libraries("Forest", 6)
                .prepare(),
        );
        pass_until(&mut game, None, |game| {
            game.turn().number == 2 && game.turn().step == TurnStep::PrecombatMain
        });
        assert_eq!(
            game.current(Driver::object(&game, 0)).unwrap().face(),
            CardFace::Back
        );
        for card in 1..=casts {
            Driver::cast(&mut game, CardId(card));
            Driver::pay(&mut game, &[if card == 1 { 3 } else { 1 }]);
            resolve(&mut game);
        }
        pass_until(&mut game, None, |game| {
            game.turn().number == 3 && game.turn().step == TurnStep::PrecombatMain
        });
        assert_eq!(
            game.current(Driver::object(&game, 0)).unwrap().face(),
            if casts == 2 {
                CardFace::Front
            } else {
                CardFace::Back
            }
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn independent_limits_still_report_the_printed_clause_that_blocks_the_card() {
    for (raw, expected_path, expected_reason) in [
        // CR 608.2h: "if it has two or more velocity counters" reads the
        // Vehicle itself, which no target slot binds.
        (DRAGSTER, "compose.control", "unbound_previous_card"),
        (DESECRATE_REALITY, "operand", "operand:target_filter:parity"),
        (
            ELDEST_REBORN,
            "composition",
            "unsupported kernel operation: move target destination at source block 2",
        ),
    ] {
        let result = mtg_witness::compile_pinned(raw);
        assert!(
            matches!(&result, CompileResult::Unsupported { path, reason } if path == expected_path && reason == expected_reason),
            "{result:?}"
        );
    }
}
