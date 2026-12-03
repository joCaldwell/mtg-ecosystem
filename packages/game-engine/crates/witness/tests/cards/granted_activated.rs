//! Quoted activated abilities granted by Auras: Hold for Ransom, Spawning
//! Grounds, Hermetic Study, Compulsory Rest and Archery Training from exact
//! current-cut source. The recipient
//! has the ability and its controller activates it (CR 113.10a, 602.1a);
//! inside the quotation the card's name is the grantor (CR 201.5a), read
//! as it is now or as last known (CR 113.7a, 608.2h), and "this creature"
//! is the recipient. No pinned ruling covers Hold for Ransom. Pinned CR
//! 113.7a, 113.10a, 201.5a, 302.6, 602.1a, 608.2h, 613.1f, 701.21a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Change, CounterKind, StaticEffect, Tiers, definition_tiers};
use mtg_contracts::strict_read;
use mtg_core::testkit::*;
use mtg_core::{ActivatedAbilityIdentity, GrantedAbilityId};

/// "Enchanted creature can't attack or block and has \"{7}: Hold for
/// Ransom's controller sacrifices it and draws a card. Activate only as a
/// sorcery.\""
const HOLD_FOR_RANSOM: &str =
    include_str!("../../../../tests/fixtures/cards/0c9336c0-c0ec-4fb4-af7c-a7766265e927.json");
/// "Enchanted land has \"{T}: Create a 5/5 green Beast creature token with
/// trample.\""
const SPAWNING_GROUNDS: &str =
    include_str!("../../../../tests/fixtures/cards/1961dd92-db0b-4f02-b9c8-08f760f4051b.json");
/// "Enchanted creature has \"{T}: This creature deals 1 damage to any
/// target.\""
const HERMETIC_STUDY: &str =
    include_str!("../../../../tests/fixtures/cards/792d7818-ee5c-4254-b969-7b50f475c629.json");
/// "Enchanted creature can't attack or block. Enchanted creature has \"{2},
/// Sacrifice this creature: You gain 2 life.\""
const COMPULSORY_REST: &str =
    include_str!("../../../../tests/fixtures/cards/020225db-5623-49c2-8cdf-1ec2a05b8b0a.json");
/// "Enchanted creature has \"{T}: This creature deals X damage to target
/// attacking or blocking creature, where X is the number of arrow counters on
/// Archery Training.\""
const ARCHERY_TRAINING: &str =
    include_str!("../../../../tests/fixtures/cards/acab4fa9-d9ab-4a89-a50f-0cee9d7ca0c3.json");
/// "All Forests are 1/1 creatures that are still lands."
const LIVING_LANDS: &str =
    include_str!("../../../../tests/fixtures/cards/8f0179fe-6d7d-49cc-ab06-d3b402c6fc8d.json");
/// "Destroy target artifact or enchantment."
const DISENCHANT: &str =
    include_str!("../../../../tests/fixtures/cards/a7e97fa9-4b72-4548-b854-5be5f18a6f1a.json");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen granted-activation witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(
        [
            HOLD_FOR_RANSOM,
            SPAWNING_GROUNDS,
            HERMETIC_STUDY,
            COMPULSORY_REST,
            ARCHERY_TRAINING,
            LIVING_LANDS,
            DISENCHANT,
        ]
        .map(lowered),
    );
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    catalog
}

/// Cards are numbered in order: `(name, controller, in hand)`.
fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::new(catalog(), "granted-activated-witness")
        .step(TurnStep::PrecombatMain)
        .seats(2);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    let mut g = Game::with_trace(board.libraries("Forest", 6).prepare(), TraceMode::Detailed);
    Driver::request(&mut g, u64::MAX);
    g
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// The grant of card `grantor`'s quoted ability (CR 113.10a, 613.1f).
fn grant_of(g: &Game, grantor: u32) -> GrantedAbilityId<ObjectId> {
    let d = g.definition(CardId(grantor)).unwrap();
    let (static_ability, change) = d
        .static_abilities
        .iter()
        .enumerate()
        .find_map(|(s, a)| match &a.effect {
            StaticEffect::Continuous { changes, .. } => changes
                .iter()
                .position(|c| matches!(c, Change::GrantAbility { .. }))
                .map(|c| (s as u32, c as u32)),
            _ => None,
        })
        .expect("a quoted grant");
    GrantedAbilityId {
        grantor: Driver::object(g, grantor),
        static_ability,
        change,
    }
}

fn activate(object: ObjectId, grant: GrantedAbilityId<ObjectId>) -> Action<Rules> {
    Action::ActivateAbility {
        object,
        ability: ActivatedAbilityIdentity::Granted { grant },
    }
}

/// The granted activations offered to the player with priority now.
fn offered(g: &mut Game) -> Vec<Action<Rules>> {
    let r = Driver::request(g, u64::MAX);
    assert_eq!(r.reason, Reason::Priority);
    r.candidates
        .into_iter()
        .filter_map(|c| match c {
            Candidate::Action { action } => Some(action),
            _ => None,
        })
        .filter(|a| {
            matches!(
                a,
                Action::ActivateAbility {
                    ability: ActivatedAbilityIdentity::Granted { .. },
                    ..
                }
            )
        })
        .collect()
}

/// Answer targets with `target`, pass priority and stop on an empty stack.
fn settle_on(g: &mut Game, target: Option<TargetEntity>) {
    for _ in 0..40 {
        let r = Driver::request(g, u64::MAX);
        let answer = match &r.reason {
            Reason::Targets { .. } => r.entity_targets(vec![target.expect("a target")]),
            Reason::Priority
                if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() =>
            {
                return;
            }
            Reason::Priority => mtg_witness::temporary::pass(&r),
            x => panic!("settle {x:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("stack did not settle");
}

/// Pass until `seat` holds priority in its precombat main phase.
fn main_phase_of(g: &mut Game, seat: PlayerId) {
    for _ in 0..200 {
        let r = Driver::request(g, u64::MAX);
        if r.player == seat
            && g.state.rules.active == Some(seat)
            && g.state.rules.turn.step == TurnStep::PrecombatMain
            && g.state.rules.stack.is_empty()
        {
            return;
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            Reason::OptionalEffect => r.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("no main phase for {seat:?}");
}

fn hand(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone
                == Zone::Hand {
                    owner: PlayerId(seat),
                }
        })
        .count()
}

/// Seat 0 enchants seat 1's Grizzly Bears with Hold for Ransom; seat 1
/// gets its main phase with seven untapped Forests.
fn ransomed(extra: &[(&str, u8, bool)]) -> (Game, ObjectId) {
    let mut cards = vec![
        ("Hold for Ransom", 0, true),
        ("Plains", 0, false),
        ("Plains", 0, false),
        ("Grizzly Bears", 1, false),
    ];
    cards.extend(std::iter::repeat_n(("Forest", 1, false), 7));
    cards.extend_from_slice(extra);
    let mut g = game(&cards);
    let bears = Driver::object(&g, 3);
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![bears])).unwrap();
    Driver::pay(&mut g, &[1, 2]);
    settle_on(&mut g, None);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().attached_to,
        Some(AttachmentHost::Object(bears))
    );
    // CR 602.1a: the Aura's controller does not control the recipient.
    assert!(offered(&mut g).is_empty());
    (g, bears)
}

/// The whole-archive tier audit reads each grant's program: "Hold for
/// Ransom's controller" is the grantor's controller, read from its
/// recorded facts once it has left (CR 113.7a, 608.2h), so it executes.
/// Archery Training's "the number of arrow counters on Archery Training"
/// counts the grantor's counters the same way.
#[test]
fn granted_activations_earn_the_executes_tier() {
    for raw in [
        HOLD_FOR_RANSOM,
        SPAWNING_GROUNDS,
        HERMETIC_STUDY,
        COMPULSORY_REST,
        ARCHERY_TRAINING,
    ] {
        let definition = lowered(raw);
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
    }
}

/// CR 201.5a, 701.21a: the activator pays {7} at sorcery speed (CR 602.5d);
/// the Aura's controller sacrifices the Aura, not the creature, and draws.
#[test]
fn hold_for_ransom_controller_sacrifices_the_aura_and_draws() {
    let (mut g, bears) = ransomed(&[]);
    let grant = grant_of(&g, 0);
    let aura = grant.grantor;
    main_phase_of(&mut g, PlayerId(1));
    assert_eq!(offered(&mut g), vec![activate(bears, grant)]);
    let (zero, one) = (hand(&g, 0), hand(&g, 1));
    Driver::action(&mut g, activate(bears, grant));
    Driver::pay(&mut g, &[4, 5, 6, 7, 8, 9, 10]);
    let entry = g.state.rules.stack.last().unwrap();
    assert_eq!(entry.controller, PlayerId(1));
    checked(&g);
    settle_on(&mut g, None);
    assert_eq!(g.current(bears).unwrap().zone, Zone::Battlefield);
    assert!(g.current(aura).is_err());
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!((hand(&g, 0), hand(&g, 1)), (zero + 1, one));
    assert!(offered(&mut g).is_empty());
    checked(&g);
}

/// CR 602.5d: in seat 1's upkeep the sorcery-speed ability is not offered.
#[test]
fn hold_for_ransom_waits_for_its_activators_main_phase() {
    let (mut g, _) = ransomed(&[]);
    for _ in 0..200 {
        let r = Driver::request(&mut g, u64::MAX);
        if g.state.rules.active == Some(PlayerId(1))
            && g.state.rules.turn.step == TurnStep::Upkeep
            && r.player == PlayerId(1)
        {
            assert!(offered(&mut g).is_empty());
            return;
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("no upkeep priority for seat 1");
}

/// CR 608.2h, 113.7a: Disenchant destroys Hold for Ransom in response. "Hold
/// for Ransom's controller" is read from its last known information, so
/// seat 0 still draws; the Aura is gone, so nothing is sacrificed and the
/// creature stays.
#[test]
fn hold_for_ransom_draw_reads_the_departed_auras_controller() {
    let (mut g, bears) = ransomed(&[
        ("Disenchant", 0, true),
        ("Plains", 0, false),
        ("Plains", 0, false),
    ]);
    let grant = grant_of(&g, 0);
    main_phase_of(&mut g, PlayerId(1));
    Driver::action(&mut g, activate(bears, grant));
    Driver::pay(&mut g, &[4, 5, 6, 7, 8, 9, 10]);
    // Priority passes around the table to seat 0 (CR 117.3d).
    loop {
        let r = Driver::request(&mut g, u64::MAX);
        if r.player == PlayerId(0) {
            break;
        }
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    }
    let zero = hand(&g, 0);
    Driver::cast(&mut g, CardId(11));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![grant.grantor]))
        .unwrap();
    Driver::pay(&mut g, &[12, 13]);
    // Disenchant resolves first; the granted ability is still on the stack.
    for _ in 0..8 {
        let r = Driver::request(&mut g, u64::MAX);
        if g.state.rules.stack.len() == 1 {
            break;
        }
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    }
    assert!(g.current(grant.grantor).is_err());
    let entry = g.state.rules.stack.last().unwrap();
    assert!(matches!(
        entry.kind,
        StackKind::Activated {
            ability: ActivatedAbilityIdentity::Granted { .. },
            ..
        }
    ));
    checked(&g);
    settle_on(&mut g, None);
    assert_eq!(g.current(bears).unwrap().zone, Zone::Battlefield);
    assert_eq!(hand(&g, 0), zero - 1 + 1);
    checked(&g);
}

/// CR 302.6, 113.10a: a land enchanted with Spawning Grounds taps for the
/// granted ability the turn it was played, as a noncreature permanent. Under
/// Living Lands the Forest is a creature that came under its controller's
/// control this turn, so its {T} ability cannot be activated; a Forest
/// controlled since the turn began still can.
#[test]
fn spawning_grounds_respects_summoning_sickness_only_on_a_creature_land() {
    for living in [false, true] {
        let mut cards = vec![("Spawning Grounds", 0, true), ("Forest", 0, true)];
        cards.extend(std::iter::repeat_n(("Forest", 0, false), 9));
        if living {
            cards.push(("Living Lands", 0, false));
        }
        let mut g = game(&cards);
        let played = Driver::object(&g, 1);
        let old = Driver::object(&g, 10);
        Driver::action(&mut g, Action::PlayLand { object: played });
        Driver::cast(&mut g, CardId(0));
        let r = Driver::request(&mut g, u64::MAX);
        // CR 400.7: the played Forest is a new object on the battlefield.
        let played = Driver::object(&g, 1);
        g.respond(r.player, r.id, r.targets(vec![played])).unwrap();
        Driver::pay(&mut g, &[2, 3, 4, 5, 6, 7, 8, 9]);
        settle_on(&mut g, None);
        let grant = grant_of(&g, 0);
        assert_eq!(
            g.current(grant.grantor).unwrap().attached_to,
            Some(AttachmentHost::Object(played))
        );
        let creature = g
            .characteristics(played)
            .unwrap()
            .has_type(CardKind::Creature);
        assert_eq!(creature, living);
        if living {
            assert!(offered(&mut g).is_empty());
            checked(&g);
            continue;
        }
        assert_eq!(offered(&mut g), vec![activate(played, grant)]);
        Driver::action(&mut g, activate(played, grant));
        Driver::request(&mut g, u64::MAX);
        assert!(g.current(played).unwrap().tapped);
        settle_on(&mut g, None);
        let beasts = g
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == Zone::Battlefield && g.state.rules.tokens.contains_key(&o.id.card)
            })
            .count();
        assert_eq!(beasts, 1);
        assert!(!g.current(old).unwrap().tapped);
        checked(&g);
    }
}

/// CR 113.10a, 613.1f: the ability exists only while Hermetic Study grants
/// it; once Disenchant destroys the Aura its creature has none, and a
/// saved stack entry must keep its grantor record.
#[test]
fn hermetic_study_grant_ends_with_the_aura_and_restores_exactly() {
    let mut g = game(&[
        ("Hermetic Study", 0, true),
        ("Grizzly Bears", 0, false),
        ("Island", 0, false),
        ("Island", 0, false),
        ("Grizzly Bears", 1, false),
        ("Disenchant", 0, true),
        ("Plains", 0, false),
        ("Plains", 0, false),
    ]);
    let bears = Driver::object(&g, 1);
    let theirs = Driver::object(&g, 4);
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![bears])).unwrap();
    Driver::pay(&mut g, &[2, 3]);
    settle_on(&mut g, None);
    let grant = grant_of(&g, 0);
    assert_eq!(offered(&mut g), vec![activate(bears, grant)]);
    Driver::action(&mut g, activate(bears, grant));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(
        r.player,
        r.id,
        r.entity_targets(vec![TargetEntity::Object { object: theirs }]),
    )
    .unwrap();
    Driver::request(&mut g, u64::MAX);
    checked(&g);
    let forge = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut forged: serde_json::Value = strict_read(&g.snapshot().unwrap()).unwrap();
        edit(&mut forged["state"]["stack"][0]["kind"]);
        forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
        Game::restore(g.prepared.as_ref().clone(), &forged.to_string()).map(|_| ())
    };
    assert_eq!(forge(&|_| {}), Ok(()));
    assert_eq!(
        forge(&|k| {
            k.as_object_mut().unwrap().remove("grantor");
        }),
        Err("snapshot granted activation grantor invariant".into())
    );
    settle_on(&mut g, None);
    assert_eq!(g.current(theirs).unwrap().marked_damage, 1.into());
    Driver::cast(&mut g, CardId(5));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![grant.grantor]))
        .unwrap();
    Driver::pay(&mut g, &[6, 7]);
    settle_on(&mut g, None);
    assert_eq!(g.granted_activated_abilities(bears), vec![]);
    assert!(offered(&mut g).is_empty());
    checked(&g);
}

/// CR 113.10a, 602.2: seat 1 activates the ability Compulsory Rest gives
/// its creature, sacrificing that creature ("this creature", the holder) as
/// a cost; the activator gains the life and the Aura follows the creature to
/// the graveyard (CR 704.5m).
#[test]
fn compulsory_rest_holder_sacrifices_itself_and_its_activator_gains() {
    let mut cards = vec![
        ("Compulsory Rest", 0, true),
        ("Plains", 0, false),
        ("Plains", 0, false),
        ("Grizzly Bears", 1, false),
    ];
    cards.extend(std::iter::repeat_n(("Forest", 1, false), 2));
    let mut g = game(&cards);
    let bears = Driver::object(&g, 3);
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![bears])).unwrap();
    Driver::pay(&mut g, &[1, 2]);
    settle_on(&mut g, None);
    let grant = grant_of(&g, 0);
    // CR 602.1a: the Aura's controller does not control the creature.
    assert!(offered(&mut g).is_empty());
    main_phase_of(&mut g, PlayerId(1));
    assert_eq!(offered(&mut g), vec![activate(bears, grant)]);
    let life = |g: &Game, seat: usize| g.state.rules.players[seat].life.clone();
    let (zero, one) = (life(&g, 0), life(&g, 1));
    Driver::action(&mut g, activate(bears, grant));
    Driver::pay(&mut g, &[4, 5]);
    assert!(g.current(bears).is_err());
    checked(&g);
    settle_on(&mut g, None);
    assert_eq!(life(&g, 0), zero);
    let mut gained = one;
    gained.add(&Quantity::from(2));
    assert_eq!(life(&g, 1), gained);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    checked(&g);
}

fn arrows(g: &Game, object: ObjectId) -> Quantity {
    // CR 122.1: one stack per counter kind.
    g.current(object)
        .unwrap()
        .counters
        .iter()
        .find(|stack| matches!(&stack.kind, CounterKind::Named { name } if name == "arrow"))
        .map_or(0.into(), |stack| stack.count.clone())
}

/// CR 113.7a, 113.10a, 608.2h: seat 0's Grizzly Bears wears Archery
/// Training, which takes an arrow counter at each of seat 0's next two
/// upkeeps. Seat 1 attacks with Colossal Dreadmaw, and the Bears' granted
/// ability targets it. X counts the counters on the Aura (the grantor), not
/// on the Bears; with `disenchant`, the Aura is destroyed in response and X
/// is read from its last-known counters.
fn archery_training_shot(disenchant: bool) {
    let mut g = game(&[
        ("Archery Training", 0, true),
        ("Plains", 0, false),
        ("Grizzly Bears", 0, false),
        ("Colossal Dreadmaw", 1, false),
        ("Disenchant", 0, true),
        ("Plains", 0, false),
        ("Plains", 0, false),
    ]);
    let bears = Driver::object(&g, 2);
    let dreadmaw = Driver::object(&g, 3);
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![bears])).unwrap();
    Driver::pay(&mut g, &[1]);
    settle_on(&mut g, None);
    let grant = grant_of(&g, 0);
    let aura = grant.grantor;
    main_phase_of(&mut g, PlayerId(1));
    main_phase_of(&mut g, PlayerId(0));
    main_phase_of(&mut g, PlayerId(1));
    main_phase_of(&mut g, PlayerId(0));
    assert_eq!(arrows(&g, aura), 2.into());
    assert_eq!(arrows(&g, bears), 0.into());
    // Seat 1 attacks; seat 0 gets priority in the declare attackers step.
    let mut attacked = false;
    loop {
        let r = Driver::request(&mut g, u64::MAX);
        if attacked && r.player == PlayerId(0) && r.reason == Reason::Priority {
            break;
        }
        let answer = match r.reason {
            Reason::Attackers if r.player == PlayerId(1) => {
                attacked = true;
                r.attack(vec![(dreadmaw, PlayerId(0))])
            }
            Reason::Attackers => r.attack(vec![]),
            Reason::Priority => mtg_witness::temporary::pass(&r),
            ref reason => panic!("unexpected boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    Driver::action(&mut g, activate(bears, grant));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(
        r.player,
        r.id,
        r.entity_targets(vec![TargetEntity::Object { object: dreadmaw }]),
    )
    .unwrap();
    if disenchant {
        Driver::cast(&mut g, CardId(4));
        let r = Driver::request(&mut g, u64::MAX);
        g.respond(r.player, r.id, r.targets(vec![aura])).unwrap();
        Driver::pay(&mut g, &[5, 6]);
        for _ in 0..8 {
            let r = Driver::request(&mut g, u64::MAX);
            if g.state.rules.stack.len() == 1 {
                break;
            }
            g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
                .unwrap();
        }
        assert!(g.current(aura).is_err());
        checked(&g);
    }
    for _ in 0..8 {
        if g.state.rules.stack.is_empty() {
            break;
        }
        let r = Driver::request(&mut g, u64::MAX);
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    }
    assert!(g.state.rules.stack.is_empty());
    assert_eq!(g.current(dreadmaw).unwrap().marked_damage, 2.into());
    checked(&g);
}

#[test]
fn archery_training_counts_the_auras_arrows() {
    archery_training_shot(false);
}

#[test]
fn archery_training_counts_the_departed_auras_last_known_arrows() {
    archery_training_shot(true);
}
