//! current-cut witnesses for temporary combat prohibitions, printed fixed-color
//! protection and static keyword grants. CR 508.1c, 509.1b, 514.2, 611.2a/c,
//! 611.3a, 613.1f, 613.11, 702.3b, 702.11b, 702.12b, 702.16a/b/g/h.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const FALTER: &str = record!("d4b50749-a016-4aff-8d70-a1707cabf57b");
const COSMOTRONIC_WAVE: &str = record!("079ac521-9414-46c1-acd9-2ff2ff047d22");
const HERO_OF_OXID_RIDGE: &str = record!("f18799c4-ec54-4435-be51-03ea25809289");
const AKROMA: &str = record!("107f204c-9fd3-490d-8887-be63d14fc6a4");
const IRIDESCENT_ANGEL: &str = record!("28fa9211-96bb-4fef-81bf-8f58114a8df7");
const AVACYN: &str = record!("216cb26e-8da9-478b-bfbc-8030f7adee72");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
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

fn with(mut board: Board, cards: &[(&str, u8, bool)]) -> Game {
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    board.libraries("Forest", 6).start()
}

/// Answer targets with `targets`, pass priority and stop on an empty stack.
fn settle(g: &mut Game, targets: &[TargetEntity]) {
    g.resolve_with(|_, r| match &r.reason {
        Reason::Targets { .. } => r.entity_targets(targets.to_vec()),
        x => panic!("settle {x:?}"),
    });
    g.checked_recoverable();
}

fn attackers(g: &mut Game) -> Decision<Rules> {
    let d = g.next_choice();
    assert_eq!(d.reason, Reason::Attackers, "{d:?}");
    d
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
fn lane4_later_base_setter_keeps_the_locked_pump() {
    let mut g = setup(
        &[GLORIOUS_CHARGE, MIRROR_ENTITY, LEAP],
        "0H Glorious Charge; 0B Mirror Entity; 0B Grizzly Bears; 0H Grizzly Bears; 0H Leap; \
     1B Grizzly Bears; 0B Plains; 0B Forest*6; 0B Island; libs Forest*6",
    );
    let bears = g.obj(2);
    exec(&mut g, "play 0 pay=6,7 check");
    assert_eq!(g.characteristics(bears).unwrap().power, Some(3.into()));
    exec(&mut g, "play 3 pay=8,9 check");
    let entrant = g.obj(3);
    assert_eq!(g.characteristics(entrant).unwrap().power, Some(2.into()));

    exec(&mut g, "use 1 x=3 pay=10,11,12 check");
    assert_eq!(g.characteristics(bears).unwrap().power, Some(4.into()));
    assert_eq!(g.characteristics(entrant).unwrap().power, Some(3.into()));
    assert!(g.characteristics(bears).unwrap().all_creature_types);
    assert!(g.characteristics(entrant).unwrap().all_creature_types);

    exec(&mut g, "play 4 t=2 pay=13 check; atk 2->1; to Blockers");
    check(&g, "has_kw 2=flying");
    assert!(!may_block(&g.req(), g.obj(5), bears));
    exec(&mut g, "blk -; next_turn");
    assert_eq!(g.characteristics(bears).unwrap().power, Some(2.into()));
    assert!(!g.characteristics(bears).unwrap().all_creature_types);
    assert!(!keywords(&g, bears).contains(&KeywordAbility::Flying));
    g.checked_recoverable();
}

#[test]
fn lane4_characteristics_expire_at_the_creators_next_turn() {
    let mut g = setup(
        &[SYLVAN_AWAKENING],
        "0H Sylvan Awakening; 0B Forest*3; 0H Forest; libs Forest*6",
    );
    exec(&mut g, "play 0 pay=1,2,3 check");
    let land = g.obj(1);
    assert_eq!(g.characteristics(land).unwrap().power, Some(2.into()));
    assert!(keywords(&g, land).contains(&KeywordAbility::Reach));
    exec(&mut g, "land 4; settle");
    assert!(
        !g.characteristics(g.obj(4))
            .unwrap()
            .has_type(CardKind::Creature)
    );
    for seat in 1..4 {
        g.next_turn();
        assert_eq!(g.state.rules.turn_owner, PlayerId(seat));
        assert_eq!(g.characteristics(land).unwrap().power, Some(2.into()));
        g.checked_recoverable();
    }
    g.next_turn();
    assert_eq!(g.state.rules.turn_owner, PlayerId(0));
    assert!(
        !g.characteristics(land)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert!(!keywords(&g, land).contains(&KeywordAbility::Reach));
    g.checked_recoverable();
}

#[test]
fn lane4_land_allowance_preserves_main_phase_limits_and_expires() {
    let mut g = setup(
        &[EXPLORE],
        "0H Explore; 0H Forest*3; 0B Forest*2; libs Forest*6",
    );
    exec(&mut g, "land 1; settle");
    let extra = g.obj(2);
    let extra_land = Candidate::Action {
        action: Action::PlayLand { object: extra },
    };
    assert!(!g.req().candidates.contains(&extra_land));
    exec(&mut g, "play 0 pay=4,5 check");
    assert!(g.req().candidates.contains(&extra_land));
    exec(&mut g, "land 2; settle");
    let third = g.obj(3);
    assert!(!g.req().candidates.contains(&Candidate::Action {
        action: Action::PlayLand { object: third }
    },));
    g.next_turn();
    assert!(g.state.rules.effects.is_empty());
    g.checked_recoverable();
}

// CR 302.6, 514.2, 613.7b, 800.4a: cleanup exposes the older grant, and the
// older effect ends when its recipient leaves.
#[test]
fn resolved_continuous_control_order_cleanup_and_departure() {
    let mut g = setup(
        &[ACT_OF_TREASON, INVOKE_THE_WINDS],
        "0H Invoke the Winds; 1H Act of Treason; 2B Grizzly Bears; 0B Island*5; 1B Mountain*3; libs Forest*6",
    );
    let bears = g.obj(2);
    exec(&mut g, "play 0 t=2 pay=3,4,5,6,7 check");
    check(&g, "ctrl 2=0");
    exec(&mut g, "to_main 1; play 1 t=2 pay=8,9,10 check");
    check(&g, "ctrl 2=1; has_kw 2=haste");
    assert!(!g.current(bears).unwrap().attack_ready);
    exec(&mut g, "next_turn");
    check(&g, "ctrl 2=0; no_kw 2=haste");
    let mut forged = g.fork();
    let effect = forged.state.rules.effects.first_mut().unwrap();
    let ResolvedEffectKind::Continuous { targets, .. } = &mut effect.kind else {
        panic!("persistent grant");
    };
    targets.push(bears);
    assert!(forged.validate_state().is_err());
    g.concede(PlayerId(0)).unwrap();
    g.req();
    assert_eq!(g.current(bears).unwrap().controller, PlayerId(2));
    assert!(g.state.rules.effects.is_empty());
    g.checked_recoverable();
}

// CR 611.2c, 613.1d-f, 613.4b-c, 613.7b: a later set overwrites base P/T
// on one captured land, an existing pump applies after both, and a new
// land remains outside the mass animation.
#[test]
fn resolved_continuous_animation_captures_and_layers() {
    let mut g = setup(
        &[NATURAL_AFFINITY, HYDROFORM],
        "0H Natural Affinity; 0H Hydroform; 0H Giant Growth; 1B Forest; 0H Forest; 0B Forest*5; \
     0B Island; libs Forest*6",
    );
    let land = g.obj(3);
    exec(&mut g, "play 0 pay=5,6,7 check");
    assert_eq!(g.characteristics(land).unwrap().power, Some(2.into()));
    exec(&mut g, "play 2 t=3 pay=8 check; play 1 t=3 pay=9,10 check");
    check(
        &g,
        "has_type 3=Creature; has_type 3=Land; pt 3=6/6; subtypes 3=Forest,Elemental; has_kw 3=flying",
    );
    exec(&mut g, "land 4; settle");
    assert!(
        !g.characteristics(g.obj(4))
            .unwrap()
            .has_type(CardKind::Creature)
    );
    exec(&mut g, "next_turn; recover");
    assert!(
        !g.characteristics(land)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert_eq!(g.characteristics(land).unwrap().power, None);
}

// CR 611.2b: Sower must still be present when its trigger resolves, and
// the first departure ends its grant even when the target stays.
// CR 107.3, 611.2d, 613.4c: the paid X is frozen with its sign.
#[test]
fn resolved_continuous_signed_announced_x_is_frozen() {
    let mut g = setup(
        &[DEATH_WIND],
        "0H Death Wind; 1B Grizzly Bears; 0B Swamp*2; libs Forest*6",
    );
    let bears = g.obj(1);
    exec(&mut g, "cast 0");
    assert_eq!(g.req().reason, Reason::AnnounceX);
    exec(&mut g, "x 1; t 1; pay 2,3; settle");
    check(&g, "pt 1=1/1");
    let mut forged = g.fork();
    let effect = forged.state.rules.effects.first_mut().unwrap();
    let ResolvedEffectKind::Continuous { announced_x, .. } = &mut effect.kind else {
        panic!("X pump");
    };
    *announced_x = Some(2.into());
    assert!(forged.validate_state().is_err());
    g.next_turn();
    assert_eq!(g.characteristics(bears).unwrap().power, Some(2.into()));
    g.checked_recoverable();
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
    for (raw, board, cast, attacker, banned, free) in [
        (
            FALTER,
            "0H Falter; 0B Grizzly Bears; 1B Grizzly Bears; 1B Vampire Nighthawk; 0B Mountain*2",
            "play 0 pay=4,5 check",
            1,
            2,
            Some(3),
        ),
        (
            COSMOTRONIC_WAVE,
            "0H Cosmotronic Wave; 0B Grizzly Bears; 1B Grizzly Bears; 0B Mountain*4",
            "play 0 pay=3,4,5,6 check",
            1,
            2,
            None,
        ),
        (
            HERO_OF_OXID_RIDGE,
            "0B Hero of Oxid Ridge; 1B Llanowar Elves; 1B Grizzly Bears",
            "",
            0,
            1,
            Some(2),
        ),
    ] {
        let mut g = setup(&[raw], &format!("{board}; libs Forest*6"));
        let attack = if cast.is_empty() {
            "atk 0->1; order 0,1; to Blockers".into()
        } else {
            format!("atk {attacker}->1; to Blockers")
        };
        let [attacker, banned] = [attacker, banned].map(|i| g.obj(i));
        let free = free.map(|i| g.obj(i));
        if !cast.is_empty() {
            let mut before = g.fork();
            exec(&mut before, &attack);
            assert!(may_block(&before.req(), banned, attacker));
            exec(&mut g, cast);
        }
        exec(&mut g, &attack);
        g.checked_recoverable();
        let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
        let r = g.req();
        assert_eq!(r.reason, Reason::Blockers);
        assert!(!may_block(&r, banned, attacker));
        if let Some(free) = free {
            assert!(may_block(&r, free, attacker));
        }
        g.respond(r.player, r.id, r.block(vec![(banned, attacker)]))
            .unwrap_err();
        exec(&mut g, "blk -; next_turn");
        assert!(g.state.rules.effects.is_empty());
        g.checked_recoverable();
    }
}

// CR 603.3d, 608.2b: the entry trigger's target cannot block this turn.
// CR 509.1b: Rogue's Passage makes its target unblockable this turn.
// CR 702.16a,b,g: two separate fixed-color protections; red Lightning Bolt
// cannot target Akroma. CR 702.16h: each color is five separate abilities.
#[test]
fn printed_fixed_color_protection_blocks_bolt_targeting() {
    let akroma = mtg_witness::lower_tiers(AKROMA, Tiers::EXECUTES);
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
    let angel = mtg_witness::lower_tiers(IRIDESCENT_ANGEL, Tiers::EXECUTES);
    for k in [
        KeywordAbility::ProtectionFromWhite,
        KeywordAbility::ProtectionFromBlue,
        KeywordAbility::ProtectionFromBlack,
        KeywordAbility::ProtectionFromRed,
        KeywordAbility::ProtectionFromGreen,
    ] {
        assert!(angel.keywords.contains(&k));
    }
    let mut g = setup(
        &[AKROMA, IRIDESCENT_ANGEL],
        "0H Lightning Bolt; 1B Akroma, Angel of Wrath; 1B Iridescent Angel; 1B Grizzly Bears; \
     0B Mountain; libs Forest*6",
    );
    let [akroma, angel, bears] = [1, 2, 3].map(|i| g.obj(i));
    exec(&mut g, "cast 0");
    let r = g.req();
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
    let mut g = setup(
        &[AVACYN],
        "0B Avacyn, Angel of Hope; 0H Murder; 0B Grizzly Bears; 1B Grizzly Bears; 0B Swamp*3; libs Forest*6",
    );
    let [avacyn, bears, theirs, swamp] = [0, 2, 3, 4].map(|i| g.obj(i));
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
    exec(&mut g, "play 1 t=2 pay=4,5,6 check");
    check(&g, "zone 2=B");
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

/// Whether P0's Lieutenant bonuses apply: the creatures' powers and the
/// Bears' granted keywords agree with `applies`.
fn assert_lieutenants(g: &Game, applies: bool, isamaru_pumped: bool) {
    let bonus = if applies { 2 } else { 0 };
    let power = |id: u32| g.characteristics(g.obj(id)).unwrap().power.clone();
    assert_eq!(power(0), Some((5 + bonus).into()));
    assert_eq!(power(1), Some((3 + 2 * bonus).into()));
    assert_eq!(power(2), Some((2 + bonus).into()));
    assert_eq!(
        power(3),
        Some((2 + if isamaru_pumped { 2 } else { 0 }).into())
    );
    let bears = keywords(g, g.obj(2));
    assert_eq!(bears.contains(&KeywordAbility::Trample), applies);
    assert_eq!(bears.contains(&KeywordAbility::Vigilance), applies);
    g.checked_recoverable();
}

/// CR 611.3a, 613.2, 800.4a: the condition is checked continuously. An
/// opponent who gains control of your commander turns both Lieutenants
/// off, and they apply again when control returns at end of turn.
#[test]
fn lieutenants_follow_control_of_the_commander() {
    let mut g = setup(
        &[THUNDERFOOT_BALOTH, ANGELIC_FIELD_MARSHAL, ACT_OF_TREASON],
        "profile=lieutenants; 0B Thunderfoot Baloth; 0B Angelic Field Marshal; 0B Grizzly Bears; \
         0B! Isamaru, Hound of Konda; 1H Act of Treason; 1B Mountain*3; libs Forest*6",
    );
    assert_lieutenants(&g, true, true);
    exec(&mut g, "to_main 1; play 4 t=3 pay=5,6,7 check");
    check(&g, "ctrl 3=1");
    assert_lieutenants(&g, false, false);
    exec(&mut g, "next_turn");
    check(&g, "ctrl 3=0");
    assert_lieutenants(&g, true, true);
}
