//! CR 115.7, 115.8, 707.10 and 702.21a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const REDIRECT: &str = record!("74a7d880-5a49-412b-af4d-0b4cdb8453ee");
const SHUNT: &str = record!("e714bcfb-b451-4b7b-ab60-4cb845c75647");
const WILD_RICOCHET: &str = record!("8c35fd11-be45-4984-bd83-6e4f3fbc47a9");
const WICKED_PACT: &str = record!("39e21a5a-b278-478a-854c-17695c0f6246");
const BY_FORCE: &str = record!("7ce950fb-e065-45d3-aeff-f8c475460754");
const GUARD: &str = record!("b68cf4e6-205e-40b6-b28b-f4b7d8af7017");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const UNSUBSTANTIATE: &str = record!("c387f46f-ad91-4964-8dc6-acefe537fe3c");
const GRAPESHOT: &str = record!("ebd2d760-5ad8-4027-b124-171822f3edfe");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const PRIMAL_COMMAND: &str = record!("350f5c0a-563f-41c5-8f7b-10f409bb4d3b");
const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const Q: u64 = 1;

fn catalog(records: &[&str]) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for record in records {
        let result = mtg_witness::compile_pinned(record);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("retarget fixture did not lower: {result:?}");
        };
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

fn board(records: &[&str], seats: u8) -> Board {
    Board::new(catalog(records), "retarget")
        .step(TurnStep::PrecombatMain)
        .seats(seats)
}

fn game(board: Board) -> Game {
    Game::with_trace(board.libraries("Forest", 8).prepare(), TraceMode::Detailed)
}

fn top(g: &Game) -> &StackInstance {
    g.state.rules.stack.last().unwrap()
}

fn priority(g: &mut Game, seat: PlayerId) -> Decision<Rules> {
    for _ in 0..g.live_players().len() {
        let request = Driver::request(g, Q);
        assert_eq!(request.reason, Reason::Priority);
        if request.player == seat {
            return request;
        }
        Driver::pass(g);
    }
    panic!("{seat:?} did not receive priority");
}

fn resolving(g: &mut Game) -> Decision<Rules> {
    let resolving = top(g).id;
    for _ in 0..=g.live_players().len() {
        let d = Driver::request(g, Q);
        if d.reason != Reason::Priority
            || g.state
                .rules
                .stack
                .last()
                .is_none_or(|entry| entry.id != resolving)
        {
            return d;
        }
        Driver::pass(g);
    }
    panic!("{resolving:?} did not resolve");
}

fn object(g: &Game, card: u32) -> Candidate<Rules> {
    Candidate::Object {
        object: Driver::object(g, card),
    }
}

fn stack(stack: StackId) -> Candidate<Rules> {
    Candidate::Stack { stack }
}

fn picks(d: &Decision<Rules>, slots: &[&[Candidate<Rules>]]) -> Answer {
    Answer::Pick {
        picks: slots
            .iter()
            .map(|slot| {
                slot.iter()
                    .map(|candidate| {
                        d.index(candidate)
                            .unwrap_or_else(|| panic!("{candidate:?} missing from {d:?}"))
                    })
                    .collect()
            })
            .collect(),
    }
}

fn answer(g: &mut Game, d: &Decision<Rules>, slots: &[&[Candidate<Rules>]]) {
    g.respond(d.player, d.id, picks(d, slots)).unwrap();
}

fn cast_target(g: &mut Game, card: u32, target: Candidate<Rules>, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    let d = Driver::request(g, Q);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    answer(g, &d, &[&[target]]);
    Driver::pay(g, lands);
}

fn recover(g: &Game) {
    assert_restorable(g);
    assert_recoverable_pending(g);
}

#[test]
fn redirect_changes_a_mixed_modal_tuple_without_changing_its_modes() {
    let mut b = board(&[REDIRECT, PRIMAL_COMMAND], 2)
        .permanent_or_hand("Primal Command", 0, 0, true)
        .permanent_or_hand("Redirect", 1, 1, true)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .permanent_or_hand("Sol Ring", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    for _ in 0..5 {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    let mut g = game(
        b.permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    let player0 = Candidate::Player { player: P0 };
    let player1 = Candidate::Player { player: P1 };
    let ring0 = object(&g, 2);
    let ring1 = object(&g, 3);
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, Q);
    let modes = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Modes { mask: 3, .. }))
        .unwrap();
    answer(&mut g, &d, &[std::slice::from_ref(modes)]);
    let d = Driver::request(&mut g, Q);
    answer(&mut g, &d, &[&[player0], &[ring0]]);
    Driver::pay(&mut g, &[5, 6, 7, 8, 9]);
    let affected = top(&g).id;
    let modes = top(&g).mode_mask;
    let mut expected_life = g.state.rules.players[1].life.clone();
    expected_life.add(&Quantity::from(7));
    priority(&mut g, P1);
    cast_target(&mut g, 1, stack(affected), &[10, 11]);
    let d = resolving(&mut g);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    assert_eq!(d.player, P1);
    assert!(d.index(&object(&g, 4)).is_none());
    answer(&mut g, &d, &[&[player1], &[ring1]]);
    recover(&g);
    assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
    assert_eq!(top(&g).id, affected);
    assert_eq!(top(&g).mode_mask, modes);
    recover(&g);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    assert_eq!(g.state.rules.players[1].life, expected_life);
    assert_eq!(g.state.rules.objects[&CardId(2)].zone, Zone::Battlefield);
    assert_eq!(
        g.state.rules.objects[&CardId(3)].zone,
        Zone::Library { owner: P1 }
    );
}

#[test]
fn separate_damage_occurrences_keep_their_allocation_and_count_repeated_targets() {
    use mtg_contracts::kir::{DamageTo, Ref, Tiers, definition_tiers};

    let mut catalog = catalog(&[REDIRECT, SHUNT]);
    let bolt = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Lightning Bolt")
        .unwrap();
    bolt.name = "Separate damage occurrences".into();
    bolt.source_labels = None;
    let program = bolt.spell.as_mut().unwrap();
    let mut second = program.targets[0].clone();
    second.slot = 1;
    second.selection_id = "second_target".into();
    program.targets.push(second);
    program.instructions = [2, 1]
        .into_iter()
        .enumerate()
        .map(|(slot, amount)| {
            Instruction::act(
                Verb::Damage {
                    source: Ref::Source,
                    to: DamageTo::Ref {
                        who: Ref::Target { slot: slot as u32 },
                    },
                    amount: Amount::fixed(amount),
                },
                0,
            )
        })
        .collect();
    bolt.capabilities = bolt.requirements();
    assert_eq!(definition_tiers(bolt).unwrap(), Tiers::SEARCH_HOSTING);
    let mut g = game(
        Board::new(catalog, "retarget-independent-occurrences")
            .step(TurnStep::PrecombatMain)
            .seats(2)
            .permanent_or_hand("Separate damage occurrences", 0, 0, true)
            .permanent_or_hand("Redirect", 1, 1, true)
            .permanent_or_hand("Shunt", 1, 1, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false),
    );
    let p0 = Candidate::Player { player: P0 };
    let p1 = Candidate::Player { player: P1 };
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, Q);
    let repeated = std::slice::from_ref(&p0);
    answer(&mut g, &d, &[repeated, repeated]);
    Driver::pay(&mut g, &[3]);
    let original = top(&g).id;
    let d = priority(&mut g, P1);
    assert!(!d.candidates.contains(&Candidate::Action {
        action: Action::Cast {
            card: Driver::object(&g, 2)
        },
    }));
    cast_target(&mut g, 1, stack(original), &[4, 5]);
    let d = resolving(&mut g);
    let Shape::Pick { rules, .. } = &d.shape else {
        panic!("{d:?}");
    };
    assert!(rules.is_empty());
    let before = g.snapshot().unwrap();
    for (pair, loss) in [
        ([p0.clone(), p0.clone()], [3, 0]),
        ([p0.clone(), p1.clone()], [2, 1]),
        ([p1.clone(), p0.clone()], [1, 2]),
    ] {
        let mut branch = restore_snapshot(&g, &before);
        let mut expected = [P0, P1].map(|p| branch.state.rules.players[p.0 as usize].life.clone());
        for (life, delta) in expected.iter_mut().zip(loss) {
            life.subtract(&Quantity::from(delta));
        }
        answer(
            &mut branch,
            &d,
            &[
                std::slice::from_ref(&pair[0]),
                std::slice::from_ref(&pair[1]),
            ],
        );
        recover(&branch);
        assert_eq!(Driver::request(&mut branch, Q).reason, Reason::Priority);
        assert_eq!(top(&branch).id, original);
        assert_eq!(resolving(&mut branch).reason, Reason::Priority);
        let actual = [P0, P1].map(|p| branch.state.rules.players[p.0 as usize].life.clone());
        assert_eq!(actual, expected);
    }
}

#[test]
fn redirect_reorders_a_counted_tuple_and_keeps_only_a_finished_distinct_assignment() {
    let mut g = game(
        board(&[REDIRECT, WICKED_PACT], 2)
            .permanent_or_hand("Wicked Pact", 0, 0, true)
            .permanent_or_hand("Redirect", 1, 1, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 1, 1, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    let a = Driver::object(&g, 2);
    let b = Driver::object(&g, 3);
    let first = object(&g, 2);
    let second = object(&g, 3);
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, Q);
    answer(&mut g, &d, &[&[first.clone(), second.clone()]]);
    Driver::pay(&mut g, &[4, 5, 6]);
    let spell = top(&g).id;
    priority(&mut g, P1);
    cast_target(&mut g, 1, stack(spell), &[7, 8]);
    let d = resolving(&mut g);
    assert_eq!((d.player, &d.reason), (P1, &Reason::ResolveEntityChoice));
    let duplicate = std::slice::from_ref(&first);
    assert!(
        g.respond(d.player, d.id, picks(&d, &[duplicate, duplicate]))
            .is_err()
    );
    recover(&g);
    let initial = g.snapshot().unwrap();
    for swap in [false, true] {
        let mut branch = restore_snapshot(&g, &initial);
        let pair = if swap {
            [&second, &first]
        } else {
            [&first, &second]
        };
        answer(
            &mut branch,
            &d,
            &[std::slice::from_ref(pair[0]), std::slice::from_ref(pair[1])],
        );
        recover(&branch);
        assert_eq!(Driver::request(&mut branch, Q).reason, Reason::Priority);
        assert_eq!(top(&branch).id, spell);
        assert_eq!(
            top(&branch).targets,
            if swap { vec![b, a] } else { vec![a, b] }
        );
        recover(&branch);
        assert_eq!(resolving(&mut branch).reason, Reason::Priority);
        assert_eq!(
            branch.state.rules.objects[&CardId(2)].zone,
            Zone::Graveyard { owner: P0 }
        );
        assert_eq!(
            branch.state.rules.objects[&CardId(3)].zone,
            Zone::Graveyard { owner: P1 }
        );
    }
}

#[test]
fn shunt_counts_each_announced_artifact_even_after_one_leaves() {
    let p2 = PlayerId(2);
    for x in 0..=2u32 {
        let mut g = game(
            board(&[BY_FORCE, SHUNT], 3)
                .permanent_or_hand("By Force", 0, 0, true)
                .permanent_or_hand("Shunt", 1, 1, true)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Sol Ring", 1, 1, false)
                .permanent_or_hand("Sol Ring", 2, 2, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Mountain", 1, 1, false)
                .permanent_or_hand("Mountain", 1, 1, false)
                .permanent_or_hand("Mountain", 1, 1, false),
        );
        Driver::cast(&mut g, CardId(0));
        let d = Driver::request(&mut g, Q);
        assert_eq!(d.reason, Reason::AnnounceX);
        g.respond(
            d.player,
            d.id,
            Answer::Number {
                value: i64::from(x).into(),
            },
        )
        .unwrap();
        let d = Driver::request(&mut g, Q);
        let targets = [object(&g, 2), object(&g, 4)];
        answer(&mut g, &d, &[&targets[..x as usize]]);
        Driver::pay(&mut g, &[5, 6, 7][..x as usize + 1]);
        let by_force = top(&g).id;
        if x == 2 {
            g.concede(p2).unwrap();
        }
        let d = priority(&mut g, P1);
        let action = Candidate::Action {
            action: Action::Cast {
                card: Driver::object(&g, 1),
            },
        };
        assert_eq!(d.candidates.contains(&action), x == 1);
        if x == 1 {
            cast_target(&mut g, 1, stack(by_force), &[8, 9, 10]);
            let d = resolving(&mut g);
            assert_eq!(d.reason, Reason::ResolveEntityChoice);
            assert!(
                !d.candidates.contains(&object(&g, 2)),
                "change is mandatory"
            );
            let replacement = object(&g, 3);
            answer(&mut g, &d, &[&[replacement]]);
            recover(&g);
            Driver::request(&mut g, Q);
            assert_eq!(top(&g).x, Some(1.into()));
            assert_eq!(top(&g).targets, vec![Driver::object(&g, 3)]);
            recover(&g);
        }
    }
}

#[test]
fn shunt_keeps_the_only_target_without_asking_for_it() {
    let mut g = game(
        board(&[BY_FORCE, SHUNT], 2)
            .permanent_or_hand("By Force", 0, 0, true)
            .permanent_or_hand("Shunt", 1, 1, true)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false),
    );
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, Q);
    g.respond(d.player, d.id, Answer::Number { value: 1.into() })
        .unwrap();
    let d = Driver::request(&mut g, Q);
    let target = object(&g, 2);
    answer(&mut g, &d, &[&[target]]);
    Driver::pay(&mut g, &[3, 4]);
    let affected = top(&g).id;
    priority(&mut g, P1);
    cast_target(&mut g, 1, stack(affected), &[5, 6, 7]);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    assert_eq!(top(&g).id, affected);
    assert_eq!(top(&g).targets, vec![Driver::object(&g, 2)]);
    recover(&g);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    assert_eq!(
        g.state.rules.objects[&CardId(2)].zone,
        Zone::Graveyard { owner: P0 }
    );
}

#[test]
fn wild_ricochet_copies_the_changed_targets_of_the_live_spell() {
    let mut g = game(
        board(&[WILD_RICOCHET, SHUNT], 2)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Wild Ricochet", 1, 1, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .permanent_or_hand("Shunt", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    );
    let first = object(&g, 2);
    let second = object(&g, 3);
    cast_target(&mut g, 0, first, &[4]);
    let spell = top(&g).id;
    priority(&mut g, P1);
    cast_target(&mut g, 1, stack(spell), &[5, 6, 7, 8]);
    let d = resolving(&mut g);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    answer(&mut g, &d, &[std::slice::from_ref(&second)]);
    let d = Driver::request(&mut g, Q);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    recover(&g);
    answer(&mut g, &d, &[&[]]);
    assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
    let [original, copy] = &g.state.rules.stack[..] else {
        panic!("expected original and copy");
    };
    assert_eq!(original.id, spell);
    assert_eq!(original.targets, vec![Driver::object(&g, 3)]);
    assert_eq!(copy.targets, original.targets);
    assert_eq!(copy.controller, P1);
    let copied = copy.id;
    recover(&g);

    priority(&mut g, P0);
    cast_target(&mut g, 9, stack(copied), &[10, 11, 12]);
    let d = resolving(&mut g);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    let bears = object(&g, 2);
    answer(&mut g, &d, &[&[bears]]);
    assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
    assert_eq!(top(&g).id, copied);
    recover(&g);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    assert_eq!(top(&g).id, spell);
    assert_eq!(
        g.state.rules.objects[&CardId(2)].zone,
        Zone::Hand { owner: P0 }
    );
    recover(&g);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    assert_eq!(
        g.state.rules.objects[&CardId(3)].zone,
        Zone::Hand { owner: P1 }
    );
    recover(&g);
}

#[test]
fn redirect_evaluates_control_relative_to_the_affected_spell() {
    use mtg_contracts::{
        TargetDomain,
        kir::{Tiers, definition_tiers},
    };

    let mut catalog = catalog(&[REDIRECT]);
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Unsummon")
        .unwrap();
    spell.name = "Return a creature you control".into();
    spell.source_labels = None;
    spell.spell.as_mut().unwrap().targets[0].domain = TargetDomain::ControlledBattlefieldPermanent;
    spell.capabilities = spell.requirements();
    assert_eq!(definition_tiers(spell).unwrap(), Tiers::SEARCH_HOSTING);
    let mut g = game(
        Board::new(catalog, "retarget-affected-controller")
            .step(TurnStep::PrecombatMain)
            .seats(2)
            .permanent_or_hand("Return a creature you control", 0, 0, true)
            .permanent_or_hand("Redirect", 1, 1, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    let original = object(&g, 2);
    cast_target(&mut g, 0, original, &[5]);
    let affected = top(&g).id;
    priority(&mut g, P1);
    cast_target(&mut g, 1, stack(affected), &[6, 7]);
    let d = resolving(&mut g);
    assert_eq!((d.player, &d.reason), (P1, &Reason::ResolveEntityChoice));
    assert!(!d.candidates.contains(&object(&g, 4)));
    let new = object(&g, 3);
    answer(&mut g, &d, &[&[new]]);
    recover(&g);
    assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    assert_eq!(
        g.state.rules.objects[&CardId(3)].zone,
        Zone::Hand { owner: P0 }
    );
}

#[test]
fn ward_uses_the_affected_spell_controller_for_both_match_and_payment() {
    for opposing_spell in [false, true] {
        let guard_owner = if opposing_spell { 1 } else { 0 };
        let mut g = game(
            board(&[REDIRECT, GUARD], 2)
                .permanent_or_hand("Unsummon", 0, 0, true)
                .permanent_or_hand("Redirect", 1, 1, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Tomakul Honor Guard", guard_owner, guard_owner, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 1, 1, false)
                .permanent_or_hand("Island", 1, 1, false),
        );
        let bears = object(&g, 2);
        let guard = object(&g, 3);
        cast_target(&mut g, 0, bears, &[4]);
        let spell = top(&g).id;
        priority(&mut g, P1);
        cast_target(&mut g, 1, stack(spell), &[5, 6]);
        let d = resolving(&mut g);
        assert_eq!(d.reason, Reason::ResolveEntityChoice);
        answer(&mut g, &d, &[&[guard]]);
        assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
        recover(&g);
        assert_eq!(
            g.state.rules.stack.len(),
            if opposing_spell { 2 } else { 1 }
        );
        if opposing_spell {
            let d = resolving(&mut g);
            assert_eq!((d.player, &d.reason), (P0, &Reason::OptionalEffect));
            let decline = d
                .pick_one(&Candidate::Flag {
                    flag: Flag::Decline,
                })
                .unwrap();
            g.respond(d.player, d.id, decline).unwrap();
            assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
            assert!(g.state.rules.stack.is_empty());
            assert_eq!(g.state.rules.objects[&CardId(3)].zone, Zone::Battlefield);
        } else {
            assert_eq!(resolving(&mut g).reason, Reason::Priority);
            assert_eq!(
                g.state.rules.objects[&CardId(3)].zone,
                Zone::Hand { owner: P0 }
            );
        }
        assert_recoverable((&g).into());
    }
}

#[test]
fn redirect_can_choose_a_newer_stack_spell_and_never_offers_the_spell_it_changes() {
    let mut g = game(
        board(&[REDIRECT, COUNTERSPELL, THINK_TWICE], 2)
            .permanent_or_hand("Think Twice", 0, 0, true)
            .permanent_or_hand("Counterspell", 1, 1, true)
            .permanent_or_hand("Think Twice", 0, 0, true)
            .permanent_or_hand("Redirect", 1, 1, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[4, 5]);
    let first = top(&g).id;
    priority(&mut g, P1);
    cast_target(&mut g, 1, stack(first), &[8, 9]);
    let counter = top(&g).id;
    priority(&mut g, P0);
    Driver::cast(&mut g, CardId(2));
    Driver::pay(&mut g, &[6, 7]);
    let newer = top(&g).id;
    priority(&mut g, P1);
    cast_target(&mut g, 3, stack(counter), &[10, 11]);
    let d = resolving(&mut g);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    assert!(!d.candidates.contains(&stack(counter)));
    answer(&mut g, &d, &[&[stack(newer)]]);
    assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
    recover(&g);
    assert_eq!(
        g.state
            .rules
            .stack
            .iter()
            .find(|entry| entry.id == counter)
            .unwrap()
            .stack_targets,
        vec![newer]
    );
    rejects_forged_target_updates(&g, counter);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    recover(&g);
    assert_eq!(top(&g).id, counter);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    assert_eq!(top(&g).id, first);
    assert_recoverable((&g).into());
}

#[test]
fn redirect_switches_the_target_branch_of_unsubstantiate() {
    let mut g = game(
        board(&[REDIRECT, UNSUBSTANTIATE, THINK_TWICE], 2)
            .permanent_or_hand("Think Twice", 0, 0, true)
            .permanent_or_hand("Unsubstantiate", 1, 1, true)
            .permanent_or_hand("Redirect", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[5, 6]);
    let spell = top(&g).id;
    priority(&mut g, P1);
    cast_target(&mut g, 1, stack(spell), &[9, 10]);
    let unsubstantiate = top(&g).id;
    priority(&mut g, P0);
    cast_target(&mut g, 2, stack(unsubstantiate), &[7, 8]);
    let d = resolving(&mut g);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    assert!(!d.candidates.contains(&object(&g, 4)), "creature arm");
    let bears = object(&g, 3);
    answer(&mut g, &d, &[&[bears]]);
    assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
    recover(&g);
    assert_eq!(top(&g).id, unsubstantiate);
    assert!(top(&g).stack_targets.is_empty());
    assert_eq!(top(&g).targets, vec![Driver::object(&g, 3)]);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    assert_eq!(top(&g).id, spell);
    assert_eq!(
        g.state.rules.objects[&CardId(3)].zone,
        Zone::Hand { owner: P0 }
    );
    assert_recoverable((&g).into());
}

#[test]
fn cast_trigger_copies_the_updated_target_while_live_or_from_last_known_information() {
    use mtg_contracts::kir::Node;
    use mtg_contracts::kir::{Tiers, definition_tiers};
    let mut catalog = catalog(&[REDIRECT, GRAPESHOT, COUNTERSPELL]);
    let cast_trigger = catalog
        .definitions
        .iter()
        .find(|def| def.name == "Grapeshot")
        .unwrap()
        .triggered
        .clone();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|def| def.name == "Unsummon")
        .unwrap();
    spell.name = "Cast-copy witness".into();
    spell.source_labels = None;
    spell.triggered = cast_trigger;
    let Instruction::Kernel {
        node:
            Node::Do(Verb::CopySpell {
                count,
                may_retarget,
                ..
            }),
        ..
    } = &mut spell.triggered[0].program.instructions[0]
    else {
        panic!("storm must lower to the existing cast-copy verb");
    };
    *count = Amount::fixed(1);
    *may_retarget = false;
    spell.capabilities = spell.requirements();
    assert_eq!(definition_tiers(spell).unwrap(), Tiers::EXECUTES);
    let mut g = game(
        Board::new(catalog, "cast-copy-target-version")
            .step(TurnStep::PrecombatMain)
            .seats(2)
            .permanent_or_hand("Cast-copy witness", 0, 0, true)
            .permanent_or_hand("Redirect", 1, 1, true)
            .permanent_or_hand("Counterspell", 1, 1, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    let first = object(&g, 3);
    cast_target(&mut g, 0, first, &[5]);
    priority(&mut g, P1);
    let original = g.state.rules.stack[0].id;
    let trigger = top(&g).id;
    assert_ne!(original, trigger);
    let cast_hash = |g: &Game| {
        let snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        snapshot["state"]["history"]["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|record| record["id"]["cast"] == serde_json::json!(original))
            .unwrap()["fact"]["cast"]["announcement_sha256"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let original_hash = cast_hash(&g);
    cast_target(&mut g, 1, stack(original), &[6, 7]);
    let d = resolving(&mut g);
    assert_eq!(d.reason, Reason::ResolveEntityChoice);
    let second = object(&g, 4);
    answer(&mut g, &d, &[&[second]]);
    assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
    assert_eq!(top(&g).id, trigger);
    recover(&g);
    assert_eq!(cast_hash(&g), original_hash);

    let boundary = g.snapshot().unwrap();
    for departed in [false, true] {
        let mut fork = restore_snapshot(&g, &boundary);
        if departed {
            priority(&mut fork, P1);
            cast_target(&mut fork, 2, stack(original), &[8, 9]);
            assert_eq!(resolving(&mut fork).reason, Reason::Priority);
            assert_eq!(top(&fork).id, trigger);
            assert!(
                fork.state
                    .rules
                    .stack
                    .iter()
                    .all(|entry| entry.id != original)
            );
            recover(&fork);
            assert_eq!(cast_hash(&fork), original_hash);
        }
        assert_eq!(resolving(&mut fork).reason, Reason::Priority);
        assert_eq!(top(&fork).targets, vec![Driver::object(&fork, 4)]);
        assert_eq!(top(&fork).controller, P0);
        assert_recoverable((&fork).into());
    }
}

#[test]
fn redirect_keeps_an_unprojectable_old_target_without_offering_it() {
    let mut g = game(
        board(&[REDIRECT, WICKED_PACT], 3)
            .permanent_or_hand("Wicked Pact", 0, 0, true)
            .permanent_or_hand("Redirect", 1, 1, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 2, 2, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    let first = object(&g, 2);
    let departed = object(&g, 3);
    let departed_id = Driver::object(&g, 3);
    let replacement = object(&g, 4);
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, Q);
    answer(&mut g, &d, &[&[first, departed.clone()]]);
    Driver::pay(&mut g, &[5, 6, 7]);
    let spell = top(&g).id;
    g.concede(PlayerId(2)).unwrap();
    priority(&mut g, P1);
    cast_target(&mut g, 1, stack(spell), &[8, 9]);
    let d = resolving(&mut g);
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected a tuple choice");
    };
    assert_eq!(
        slots.iter().map(|slot| slot.min).collect::<Vec<_>>(),
        [1, 0]
    );
    assert!(!d.candidates.contains(&departed));
    assert_recoverable_pending(&g);
    answer(&mut g, &d, &[&[replacement], &[]]);
    assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
    assert_eq!(top(&g).targets, vec![Driver::object(&g, 4), departed_id]);
    assert_restorable(&g);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    assert_eq!(g.state.rules.objects[&CardId(2)].zone, Zone::Battlefield);
    assert_eq!(
        g.state.rules.objects[&CardId(4)].zone,
        Zone::Graveyard { owner: P1 }
    );
    assert_recoverable((&g).into());
}

#[test]
fn redirect_preserves_existing_ward_and_creates_one_new_occurrence_on_return() {
    let mut g = game(
        board(&[REDIRECT, GUARD], 2)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Redirect", 1, 1, true)
            .permanent_or_hand("Redirect", 1, 1, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Tomakul Honor Guard", 1, 1, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false)
            .permanent_or_hand("Island", 1, 1, false),
    );
    let guard = object(&g, 4);
    let bears = object(&g, 3);
    cast_target(&mut g, 0, guard.clone(), &[5]);
    priority(&mut g, P1);
    let affected = g.state.rules.stack[0].id;
    let ward = top(&g).id;
    assert_ne!(ward, affected);
    for (card, lands, target) in [(1, [6, 7], bears), (2, [8, 9], guard)] {
        cast_target(&mut g, card, stack(affected), &lands);
        let d = resolving(&mut g);
        assert_eq!(d.reason, Reason::ResolveEntityChoice);
        answer(&mut g, &d, &[&[target]]);
        assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
        assert_eq!(g.state.rules.stack[1].id, ward);
        assert_eq!(g.state.rules.stack.len(), card as usize + 1);
        recover(&g);
        if card == 1 {
            priority(&mut g, P1);
        }
    }
    assert_ne!(top(&g).id, ward);
    assert_recoverable((&g).into());
}

fn rejects_forged_target_updates(g: &Game, affected: StackId) {
    let original = g.snapshot().unwrap();
    for forgery in [
        "missing",
        "id",
        "target",
        "program",
        "actor",
        "handle",
        "duplicate",
        "no pointer",
    ] {
        let mut raw: serde_json::Value = serde_json::from_str(&original).unwrap();
        let state = &mut raw["state"];
        let history = state["history"]["records"].as_array_mut().unwrap();
        let position = history
            .iter()
            .position(|record| record["id"]["target_update"].is_object())
            .unwrap();
        let receipt = &mut history[position];
        match forgery {
            "missing" => {
                history.remove(position);
            }
            "id" => receipt["id"]["target_update"]["cursor"] = 99.into(),
            "target" => receipt["fact"]["update"]["affected"] = serde_json::json!(StackId(0)),
            "program" => receipt["fact"]["update"]["source_block"] = 99.into(),
            "actor" => receipt["player"] = serde_json::json!(P0),
            "handle" => {
                let handles = receipt["fact"]["update"]["after"][0]["handles"]
                    .as_array_mut()
                    .unwrap();
                handles.swap(0, 1);
            }
            "duplicate" => {
                let duplicate = receipt.clone();
                history.insert(position, duplicate);
            }
            "no pointer" => {
                let spell = state["stack"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|entry| entry["id"] == serde_json::json!(affected))
                    .unwrap();
                assert!(
                    spell
                        .as_object_mut()
                        .unwrap()
                        .remove("target_update")
                        .is_some()
                );
            }
            _ => unreachable!(),
        }
        let mut snapshot: Snapshot = serde_json::from_value(raw).unwrap();
        snapshot.state_sha256 = mtg_contracts::digest(&snapshot.state).unwrap();
        let wire = mtg_contracts::canonical(&snapshot).unwrap();
        assert!(
            Game::read_snapshot(g.prepared.as_ref().clone(), &wire).is_err(),
            "accepted {forgery}"
        );
    }
}
