//! Quoted activated abilities granted by Auras: Hold for Ransom, Spawning
//! Grounds, Hermetic Study, Compulsory Rest and Archery Training from exact
//! current-cut source. The recipient
//! has the ability and its controller activates it (CR 113.10a, 602.1a);
//! inside the quotation the card's name is the grantor (CR 201.5a), read
//! as it is now or as last known (CR 113.7a, 608.2h), and "this creature"
//! is the recipient. No pinned ruling covers Hold for Ransom. Pinned CR
//! 113.7a, 113.10a, 201.5a, 302.6, 602.1a, 608.2h, 613.1f, 701.21a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Change, CounterKind, StaticEffect};
use mtg_contracts::strict_read;
use mtg_core::testkit::*;
use mtg_core::{ActivatedAbilityIdentity, GrantedAbilityId};
use mtg_witness::{check, exec, setup};

/// "Enchanted creature can't attack or block and has \"{7}: Hold for
/// Ransom's controller sacrifices it and draws a card. Activate only as a
/// sorcery.\""
const HOLD_FOR_RANSOM: &str = mtg_witness::record!("0c9336c0-c0ec-4fb4-af7c-a7766265e927");
/// "Enchanted creature has \"{T}: This creature deals 1 damage to any
/// target.\""
const HERMETIC_STUDY: &str = mtg_witness::record!("792d7818-ee5c-4254-b969-7b50f475c629");
/// "Enchanted creature has \"{T}: This creature deals X damage to target
/// attacking or blocking creature, where X is the number of arrow counters on
/// Archery Training.\""
const ARCHERY_TRAINING: &str = mtg_witness::record!("acab4fa9-d9ab-4a89-a50f-0cee9d7ca0c3");
/// "Whenever an Equipment you control enters, you may draw a card. /
/// Metalcraft — Equipment you control have equip {0} as long as you
/// control three or more artifacts."
const PURESTEEL_PALADIN: &str = mtg_witness::record!("74a62c7b-4753-4af2-b7a1-9a4ae8988801");
/// "Vehicles you control have crew 2. / At the beginning of combat on your
/// turn, target artifact creature you control gains lifelink and vigilance
/// until end of turn."
const KOTORI: &str = mtg_witness::record!("0659a5b0-9807-4e4c-8af3-b6e233051ad6");
/// "Equipped creature has flying and ward {4}. / Equip {1}"
const WINGED_BOOTS: &str = mtg_witness::record!("a178a789-1f5f-46ca-a90b-574bd236a671");
/// "Flying"
const ORNITHOPTER: &str = mtg_witness::record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
/// "Crew 2" Vehicle.
const SKYBOX_FERRY: &str = mtg_witness::record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");
/// "Destroy target artifact or enchantment."
const DISENCHANT: &str = mtg_witness::record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
/// "{T}: Add one mana of any color. Spend this mana only to cast a creature
/// spell. / {T}: Until end of turn, target creature you control with power
/// 4 or greater gains trample and \"Whenever this creature deals combat
/// damage to a player, draw a card.\""
const HERD_HEIRLOOM: &str = mtg_witness::record!("78b6dd40-c182-4037-a4d3-9fd012b2c584");
/// "Until end of turn, creatures you control gain \"{T}: This creature
/// deals 1 damage to any target.\""
const LIGHTNING_VOLLEY: &str = mtg_witness::record!("93b6083b-f49a-4641-b76f-8ccbec22f91d");
/// "Until end of turn, target creature loses all abilities and becomes a
/// blue Frog with base power and toughness 1/1."
const TURN_TO_FROG: &str = mtg_witness::record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");

/// The grant of card `grantor`'s quoted ability (CR 113.10a, 613.1f).
fn grant_of(g: &Game, grantor: u32) -> GrantedAbilityId<ObjectId, mtg_core::EffectKey> {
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
    GrantedAbilityId::Static {
        grantor: g.obj(grantor),
        static_ability,
        change,
    }
}

fn activate(
    object: ObjectId,
    grant: GrantedAbilityId<ObjectId, mtg_core::EffectKey>,
) -> Action<Rules> {
    Action::ActivateAbility {
        object,
        ability: ActivatedAbilityIdentity::Granted { grant },
    }
}

/// The granted activations offered to the player with priority now.
fn offered(g: &mut Game) -> Vec<Action<Rules>> {
    let r = g.req();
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

/// Pass until `seat` holds priority in its precombat main phase.
fn main_phase_of(g: &mut Game, seat: PlayerId) {
    for _ in 0..200 {
        let r = g.req();
        if r.player == seat
            && g.state.rules.active == Some(seat)
            && g.state.rules.turn.step == TurnStep::PrecombatMain
            && g.state.rules.stack.is_empty()
        {
            return;
        }
        let answer = match r.reason {
            Reason::Priority => default_answer(&r),
            Reason::Attackers => r.attack(vec![]),
            Reason::OptionalEffect => r.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.reply(&r, answer);
    }
    panic!("no main phase for {seat:?}");
}

/// Seat 0 enchants seat 1's Grizzly Bears with Hold for Ransom; seat 1
/// gets its main phase with seven untapped Forests.
fn ransomed() -> (Game, ObjectId) {
    let mut g = setup(
        &[HOLD_FOR_RANSOM],
        "any; profile=granted-activated-witness; 0H Hold for Ransom; 0B Plains*2; 1B Grizzly Bears; 1B Forest*7; libs Forest*6",
    );
    exec(&mut g, "play 0 t=3 pay=1,2");
    check(&g, "attach 0=3");
    // The Aura's controller cannot activate the recipient's ability.
    assert!(offered(&mut g).is_empty());
    let bears = g.obj(3);
    (g, bears)
}

/// CR 201.5a, 701.21a: the activator pays {7} at sorcery speed (CR 602.5d);
/// the Aura's controller sacrifices the Aura, not the creature, and draws.
#[test]
fn hold_for_ransom_controller_sacrifices_the_aura_and_draws() {
    let (mut g, bears) = ransomed();
    let grant = grant_of(&g, 0);
    let aura = *grant.grantor().unwrap();
    main_phase_of(&mut g, PlayerId(1));
    assert_eq!(offered(&mut g), vec![activate(bears, grant)]);
    let (zero, one) = (g.hand_cards(0).len(), g.hand_cards(1).len());
    Driver::action(&mut g, activate(bears, grant));
    exec(&mut g, "pay 4,5,6,7,8,9,10");
    let entry = g.state.rules.stack.last().unwrap();
    assert_eq!(entry.controller, PlayerId(1));
    g.checked_recoverable();
    exec(&mut g, "settle_stack");
    assert_eq!(g.current(bears).unwrap().zone, Zone::Battlefield);
    assert!(g.current(aura).is_err());
    assert_eq!(
        g.current(g.obj(0)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!(
        (g.hand_cards(0).len(), g.hand_cards(1).len()),
        (zero + 1, one)
    );
    assert!(offered(&mut g).is_empty());
    g.checked_recoverable();
}

/// CR 113.10a, 613.1f: the ability exists only while Hermetic Study grants
/// it; once Disenchant destroys the Aura its creature has none, and a
/// saved stack entry must keep its grantor record.
#[test]
fn hermetic_study_grant_ends_with_the_aura_and_restores_exactly() {
    let mut g = setup(
        &[HERMETIC_STUDY, DISENCHANT],
        "any; profile=granted-activated-witness; 0H Hermetic Study; 0B Grizzly Bears; 0B Island*2; 1B Grizzly Bears; 0H Disenchant; 0B Plains*2; libs Forest*6",
    );
    let bears = g.obj(1);
    exec(&mut g, "play 0 t=1 pay=2,3");
    let grant = grant_of(&g, 0);
    assert_eq!(offered(&mut g), vec![activate(bears, grant)]);
    Driver::action(&mut g, activate(bears, grant));
    exec(&mut g, "t 4; req");
    g.checked_recoverable();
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
    exec(&mut g, "settle_stack");
    check(&g, "dmg 4=1");
    exec(&mut g, "play 5 t=0 pay=6,7");
    assert_eq!(g.granted_activated_abilities(bears), vec![]);
    assert!(offered(&mut g).is_empty());
    g.checked_recoverable();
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
#[test]
fn archery_training_counts_the_departed_auras_last_known_arrows() {
    let mut g = setup(
        &[ARCHERY_TRAINING, DISENCHANT],
        "any; profile=granted-activated-witness; 0H Archery Training; 0B Plains; 0B Grizzly Bears; 1B Colossal Dreadmaw; 0H Disenchant; 0B Plains*2; libs Forest*6",
    );
    let bears = g.obj(2);
    exec(&mut g, "play 0 t=2 pay=1");
    let grant = grant_of(&g, 0);
    let aura = *grant.grantor().unwrap();
    main_phase_of(&mut g, PlayerId(1));
    main_phase_of(&mut g, PlayerId(0));
    main_phase_of(&mut g, PlayerId(1));
    main_phase_of(&mut g, PlayerId(0));
    assert_eq!(arrows(&g, aura), 2.into());
    assert_eq!(arrows(&g, bears), 0.into());
    // Seat 1 attacks; seat 0 gets priority in the declare attackers step.
    let mut attacked = false;
    loop {
        let r = g.req();
        if attacked && r.player == PlayerId(0) && r.reason == Reason::Priority {
            break;
        }
        let answer = match r.reason {
            Reason::Attackers if r.player == PlayerId(1) => {
                attacked = true;
                r.attack(vec![(g.obj(3), PlayerId(0))])
            }
            Reason::Attackers => r.attack(vec![]),
            Reason::Priority => default_answer(&r),
            ref reason => panic!("unexpected boundary {reason:?}"),
        };
        g.reply(&r, answer);
    }
    Driver::action(&mut g, activate(bears, grant));
    exec(&mut g, "t 3; play 4 t=0 pay=5,6 prio");
    g.pass_until(|game, decision| {
        game.state.rules.stack.len() == 1 && decision.reason == Reason::Priority
    });
    assert!(g.current(aura).is_err());
    g.checked_recoverable();
    exec(&mut g, "settle_stack");
    check(&g, "stack=0; dmg 3=2");
    g.checked_recoverable();
}

/// CR 113.10, 602.2a, 113.7a: a keyword with a cost that a static grants
/// is the activated ability its rule defines (equip CR 702.6a, crew
/// 702.122a), read as the activation is announced. Puresteel Paladin's
/// Winged Boots have equip {0} only while seat 0 controls three artifacts;
/// the equip on the stack still attaches after Disenchant drops the count
/// to two. Kotori's Ferry has crew 2: tapping Grizzly Bears pays it, and
/// the crew on the stack still animates the Ferry after Kotori dies.
#[test]
fn granted_equip_and_crew_resolve_once_announced() {
    let mut g = setup(
        &[PURESTEEL_PALADIN, WINGED_BOOTS, ORNITHOPTER, DISENCHANT],
        "any; profile=granted-activated-witness; 0B Puresteel Paladin; 0B Winged Boots; 0B Ornithopter; 0B Sol Ring; 0H Disenchant; 0B Plains*2; libs Forest*6",
    );
    let (boots, thopter, ring) = (g.obj(1), g.obj(2), g.obj(3));
    let equip = activate(boots, grant_of(&g, 0));
    assert_eq!(offered(&mut g), vec![equip.clone()]);
    Driver::action(&mut g, equip.clone());
    let r = g.req();
    g.reply(&r, r.targets(vec![thopter]));
    exec(&mut g, "cast 4");
    let r = g.req();
    g.reply(&r, r.targets(vec![ring]));
    exec(&mut g, "pay 5,6");
    check(&g, "stack=2");
    g.checked_recoverable();
    exec(&mut g, "settle_stack");
    assert!(g.current(ring).is_err());
    assert_eq!(
        g.current(boots).unwrap().attached_to,
        Some(AttachmentHost::Object(thopter))
    );
    assert!(offered(&mut g).is_empty());

    let mut g = setup(
        &[KOTORI, SKYBOX_FERRY],
        "any; profile=granted-activated-witness; 0B Kotori, Pilot Prodigy; 0B Skybox Ferry; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Forest*6",
    );
    let (kotori, ferry, bears) = (g.obj(0), g.obj(1), g.obj(2));
    let crew = activate(ferry, grant_of(&g, 0));
    assert_eq!(offered(&mut g), vec![crew.clone()]);
    Driver::action(&mut g, crew);
    Driver::pick_object(&mut g, bears);
    let r = g.req();
    g.reply(
        &r,
        Answer::Pick {
            picks: vec![vec![]],
        },
    );
    assert_eq!(g.req().reason, Reason::Priority);
    assert!(g.current(bears).unwrap().tapped);
    exec(&mut g, "cast 3");
    let r = g.req();
    g.reply(&r, r.targets(vec![kotori]));
    exec(&mut g, "pay 4,5,6");
    exec(&mut g, "settle_stack");
    assert!(g.current(kotori).is_err());
    let c = g.characteristics(ferry).unwrap();
    assert!(c.has_type(CardKind::Artifact) && c.has_type(CardKind::Creature));
}

/// The resolved-effect granted triggers on the stack (CR 113.10a, 611.2c).
fn effect_triggers(g: &Game) -> usize {
    g.state
        .rules
        .stack
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                StackKind::Triggered {
                    ability: EffectiveTriggerAbility::Granted {
                        grant: GrantedAbilityId::Effect { .. },
                        ..
                    },
                    ..
                }
            )
        })
        .count()
}

/// Seat 0 attacks seat 1 with `attacker` unblocked and passes to its
/// postcombat main phase. Whether a resolved grant's trigger was put on the
/// stack, checked there.
fn swing(g: &mut Game, attacker: ObjectId) -> bool {
    let (mut attacked, mut triggered) = (false, false);
    for _ in 0..80 {
        let r = g.req();
        if effect_triggers(g) > 0 && !triggered {
            triggered = true;
            g.checked_recoverable();
        }
        if attacked
            && r.reason == Reason::Priority
            && g.state.rules.turn.step == TurnStep::PostcombatMain
            && g.state.rules.stack.is_empty()
        {
            return triggered;
        }
        let answer = match r.reason {
            Reason::Attackers => {
                attacked = true;
                r.attack(vec![(attacker, PlayerId(1))])
            }
            Reason::Blockers => r.block(vec![]),
            Reason::Priority => default_answer(&r),
            ref reason => panic!("unexpected combat decision {reason:?}"),
        };
        g.reply(&r, answer);
    }
    panic!("combat did not end");
}

/// Herd Heirloom's ability targets Yargle and Multani (18/6, no
/// keywords); seat 0 also holds `spell` and the two `lands` that pay for it.
fn heirloomed(spell: &str, lands: [&str; 2]) -> (Game, ObjectId, ObjectId) {
    let mut g = setup(
        &[HERD_HEIRLOOM, DISENCHANT, TURN_TO_FROG],
        &format!(
            "any; profile=granted-activated-witness; 0B Herd Heirloom; 0B Yargle and Multani; 0H {spell}; 0B {}; 0B {}; libs Forest*6",
            lands[0], lands[1]
        ),
    );
    let (heirloom, yargle) = (g.obj(0), g.obj(1));
    exec(&mut g, "use 0 t=1");
    check(&g, "has_kw 1=Trample");
    (g, heirloom, yargle)
}

/// CR 113.10a, 611.2c, 613.1f: a resolving step grants a quoted ability to
/// the objects it captures, for its duration; the grant names its effect,
/// so it outlives the spell or the permanent whose ability made it, and on
/// the stack the ability stands alone (CR 113.7a).
/// - Herd Heirloom: Yargle and Multani gains trample and the draw trigger; the
///   Heirloom is destroyed and both stay; combat damage draws a card; next
///   turn both are gone. A later "loses all abilities" (Turn to Frog,
///   CR 613.7) takes both.
/// - Lightning Volley: the Elves there at resolution each have the ability
///   after the spell is gone, a later Elf and seat 1's Bears do not; an
///   activation resolves after its Elf died; next turn none has it.
#[test]
fn resolved_grants_outlive_their_source_and_end_with_their_effect() {
    let (mut g, heirloom, yargle) = heirloomed("Disenchant", ["Plains", "Plains"]);
    exec(&mut g, "play 2 t=0 pay=3,4");
    assert!(g.current(heirloom).is_err());
    assert!(
        g.current_keywords(yargle)
            .contains(&KeywordAbility::Trample)
    );
    let drawn = g.hand_cards(0).len();
    assert!(swing(&mut g, yargle));
    assert_eq!(g.hand_cards(0).len(), drawn + 1);
    main_phase_of(&mut g, PlayerId(1));
    assert!(
        !g.current_keywords(yargle)
            .contains(&KeywordAbility::Trample)
    );
    assert!(g.state.rules.effects.is_empty());
    g.checked_recoverable();

    let (mut g, _, yargle) = heirloomed("Turn to Frog", ["Island", "Island"]);
    exec(&mut g, "play 2 t=1 pay=3,4");
    assert!(
        !g.current_keywords(yargle)
            .contains(&KeywordAbility::Trample)
    );
    let drawn = g.hand_cards(0).len();
    assert!(!swing(&mut g, yargle));
    assert_eq!(g.hand_cards(0).len(), drawn);

    let mut g = setup(
        &[LIGHTNING_VOLLEY],
        "any; profile=granted-activated-witness; 0H Lightning Volley; 0B Mountain*4; 0B Llanowar Elves*2; 0H Llanowar Elves; 0B Forest; 1B Grizzly Bears; libs Forest*6",
    );
    let (first, second, later, bears) = (g.obj(5), g.obj(6), g.obj(7), g.obj(9));
    exec(&mut g, "play 0 pay=1,2,3,4; play 7 pay=8");
    let [shot, ping] = [first, second].map(|elf| {
        let [grant] = <[_; 1]>::try_from(g.granted_activated_abilities(elf)).unwrap();
        assert!(matches!(grant, GrantedAbilityId::Effect { .. }));
        activate(elf, grant)
    });
    assert_eq!(offered(&mut g), vec![shot.clone(), ping.clone()]);
    assert_eq!(g.granted_activated_abilities(later), vec![]);
    assert_eq!(g.granted_activated_abilities(bears), vec![]);
    Driver::action(&mut g, shot);
    exec(&mut g, "t p1");
    Driver::action(&mut g, ping);
    exec(&mut g, "t 5; req");
    g.checked_recoverable();
    exec(&mut g, "settle_stack");
    assert!(g.current(first).is_err());
    check(&g, "life 1=39");
    main_phase_of(&mut g, PlayerId(1));
    assert_eq!(g.granted_activated_abilities(second), vec![]);
    g.checked_recoverable();
}
