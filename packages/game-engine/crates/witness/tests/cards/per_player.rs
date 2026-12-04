//! Per-player "they" (CR 608.2c): "each player gains control of all
//! creatures they own" gives each player control of their own cards (CR
//! 108.3, 613.1b, 613.7), one effect per player, and "sacrifice all
//! creatures you control" sacrifices every qualifying permanent at once
//! without a choice (CR 701.21a). Witnessed from pinned Oracle text; every
//! decision replays in all trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{
    Atom, Change, Domain, Node, PlayerExpr, Pred, Ref, SetExpr, Tiers, Verb, definition_tiers,
};
use mtg_contracts::{Definition, Instruction};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const CHAINWHIRLER: &str = r7!("0342b085-be20-475a-bc38-59b9cb6012e8");
const BROODING_SAURIAN: &str = r7!("2fb7f844-edaf-43ef-9121-318baf9ec9ce");
const HUM_OF_THE_RADIX: &str = r7!("95803a5a-9f98-4764-b6bd-6cf4cdcb740b");

const HOMEWARD_PATH: &str = r7!("cb8ec2e4-8223-4172-8f2c-37c918a573fa");
const TROSTANI: &str = r7!("9a2fdc0e-e0de-47fc-95e4-04e725ddf060");
const DEATH_PIT_OFFERING: &str = r7!("d445032b-b243-4203-9c88-a0ac357fb9b5");
const YUKORA: &str = r7!("10026343-a8cd-4a99-b4d9-ff7611f52052");
const INVOKE_THE_WINDS: &str =
    include_str!("../../../../tests/fixtures/cards/721c3255-953c-49cd-a5dd-852c3d09eae4.json");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(card: &str) -> Definition {
    let result = mtg_witness::compile_pinned(card);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("per-player witness failed to lower: {result:?}");
    };
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    *definition
}

fn board_with(definitions: Vec<Definition>) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(definitions);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    Board::new(catalog, "per-player")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([37; 32])
}

/// `cards` are (name, owner, controller, in hand).
fn game(definitions: Vec<Definition>, cards: &[(&str, u8, u8, bool)]) -> Game {
    let mut board = board_with(definitions);
    for &(name, owner, controller, hand) in cards {
        board = board.permanent_or_hand(name, owner, controller, hand);
    }
    let mut g = Game::new(board.libraries("Forest", 8).prepare());
    Driver::request(&mut g, u64::MAX);
    g
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Answer targets with `targets`, pass priority and stop on an empty stack.
fn settle(g: &mut Game, targets: &[TargetEntity]) {
    for _ in 0..40 {
        let r = Driver::request(g, u64::MAX);
        let answer = match &r.reason {
            Reason::Targets { .. } => r.entity_targets(targets.to_vec()),
            Reason::Priority if g.state.rules.stack.is_empty() => return,
            Reason::Priority => mtg_witness::temporary::pass(&r),
            x => panic!("settle {x:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("stack did not settle");
}

fn cast_on(g: &mut Game, spell: u32, targets: &[TargetEntity], mana: &[u32]) {
    Driver::cast(g, CardId(spell));
    if !targets.is_empty() {
        let r = Driver::request(g, u64::MAX);
        g.respond(r.player, r.id, r.entity_targets(targets.to_vec()))
            .unwrap();
    }
    Driver::pay(g, mana);
    settle(g, &[]);
}

fn target(object: ObjectId) -> TargetEntity {
    TargetEntity::Object { object }
}

fn controller(g: &Game, id: u32) -> PlayerId {
    g.current(Driver::object(g, id)).unwrap().controller
}

fn on_battlefield(g: &Game, id: u32) -> bool {
    g.zone(Driver::object(g, id)) == Some(Zone::Battlefield)
}

/// Activate Homeward Path's "{T}: Each player gains control of all
/// creatures they own." and resolve it.
fn activate_path(g: &mut Game, path: u32) {
    let object = Driver::object(g, path);
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    checked(g);
    settle(g, &[]);
}

/// Pass priority until the trigger of P0's end step is on the stack.
fn to_end_step_trigger(g: &mut Game) {
    for _ in 0..40 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.turn.step == TurnStep::End && !g.state.rules.stack.is_empty() {
            return;
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("no end step trigger");
}

/// Homeward Path (activated) and Trostani Discordant (end step trigger):
/// each player gains control of the creatures they own; a creature a player
/// already controls and owns, and a noncreature permanent, keep their
/// controller. One effect is created per player whose cards change hands.
#[test]
fn each_player_gains_control_of_the_creatures_they_own() {
    // 0 Homeward Path, 1 Grizzly Bears (P1's), 2 Llanowar Elves (P0's,
    // under P1), 3 Island (P1's), 4 Typhoid Rats (P0's).
    let mut g = game(
        vec![lowered(HOMEWARD_PATH)],
        &[
            ("Homeward Path", 0, 0, false),
            ("Grizzly Bears", 1, 0, false),
            ("Llanowar Elves", 0, 1, false),
            ("Island", 1, 0, false),
            ("Typhoid Rats", 0, 0, false),
        ],
    );
    assert_eq!(controller(&g, 1), P0);
    assert_eq!(controller(&g, 2), P1);
    activate_path(&mut g, 0);
    assert_eq!(controller(&g, 1), P1);
    assert_eq!(controller(&g, 2), P0);
    assert_eq!(controller(&g, 3), P0);
    assert_eq!(controller(&g, 4), P0);
    assert_eq!(g.state.rules.effects.len(), 2);
    checked(&g);

    // 0 Trostani Discordant, 1 Grizzly Bears (P1's, under P0).
    let mut g = game(
        vec![lowered(TROSTANI)],
        &[
            ("Trostani Discordant", 0, 0, false),
            ("Grizzly Bears", 1, 0, false),
        ],
    );
    let bears = Driver::object(&g, 1);
    assert_eq!(g.characteristics(bears).unwrap().power, Some(3.into()));
    to_end_step_trigger(&mut g);
    checked(&g);
    settle(&mut g, &[]);
    assert_eq!(controller(&g, 1), P1);
    assert_eq!(controller(&g, 0), P0);
    // CR 613.4c: "other creatures you control" no longer includes it.
    assert_eq!(g.characteristics(bears).unwrap().power, Some(2.into()));
    checked(&g);
}

/// Interaction: Invoke the Winds' earlier indefinite control effect is
/// overridden by Homeward Path's later one (CR 613.7), and a forged member
/// effect giving a player a card they don't own is refused on validation.
#[test]
fn a_later_owner_control_effect_overrides_an_earlier_theft() {
    let invoke = mtg_witness::compile_pinned(INVOKE_THE_WINDS);
    let mtg_compiler::CompileResult::Lowered { definition: invoke } = invoke else {
        panic!("Invoke the Winds failed to lower");
    };
    // 0 Invoke the Winds, 1 Homeward Path, 2 Grizzly Bears (P1's),
    // 3-7 Islands.
    let mut g = game(
        vec![lowered(HOMEWARD_PATH), *invoke],
        &[
            ("Invoke the Winds", 0, 0, true),
            ("Homeward Path", 0, 0, false),
            ("Grizzly Bears", 1, 1, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
            ("Island", 0, 0, false),
        ],
    );
    let bears = Driver::object(&g, 2);
    cast_on(&mut g, 0, &[target(bears)], &[3, 4, 5, 6, 7]);
    assert_eq!(controller(&g, 2), P0);
    activate_path(&mut g, 1);
    assert_eq!(controller(&g, 2), P1);
    assert_eq!(g.state.rules.effects.len(), 2);
    checked(&g);

    let mut forged = g.fork();
    let effect = forged.state.rules.effects.last_mut().unwrap();
    let ResolvedEffectKind::Continuous { changes, .. } = &mut effect.kind else {
        panic!("member control effect");
    };
    let [ResolvedChange::Controller { player }] = changes.as_mut_slice() else {
        panic!("member control change");
    };
    *player = P0;
    assert!(forged.validate_state().is_err());
}

/// Death Pit Offering (enters) and Yukora, the Prisoner (leaves): "sacrifice
/// all [creatures] you control" sacrifices every qualifying creature its
/// controller controls at once, offering no choice; other players'
/// creatures and excluded ones remain.
#[test]
fn sacrifice_all_takes_every_qualifying_permanent_without_a_choice() {
    // 0 Death Pit Offering, 1 Grizzly Bears, 2 Llanowar Elves, 3 Typhoid
    // Rats (P1's), 4-7 Swamps.
    let mut g = game(
        vec![lowered(DEATH_PIT_OFFERING)],
        &[
            ("Death Pit Offering", 0, 0, true),
            ("Grizzly Bears", 0, 0, false),
            ("Llanowar Elves", 0, 0, false),
            ("Typhoid Rats", 1, 1, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
        ],
    );
    cast_on(&mut g, 0, &[], &[4, 5, 6, 7]);
    assert!(on_battlefield(&g, 0));
    assert!(!on_battlefield(&g, 1));
    assert!(!on_battlefield(&g, 2));
    assert!(on_battlefield(&g, 3));
    checked(&g);

    // 0 Murder, 1 Yukora, 2 Grizzly Bears, 3 Llanowar Elves, 4 Typhoid Rats
    // (P1's), 5-7 Swamps.
    let mut g = game(
        vec![lowered(YUKORA)],
        &[
            ("Murder", 0, 0, true),
            ("Yukora, the Prisoner", 0, 0, false),
            ("Grizzly Bears", 0, 0, false),
            ("Llanowar Elves", 0, 0, false),
            ("Typhoid Rats", 1, 1, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
        ],
    );
    let yukora = Driver::object(&g, 1);
    cast_on(&mut g, 0, &[target(yukora)], &[5, 6, 7]);
    assert!(!on_battlefield(&g, 1));
    assert!(!on_battlefield(&g, 2));
    assert!(!on_battlefield(&g, 3));
    assert!(on_battlefield(&g, 4));
    checked(&g);
}

/// Each player's part of "each player sacrifices all creatures they
/// control" (CR 101.4, 701.21a): with Death Pit Offering's player widened
/// to each player, every creature on the battlefield is sacrificed in one
/// simultaneous event.
#[test]
fn each_player_sacrifices_all_they_control_at_once() {
    let mut offering = lowered(DEATH_PIT_OFFERING);
    let mut widened = 0;
    for ability in &mut offering.triggered {
        for instruction in &mut ability.program.instructions {
            if let Instruction::Kernel {
                node:
                    Node::Do(Verb::Sacrifice {
                        player,
                        count: None,
                        ..
                    }),
                ..
            } = instruction
            {
                *player = PlayerExpr::EachPlayer;
                widened += 1;
            }
        }
    }
    assert_eq!(widened, 1);
    offering.capabilities = offering.requirements();
    assert_eq!(definition_tiers(&offering).unwrap(), Tiers::EXECUTES);
    let mut g = game(
        vec![offering],
        &[
            ("Death Pit Offering", 0, 0, true),
            ("Grizzly Bears", 0, 0, false),
            ("Typhoid Rats", 1, 1, false),
            ("Llanowar Elves", 1, 1, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
            ("Swamp", 0, 0, false),
        ],
    );
    cast_on(&mut g, 0, &[], &[4, 5, 6, 7]);
    for id in 1..=3 {
        assert!(!on_battlefield(&g, id));
    }
    checked(&g);
}

/// Negative neighbours: the per-player control change must give the bound
/// player the cards that player owns, as the instruction's own node; a
/// sacrifice of "all" can't name one object or a greatest-power choice.
#[test]
fn per_player_forms_stay_bounded() {
    let path = lowered(HOMEWARD_PATH);
    let mutate = |change: &dyn Fn(&mut Node)| {
        let mut definition = path.clone();
        let mut changed = 0;
        for ability in &mut definition.activated {
            for instruction in &mut ability.program.instructions {
                if let Instruction::Kernel { node, .. } = instruction
                    && matches!(node, Node::ForEach { .. })
                {
                    change(node);
                    changed += 1;
                }
            }
        }
        assert_eq!(changed, 1);
        definition_tiers(&definition)
    };
    assert!(mutate(&|_| {}).is_ok());
    // The set is not the bound player's own cards.
    assert!(
        mutate(&|node| {
            if let Node::ForEach { body, .. } = node
                && let Node::Do(Verb::Continuous {
                    what: SetExpr::Matching { filter, .. },
                    ..
                }) = &mut **body
            {
                filter
                    .0
                    .retain(|atom| !matches!(atom, Atom::OwnedBy { .. }));
            }
        })
        .is_err()
    );
    // The recipient is not the bound player.
    assert!(
        mutate(&|node| {
            if let Node::ForEach { body, .. } = node
                && let Node::Do(Verb::Continuous { changes, .. }) = &mut **body
                && let [Change::Controller { player }] = changes.as_mut_slice()
            {
                *player = PlayerExpr::opponents(mtg_contracts::kir::Context::Spell);
            }
        })
        .is_err()
    );
    // Over objects rather than players.
    assert!(
        mutate(&|node| {
            if let Node::ForEach { over, .. } = node {
                *over = Domain::Objects {
                    set: SetExpr::battlefield(Pred::default()),
                };
            }
        })
        .is_err()
    );
    // Nested below the instruction's own node.
    assert!(mutate(&|node| *node = Node::Seq(vec![node.clone()])).is_err());

    let offering = lowered(DEATH_PIT_OFFERING);
    let sacrifice = |change: &dyn Fn(&mut Pred, &mut bool)| {
        let mut definition = offering.clone();
        for ability in &mut definition.triggered {
            for instruction in &mut ability.program.instructions {
                if let Instruction::Kernel {
                    node:
                        Node::Do(Verb::Sacrifice {
                            what: SetExpr::Matching { filter, .. },
                            greatest_power,
                            ..
                        }),
                    ..
                } = instruction
                {
                    change(filter, greatest_power);
                }
            }
        }
        definition_tiers(&definition)
    };
    assert!(
        sacrifice(&|filter, _| {
            *filter = Pred(vec![Atom::Is {
                object: Ref::Source,
            }]);
        })
        .is_err()
    );
    assert!(sacrifice(&|_, greatest| *greatest = true).is_err());
}

/// CR 120.3c, 120.4: the damage uses the permanent's controller at
/// resolution. Creatures, planeswalkers and players share one damage event.
#[test]
fn chainwhirler_damages_current_opponents_and_their_creatures_and_planeswalkers() {
    let prepared = board_with(vec![
        lowered(CHAINWHIRLER),
        lowered(super::planeswalker::JACE),
    ])
    .permanent_or_hand("Goblin Chainwhirler", 0, 0, true)
    .permanent_or_hand("Mountain", 0, 0, false)
    .permanent_or_hand("Mountain", 0, 0, false)
    .permanent_or_hand("Mountain", 0, 0, false)
    .permanent_or_hand("Jace Beleren", 1, 1, false)
    .permanent_or_hand("Grizzly Bears", 0, 1, false)
    .permanent_or_hand("Grizzly Bears", 1, 0, false)
    .permanent_or_hand("Sol Ring", 1, 1, false)
    .libraries("Forest", 8)
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let mut expected_life = g.state.rules.players[1].life.clone();
    expected_life.subtract(&1.into());
    cast_on(&mut g, 0, &[], &[1, 2, 3]);

    assert_eq!(g.state.rules.players[1].life, expected_life);
    assert_eq!(
        g.current(Driver::object(&g, 4)).unwrap().loyalty_counters,
        2.into()
    );
    for (card, damage) in [(5, 1), (6, 0), (7, 0)] {
        assert_eq!(
            g.current(Driver::object(&g, card)).unwrap().marked_damage,
            damage.into()
        );
    }
    assert_eq!(
        g.trace()
            .batches()
            .flat_map(|batch| &batch.occurrences)
            .filter(|row| matches!(row.proposed, ProposedEvent::Damage { .. }))
            .count(),
        1
    );
    checked(&g);
}

#[test]
fn brooding_saurian_returns_a_stolen_artifact_to_its_owner() {
    let mut g = game(
        vec![lowered(BROODING_SAURIAN)],
        &[("Brooding Saurian", 0, 0, false), ("Sol Ring", 1, 0, false)],
    );
    assert_eq!(controller(&g, 1), P0);
    to_end_step_trigger(&mut g);
    settle(&mut g, &[]);
    assert_eq!(controller(&g, 1), P1);
    checked(&g);
}

#[test]
fn hum_of_the_radix_stops_at_cost_lowering() {
    let result = mtg_witness::compile_pinned(HUM_OF_THE_RADIX);
    let mtg_compiler::CompileResult::Unsupported { path, reason } = result else {
        panic!("expected an explicit rejection: {result:?}");
    };
    assert_eq!(path, "static");
    assert_eq!(reason, "static:scope:operand:filter:controlled_by");
}
