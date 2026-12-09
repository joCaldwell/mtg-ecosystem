//! current-cut witnesses for temporary combat prohibitions, printed fixed-color
//! protection and static keyword grants. CR 508.1c, 509.1b, 514.2, 611.2a/c,
//! 611.3a, 613.1f, 613.11, 702.3b, 702.11b, 702.12b, 702.16a/b/g/h.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const FALTER: &str = record!("d4b50749-a016-4aff-8d70-a1707cabf57b");
const COSMOTRONIC_WAVE: &str = record!("079ac521-9414-46c1-acd9-2ff2ff047d22");
const HERO_OF_OXID_RIDGE: &str = record!("f18799c4-ec54-4435-be51-03ea25809289");
const AKROMA: &str = record!("107f204c-9fd3-490d-8887-be63d14fc6a4");
const IRIDESCENT_ANGEL: &str = record!("28fa9211-96bb-4fef-81bf-8f58114a8df7");
const AVACYN: &str = record!("216cb26e-8da9-478b-bfbc-8030f7adee72");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
const KEIGA: &str = record!("521b1598-58c6-47a0-a7b3-021d70bf2b05");
const INVOKE_THE_WINDS: &str = record!("721c3255-953c-49cd-a5dd-852c3d09eae4");
const DEATH_WIND: &str = record!("a636b62a-340b-444d-9161-f6d3367b745c");
const NATURAL_AFFINITY: &str = record!("09a1ab1b-d9f0-4a2a-a448-3190f85006e4");
const HYDROFORM: &str = record!("d8b6ea82-da4e-4763-84b1-4caa214ed945");
const DARKEST_HOUR: &str = record!("5667376e-e59c-4b17-b096-5d92cdfe3db1");

const EXPLORE: &str = record!("b8f566ea-8283-4afa-9ac8-737e26419283");
const MIRROR_ENTITY: &str = record!("17e905ca-c0bd-473d-95a7-e180ba5fea43");
const VEDALKEN_HUMILIATOR: &str = record!("17c3a888-84d2-4c21-8fa3-d2d825dd7601");
const GLORIOUS_CHARGE: &str = record!("754d5009-7887-4293-b554-b3decddb33f7");
const LEAP: &str = record!("e89a3ce0-6b38-4326-a7af-8575af371baa");
const SYLVAN_AWAKENING: &str = record!("66b46257-b64c-4672-bf47-12bf0bcd6f8f");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");

mod affected_set;
mod attached_statics;
mod durations;
mod recipient;
mod record;
mod static_control;
mod zoned_statics;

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
            Reason::OrderTriggers => Answer::Order {
                order: (0..r.candidates.len() as u32).collect(),
            },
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
fn lane4_land_allowance_preserves_main_phase_limits_and_expires() {
    let mut g = with(
        board(&[EXPLORE]),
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
// CR 302.6, 510.2, 613.1f, 702.10 and 702.111: haste permits the attack,
// menace prevents a single blocker, and the captured grants survive damage validation.
// CR 205.2b, 510.2, 613.1d: a land with the creature type deals combat damage.
// CR 122.1a, 122.2, 613.4c: a +1/+1 counter remains on the Forest when
// animation ends, with no power or toughness to modify until it animates again.
// CR 205.2b, 601.2c, 613.1d: the simulator's permitted view retains the
// creature type of the animated land, and the engine accepts its selection.

// CR 611.2c, 613.11: a resolving "[class] can't block this turn" modifies the
// rules, so the class is read at the block declaration, "your opponents"
// from the saved controller (CR 109.5). Each row restores the game with its
// saved class before declaring. CR 514.2 ends it at cleanup.
#[test]
fn a_class_of_creatures_cant_block_this_turn() {
    // (card, cast from hand, board, attacker, can't block, may block)
    type Row = (
        &'static str,
        bool,
        &'static [(&'static str, u8, bool)],
        u32,
        u32,
        Option<u32>,
    );
    let rows: [Row; 3] = [
        // Falter: a flier is outside "creatures without flying".
        (
            FALTER,
            true,
            &[
                ("Falter", 0, true),
                ("Grizzly Bears", 0, false),
                ("Grizzly Bears", 1, false),
                ("Vampire Nighthawk", 1, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
            ],
            1,
            2,
            Some(3),
        ),
        // Cosmotronic Wave: its caster's opponent's 2/2 survives the damage and can't block.
        (
            COSMOTRONIC_WAVE,
            true,
            &[
                ("Cosmotronic Wave", 0, true),
                ("Grizzly Bears", 0, false),
                ("Grizzly Bears", 1, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
            ],
            1,
            2,
            None,
        ),
        // Hero of Oxid Ridge's attack trigger: power 1 can't block, power 2 may.
        (
            HERO_OF_OXID_RIDGE,
            false,
            &[
                ("Hero of Oxid Ridge", 0, false),
                ("Llanowar Elves", 1, false),
                ("Grizzly Bears", 1, false),
            ],
            0,
            1,
            Some(2),
        ),
    ];
    for (raw, cast, cards, attacker, banned, free) in rows {
        let mut g = with(board(&[raw]), cards);
        let [attacker, banned] = [attacker, banned].map(|i| object(&g, i));
        let free = free.map(|i| object(&g, i));
        if cast {
            assert!(may_block(
                &blockers(&mut g.fork(), &[attacker]),
                banned,
                attacker
            ));
            Driver::cast(&mut g, CardId(0));
            pay(&mut g);
            settle(&mut g, &[]);
        }
        blockers(&mut g, &[attacker]);
        checked(&g);
        let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
        let r = Driver::request(&mut g, u64::MAX);
        assert_eq!(r.reason, Reason::Blockers);
        assert!(!may_block(&r, banned, attacker));
        if let Some(free) = free {
            assert!(may_block(&r, free, attacker));
        }
        g.respond(r.player, r.id, r.block(vec![(banned, attacker)]))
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
}

// CR 603.3d, 608.2b: the entry trigger's target cannot block this turn.
// CR 509.1b: Rogue's Passage makes its target unblockable this turn.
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
// CR 702.3b: an Aura-granted defender stops the enchanted creature attacking.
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
