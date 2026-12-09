//! CR 115.5, 115.7, 115.8, 707.10 and 702.21a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const REDIRECT: &str = record!("74a7d880-5a49-412b-af4d-0b4cdb8453ee");
const SHUNT: &str = record!("e714bcfb-b451-4b7b-ab60-4cb845c75647");
const WILD_RICOCHET: &str = record!("8c35fd11-be45-4984-bd83-6e4f3fbc47a9");
const GUARD: &str = record!("b68cf4e6-205e-40b6-b28b-f4b7d8af7017");
const UNSUBSTANTIATE: &str = record!("c387f46f-ad91-4964-8dc6-acefe537fe3c");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const PRIMAL_COMMAND: &str = record!("350f5c0a-563f-41c5-8f7b-10f409bb4d3b");
const SWAT: &str = record!("ae120613-97d6-4393-b39d-c3e6c076f5d6");
const MALFUNCTION: &str = record!("2c49d24a-98a4-43c2-bb59-1ef13d4214c2");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const PYROMANCER: &str = record!("29b3cb3e-aeb1-43eb-8095-9f7881aa34bd");
const WILLBENDER: &str = record!("0aae277e-e58e-4115-b5fd-0459451e17ec");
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

fn board(records: &[&str]) -> Board {
    Board::new(catalog(records), "retarget").step(TurnStep::PrecombatMain)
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
    let mut b = board(&[REDIRECT, PRIMAL_COMMAND])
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
                Verb::damage(
                    Ref::Source,
                    DamageTo::Ref {
                        who: Ref::Target { slot: slot as u32 },
                    },
                    Amount::fixed(amount),
                ),
                0,
            )
        })
        .collect();
    bolt.capabilities = bolt.requirements();
    assert_eq!(definition_tiers(bolt).unwrap(), Tiers::SEARCH_HOSTING);
    let mut g = game(
        Board::new(catalog, "retarget-independent-occurrences")
            .step(TurnStep::PrecombatMain)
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
fn wild_ricochet_copies_the_changed_targets_of_the_live_spell() {
    let mut g = game(
        board(&[WILD_RICOCHET, SHUNT])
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
fn ward_uses_the_affected_spell_controller_for_both_match_and_payment() {
    for opposing_spell in [false, true] {
        let guard_owner = if opposing_spell { 1 } else { 0 };
        let mut g = game(
            board(&[REDIRECT, GUARD])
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
fn redirect_switches_the_target_branch_of_unsubstantiate() {
    let mut g = game(
        board(&[REDIRECT, UNSUBSTANTIATE, THINK_TWICE])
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

/// Deflecting Swat chooses new targets and Untimely Malfunction changes the
/// single target of an ability (CR 115.7a, d). Exclusion Mage's trigger and
/// Prodigal Pyromancer's activation are the first player's. A new target is
/// legal for the ability's controller (CR 115.7d), so the first player's own
/// Grizzly Bears is never offered for "a creature an opponent controls", and
/// with no other legal target "change the target" changes nothing. Tomakul
/// Honor Guard's ward triggers against the ability's controller, not the
/// retargeting spell's (CR 702.21a).
#[test]
fn a_spell_changes_the_targets_of_an_ability() {
    // (row, retargeting card, the ability is Exclusion Mage's trigger,
    // Honor Guard is on the battlefield)
    for (name, card, trigger, guard) in [
        ("Swat, trigger", 7, true, true),
        ("Swat, activated", 7, false, true),
        ("Malfunction, activated", 8, false, true),
        ("Malfunction, trigger, no alternative", 8, true, false),
    ] {
        let mut b = board(&[SWAT, MALFUNCTION, EXCLUSION_MAGE, PYROMANCER, GUARD])
            .permanent_or_hand("Exclusion Mage", 0, 0, true)
            .permanent_or_hand("Prodigal Pyromancer", 0, 0, false);
        for _ in 0..3 {
            b = b.permanent_or_hand("Island", 0, 0, false);
        }
        b = b
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Deflecting Swat", 1, 1, true)
            .permanent_or_hand("Untimely Malfunction", 1, 1, true);
        for _ in 0..3 {
            b = b.permanent_or_hand("Mountain", 1, 1, false);
        }
        if guard {
            b = b.permanent_or_hand("Tomakul Honor Guard", 1, 1, false);
        }
        let mut g = game(b);
        let bears = object(&g, 5);
        if trigger {
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &[2, 3, 4]);
            let d = resolving(&mut g);
            assert!(matches!(d.reason, Reason::Targets { .. }), "{name}: {d:?}");
            answer(&mut g, &d, &[std::slice::from_ref(&bears)]);
        } else {
            let pyromancer = Driver::object(&g, 1);
            Driver::action(
                &mut g,
                Action::ActivateAbility {
                    object: pyromancer,
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            let d = Driver::request(&mut g, Q);
            answer(&mut g, &d, &[std::slice::from_ref(&bears)]);
        }
        let ability = top(&g).id;
        assert!(!top(&g).kind.is_spell(), "{name}");
        priority(&mut g, P1);
        Driver::cast(&mut g, CardId(card));
        if card == 8 {
            let d = Driver::request(&mut g, Q);
            let mode = d
                .candidates
                .iter()
                .find(|c| matches!(c, Candidate::Modes { mask: 2, .. }))
                .unwrap()
                .clone();
            answer(&mut g, &d, &[&[mode]]);
        }
        let d = Driver::request(&mut g, Q);
        answer(&mut g, &d, &[&[stack(ability)]]);
        Driver::pay(&mut g, if card == 7 { &[9, 10, 11] } else { &[9, 10] });
        let d = resolving(&mut g);
        if !guard {
            assert_eq!(d.reason, Reason::Priority, "{name}");
            assert_eq!(top(&g).id, ability, "{name}");
            assert_eq!(top(&g).targets, vec![Driver::object(&g, 5)], "{name}");
            assert_eq!(resolving(&mut g).reason, Reason::Priority);
            assert_eq!(
                g.state.rules.objects[&CardId(5)].zone,
                Zone::Hand { owner: P1 },
                "{name}"
            );
            assert_recoverable((&g).into());
            continue;
        }
        assert_eq!((d.player, &d.reason), (P1, &Reason::ResolveEntityChoice));
        assert_eq!(d.index(&object(&g, 6)).is_some(), !trigger, "{name}");
        let guard = object(&g, 12);
        answer(&mut g, &d, &[&[guard]]);
        assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
        recover(&g);
        let [entry, ward] = &g.state.rules.stack[..] else {
            panic!("{name}: the ability and its ward trigger");
        };
        assert_eq!(entry.id, ability, "{name}");
        let guard = Driver::object(&g, 12);
        let targeted = if trigger {
            entry.targets == [guard]
        } else {
            entry.entity_targets == [TargetEntity::Object { object: guard }]
        };
        assert!(targeted, "{name}: {entry:?}");
        assert_eq!(ward.controller, P1, "{name}");
        let d = resolving(&mut g);
        assert_eq!((d.player, &d.reason), (P0, &Reason::OptionalEffect));
        let decline = d
            .pick_one(&Candidate::Flag {
                flag: Flag::Decline,
            })
            .unwrap();
        g.respond(d.player, d.id, decline).unwrap();
        assert_eq!(
            Driver::request(&mut g, Q).reason,
            Reason::Priority,
            "{name}"
        );
        assert!(g.state.rules.stack.is_empty(), "{name}");
        assert_eq!(g.state.rules.objects[&CardId(12)].zone, Zone::Battlefield);
        assert_recoverable((&g).into());
    }
}

/// Willbender's "turned face up" trigger changes the single target of the
/// second player's Lightning Bolt (CR 115.7a). Its controller chooses both
/// the stack target and the new target. The trigger is never offered as its
/// own target (CR 115.5), and Bolt is never offered as Bolt's new target.
#[test]
fn an_ability_changes_the_target_of_a_spell() {
    let mut b = board(&[WILLBENDER])
        .permanent_or_hand("Willbender", 0, 0, true)
        .permanent_or_hand("Lightning Bolt", 1, 1, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    for _ in 0..5 {
        b = b.permanent_or_hand("Island", 0, 0, false);
    }
    let mut g = game(b.permanent_or_hand("Mountain", 1, 1, false));
    let willbender = Driver::object(&g, 0);
    Driver::action(&mut g, Action::CastFaceDown { card: willbender });
    Driver::request(&mut g, Q);
    Driver::pay(&mut g, &[4, 5, 6]);
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    let willbender = Driver::object(&g, 0);
    assert!(g.current(willbender).unwrap().face_down);
    priority(&mut g, P1);
    let bears = object(&g, 2);
    cast_target(&mut g, 1, bears, &[9]);
    let bolt = top(&g).id;
    priority(&mut g, P0);
    Driver::action(&mut g, Action::TurnFaceUp { object: willbender });
    Driver::pay(&mut g, &[7, 8]);
    let trigger = top(&g).id;
    assert_ne!(trigger, bolt);
    let d = Driver::request(&mut g, Q);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    assert_eq!(d.player, P0);
    assert!(d.index(&stack(trigger)).is_none(), "CR 115.5");
    answer(&mut g, &d, &[&[stack(bolt)]]);
    recover(&g);
    let d = resolving(&mut g);
    assert_eq!((d.player, &d.reason), (P0, &Reason::ResolveEntityChoice));
    assert!(d.index(&stack(bolt)).is_none(), "CR 115.7a");
    let other = object(&g, 3);
    answer(&mut g, &d, &[&[other]]);
    assert_eq!(Driver::request(&mut g, Q).reason, Reason::Priority);
    recover(&g);
    assert_eq!(top(&g).id, bolt);
    assert_eq!(
        top(&g).entity_targets,
        [TargetEntity::Object {
            object: Driver::object(&g, 3)
        }]
    );
    assert_eq!(resolving(&mut g).reason, Reason::Priority);
    assert!(g.state.rules.stack.is_empty());
    assert_eq!(g.state.rules.objects[&CardId(2)].zone, Zone::Battlefield);
    assert_eq!(
        g.state.rules.objects[&CardId(3)].zone,
        Zone::Graveyard { owner: P1 }
    );
    recover(&g);
}
