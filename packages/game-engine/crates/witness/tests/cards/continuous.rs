//! current-cut witnesses for temporary combat prohibitions, printed fixed-color
//! protection and static keyword grants. CR 508.1c, 509.1b, 514.2, 611.2a/c,
//! 611.3a, 613.1f, 613.11, 702.3b, 702.11b, 702.12b, 702.16a/b/g/h.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const FALTER: &str = record!("d4b50749-a016-4aff-8d70-a1707cabf57b");
const CROSSWAY_VAMPIRE: &str = record!("543071da-fc89-4274-a2ae-d5d755d1f2a9");
const ROGUES_PASSAGE: &str = record!("f29dc596-2121-4421-8463-15f6c2e8b9b3");
const AKROMA: &str = record!("107f204c-9fd3-490d-8887-be63d14fc6a4");
const IRIDESCENT_ANGEL: &str = record!("28fa9211-96bb-4fef-81bf-8f58114a8df7");
const BANESLAYER: &str = record!("0e11792b-7fe5-4208-aa0b-e5d09b2b65fe");
const AVACYN: &str = record!("216cb26e-8da9-478b-bfbc-8030f7adee72");
const LEONIN_ABUNAS: &str = record!("10064324-34a0-47eb-a58e-01db10234ed9");
const ZEPHYR_NET: &str = record!("cd510cf2-df54-4024-919b-e4377cdb2be1");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
const KEIGA: &str = record!("521b1598-58c6-47a0-a7b3-021d70bf2b05");
const HARMLESS_OFFERING: &str = record!("f5d32e5f-066b-42cf-8dd1-072a96275313");
const INVOKE_THE_WINDS: &str = record!("721c3255-953c-49cd-a5dd-852c3d09eae4");
const SOWER: &str = record!("5881aac2-4f31-45cb-bdb5-64a29ec23316");
const DEATH_WIND: &str = record!("a636b62a-340b-444d-9161-f6d3367b745c");
const AURA_THIEF: &str = record!("cf0936ea-2741-43a4-ad6a-a1258b54945b");
const NATURAL_AFFINITY: &str = record!("09a1ab1b-d9f0-4a2a-a448-3190f85006e4");
const HYDROFORM: &str = record!("d8b6ea82-da4e-4763-84b1-4caa214ed945");
const DARKSTEEL_BRUTE: &str = record!("4f7d2774-2aec-4992-b35b-e03265e517af");
const CRIMSON_WISPS: &str = record!("e699d140-eb13-4f15-aecb-85c76e8b1b14");
const TURTLE_DUCK: &str = record!("e93782e3-1b93-459a-a7de-06c3b6591e6f");
const CELESTIAL_COLONNADE: &str = record!("876ac6f6-74de-4666-84c6-83d81f054723");
const DARKEST_HOUR: &str = record!("5667376e-e59c-4b17-b096-5d92cdfe3db1");
const THRAN_LENS: &str = record!("0ac723bf-ce86-4028-a693-0ef498e4c82d");
const LOSE_CALM: &str = record!("73d71731-f694-471c-b2ad-a36854bb06a1");
const RUBBLEBELT_MAVERICK: &str = record!("1ba59349-a162-4444-b3e0-cddfc01ef03b");

const EXPLORE: &str = record!("b8f566ea-8283-4afa-9ac8-737e26419283");
const MIRROR_ENTITY: &str = record!("17e905ca-c0bd-473d-95a7-e180ba5fea43");
const BIOMASS_MUTATION: &str = record!("2dbe8aaa-2e34-4552-8da7-cf8ecbbaa7b6");
const SQUARE_UP: &str = record!("013a465b-7034-45fe-bf62-c3d273131ec5");
const VEDALKEN_HUMILIATOR: &str = record!("17c3a888-84d2-4c21-8fa3-d2d825dd7601");
const GLORIOUS_CHARGE: &str = record!("754d5009-7887-4293-b554-b3decddb33f7");
const LEAP: &str = record!("e89a3ce0-6b38-4326-a7af-8575af371baa");
const SYLVAN_AWAKENING: &str = record!("66b46257-b64c-4672-bf47-12bf0bcd6f8f");
const SKILLED_ANIMATOR: &str = record!("6e51a0b2-e07f-4c9d-b055-dd1dcd2e29d4");
const GRIM_CAPTAINS_LOCKER: &str = record!("29931e18-9dac-46fe-b9a4-72d838d79882");
const AMARANTHINE_WALL: &str = record!("3c9fcda6-3ebc-4f9d-9f73-2bb4252d9420");
const ONE_WITH_THE_STARS: &str = record!("0ab43fc3-53ec-4686-873d-8dbeee2634f4");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
const THRESHER_LIZARD: &str = record!("46a69558-fad1-4a04-9bb6-8f971bbbb038");
const MOTORCYCLE: &str = record!("19e60344-57a8-41e0-8eca-87dbedf5a81a");
const FANG_GUARDIAN: &str = record!("1e0b9767-8e51-4021-a8fb-22259e2f5347");

mod affected_set;
mod attached_statics;
mod durations;
mod enchant_restriction;
mod granted_protection;
mod keyword_grants;
mod power_toughness;
mod recipient;
mod record;
mod static_control;

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen witness failed: {result:?}");
    };
    definition.validate().unwrap();
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    *definition
}

fn board(raws: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .extend(raws.iter().map(|raw| lowered(raw)));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    Board::new(catalog, "r4-continuous-effects").step(TurnStep::PrecombatMain)
}

fn with(board: Board, cards: &[(&str, u8, bool)]) -> Game {
    let mut board = board;
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    let mut game = Game::with_trace(board.libraries("Forest", 6).prepare(), TraceMode::Detailed);
    Driver::request(&mut game, u64::MAX);
    game
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_recoverable(g.into());
}

/// Answer targets with `targets`, pass priority and stop on an empty stack.
fn settle(g: &mut Game, targets: &[TargetEntity]) {
    for _ in 0..40 {
        let r = Driver::request(g, u64::MAX);
        let answer = match &r.reason {
            Reason::Targets { .. } => r.entity_targets(targets.to_vec()),
            Reason::Priority if g.state.rules.stack.is_empty() => return checked(g),
            Reason::Priority => mtg_witness::temporary::pass(&r),
            x => panic!("settle {x:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("stack did not settle");
}

fn pay(g: &mut Game) {
    mtg_witness::equipped::pay_to_priority(g, u64::MAX, vec![]);
}

/// Pass priority to the attack declaration, declare `attackers` at seat 1,
/// then return seat 1's block declaration.
fn blockers(g: &mut Game, attackers: &[ObjectId]) -> Decision<Rules> {
    for _ in 0..40 {
        let r = Driver::request(g, u64::MAX);
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => {
                for a in attackers {
                    assert!(r.index(&Candidate::Object { object: *a }).is_some());
                }
                r.attack(attackers.iter().map(|a| (*a, PlayerId(1))).collect())
            }
            Reason::Blockers => return r,
            ref x => panic!("combat {x:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("no block declaration");
}

fn attackers(g: &mut Game) -> Decision<Rules> {
    for _ in 0..40 {
        let r = Driver::request(g, u64::MAX);
        match r.reason {
            Reason::Priority => {
                let answer = mtg_witness::temporary::pass(&r);
                g.respond(r.player, r.id, answer).unwrap();
            }
            Reason::Attackers => return r,
            ref x => panic!("combat {x:?}"),
        }
    }
    panic!("no attack declaration");
}

/// Whether `blocker` may block `attacker` in this declaration.
fn may_block(r: &Decision<Rules>, blocker: ObjectId, attacker: ObjectId) -> bool {
    let Shape::Pick { slots, .. } = &r.shape else {
        panic!("block shape")
    };
    let (Some(subject), Some(row)) = (
        r.index(&Candidate::Object { object: blocker }),
        r.index(&Candidate::Object { object: attacker }),
    ) else {
        return false;
    };
    slots
        .iter()
        .any(|s| s.subject == Some(subject) && s.allowed.contains(&row))
}

fn object(g: &Game, id: u32) -> ObjectId {
    Driver::object(g, id)
}

fn keywords(g: &Game, id: ObjectId) -> Vec<KeywordAbility> {
    g.visible_object(PlayerId(0), g.current(id).unwrap())
        .unwrap()
        .unwrap()
        .keywords
}

fn target(object: ObjectId) -> TargetEntity {
    TargetEntity::Object { object }
}

#[test]
fn resolved_continuous_operations_lower() {
    for raw in [
        ACT_OF_TREASON,
        KEIGA,
        INVOKE_THE_WINDS,
        SOWER,
        AURA_THIEF,
        NATURAL_AFFINITY,
        HYDROFORM,
        DARKSTEEL_BRUTE,
        CRIMSON_WISPS,
        TURTLE_DUCK,
        CELESTIAL_COLONNADE,
        DEATH_WIND,
    ] {
        assert_eq!(definition_tiers(&lowered(raw)).unwrap(), Tiers::EXECUTES);
    }
    let result = mtg_witness::compile_pinned(HARMLESS_OFFERING);
    assert!(
        matches!(result, mtg_compiler::CompileResult::Unsupported { reason, .. }
        if reason.contains("mixed creature/player target domains"))
    );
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

#[test]
fn lane4_exact_fixed_and_announced_base_setters_and_quoted_boundary() {
    for raw in [SQUARE_UP, BIOMASS_MUTATION, MIRROR_ENTITY] {
        assert!(crate::has_verb(&lowered(raw), |verb| matches!(
            verb,
            mtg_contracts::kir::Verb::Continuous { changes, .. }
                if changes.iter().any(|c| matches!(c, mtg_contracts::kir::Change::SetPowerToughness { .. }))
        )));
    }
    crate::rejects_at(
        mtg_witness::CURRENT_MANIFEST,
        GRIM_CAPTAINS_LOCKER,
        "operand",
        "operand:granted_ability:quoted",
    );
}

#[test]
fn lane4_later_base_setter_keeps_the_locked_pump() {
    let mut g = with(
        board(&[GLORIOUS_CHARGE, MIRROR_ENTITY, LEAP]),
        &[
            ("Glorious Charge", 0, true),
            ("Mirror Entity", 0, false),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 0, true),
            ("Leap", 0, true),
            ("Grizzly Bears", 1, false),
            ("Plains", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Island", 0, false),
        ],
    );
    let bears = object(&g, 2);
    cast_on(&mut g, 0, &[], &[6, 7]);
    assert_eq!(g.characteristics(bears).unwrap().power, Some(3.into()));
    cast_on(&mut g, 3, &[], &[8, 9]);
    let entrant = object(&g, 3);
    assert_eq!(g.characteristics(entrant).unwrap().power, Some(2.into()));

    let entity = object(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: entity,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::answer(&mut g, u64::MAX, Answer::Number { value: 3.into() });
    Driver::pay(&mut g, &[10, 11, 12]);
    settle(&mut g, &[]);
    assert_eq!(g.characteristics(bears).unwrap().power, Some(4.into()));
    assert_eq!(g.characteristics(entrant).unwrap().power, Some(3.into()));
    assert!(g.characteristics(bears).unwrap().all_creature_types);
    assert!(g.characteristics(entrant).unwrap().all_creature_types);

    cast_on(&mut g, 4, &[target(bears)], &[13]);
    assert!(keywords(&g, bears).contains(&KeywordAbility::Flying));
    let block = blockers(&mut g, &[bears]);
    assert!(!may_block(&block, object(&g, 5), bears));
    g.respond(block.player, block.id, block.block(vec![]))
        .unwrap();
    next_turn(&mut g);
    assert_eq!(g.characteristics(bears).unwrap().power, Some(2.into()));
    assert!(!g.characteristics(bears).unwrap().all_creature_types);
    assert!(!keywords(&g, bears).contains(&KeywordAbility::Flying));
    checked(&g);
}

#[test]
fn lane4_characteristics_expire_at_the_creators_next_turn() {
    let mut g = with(
        board(&[SYLVAN_AWAKENING]),
        &[
            ("Sylvan Awakening", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, true),
        ],
    );
    cast_on(&mut g, 0, &[], &[1, 2, 3]);
    let land = object(&g, 1);
    assert_eq!(g.characteristics(land).unwrap().power, Some(2.into()));
    assert!(keywords(&g, land).contains(&KeywordAbility::Reach));
    let late = object(&g, 4);
    Driver::action(&mut g, Action::PlayLand { object: late });
    settle(&mut g, &[]);
    assert!(
        !g.characteristics(object(&g, 4))
            .unwrap()
            .has_type(CardKind::Creature)
    );
    for seat in 1..4 {
        next_turn(&mut g);
        assert_eq!(g.state.rules.turn_owner, PlayerId(seat));
        assert_eq!(g.characteristics(land).unwrap().power, Some(2.into()));
        checked(&g);
    }
    next_turn(&mut g);
    assert_eq!(g.state.rules.turn_owner, PlayerId(0));
    assert!(
        !g.characteristics(land)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert!(!keywords(&g, land).contains(&KeywordAbility::Reach));
    checked(&g);
}

#[test]
fn lane4_characteristics_end_when_the_exact_source_leaves() {
    let mut g = with(
        board(&[SKILLED_ANIMATOR, DARKSTEEL_BRUTE]),
        &[
            ("Skilled Animator", 0, true),
            ("Darksteel Brute", 0, false),
            ("Lightning Bolt", 0, true),
            ("Island", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let artifact = object(&g, 1);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4, 5]);
    settle(&mut g, &[target(artifact)]);
    assert_eq!(g.characteristics(artifact).unwrap().power, Some(5.into()));
    let animator = object(&g, 0);
    cast_on(&mut g, 2, &[target(animator)], &[6]);
    assert!(
        !g.characteristics(artifact)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    checked(&g);
}

#[test]
fn cor4_a_noncreature_source_gains_indestructible_and_publishes_its_keywords() {
    // CR 613.1f: the Wall can gain an ability as an enchantment. It also
    // keeps the flying that Leap granted when it was a legal creature target.
    let mut g = with(
        board(&[AMARANTHINE_WALL, ONE_WITH_THE_STARS, DISENCHANT, LEAP]).seats(2),
        &[
            ("Amaranthine Wall", 0, false),
            ("One with the Stars", 0, true),
            ("Leap", 0, true),
            ("Disenchant", 0, true),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Island", 0, false),
            ("Plains", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let wall = object(&g, 0);
    cast_on(&mut g, 2, &[target(wall)], &[8]);
    cast_on(&mut g, 1, &[target(wall)], &[4, 5, 6, 7]);
    let c = g.characteristics(wall).unwrap();
    assert_eq!(c.kind, CardKind::Enchantment);
    assert_eq!(c.power, None);
    assert!(keywords(&g, wall).contains(&KeywordAbility::Flying));

    Driver::cast(&mut g, CardId(3));
    Driver::pick_object(&mut g, wall);
    Driver::pay(&mut g, &[9, 10]);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: wall,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[11, 12]);
    while g.state.rules.stack.len() == 2 {
        Driver::pass(&mut g);
        Driver::request(&mut g, u64::MAX);
    }
    assert_eq!(g.state.rules.stack.len(), 1);
    assert!(
        g.current_keywords(wall)
            .contains(&KeywordAbility::Indestructible)
    );
    assert!(keywords(&g, wall).contains(&KeywordAbility::Indestructible));
    checked(&g);
    let snapshot = g.snapshot().unwrap();
    let mut restored = restore_snapshot(&g, &snapshot);
    assert_eq!(keywords(&restored, wall), keywords(&g, wall));
    settle(&mut restored, &[]);
    assert_eq!(restored.current(wall).unwrap().zone, Zone::Battlefield);
}

#[test]
fn a_self_pump_takes_effect_when_its_source_later_becomes_a_creature() {
    use mtg_contracts::kir::{Change, Until};

    // CR 208.3a: an unanimated artifact keeps its own temporary P/T effect.
    let mut artifact = lowered(DARKSTEEL_BRUTE);
    artifact.name = "Private Pumping Artifact".into();
    let mut pump = artifact.activated[0].clone();
    pump.program.instructions = vec![Instruction::act(
        Verb::Continuous {
            what: SetExpr::One {
                object: Ref::Source,
            },
            changes: vec![Change::PowerToughness {
                power: Amount::fixed(1),
                toughness: Amount::fixed(1),
            }],
            until: Until::EndOfTurn,
        },
        0,
    )];
    artifact.activated.push(pump);
    artifact.source_labels = None;
    artifact.capabilities = artifact.requirements();
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(artifact);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let b = Board::new(catalog, "self-pump-before-animation").step(TurnStep::PrecombatMain);
    let mut g = with(
        b,
        &[
            ("Private Pumping Artifact", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let source = object(&g, 0);
    for (ability, mana, power) in [(1, [1, 2, 3], None), (0, [4, 5, 6], Some(3.into()))] {
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: source,
                ability: ActivatedAbilityIdentity::Printed { index: ability },
            },
        );
        Driver::pay(&mut g, &mana);
        settle(&mut g, &[]);
        assert_eq!(g.characteristics(source).unwrap().power, power);
    }
    next_turn(&mut g);
    assert_eq!(g.characteristics(source).unwrap().power, None);
}

#[test]
fn lane4_land_allowance_preserves_main_phase_limits_and_expires() {
    let mut g = with(
        board(&[EXPLORE]).seats(2),
        &[
            ("Explore", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let first = object(&g, 1);
    Driver::action(&mut g, Action::PlayLand { object: first });
    settle(&mut g, &[]);
    let extra = object(&g, 2);
    let extra_land = Candidate::Action {
        action: Action::PlayLand { object: extra },
    };
    assert!(
        !Driver::request(&mut g, u64::MAX)
            .candidates
            .contains(&extra_land)
    );
    cast_on(&mut g, 0, &[], &[4, 5]);
    assert!(
        Driver::request(&mut g, u64::MAX)
            .candidates
            .contains(&extra_land)
    );
    Driver::action(&mut g, Action::PlayLand { object: extra });
    settle(&mut g, &[]);
    let third = object(&g, 3);
    assert!(
        !Driver::request(&mut g, u64::MAX)
            .candidates
            .contains(&Candidate::Action {
                action: Action::PlayLand { object: third }
            },)
    );
    next_turn(&mut g);
    assert!(g.state.rules.effects.is_empty());
    checked(&g);
}

fn next_turn(g: &mut Game) {
    let turn = g.state.rules.turn.number;
    for _ in 0..100 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.turn.number > turn {
            return;
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("cleanup did not finish");
}

// CR 302.6, 514.2, 613.7b, 800.4a: cleanup exposes the older grant, and the
// older effect ends when its recipient leaves.
#[test]
fn resolved_continuous_control_order_cleanup_and_departure() {
    let mut g = with(
        board(&[ACT_OF_TREASON, INVOKE_THE_WINDS]),
        &[
            ("Invoke the Winds", 0, true),
            ("Act of Treason", 1, true),
            ("Grizzly Bears", 2, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
        ],
    );
    let bears = object(&g, 2);
    cast_on(&mut g, 0, &[target(bears)], &[3, 4, 5, 6, 7]);
    assert_eq!(g.current(bears).unwrap().controller, PlayerId(0));
    next_turn(&mut g);
    while g.state.rules.turn.step != TurnStep::PrecombatMain {
        Driver::pass(&mut g);
        Driver::request(&mut g, u64::MAX);
    }
    cast_on(&mut g, 1, &[target(bears)], &[8, 9, 10]);
    assert_eq!(g.current(bears).unwrap().controller, PlayerId(1));
    assert!(!g.current(bears).unwrap().attack_ready);
    assert!(keywords(&g, bears).contains(&KeywordAbility::Haste));
    next_turn(&mut g);
    assert_eq!(g.current(bears).unwrap().controller, PlayerId(0));
    assert!(!keywords(&g, bears).contains(&KeywordAbility::Haste));
    let mut forged = g.fork();
    let effect = forged.state.rules.effects.first_mut().unwrap();
    let ResolvedEffectKind::Continuous { targets, .. } = &mut effect.kind else {
        panic!("persistent grant");
    };
    targets.push(bears);
    assert!(forged.validate_state().is_err());
    g.concede(PlayerId(0)).unwrap();
    Driver::request(&mut g, u64::MAX);
    assert_eq!(g.current(bears).unwrap().controller, PlayerId(2));
    assert!(g.state.rules.effects.is_empty());
    checked(&g);
}

// CR 611.2c, 613.1d-f, 613.4b-c, 613.7b: a later set overwrites base P/T
// on one captured land, an existing pump applies after both, and a new
// land remains outside the mass animation.
#[test]
fn resolved_continuous_animation_captures_and_layers() {
    let mut g = with(
        board(&[NATURAL_AFFINITY, HYDROFORM]),
        &[
            ("Natural Affinity", 0, true),
            ("Hydroform", 0, true),
            ("Giant Growth", 0, true),
            ("Forest", 1, false),
            ("Forest", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Island", 0, false),
        ],
    );
    let land = object(&g, 3);
    cast_on(&mut g, 0, &[], &[5, 6, 7]);
    assert_eq!(g.characteristics(land).unwrap().power, Some(2.into()));
    cast_on(&mut g, 2, &[target(land)], &[8]);
    cast_on(&mut g, 1, &[target(land)], &[9, 10]);
    let facts = g.characteristics(land).unwrap();
    assert!(facts.has_type(CardKind::Creature) && facts.has_type(CardKind::Land));
    assert_eq!(facts.power, Some(6.into()));
    assert_eq!(facts.toughness, Some(6.into()));
    assert_eq!(facts.subtypes, ["Forest", "Elemental"]);
    assert!(keywords(&g, land).contains(&KeywordAbility::Flying));
    let land_in_hand = object(&g, 4);
    Driver::action(
        &mut g,
        Action::PlayLand {
            object: land_in_hand,
        },
    );
    settle(&mut g, &[]);
    let entrant = object(&g, 4);
    assert!(
        !g.characteristics(entrant)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    next_turn(&mut g);
    assert!(
        !g.characteristics(land)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert_eq!(g.characteristics(land).unwrap().power, None);
    checked(&g);
}

// CR 611.2b: Sower must still be present when its trigger resolves, and
// the first departure ends its grant even when the target stays.
#[test]
fn resolved_continuous_source_duration_ends_when_the_source_leaves() {
    let mut g = with(
        board(&[SOWER]),
        &[
            ("Sower of Temptation", 0, true),
            ("Grizzly Bears", 1, false),
            ("Unsummon", 0, true),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
        ],
    );
    let bears = object(&g, 1);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4, 5, 6]);
    settle(&mut g, &[target(bears)]);
    assert_eq!(g.current(bears).unwrap().controller, PlayerId(0));
    let source = object(&g, 0);
    cast_on(&mut g, 2, &[target(source)], &[7]);
    assert_eq!(g.current(bears).unwrap().controller, PlayerId(1));
    assert!(g.state.rules.effects.is_empty());
    checked(&g);
}

// CR 107.3, 611.2d, 613.4c: the paid X is frozen with its sign.
#[test]
fn resolved_continuous_signed_announced_x_is_frozen() {
    let mut g = with(
        board(&[DEATH_WIND]),
        &[
            ("Death Wind", 0, true),
            ("Grizzly Bears", 1, false),
            ("Swamp", 0, false),
            ("Swamp", 0, false),
        ],
    );
    let bears = object(&g, 1);
    Driver::cast(&mut g, CardId(0));
    let announce = Driver::request(&mut g, u64::MAX);
    assert_eq!(announce.reason, Reason::AnnounceX);
    g.respond(
        announce.player,
        announce.id,
        Answer::Number { value: 1.into() },
    )
    .unwrap();
    Driver::pick_object(&mut g, bears);
    Driver::pay(&mut g, &[2, 3]);
    settle(&mut g, &[]);
    assert_eq!(g.characteristics(bears).unwrap().power, Some(1.into()));
    assert_eq!(g.characteristics(bears).unwrap().toughness, Some(1.into()));
    let mut forged = g.fork();
    let effect = forged.state.rules.effects.first_mut().unwrap();
    let ResolvedEffectKind::Continuous { announced_x, .. } = &mut effect.kind else {
        panic!("X pump");
    };
    *announced_x = Some(2.into());
    assert!(forged.validate_state().is_err());
    next_turn(&mut g);
    assert_eq!(g.characteristics(bears).unwrap().power, Some(2.into()));
    checked(&g);
}

// CR 613.1e, 613.7: entry and resolution use one timestamp domain.
#[test]
fn resolved_continuous_setter_orders_between_two_static_sources() {
    let mut g = with(
        board(&[CRIMSON_WISPS, DARKEST_HOUR, THRAN_LENS]),
        &[
            ("Crimson Wisps", 0, true),
            ("Darkest Hour", 0, false),
            ("Thran Lens", 0, true),
            ("Grizzly Bears", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let bears = object(&g, 3);
    assert_eq!(g.characteristics(bears).unwrap().colors, [Color::B]);
    cast_on(&mut g, 0, &[target(bears)], &[4]);
    assert_eq!(g.characteristics(bears).unwrap().colors, [Color::R]);
    cast_on(&mut g, 2, &[], &[5, 6]);
    assert!(g.characteristics(bears).unwrap().colors.is_empty());
    let mut forged = g.fork();
    let effect = forged.state.rules.effects.first_mut().unwrap();
    assert!(matches!(effect.kind, ResolvedEffectKind::Continuous { .. }));
    effect.timestamp = u64::MAX;
    assert!(forged.validate_state().is_err());
}

// CR 302.6, 510.2, 613.1f, 702.10 and 702.111: haste permits the attack,
// menace prevents a single blocker, and the captured grants survive damage validation.
#[test]
fn resolved_continuous_stolen_creature_with_menace_deals_combat_damage() {
    let mut g = with(
        board(&[LOSE_CALM]),
        &[
            ("Lose Calm", 0, true),
            ("Grizzly Bears", 1, false),
            ("Grizzly Bears", 1, false),
            ("Grizzly Bears", 1, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let [attacker, first, second] = [1, 2, 3].map(|card| object(&g, card));
    cast_on(&mut g, 0, &[target(attacker)], &[4, 5, 6, 7]);
    let request = blockers(&mut g, &[attacker]);
    assert!(
        g.respond(
            request.player,
            request.id,
            request.block(vec![(first, attacker)])
        )
        .is_err()
    );
    g.fork()
        .respond(
            request.player,
            request.id,
            request.block(vec![(first, attacker), (second, attacker)]),
        )
        .unwrap();
    unblocked_damage(&mut g, &request, 2);
}

// CR 205.2b, 510.2, 613.1d: a land with the creature type deals combat damage.
#[test]
fn resolved_continuous_animated_land_deals_combat_damage() {
    let mut g = with(
        board(&[NATURAL_AFFINITY]),
        &[
            ("Natural Affinity", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Grizzly Bears", 1, false),
        ],
    );
    let land = object(&g, 1);
    cast_on(&mut g, 0, &[], &[2, 3, 4]);
    let request = blockers(&mut g, &[land]);

    let mut blocked = g.fork();
    let bears = object(&blocked, 5);
    blocked
        .respond(
            request.player,
            request.id,
            request.block(vec![(bears, land)]),
        )
        .unwrap();
    let graveyard = Zone::Graveyard { owner: PlayerId(0) };
    for _ in 0..20 {
        let decision = Driver::request(&mut blocked, u64::MAX);
        if blocked.zone(object(&blocked, 1)) == Some(graveyard) {
            break;
        }
        let pass = mtg_witness::temporary::pass(&decision);
        blocked.respond(decision.player, decision.id, pass).unwrap();
    }
    assert_eq!(blocked.zone(object(&blocked, 1)), Some(graveyard));
    checked(&blocked);

    unblocked_damage(&mut g, &request, 2);
}

// CR 122.1a, 122.2, 613.4c: a +1/+1 counter remains on the Forest when
// animation ends, with no power or toughness to modify until it animates again.
#[test]
fn resolved_continuous_animated_land_keeps_counter_after_cleanup() {
    let mut g = with(
        board(&[NATURAL_AFFINITY, RUBBLEBELT_MAVERICK]).card(
            "Rubblebelt Maverick",
            0,
            0,
            Zone::Graveyard { owner: PlayerId(0) },
        ),
        &[
            ("Natural Affinity", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let maverick = object(&g, 0);
    let land = object(&g, 2);
    cast_on(&mut g, 1, &[], &[3, 4, 5]);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: maverick,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut g, land);
    Driver::pay(&mut g, &[6]);
    settle(&mut g, &[]);
    assert_eq!(g.characteristics(land).unwrap().power, Some(3.into()));

    next_turn(&mut g);
    let current = g.characteristics(land).unwrap();
    assert!(!current.has_type(CardKind::Creature));
    assert_eq!(current.power, None);
    assert_eq!(g.current(land).unwrap().plus_one_counters, 1.into());
    checked(&g);
}

// CR 205.2b, 601.2c, 613.1d: the simulator's permitted view retains the
// creature type of the animated land, and the engine accepts its selection.
#[test]
fn resolved_continuous_bolt_policy_targets_an_animated_land() {
    use mtg_core::query::{self, Tri};
    use mtg_sim::policy::{Policy, Strategy};

    let mut g = with(
        board(&[NATURAL_AFFINITY]),
        &[
            ("Natural Affinity", 0, true),
            ("Forest", 1, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Lightning Bolt", 0, true),
            ("Mountain", 0, false),
        ],
    );
    cast_on(&mut g, 0, &[], &[2, 3, 4]);
    Driver::cast(&mut g, CardId(5));
    let request = Driver::request(&mut g, u64::MAX);
    let session = g.player_session(request.player);
    let QueryResult::Complete(QueryValue::Observation(observation)) =
        session.observe(Budget::unlimited())
    else {
        panic!("expected permitted observation");
    };
    let decision = observation.decision.as_ref().unwrap();
    let Reason::Targets { specs } = &decision.reason else {
        panic!("expected Bolt target");
    };
    let view = &observation.view;
    let forest = view
        .objects
        .iter()
        .find(|object| object.owner == PlayerId(1) && object.zone == Zone::Battlefield)
        .unwrap();
    let offered = Candidate::Object {
        object: forest.handle.clone(),
    };
    assert!(decision.index(&offered).is_some());
    assert_eq!(
        query::matches_target_domain(&query::in_view(view, forest), view.viewer, &specs[0].domain),
        Tri::Yes
    );
    let answer = Strategy::new(&g.prepared.catalog, Policy::Develop, [0; 4])
        .choose(&observation)
        .unwrap();
    assert_eq!(answer, decision.pick_one(&offered).unwrap());
    let QueryResult::Complete(QueryValue::Validated(receipt)) =
        session.check_response(decision.id.clone(), answer, Budget::unlimited())
    else {
        panic!("invalid permitted answer");
    };
    g.submit(receipt).unwrap();
    Driver::pay(&mut g, &[6]);
    settle(&mut g, &[]);
    assert_eq!(
        g.zone(object(&g, 1)),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
}

fn unblocked_damage(g: &mut Game, request: &Decision<Rules>, damage: i64) {
    assert_eq!(request.player, PlayerId(1));
    let mut expected = g.state.rules.players[1].life.clone();
    expected.subtract(&damage.into());
    g.respond(request.player, request.id, request.block(vec![]))
        .unwrap();
    for _ in 0..20 {
        let decision = Driver::request(g, u64::MAX);
        if g.state.rules.players[1].life == expected {
            checked(g);
            return;
        }
        let pass = mtg_witness::temporary::pass(&decision);
        g.respond(decision.player, decision.id, pass).unwrap();
    }
    panic!("unblocked attacker failed to deal combat damage");
}

#[test]
fn combat_prohibitions_require_their_runtime_capability() {
    for raw in [FALTER, CROSSWAY_VAMPIRE, ROGUES_PASSAGE] {
        let definition = lowered(raw);
        assert!(
            definition
                .capabilities
                .contains(&Capability::TemporaryCombatProhibitionV1)
        );
    }
}

// CR 611.2c, 613.11: Falter modifies the rules, so the class is read at the
// block declaration; a flier is not restricted. CR 514.2 ends it at cleanup.
#[test]
fn falter_stops_only_nonflying_blockers_this_turn() {
    let mut g = with(
        board(&[FALTER]),
        &[
            ("Falter", 0, true),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 1, false),
            ("Vampire Nighthawk", 1, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let [attacker, ground, flier] = [1, 2, 3].map(|i| object(&g, i));
    let before = blockers(&mut g.fork(), &[attacker]);
    assert!(may_block(&before, ground, attacker));
    Driver::cast(&mut g, CardId(0));
    pay(&mut g);
    settle(&mut g, &[]);
    assert_eq!(g.state.rules.effects.len(), 1);
    let r = blockers(&mut g, &[attacker]);
    assert!(!may_block(&r, ground, attacker));
    assert!(may_block(&r, flier, attacker));
    g.respond(r.player, r.id, r.block(vec![(ground, attacker)]))
        .unwrap_err();
    let turn = g.state.rules.turn.number;
    for _ in 0..80 {
        if g.state.rules.turn.number != turn {
            break;
        }
        let r = Driver::request(&mut g, u64::MAX);
        let answer = mtg_witness::temporary::pass(&r);
        g.respond(r.player, r.id, answer).unwrap();
    }
    assert_ne!(g.state.rules.turn.number, turn);
    assert!(g.state.rules.effects.is_empty());
    checked(&g);
}

// CR 603.3d, 608.2b: the entry trigger's target cannot block this turn.
#[test]
fn crossway_vampire_trigger_restricts_its_target() {
    let mut g = with(
        board(&[CROSSWAY_VAMPIRE]),
        &[
            ("Crossway Vampire", 0, true),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 1, false),
            ("Colossal Dreadmaw", 1, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let [attacker, bears, big] = [1, 2, 3].map(|i| object(&g, i));
    Driver::cast(&mut g, CardId(0));
    pay(&mut g);
    settle(&mut g, &[target(big)]);
    let r = blockers(&mut g, &[attacker]);
    assert!(!may_block(&r, big, attacker));
    assert!(may_block(&r, bears, attacker));
}

// CR 509.1b: Rogue's Passage makes its target unblockable this turn.
#[test]
fn rogues_passage_makes_the_target_unblockable() {
    let mut g = with(
        board(&[ROGUES_PASSAGE]),
        &[
            ("Rogue's Passage", 0, false),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 0, false),
            ("Colossal Dreadmaw", 1, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let [passage, sneaky, plain, big] = [0, 1, 2, 3].map(|i| object(&g, i));
    assert_eq!(g.definition(passage.card).unwrap().activated.len(), 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: passage,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.entity_targets(vec![target(sneaky)]))
        .unwrap();
    Driver::pay(&mut g, &[4, 5, 6, 7]);
    settle(&mut g, &[]);
    let r = blockers(&mut g, &[sneaky, plain]);
    assert!(!may_block(&r, big, sneaky));
    assert!(may_block(&r, big, plain));
}

// CR 702.16a,b,g: two separate fixed-color protections; red Lightning Bolt
// cannot target Akroma. CR 702.16h: each color is five separate abilities.
#[test]
fn printed_fixed_color_protection_blocks_bolt_targeting() {
    let akroma = lowered(AKROMA);
    assert!(
        akroma
            .keywords
            .contains(&KeywordAbility::ProtectionFromBlack)
    );
    assert!(akroma.keywords.contains(&KeywordAbility::ProtectionFromRed));
    assert!(
        !akroma
            .keywords
            .contains(&KeywordAbility::ProtectionFromWhite)
    );
    let angel = lowered(IRIDESCENT_ANGEL);
    for k in [
        KeywordAbility::ProtectionFromWhite,
        KeywordAbility::ProtectionFromBlue,
        KeywordAbility::ProtectionFromBlack,
        KeywordAbility::ProtectionFromRed,
        KeywordAbility::ProtectionFromGreen,
    ] {
        assert!(angel.keywords.contains(&k));
    }
    let mut g = with(
        board(&[AKROMA, IRIDESCENT_ANGEL]),
        &[
            ("Lightning Bolt", 0, true),
            ("Akroma, Angel of Wrath", 1, false),
            ("Iridescent Angel", 1, false),
            ("Grizzly Bears", 1, false),
            ("Mountain", 0, false),
        ],
    );
    let [akroma, angel, bears] = [1, 2, 3].map(|i| object(&g, i));
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    assert!(matches!(r.reason, Reason::Targets { .. }));
    assert!(r.index(&Candidate::Object { object: akroma }).is_none());
    assert!(r.index(&Candidate::Object { object: angel }).is_none());
    assert!(r.index(&Candidate::Object { object: bears }).is_some());
}

// Protection from creature types is not a fixed color; the printed keyword
// reader does not spell it, so the block account declines the line.
#[test]
fn protection_from_subtypes_rejects() {
    crate::account_rejects(BANESLAYER, "account:keywords:unspelled");
}

// CR 611.3a, 613.1f, 702.12b: Avacyn grants indestructible to other
// permanents its controller controls, including lands; Murder fails.
#[test]
fn avacyn_grants_indestructible_to_other_permanents() {
    let mut g = with(
        board(&[AVACYN]),
        &[
            ("Avacyn, Angel of Hope", 0, false),
            ("Murder", 0, true),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 1, false),
            ("Swamp", 0, false),
            ("Swamp", 0, false),
            ("Swamp", 0, false),
        ],
    );
    let [avacyn, bears, theirs, swamp] = [0, 2, 3, 4].map(|i| object(&g, i));
    assert!(keywords(&g, bears).contains(&KeywordAbility::Indestructible));
    assert_eq!(keywords(&g, swamp), [KeywordAbility::Indestructible]);
    assert!(!keywords(&g, theirs).contains(&KeywordAbility::Indestructible));
    assert_eq!(
        keywords(&g, avacyn)
            .iter()
            .filter(|k| **k == KeywordAbility::Indestructible)
            .count(),
        1
    );
    Driver::cast(&mut g, CardId(1));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.entity_targets(vec![target(bears)]))
        .unwrap();
    pay(&mut g);
    settle(&mut g, &[]);
    assert_eq!(g.current(bears).unwrap().zone, Zone::Battlefield);
}

// CR 702.11b: Leonin Abunas gives its controller's artifacts hexproof.
#[test]
fn leonin_abunas_grants_artifacts_hexproof() {
    let g = with(
        board(&[LEONIN_ABUNAS]),
        &[
            ("Leonin Abunas", 0, false),
            ("Sol Ring", 0, false),
            ("Sol Ring", 1, false),
        ],
    );
    let [abunas, ring, theirs] = [0, 1, 2].map(|i| object(&g, i));
    assert_eq!(keywords(&g, ring), [KeywordAbility::Hexproof]);
    assert!(!g.targetable_by(ring, PlayerId(1)));
    assert!(g.targetable_by(ring, PlayerId(0)));
    assert!(g.targetable_by(theirs, PlayerId(0)));
    assert!(g.targetable_by(abunas, PlayerId(1)));
    checked(&g);
}

// CR 702.3b: an Aura-granted defender stops the enchanted creature attacking.
#[test]
fn zephyr_net_grants_defender_and_flying() {
    let mut g = with(
        board(&[ZEPHYR_NET]),
        &[
            ("Zephyr Net", 0, true),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
        ],
    );
    let [netted, free] = [1, 2].map(|i| object(&g, i));
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.entity_targets(vec![target(netted)]))
        .unwrap();
    pay(&mut g);
    settle(&mut g, &[]);
    let granted = keywords(&g, netted);
    assert!(granted.contains(&KeywordAbility::Defender));
    assert!(granted.contains(&KeywordAbility::Flying));
    let r = attackers(&mut g);
    assert!(r.index(&Candidate::Object { object: netted }).is_none());
    assert!(r.index(&Candidate::Object { object: free }).is_some());
}

/// CR 613.8: Hivestone depends on the animation for this recipient.
/// Hydroform sets a creature subtype before the older effect adds Sliver.
#[test]
fn creature_subtype_addition_waits_for_animation() {
    const HIVESTONE: &str = record!("72aeed80-653b-4c53-ba65-a339aad14b9a");
    let mut g = with(
        board(&[HIVESTONE, HYDROFORM]),
        &[
            ("Hivestone", 0, false),
            ("Hydroform", 0, true),
            ("Forest", 0, false),
            ("Island", 0, false),
            ("Forest", 0, false),
        ],
    );
    let land = object(&g, 2);
    assert!(!g.characteristics(land).unwrap().has_subtype("Sliver"));
    cast_on(&mut g, 1, &[target(land)], &[3, 4]);
    let facts = g.characteristics(land).unwrap();
    assert!(facts.has_subtype("Elemental"));
    assert!(facts.has_subtype("Sliver"));
    checked(&g);
}

/// Frozen R7-2 Lieutenant sources: "As long as you control your commander,
/// this creature gets +2/+2 and other creatures you control get +2/+2 and
/// have trample." and "... this creature gets +2/+2 and creatures you
/// control have vigilance."
const THUNDERFOOT_BALOTH: &str = include_str!(concat!(
    "../../../../tests/fixtures/cards/",
    "f55334d9-1ec2-4667-bf28-5a0384d6f053.json"
));
const ANGELIC_FIELD_MARSHAL: &str = include_str!(concat!(
    "../../../../tests/fixtures/cards/",
    "502575f4-7c56-44bc-a77f-ae28d66c8e1f.json"
));

/// Baloth, Field Marshal and Grizzly Bears for P0 (cards 0-2), Isamaru
/// owned by `owner` and controlled by `controller` (card 3), designated a
/// commander when `designated`, and Act of Treason with three Mountains for
/// P1 (cards 4-7).
fn lieutenants(owner: u8, controller: u8, designated: bool) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(lowered(ACT_OF_TREASON));
    for raw in [THUNDERFOOT_BALOTH, ANGELIC_FIELD_MARSHAL] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("Lieutenant witness failed: {result:?}");
        };
        definition.validate().unwrap();
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "lieutenants")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Thunderfoot Baloth", 0, 0, false)
        .permanent_or_hand("Angelic Field Marshal", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Isamaru, Hound of Konda", owner, controller, false)
        .permanent_or_hand("Act of Treason", 1, 1, true)
        .permanent_or_hand("Mountain", 1, 1, false)
        .permanent_or_hand("Mountain", 1, 1, false)
        .permanent_or_hand("Mountain", 1, 1, false);
    if designated {
        board = board.commander(CardId(3));
    }
    let mut game = Game::with_trace(board.libraries("Forest", 6).prepare(), TraceMode::Detailed);
    Driver::request(&mut game, u64::MAX);
    game
}

/// Whether P0's Lieutenant bonuses apply: the creatures' powers and the
/// Bears' granted keywords agree with `applies`.
fn assert_lieutenants(g: &Game, applies: bool, isamaru_pumped: bool) {
    let bonus = if applies { 2 } else { 0 };
    let power = |id: u32| g.characteristics(object(g, id)).unwrap().power.clone();
    assert_eq!(power(0), Some((5 + bonus).into()));
    assert_eq!(power(1), Some((3 + 2 * bonus).into()));
    assert_eq!(power(2), Some((2 + bonus).into()));
    assert_eq!(
        power(3),
        Some((2 + if isamaru_pumped { 2 } else { 0 }).into())
    );
    let bears = keywords(g, object(g, 2));
    assert_eq!(bears.contains(&KeywordAbility::Trample), applies);
    assert_eq!(bears.contains(&KeywordAbility::Vigilance), applies);
    checked(g);
}

/// CR 903.3, 613.4c, 613.1f: a Lieutenant's bonuses apply only while its
/// controller controls a commander that player owns. "Other creatures you
/// control" includes the commander itself. An opponent's commander you
/// control, your commander an opponent controls, or an undesignated card
/// does not count.
#[test]
fn lieutenants_apply_only_while_you_control_your_own_commander() {
    for (owner, controller, designated, applies) in [
        (0, 0, true, true),
        (1, 0, true, false),
        (0, 1, true, false),
        (0, 0, false, false),
    ] {
        let g = lieutenants(owner, controller, designated);
        assert_lieutenants(&g, applies, applies);
    }
}

/// CR 611.3a, 613.2, 800.4a: the condition is checked continuously. An
/// opponent who gains control of your commander turns both Lieutenants
/// off, and they apply again when control returns at end of turn.
#[test]
fn lieutenants_follow_control_of_the_commander() {
    let mut g = lieutenants(0, 0, true);
    assert_lieutenants(&g, true, true);
    next_turn(&mut g);
    while g.state.rules.turn.step != TurnStep::PrecombatMain {
        Driver::pass(&mut g);
        Driver::request(&mut g, u64::MAX);
    }
    let isamaru = object(&g, 3);
    cast_on(&mut g, 4, &[target(isamaru)], &[5, 6, 7]);
    assert_eq!(g.current(isamaru).unwrap().controller, PlayerId(1));
    assert_lieutenants(&g, false, false);
    next_turn(&mut g);
    assert_eq!(g.current(isamaru).unwrap().controller, PlayerId(0));
    assert_lieutenants(&g, true, true);
}

/// CR 604.1, 611.3a: Thresher Lizard "gets +1/+2 as long as you have one
/// or fewer cards in hand". With two cards in its controller's hand it is a
/// 3/2; playing one makes it a 4/4. The opponent's larger hand is not read.
#[test]
fn thresher_lizard_reads_only_its_controllers_hand_size() {
    let mut g = with(
        board(&[THRESHER_LIZARD]),
        &[
            ("Thresher Lizard", 0, false),
            ("Forest", 0, true),
            ("Forest", 0, true),
            ("Forest", 1, true),
            ("Forest", 1, true),
            ("Forest", 1, true),
        ],
    );
    let lizard = object(&g, 0);
    let pt = |g: &Game| {
        let c = g.characteristics(lizard).unwrap();
        (c.power.unwrap(), c.toughness.unwrap())
    };
    assert_eq!(pt(&g), (3.into(), 2.into()));
    checked(&g);
    let forest = object(&g, 1);
    Driver::action(&mut g, Action::PlayLand { object: forest });
    Driver::request(&mut g, u64::MAX);
    assert_eq!(pt(&g), (4.into(), 4.into()));
    checked(&g);
}
