//! CR 400.6, 614.5–6, 616.1, 701.8, 702.27a, 716.3d.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

pub(super) const RIP: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");
const CAPSIZE: &str = record!("77637eff-2963-4402-88f3-ca346f762fc8");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const MODES: [TraceMode; 2] = [TraceMode::Off, TraceMode::Detailed];

fn board(records: &[&str]) -> Board {
    board_with(records, |_| {})
}

fn board_with(records: &[&str], customize: impl FnOnce(&mut Catalog)) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for record in records {
        let result = mtg_witness::compile_pinned(record);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("replacement witness rejected: {result:?}");
        };
        catalog.definitions.push(*definition);
    }
    customize(&mut catalog);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "cap21-move").step(TurnStep::PrecombatMain)
}

fn next(g: &mut Game, quantum: u64, leave_stack: bool) -> Decision<Rules> {
    for _ in 0..32 {
        let d = Driver::request(g, quantum);
        if d.reason != Reason::Priority || (!leave_stack && g.state.rules.stack.is_empty()) {
            return d;
        }
        let pass = mtg_witness::temporary::pass(&d);
        g.respond(d.player, d.id, pass).unwrap();
    }
    panic!("missing resolution decision")
}

fn pick_destination(g: &mut Game, d: &Decision<Rules>, destination: Zone, grants_play: bool) {
    pick(
        g,
        d,
        Candidate::Replacement {
            choice: ReplacementOption::Move {
                destination,
                grants_play,
            },
        },
    );
}

fn pick(g: &mut Game, d: &Decision<Rules>, candidate: Candidate<Rules>) {
    let answer = d
        .pick_one(&candidate)
        .unwrap_or_else(|error| panic!("{candidate:?}: {error}: {d:?}"));
    g.respond(d.player, d.id, answer).unwrap();
}

fn reject_forged_move_offer(g: &Game) {
    let raw = g.snapshot().unwrap();
    let mut snapshot: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let member = &mut snapshot["state"]["frame"]["order"]["request"]["choice"]["offer"]["member"];
    assert_eq!(member.as_u64(), Some(0));
    *member = 1.into();
    snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
    assert!(Game::restore(g.prepared.as_ref().clone(), &snapshot.to_string()).is_err());
}

#[test]
fn rest_in_peace_exiles_graveyards_and_replaces_the_actual_noncreature_departure() {
    for mode in MODES {
        for quantum in [1, u64::MAX] {
            let mut g = Game::with_trace(
                board(&[RIP])
                    .permanent_or_hand("Rest in Peace", 0, 0, true)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
                    .card("Sol Ring", 1, 1, Zone::Graveyard { owner: P1 })
                    .permanent_or_hand("Sol Ring", 1, 1, false)
                    .libraries("Island", 5)
                    .prepare(),
                mode,
            );
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &[1, 2]);
            assert_eq!(next(&mut g, quantum, false).reason, Reason::Priority);
            for card in 3..5 {
                assert_eq!(g.zone(Driver::object(&g, card)), Some(Zone::Exile));
            }
            assert_recoverable((&g).into());
            let ring = Driver::object(&g, 5);
            let rip = Driver::object(&g, 0);
            g.actual_journal = Some(Box::default());
            g.commit_batch(
                BatchCause::Fixture,
                EventGroup::Occurrence {
                    proposed: ProposedEvent::DestroyPermanent { object: ring },
                },
            )
            .unwrap();
            let journal = g.actual_journal.take().unwrap();
            let departure = journal
                .actuals
                .iter()
                .find(|actual| actual.departure().is_some())
                .unwrap();
            let movement = departure.zone_change().unwrap();
            assert_eq!(movement.previous, ring);
            assert_eq!(movement.destination, Zone::Exile);
            assert!(matches!(
                movement.redirect.as_ref().unwrap().applied.as_slice(),
                [MoveReplacementKey::Static {
                    source,
                    ability: 0,
                    ..
                }] if *source == rip
            ));
            assert_eq!(
                departure.lineage.as_ref().unwrap().applied_moves,
                movement.redirect.as_ref().unwrap().applied
            );
            g.validate_state().unwrap();
        }
    }
}

#[test]
fn redirected_mill_keeps_hidden_positions_private_and_retains_lineage() {
    let views = [["Sol Ring", "Grizzly Bears"], ["Grizzly Bears", "Sol Ring"]].map(|library| {
        let mut game = Game::new(
            board(&[RIP])
                .permanent_or_hand("Rest in Peace", 0, 0, false)
                .library_card(library[0], 1)
                .library_card(library[1], 1)
                .empty_libraries()
                .prepare(),
        );
        let cards = game.library_prefix(P1, &2.into()).unwrap();
        let batch = game
            .commit_batch(
                BatchCause::Fixture,
                EventGroup::Occurrence {
                    proposed: ProposedEvent::Mill {
                        player: P1,
                        count: 2.into(),
                        cards,
                    },
                },
            )
            .unwrap();
        let movements = &batch.occurrences[0].actual.movements;
        assert_eq!(movements.len(), 2);
        for movement in movements {
            let redirect = movement
                .redirect
                .as_ref()
                .expect("Rest in Peace replacement");
            assert_eq!(movement.destination, Zone::Exile);
            assert_eq!(redirect.proposed_destination, Zone::Graveyard { owner: P1 });
            assert_eq!(redirect.applied.len(), 1);
        }
        game.refresh_visibility().unwrap();
        [P0, P1].map(|seat| {
            let QueryResult::Complete(QueryValue::Observation(view)) =
                game.observe(seat, Budget::unlimited())
            else {
                panic!("missing redirected mill observation");
            };
            assert_eq!(view.view.players[1].exile.len(), 2);
            view
        })
    });
    assert_eq!(views[0], views[1]);
}

#[test]
fn buyback_and_graveyard_exile_are_distinct_choices_with_an_exact_receipt() {
    for mode in MODES {
        for quantum in [1, u64::MAX] {
            for destination in [Zone::Hand { owner: P0 }, Zone::Exile] {
                let mut fixture = board(&[RIP, CAPSIZE])
                    .permanent_or_hand("Capsize", 0, 0, true)
                    .permanent_or_hand("Rest in Peace", 1, 1, false)
                    .permanent_or_hand("Sol Ring", 1, 1, false);
                for _ in 0..6 {
                    fixture = fixture.permanent_or_hand("Island", 0, 0, false);
                }
                let mut g = Game::with_trace(fixture.libraries("Island", 5).prepare(), mode);
                let ring = Driver::object(&g, 2);
                Driver::cast(&mut g, CardId(0));
                let cost = Driver::request(&mut g, quantum);
                assert_eq!(cost.reason, Reason::AdditionalCosts);
                g.respond(
                    cost.player,
                    cost.id,
                    Answer::Pick {
                        picks: vec![vec![0]],
                    },
                )
                .unwrap();
                Driver::pick_object(&mut g, ring);
                Driver::pay(&mut g, &[3, 4, 5, 6, 7, 8]);
                let d = next(&mut g, quantum, true);
                assert_eq!(d.player, P0);
                assert!(matches!(d.reason, Reason::Replacement { .. }));
                assert_recoverable((&g).into());
                reject_forged_move_offer(&g);
                pick_destination(&mut g, &d, destination, false);
                assert_eq!(next(&mut g, quantum, false).reason, Reason::Priority);
                assert_eq!(g.zone(Driver::object(&g, 0)), Some(destination));
                assert_eq!(
                    g.zone(Driver::object(&g, 2)),
                    Some(Zone::Hand { owner: P1 })
                );
                assert_recoverable((&g).into());
            }
        }
    }
}

/// CR 702.84a and 903.9: the witness treats the Zombie as commander
/// to isolate competing unearth and command-zone replacements.
#[test]
fn an_unearthed_commander_reaches_exile_under_either_replacement_order() {
    for quantum in [1, u64::MAX] {
        for first in [Zone::Exile, Zone::Command { owner: P0 }] {
            let mut g = Game::new(
                board_with(&[DREGSCAPE_ZOMBIE], |catalog| {
                    let zombie = catalog
                        .definitions
                        .iter_mut()
                        .find(|definition| definition.name == "Dregscape Zombie")
                        .unwrap();
                    zombie.characteristics.legendary = true;
                    zombie.capabilities = zombie.requirements();
                })
                .card("Dregscape Zombie", 0, 0, Zone::Graveyard { owner: P0 })
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Unsummon", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .commander(CardId(0))
                .libraries("Island", 5)
                .prepare(),
            );
            let source = Driver::object(&g, 0);
            Driver::action(
                &mut g,
                Action::ActivateAbility {
                    object: source,
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            Driver::pay(&mut g, &[1]);
            assert_eq!(next(&mut g, quantum, false).reason, Reason::Priority);
            let unearthed = Driver::object(&g, 0);
            Driver::cast(&mut g, CardId(2));
            Driver::pick_object(&mut g, unearthed);
            Driver::pay(&mut g, &[3]);
            let order = next(&mut g, quantum, true);
            assert!(matches!(order.reason, Reason::Replacement { .. }));
            assert_recoverable((&g).into());
            g.actual_journal = Some(Box::default());
            pick_destination(&mut g, &order, first, false);
            let sba = next(&mut g, quantum, true);
            assert!(matches!(
                sba.reason,
                Reason::CommanderReturn {
                    destination: Zone::Exile,
                    ..
                }
            ));
            let journal = g.actual_journal.take().unwrap();
            let departure = journal
                .actuals
                .iter()
                .filter_map(Actual::zone_change)
                .find(|movement| movement.previous == unearthed)
                .unwrap();
            assert_eq!(departure.destination, Zone::Exile);
            let applied = &departure.redirect.as_ref().unwrap().applied;
            if first == Zone::Exile {
                assert_eq!(applied, &[MoveReplacementKey::ExileOnLeave]);
            } else {
                assert_eq!(
                    applied,
                    &[
                        MoveReplacementKey::Commander,
                        MoveReplacementKey::ExileOnLeave
                    ]
                );
            }
            assert_eq!(g.zone(departure.successor), Some(Zone::Exile));
            assert_recoverable((&g).into());
            pick(
                &mut g,
                &sba,
                Candidate::Flag {
                    flag: Flag::CommandZone,
                },
            );
            assert_eq!(next(&mut g, quantum, false).reason, Reason::Priority);
            assert_eq!(
                g.zone(Driver::object(&g, 0)),
                Some(Zone::Command { owner: P0 })
            );
            assert_recoverable((&g).into());
        }
    }
}
