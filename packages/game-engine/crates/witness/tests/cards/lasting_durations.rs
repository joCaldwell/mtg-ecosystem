//! CR 611.2a-b, 800.4m: a resolved keyword grant may last "for as long as"
//! a bound on its source or its controller holds, and a resolved P/T change
//! may last until its controller's next turn. A bound false as the effect
//! is created starts it only if it becomes true before the resolution ends.
//! A turn-bounded effect whose controller has left ends where that
//! player's next turn would have begun.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{
    Atom, Change, Cond, Context, Node, PlayerExpr, Pred, Ref, SetExpr, Tiers, Until, Verb,
    definition_tiers,
};
use mtg_contracts::{Definition, Instruction, TargetDomain, TargetSpec};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const AEGIS_ANGEL: &str = record!("5902e074-7154-4fc7-8776-b87e8b1925e7");
const KYODAI: &str = record!("d89bd776-8489-4c34-94ea-db1b088d9379");
const MU_YANLING: &str = record!("5f39accf-62fd-407a-a147-781210569d33");
const WASP: &str = record!("002cd9b4-efce-429f-82cd-d37352d2e932");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
const ACT_OF_AGGRESSION: &str = record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c");
const ZOETIC_CAVERN: &str = record!("3763de30-28e1-4689-a71c-07d2fea3a466");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("lasting-duration witness did not lower: {result:?}")
    };
    definition.validate().unwrap();
    assert_eq!(
        definition_tiers(&definition).unwrap(),
        Tiers::EXECUTES,
        "{}",
        definition.name
    );
    *definition
}

fn catalog(extra: Vec<Definition>) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in [
        AEGIS_ANGEL,
        KYODAI,
        MU_YANLING,
        ACT_OF_TREASON,
        ACT_OF_AGGRESSION,
    ]
    .map(lowered)
    .into_iter()
    .chain(extra)
    {
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    catalog
}

/// Seat 0's precombat main phase. Each entry is (name, controller, in
/// hand); object ids follow the order.
fn game(catalog: Catalog, cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::new(catalog, "cap30-lasting-durations").step(TurnStep::PrecombatMain);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    Game::with_trace(
        board.libraries("Island", 8).seed([30; 32]).prepare(),
        TraceMode::Detailed,
    )
}

/// Every step leaves a restorable, recoverable state.
fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority and answer targets with `targets` until `stop` accepts a
/// decision, which is returned unanswered.
fn until(
    g: &mut Game,
    targets: &[ObjectId],
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Decision<Rules> {
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        if stop(g, &d) {
            return d;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Targets { .. } => d.targets(targets.to_vec()),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never stopped");
}

/// Until the stack is empty and a player holds priority.
fn settled(g: &mut Game, targets: &[ObjectId]) {
    until(g, targets, |g, d| {
        d.reason == Reason::Priority && g.state.rules.stack.is_empty()
    });
    checked(g);
}

/// Until priority in live `seat`'s end step.
fn end_step(g: &mut Game, seat: PlayerId) {
    until(g, &[], |g, d| {
        d.reason == Reason::Priority
            && g.state.rules.active == Some(seat)
            && g.state.rules.turn.step == TurnStep::End
    });
    checked(g);
}

/// Until `seat` holds priority on an empty stack in its main phase.
fn main_phase(g: &mut Game, seat: PlayerId) {
    until(g, &[], |g, d| {
        d.reason == Reason::Priority
            && d.player == seat
            && g.state.rules.active == Some(seat)
            && g.state.rules.turn.step == TurnStep::PrecombatMain
            && g.state.rules.stack.is_empty()
    });
    checked(g);
}

fn controller(g: &Game, object: ObjectId) -> PlayerId {
    g.current(object).unwrap().controller
}

fn indestructible(g: &Game, object: ObjectId) -> bool {
    g.visible_object(P0, g.current(object).unwrap())
        .unwrap()
        .unwrap()
        .keywords
        .contains(&KeywordAbility::Indestructible)
}

fn power(g: &Game, object: ObjectId) -> Option<Quantity> {
    g.characteristics(object).unwrap().power
}

fn as_long_as(g: &Game) -> usize {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.duration.until, Until::AsLongAs { .. }))
        .count()
}

/// Cast `card` on `object`, paying {R} for each Phyrexian symbol and the
/// rest with `lands`.
fn cast_on(g: &mut Game, card: u32, object: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    loop {
        let d = Driver::request(g, u64::MAX);
        let answer = match d.reason {
            Reason::ManaCostChoices => {
                let Shape::Pick { slots, .. } = &d.shape else {
                    panic!("expected pick: {d:?}");
                };
                let red = d
                    .index(&Candidate::HybridPayment {
                        payment: HybridPayment::Mana(Color::R),
                    })
                    .unwrap();
                Answer::Pick {
                    picks: slots.iter().map(|_| vec![red]).collect(),
                }
            }
            Reason::Targets { .. } => d.targets(vec![object]),
            _ => break,
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    Driver::pay(g, lands);
}

/// The first top-level continuous effect of each ability, with its target
/// slots.
fn continuous(definition: &Definition) -> Vec<(Verb, Vec<TargetSpec>)> {
    definition
        .triggered
        .iter()
        .map(|t| &t.program)
        .chain(definition.activated.iter().map(|a| &a.program))
        .filter_map(|program| {
            let verb = program.instructions.iter().find_map(|i| match i {
                Instruction::Kernel {
                    node: Node::Do(verb @ Verb::Continuous { .. }),
                    ..
                } => Some(verb.clone()),
                _ => None,
            })?;
            Some((verb, program.targets.clone()))
        })
        .collect()
}

/// Aegis Angel and Kyodai grant indestructible to "another target
/// permanent" (any permanent but the source, not only a creature) for as
/// long as the trigger's controller controls the source. Mu Yanling's +1
/// gives "up to one target creature" -5/-0 and Wasp's attack trigger gives
/// "up to one other target creature" -3/-0, each until the controller's
/// next turn.
#[test]
fn lasting_grants_and_pumps_lower_with_their_printed_recipients() {
    for raw in [AEGIS_ANGEL, KYODAI] {
        let definition = lowered(raw);
        let (verb, targets) = continuous(&definition).remove(0);
        assert_eq!(
            verb,
            Verb::Continuous {
                what: SetExpr::target(0),
                changes: vec![Change::AddKeywords {
                    keywords: vec![KeywordAbility::Indestructible],
                }],
                until: Until::AsLongAs {
                    cond: Cond::Satisfies {
                        object: Ref::Source,
                        filter: Pred(vec![Atom::ControlledBy {
                            player: PlayerExpr::you(Context::Triggered),
                        }]),
                    },
                },
            },
            "{}",
            definition.name
        );
        let [target] = targets.as_slice() else {
            panic!("{}: {targets:?}", definition.name)
        };
        let filter = target.filter.as_ref().unwrap();
        assert_eq!(target.domain, TargetDomain::BattlefieldPermanent);
        assert!(filter.types.is_empty(), "{}: {filter:?}", definition.name);
        assert_eq!(
            filter.predicate,
            Some(Pred(vec![Atom::IsNot {
                object: Ref::Source
            }])),
            "{}",
            definition.name
        );
        assert!(!target.announcement.optional);
    }

    let other = Some(Pred(vec![Atom::IsNot {
        object: Ref::Source,
    }]));
    for (raw, delta, predicate) in [(MU_YANLING, -5, None), (WASP, -3, other)] {
        let definition = lowered(raw);
        let (verb, targets) = continuous(&definition).remove(0);
        assert_eq!(
            verb,
            Verb::Continuous {
                what: SetExpr::target(0),
                changes: vec![Change::PowerToughness {
                    power: mtg_contracts::kir::Amount::fixed(delta),
                    toughness: mtg_contracts::kir::Amount::fixed(0),
                }],
                until: Until::ControllerNextTurn,
            },
            "{}",
            definition.name
        );
        let [target] = targets.as_slice() else {
            panic!("{}: {targets:?}", definition.name)
        };
        let filter = target.filter.as_ref().unwrap();
        assert_eq!(filter.types, [CardKind::Creature], "{}", definition.name);
        assert_eq!(filter.predicate, predicate, "{}", definition.name);
        assert!(target.announcement.optional, "{}", definition.name);
    }
}

/// CR 611.2b: Aegis Angel (card 0) gives seat 1's Bears indestructible.
/// When Act of Treason takes the Angel, seat 0 no longer controls it and
/// the grant ends; it stays ended when the Angel returns at cleanup.
/// Cards: 0 Angel, 1-6 Plains, 7 Bears, 8 Act of Treason, 9-11 Mountains.
#[test]
fn aegis_angels_grant_ends_when_its_controller_loses_the_angel() {
    let mut cards = vec![("Aegis Angel", 0, true)];
    cards.extend([("Plains", 0, false); 6]);
    cards.extend([
        ("Grizzly Bears", 1, false),
        ("Act of Treason", 1, true),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
    ]);
    let mut g = game(catalog(vec![]), &cards);
    let bears = Driver::object(&g, 7);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    settled(&mut g, &[bears]);
    let angel = Driver::object(&g, 0);
    assert!(indestructible(&g, bears));
    assert!(!indestructible(&g, angel));
    assert_eq!(as_long_as(&g), 1);

    main_phase(&mut g, P1);
    assert!(indestructible(&g, bears));
    cast_on(&mut g, 8, angel, &[9, 10, 11]);
    settled(&mut g, &[]);
    assert_eq!(controller(&g, angel), P1);
    assert!(!indestructible(&g, bears));
    assert_eq!(as_long_as(&g), 0);

    main_phase(&mut g, P0);
    assert_eq!(controller(&g, angel), P0);
    assert!(!indestructible(&g, bears));
}

/// CR 611.2b: Act of Aggression takes Aegis Angel in response to its
/// trigger. The grant is created while seat 0 doesn't control the Angel,
/// never starts, and is gone after the resolution, even once the Angel
/// returns. Cards: 0 Angel, 1-6 Plains, 7 Bears, 8 Act of Aggression,
/// 9-13 Mountains.
#[test]
fn aegis_angel_stolen_in_response_never_grants_indestructible() {
    let mut cards = vec![("Aegis Angel", 0, true)];
    cards.extend([("Plains", 0, false); 6]);
    cards.extend([("Grizzly Bears", 1, false), ("Act of Aggression", 1, true)]);
    cards.extend([("Mountain", 1, false); 5]);
    let mut g = game(catalog(vec![]), &cards);
    let bears = Driver::object(&g, 7);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    until(&mut g, &[bears], |g, d| {
        d.reason == Reason::Priority
            && d.player == P1
            && !g.state.rules.stack.is_empty()
            && g.current(Driver::object(g, 0)).unwrap().zone == Zone::Battlefield
    });
    let angel = Driver::object(&g, 0);
    cast_on(&mut g, 8, angel, &[9, 10, 11, 12, 13]);
    settled(&mut g, &[]);
    assert_eq!(controller(&g, angel), P1);
    assert!(!indestructible(&g, bears));
    assert_eq!(as_long_as(&g), 0);
    assert!(g.state.rules.pending_effects.is_empty());

    main_phase(&mut g, P1);
    assert_eq!(controller(&g, angel), P0);
    assert!(!indestructible(&g, bears));
    assert_eq!(as_long_as(&g), 0);
}

/// Aegis Angel's trigger, then "gain control of this permanent": a
/// synthetic program from its lowered face whose bound starts false and
/// becomes true within one resolution.
fn reclaiming_angel() -> Definition {
    let mut angel = lowered(AEGIS_ANGEL);
    angel.name = "Synthetic Reclaiming Angel".into();
    angel.oracle_id = "3a0e7c52-30a1-4c55-9d1e-6c1f0b0d7e30".into();
    let program = &mut angel.triggered[0].program;
    let Instruction::Kernel { source_block, .. } = program.instructions[0];
    program.instructions.push(Instruction::Kernel {
        source_block,
        node: Node::Do(Verb::Continuous {
            what: SetExpr::source(),
            changes: vec![Change::Controller {
                player: PlayerExpr::you(Context::Triggered),
            }],
            until: Until::Indefinite,
        }),
    });
    angel.source_labels = None;
    angel.capabilities = angel.requirements();
    angel.validate().unwrap();
    assert_eq!(definition_tiers(&angel).unwrap(), Tiers::EXECUTES);
    angel
}

/// CR 611.2b: the Angel is stolen in response, so its grant is created
/// pending; the same resolution then gives the Angel back, and the grant
/// starts at the end of that batch and lasts.
#[test]
fn a_pending_grant_starts_when_its_bound_holds_later_in_the_resolution() {
    let mut cards = vec![("Synthetic Reclaiming Angel", 0, true)];
    cards.extend([("Plains", 0, false); 6]);
    cards.extend([("Grizzly Bears", 1, false), ("Act of Aggression", 1, true)]);
    cards.extend([("Mountain", 1, false); 5]);
    let mut g = game(catalog(vec![reclaiming_angel()]), &cards);
    let bears = Driver::object(&g, 7);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    until(&mut g, &[bears], |g, d| {
        d.reason == Reason::Priority
            && d.player == P1
            && !g.state.rules.stack.is_empty()
            && g.current(Driver::object(g, 0)).unwrap().zone == Zone::Battlefield
    });
    let angel = Driver::object(&g, 0);
    cast_on(&mut g, 8, angel, &[9, 10, 11, 12, 13]);
    settled(&mut g, &[]);
    assert_eq!(controller(&g, angel), P0);
    assert!(indestructible(&g, bears));
    assert_eq!(as_long_as(&g), 1);
    assert!(g.state.rules.pending_effects.is_empty());

    main_phase(&mut g, P1);
    assert_eq!(controller(&g, angel), P0);
    assert!(indestructible(&g, bears));
}

/// CR 611.2a, 800.4a, 800.4m: Mu Yanling's +1 gives seat 1's Bears -5/-0
/// until seat 0's next turn; seat 0 concedes in seat 1's turn. The change
/// is not a control effect, so it stands through seats 1, 2 and 3's end
/// steps and ends where seat 0's next turn would have begun: as seat 1's
/// next turn begins. Cards: 0 Mu Yanling, 1-6 Islands, 7 Bears.
#[test]
fn mu_yanlings_pump_ends_where_its_departed_controllers_turn_would_have_begun() {
    let mut cards = vec![("Mu Yanling, Celestial Wind", 0, true)];
    cards.extend([("Island", 0, false); 6]);
    cards.push(("Grizzly Bears", 1, false));
    let mut g = game(catalog(vec![]), &cards);
    let bears = Driver::object(&g, 7);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    settled(&mut g, &[]);
    let mu = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: mu,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    settled(&mut g, &[bears]);
    assert_eq!(power(&g, bears), Some((-3).into()));
    assert!(
        g.state
            .rules
            .effects
            .iter()
            .any(|e| e.duration.until == Until::ControllerNextTurn)
    );

    main_phase(&mut g, P1);
    assert_eq!(power(&g, bears), Some((-3).into()));
    g.concede(P0).unwrap();
    checked(&g);
    assert_eq!(power(&g, bears), Some((-3).into()));
    for seat in [P1, P2, P3] {
        end_step(&mut g, seat);
        assert_eq!(power(&g, bears), Some((-3).into()));
    }
    main_phase(&mut g, P1);
    assert_eq!(power(&g, bears), Some(2.into()));
    assert!(g.state.rules.effects.is_empty());
}

/// CR 611.2a: Mu Yanling's -5/-0 lasts through seats 1, 2 and 3's end
/// steps and ends as seat 0's next turn begins.
#[test]
fn mu_yanlings_pump_lasts_until_its_controllers_next_turn() {
    let mut cards = vec![("Mu Yanling, Celestial Wind", 0, true)];
    cards.extend([("Island", 0, false); 6]);
    cards.push(("Grizzly Bears", 1, false));
    let mut g = game(catalog(vec![]), &cards);
    let bears = Driver::object(&g, 7);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    settled(&mut g, &[]);
    let mu = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: mu,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    settled(&mut g, &[bears]);
    assert_eq!(power(&g, bears), Some((-3).into()));
    for seat in [P1, P2, P3] {
        end_step(&mut g, seat);
        assert_eq!(power(&g, bears), Some((-3).into()));
    }
    main_phase(&mut g, P0);
    assert_eq!(power(&g, bears), Some(2.into()));
}

/// Seat 1 casts card 9 (Zoetic Cavern) face down in its first turn, paying
/// cards 10-12, and on seat 0's next turn Mu Yanling's +1 captures it
/// (CR 611.2c). Cards: 0 Mu Yanling, 1-6 Islands, 7 Mountain, 8 Lightning
/// Bolt, 9 Zoetic Cavern, 10-14 seat 1's Islands.
fn mu_yanling_captures_a_face_down_cavern() -> (Game, ObjectId) {
    let mut cards = vec![("Mu Yanling, Celestial Wind", 0, true)];
    cards.extend([("Island", 0, false); 6]);
    cards.extend([("Mountain", 0, false), ("Lightning Bolt", 0, true)]);
    cards.push(("Zoetic Cavern", 1, true));
    cards.extend([("Island", 1, false); 5]);
    let mut g = game(catalog(vec![lowered(ZOETIC_CAVERN)]), &cards);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    settled(&mut g, &[]);
    main_phase(&mut g, P1);
    let card = Driver::object(&g, 9);
    Driver::action(&mut g, Action::CastFaceDown { card });
    Driver::pay(&mut g, &[10, 11, 12]);
    settled(&mut g, &[]);
    let cavern = Driver::object(&g, 9);
    assert_eq!(g.characteristics(cavern).unwrap().kind, CardKind::Creature);
    main_phase(&mut g, P0);
    let mu = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: mu,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    settled(&mut g, &[cavern]);
    assert_eq!(power(&g, cavern), Some((-3).into()));
    assert!(captures(&g, cavern));
    (g, cavern)
}

/// Mu Yanling's -5/-0 still holds exactly the object it captured.
fn captures(g: &Game, object: ObjectId) -> bool {
    g.state.rules.effects.iter().any(|e| {
        e.duration.until == Until::ControllerNextTurn
            && matches!(&e.kind, ResolvedEffectKind::Continuous { targets, .. } if *targets == [object])
    })
}

/// CR 110.1, 611.2c, 708.2: a captured face-down creature that dies stays
/// in the capture, which validates and restores at seats 1, 2 and 3's end
/// steps from where the card is, reading no face of the object that left,
/// and ends as seat 0's next turn begins.
#[test]
fn a_captured_face_down_creature_that_dies_stays_captured_until_the_next_turn() {
    let (mut g, cavern) = mu_yanling_captures_a_face_down_cavern();
    Driver::cast(&mut g, CardId(8));
    let d = Driver::request(&mut g, u64::MAX);
    g.respond(d.player, d.id, d.targets(vec![cavern])).unwrap();
    Driver::pay(&mut g, &[7]);
    settled(&mut g, &[]);
    assert_eq!(
        g.zone(Driver::object(&g, 9)),
        Some(Zone::Graveyard { owner: P1 })
    );
    assert!(captures(&g, cavern));
    for seat in [P1, P2, P3] {
        end_step(&mut g, seat);
        assert!(captures(&g, cavern));
    }
    main_phase(&mut g, P0);
    assert!(g.state.rules.effects.is_empty());
}

/// CR 110.4c, 611.2c, 708.8, 800.4a: the captured face-down Cavern is turned
/// face up into a land, still the captured object, and leaves the game with
/// its conceding owner. The capture validates and restores at seats 2 and
/// 3's end steps and ends as seat 0's next turn begins.
#[test]
fn a_captured_cavern_turned_face_up_keeps_its_capture_after_its_owner_leaves() {
    let (mut g, cavern) = mu_yanling_captures_a_face_down_cavern();
    main_phase(&mut g, P1);
    Driver::action(&mut g, Action::TurnFaceUp { object: cavern });
    Driver::pay(&mut g, &[13, 14]);
    checked(&g);
    let c = g.characteristics(cavern).unwrap();
    assert_eq!(c.kind, CardKind::Land);
    assert!(!c.has_type(CardKind::Creature));
    assert!(captures(&g, cavern));
    g.concede(P1).unwrap();
    checked(&g);
    for seat in [P2, P3] {
        end_step(&mut g, seat);
        assert!(captures(&g, cavern));
    }
    assert!(g.state.rules.objects.get(&cavern.card).is_none());
    main_phase(&mut g, P0);
    assert!(g.state.rules.effects.is_empty());
}
