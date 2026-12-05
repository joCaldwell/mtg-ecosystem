//! CR 601.2c, 608.2b–c, 700.2c–d and 707.10c:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_core::VisibleEntityTarget;

const PRIMAL: &str =
    include_str!("../../../../../tests/fixtures/cards/350f5c0a-563f-41c5-8f7b-10f409bb4d3b.json");
const KILL_MAIM_BURN: &str =
    include_str!("../../../../../tests/fixtures/cards/05c7d88d-c081-411b-a530-969b5816d792.json");
const TWINCAST: &str =
    include_str!("../../../../../tests/fixtures/cards/8f878efc-850f-43d2-a6fe-5ea8d1dd5afb.json");
const CASTER: PlayerId = PlayerId(0);
const OPPONENT: PlayerId = PlayerId(1);
const OTHER: PlayerId = PlayerId(2);
const RING: u32 = 6;
const BEARS: u32 = 7;
const BOLT: u32 = 8;
const FOUND: u32 = 9;
const PAIR_MASKS: [u8; 6] = [3, 5, 6, 9, 10, 12];

fn board(copy: bool) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [PRIMAL].into_iter().chain(copy.then_some(TWINCAST)) {
        let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw)
        else {
            panic!("modal fixture did not lower");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "primal-command")
        .seats(3)
        .step(TurnStep::PrecombatMain)
        .seed([7; 32])
        .permanent_or_hand("Primal Command", 0, 0, true)
}

fn game(copy: bool) -> Game {
    let mut b = board(copy);
    for _ in 0..5 {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    b = b
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .card("Lightning Bolt", 1, 1, Zone::Graveyard { owner: OPPONENT })
        .library_card("Grizzly Bears", 0);
    if copy {
        b = b
            .permanent_or_hand("Twincast", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false);
    }
    Game::with_trace(b.libraries("Forest", 3).prepare(), TraceMode::Detailed)
}

fn pick(g: &mut Game, d: &Decision<Rules>, candidate: Candidate<Rules>) {
    g.respond(d.player, d.id, d.pick_one(&candidate).unwrap())
        .unwrap();
}

fn choose_modes(g: &mut Game, mask: u8) -> Decision<Rules> {
    Driver::cast(g, CardId(0));
    let d = Driver::request(g, 1);
    assert_eq!(d.reason, Reason::ChooseModes);
    assert_eq!(
        d.candidates
            .iter()
            .map(|c| match c {
                Candidate::Modes { mask, .. } => *mask,
                _ => panic!("expected a mode pair"),
            })
            .collect::<Vec<_>>(),
        PAIR_MASKS
    );
    assert_recoverable_pending(g);
    let candidate = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Modes { mask: candidate, .. } if *candidate == mask))
        .unwrap();
    pick(g, &d, candidate.clone());
    let targets = Driver::request(g, 1);
    assert!(matches!(targets.reason, Reason::Targets { .. }));
    assert_recoverable_pending(g);
    targets
}

fn announce(g: &mut Game, d: &Decision<Rules>, chosen: &[Candidate<Rules>]) {
    let Shape::Pick { slots, rules } = &d.shape else {
        panic!("expected fixed target slots");
    };
    assert!(rules.is_empty());
    assert_eq!(slots.len(), chosen.len());
    for (slot, target) in slots.iter().zip(chosen) {
        assert_eq!((slot.min, slot.max), (1, 1));
        assert!(slot.allowed.contains(&d.index(target).unwrap()));
        for index in &slot.allowed {
            let candidate = &d.candidates[*index as usize];
            match target {
                Candidate::Player { .. } => assert!(matches!(candidate, Candidate::Player { .. })),
                Candidate::Object { .. } => {
                    assert!(matches!(candidate, Candidate::Object { object }
                    if *object != Driver::object(g, BEARS)))
                }
                _ => panic!("unexpected target"),
            }
        }
    }
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: chosen
                .iter()
                .map(|target| vec![d.index(target).unwrap()])
                .collect(),
        },
    )
    .unwrap();
    assert_recoverable_pending(g);
    Driver::pay(g, &[1, 2, 3, 4, 5]);
}

fn until_choice(g: &mut Game, quantum: u64) -> Decision<Rules> {
    loop {
        let d = Driver::request(g, quantum);
        if d.reason != Reason::Priority || g.state.rules.stack.is_empty() {
            return d;
        }
        Driver::pass(g);
    }
}

fn shuffles(g: &Game, seat: PlayerId) -> u64 {
    g.state.rules.match_state.as_ref().unwrap().library_shuffles[usize::from(seat.0)]
}

#[test]
fn primal_command_selected_programs_keep_the_printed_target_occurrences() {
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(PRIMAL)
    else {
        panic!("modal fixture did not lower");
    };
    let modal = definition.modal_spell.unwrap();
    for (mask, selections) in [
        (3, &["line:1:1", "line:2:2"][..]),
        (5, &["line:1:1", "line:3:1"][..]),
        (6, &["line:2:2", "line:3:1"][..]),
        (9, &["line:1:1"][..]),
        (10, &["line:2:2"][..]),
        (12, &["line:3:1"][..]),
    ] {
        let program = &modal.selections[&mask];
        assert!(
            program
                .targets
                .iter()
                .map(|s| s.selection_id.as_str())
                .eq(selections.iter().copied())
        );
        assert!(
            program
                .targets
                .iter()
                .map(|s| s.slot)
                .eq(0..selections.len() as u32)
        );
        assert_eq!(program.uses_mixed_entity_targets(), matches!(mask, 3 | 6));
    }
}

#[test]
fn primal_command_resolves_each_printed_pair_in_order() {
    for (mask, life_target) in PAIR_MASKS
        .into_iter()
        .map(|mask| (mask, OTHER))
        .chain([(5, OPPONENT)])
    {
        let mut g = game(false);
        let ring_id = Driver::object(&g, RING);
        let mut expected_life = g.state.rules.players[life_target.0 as usize].life.clone();
        let d = choose_modes(&mut g, mask);
        let player = |player| Candidate::Player { player };
        let ring = Candidate::Object { object: ring_id };
        let targets = match mask {
            3 => vec![player(life_target), ring],
            5 => vec![player(life_target), player(OPPONENT)],
            6 => vec![ring, player(OPPONENT)],
            9 => vec![player(life_target)],
            10 => vec![ring],
            12 => vec![player(OPPONENT)],
            _ => unreachable!(),
        };
        announce(&mut g, &d, &targets);
        if mask & 8 != 0 {
            let search = until_choice(&mut g, 1);
            assert_eq!(
                (search.player, &search.reason),
                (CASTER, &Reason::SearchLibrary)
            );
            assert_recoverable_pending(&g);
            let found = Driver::object(&g, FOUND);
            pick(&mut g, &search, Candidate::Object { object: found });
            assert_eq!(until_choice(&mut g, 1).reason, Reason::Priority);
            assert_eq!(
                g.zone(Driver::object(&g, FOUND)),
                Some(Zone::Hand { owner: CASTER })
            );
            assert!(g.trace().occurrences().any(|row| matches!(
                row.proposed,
                ProposedEvent::RevealFound { .. }
            ) && row.actual.objects.contains(&found)));
            assert_eq!(shuffles(&g, CASTER), 1);
        } else {
            assert_eq!(until_choice(&mut g, 1).reason, Reason::Priority);
            assert_eq!(shuffles(&g, CASTER), 0);
        }
        assert!(g.state.rules.stack.is_empty());
        if mask & 1 != 0 {
            expected_life.add(&Quantity::from(7));
        }
        assert_eq!(
            g.state.rules.players[life_target.0 as usize].life,
            expected_life
        );
        let opponent_library = &g.state.rules.libraries[&OPPONENT];
        assert_eq!(opponent_library.contains(&CardId(BOLT)), mask & 4 != 0);
        assert_eq!(opponent_library.contains(&CardId(RING)), mask & 2 != 0);
        assert_eq!(shuffles(&g, OPPONENT), u64::from(mask & 4 != 0));
        if mask == 6 {
            let trace: Vec<_> = g.trace().occurrences().collect();
            let placed = trace
                .iter()
                .position(|row| {
                    matches!(row.proposed,
                ProposedEvent::PutOnTopOwnerLibrary { object }
                    if object == ring_id)
                })
                .unwrap();
            let shuffled = trace
                .iter()
                .position(|row| {
                    matches!(
                        row.proposed,
                        ProposedEvent::ShuffleLibrary { player: OPPONENT }
                    )
                })
                .unwrap();
            assert!(placed < shuffled);
            assert_ne!(
                opponent_library.first(),
                Some(&CardId(RING)),
                "ring placed on top must participate in the subsequent seeded shuffle"
            );
        } else if mask & 2 != 0 {
            assert_eq!(opponent_library.first(), Some(&CardId(RING)));
        }
        assert_recoverable((&g).into());
    }
}

#[test]
fn primal_command_omits_pairs_without_a_legal_noncreature_permanent() {
    let mut b = board(false);
    for _ in 0..5 {
        b = b.permanent_or_hand("Birds of Paradise", 0, 0, false);
    }
    let mut g = Game::new(b.libraries("Forest", 2).prepare());
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.reason, Reason::ChooseModes);
    assert!(
        d.candidates
            .iter()
            .map(|c| match c {
                Candidate::Modes { mask, .. } => *mask,
                _ => panic!("expected a mode pair"),
            })
            .eq([5, 9, 12])
    );
    assert_recoverable((&g).into());
}

#[test]
fn primal_command_rechecks_each_selected_target() {
    for life_target in [OTHER, OPPONENT] {
        let mut g = game(false);
        let mut expected = g.state.rules.players[life_target.0 as usize].life.clone();
        let d = choose_modes(&mut g, 3);
        let ring = Driver::object(&g, RING);
        announce(
            &mut g,
            &d,
            &[
                Candidate::Player {
                    player: life_target,
                },
                Candidate::Object { object: ring },
            ],
        );
        g.concede(OPPONENT).unwrap();
        assert_eq!(until_choice(&mut g, 1).reason, Reason::Priority);
        assert!(g.state.rules.stack.is_empty());
        assert!(g.object_id(CardId(RING)).is_none());
        if life_target == OTHER {
            expected.add(&Quantity::from(7));
        }
        assert_eq!(g.state.rules.players[life_target.0 as usize].life, expected);
        assert_recoverable((&g).into());
    }
}

#[test]
fn kill_maim_burn_resolves_each_mixed_selection() {
    let mtg_compiler::CompileResult::Lowered { definition } =
        mtg_witness::compile_pinned(KILL_MAIM_BURN)
    else {
        panic!("Kill! Maim! Burn! did not lower");
    };
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let prepared = Board::new(catalog, "kill-maim-burn")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Kill! Maim! Burn!", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .libraries("Forest", 3)
        .prepare();

    for mask in [5, 6, 7] {
        let mut g = Game::new(prepared.clone());
        let mut life = g.state.rules.players[1].life.clone();
        life.subtract(&3.into());
        Driver::cast(&mut g, CardId(0));
        let modes = Driver::request(&mut g, 1);
        assert_eq!(modes.reason, Reason::ChooseModes);
        let mode = modes
            .candidates
            .iter()
            .find(|candidate| matches!(candidate, Candidate::Modes { mask: m, .. } if *m == mask))
            .unwrap();
        pick(&mut g, &modes, mode.clone());
        let targets = Driver::request(&mut g, 1);
        assert!(matches!(targets.reason, Reason::Targets { .. }));
        let picks = [
            Candidate::Object {
                object: Driver::object(&g, RING),
            },
            Candidate::Object {
                object: Driver::object(&g, BEARS),
            },
            Candidate::Player { player: OPPONENT },
        ]
        .iter()
        .enumerate()
        .filter(|(index, _)| mask & (1 << index) != 0)
        .map(|(_, candidate)| vec![targets.index(candidate).unwrap()])
        .collect();
        g.respond(targets.player, targets.id, Answer::Pick { picks })
            .unwrap();
        Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
        assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
        assert_recoverable_pending(&g);

        assert_eq!(until_choice(&mut g, 1).reason, Reason::Priority);
        assert!(g.state.rules.stack.is_empty());
        assert_eq!(g.state.rules.players[1].life, life);
        for (card, destroy) in [(RING, mask & 1 != 0), (BEARS, mask & 2 != 0)] {
            let expected = if destroy {
                Zone::Graveyard { owner: OPPONENT }
            } else {
                Zone::Battlefield
            };
            assert_eq!(g.zone(Driver::object(&g, card)), Some(expected));
        }
        assert_recoverable((&g).into());
    }
}

#[test]
fn primal_command_copy_keeps_modes_and_retargets_each_slot_by_its_spec() {
    let mut g = game(true);
    let ring = Driver::object(&g, RING);
    let forest = Driver::object(&g, 1);
    let bears = Driver::object(&g, BEARS);
    let d = choose_modes(&mut g, 3);
    announce(
        &mut g,
        &d,
        &[
            Candidate::Player { player: OTHER },
            Candidate::Object { object: ring },
        ],
    );
    let original = g.state.rules.stack.last().unwrap().id;
    Driver::cast(&mut g, CardId(10));
    let select = Driver::request(&mut g, 1);
    pick(&mut g, &select, Candidate::Stack { stack: original });
    Driver::pay(&mut g, &[11, 12]);
    let players = until_choice(&mut g, 1);
    assert_eq!(players.reason, Reason::ResolveEntityChoice);
    assert!(
        players
            .candidates
            .iter()
            .all(|c| matches!(c, Candidate::Player { .. }))
    );
    assert_recoverable_pending(&g);
    pick(&mut g, &players, Candidate::Player { player: CASTER });
    let permanents = Driver::request(&mut g, 1);
    assert_eq!(permanents.reason, Reason::ResolveEntityChoice);
    assert!(
        permanents
            .candidates
            .iter()
            .all(|c| matches!(c, Candidate::Object { object }
        if *object != bears))
    );
    assert_recoverable_pending(&g);
    pick(&mut g, &permanents, Candidate::Object { object: forest });
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.reason, Reason::Priority);
    let copy = g.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, original);
    assert_eq!(copy.mode_mask, Some(3));
    assert_eq!(
        copy.entity_targets,
        [
            TargetEntity::Player { player: CASTER },
            TargetEntity::Object { object: forest },
        ]
    );
    assert_recoverable_pending(&g);
    let before = [CASTER, OTHER].map(|p| g.state.rules.players[p.0 as usize].life.clone());
    assert_eq!(until_choice(&mut g, 1).reason, Reason::Priority);
    assert_eq!(g.state.rules.libraries[&CASTER].first(), Some(&CardId(1)));
    assert_eq!(
        g.state.rules.libraries[&OPPONENT].first(),
        Some(&CardId(RING))
    );
    for (seat, mut expected) in [CASTER, OTHER].into_iter().zip(before) {
        expected.add(&Quantity::from(7));
        assert_eq!(g.state.rules.players[seat.0 as usize].life, expected);
    }
    assert_recoverable((&g).into());
}

#[test]
fn primal_command_restore_checks_the_mixed_tuple_and_handles() {
    let mut g = game(false);
    let ring = Driver::object(&g, RING);
    let d = choose_modes(&mut g, 3);
    announce(
        &mut g,
        &d,
        &[
            Candidate::Player { player: OTHER },
            Candidate::Object { object: ring },
        ],
    );
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    let QueryResult::Complete(QueryValue::Observation(view)) =
        g.observe(OPPONENT, Budget::unlimited())
    else {
        panic!("missing public announcement");
    };
    let entry = view.view.stack.last().unwrap();
    assert_eq!(entry.mode_mask, Some(3));
    assert!(entry.targets.is_empty() && entry.player_targets.is_empty());
    assert!(matches!(entry.entity_targets.as_slice(),
        [VisibleEntityTarget::Player { player: OTHER }, VisibleEntityTarget::Object { object }]
            if object.current.is_some()));
    let snapshot = g.snapshot().unwrap();
    assert_restorable(&g);
    for (change, reason) in [
        (0, "snapshot mixed entity target slot invariant"),
        (1, "snapshot mixed entity target count invariant"),
        (2, "snapshot entity binding invariant"),
        (3, "snapshot mixed entity target handle invariant"),
    ] {
        let mut forged: Snapshot = serde_json::from_str(&snapshot).unwrap();
        let entry = forged.state.rules.stack.last_mut().unwrap();
        match change {
            0 => {
                entry.entity_targets.swap(0, 1);
                for row in &mut entry.announced_entity_targets {
                    row.swap(0, 1);
                }
            }
            1 => {
                entry.entity_targets.pop();
                for row in &mut entry.announced_entity_targets {
                    row.pop();
                }
            }
            2 => {
                entry
                    .entity_targets
                    .push(TargetEntity::Player { player: CASTER });
                for row in &mut entry.announced_entity_targets {
                    row.push(None);
                }
            }
            3 => {
                entry.announced_entity_targets[0][1] = entry.announced_entity_targets[1][1].clone()
            }
            _ => unreachable!(),
        }
        forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
        let error = Game::restore(
            g.prepared.as_ref().clone(),
            &mtg_contracts::canonical(&forged).unwrap(),
        )
        .err()
        .expect("forged target tuple restored");
        assert!(error.contains(reason), "{change}: {error}");
    }
}
