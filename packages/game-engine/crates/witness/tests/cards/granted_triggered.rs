//! Quoted triggered abilities granted by statics: Infernal Scarring, Dormant
//! Sliver, Kataki, War's Wage, Retaliation, Diamond Pick-Axe, Curious Inquiry
//! and Opaline Sliver from exact current-cut source. The recipient has the
//! ability and its controller controls the trigger (CR 113.10a, 603.3a);
//! each grant is its own ability, so two grantors give two triggers (CR
//! 113.2c, 613.1f). A trigger that has triggered is independent of its
//! grantor (CR 113.7a); an ability lost or a grant ended before the event
//! does not trigger (CR 603.10, 613.1f). Pinned CR 113.2c, 113.7a, 113.10a,
//! 603.2, 603.3a, 603.6a, 603.10a, 613.1f, 701.21a, 702.3b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Change, StaticEffect, Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_core::{ActivatedAbilityIdentity, GrantedAbilityId};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "Enchanted creature gets +2/+0 and has \"When this creature dies, draw
/// a card.\""
const INFERNAL_SCARRING: &str = record!("3fc640dd-6292-4d36-82fb-bd366bc00bd3");
/// "All Slivers have \"When this permanent enters, draw a card.\""
const DORMANT_SLIVER: &str = record!("2bc3d5b2-076f-4e01-87be-28d7eb70a2db");
/// "All artifacts have \"At the beginning of your upkeep, sacrifice this
/// artifact unless you pay {1}.\""
const KATAKI: &str = record!("27ffa6e9-c161-4f53-8b41-7fae5f199f41");
/// "Creatures you control have \"Whenever this creature becomes blocked by
/// a creature, this creature gets +1/+1 until end of turn.\""
const RETALIATION: &str = record!("51571fa8-fd52-4439-8331-4eb4f651e764");
/// "Equipped creature gets +1/+1 and has \"Whenever this creature attacks,
/// create a Treasure token.\""
const DIAMOND_PICK_AXE: &str = record!("542e7d60-3fc8-46e2-8786-f7c8b3d4c979");
/// "Enchanted creature gets +1/+1 and has \"Whenever this creature deals
/// combat damage to a player, investigate.\""
const CURIOUS_INQUIRY: &str = record!("52fe8101-82af-4aed-a395-54e7b7639bd2");
/// "All Slivers have \"Whenever this permanent becomes the target of a spell
/// an opponent controls, you may draw a card.\""
const OPALINE_SLIVER: &str = record!("a871b03e-0218-4c15-8ad8-c8284b5be45f");
/// "Enchanted creature gets -2/-0 and loses all abilities."
const MYSTIC_SUBDUAL: &str = record!("fdd423d5-f19b-4bb2-98ca-75cc3c058d32");
/// "Destroy target artifact or enchantment."
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
/// "Flying"
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
/// "Gain control of target creature an opponent controls until end of
/// turn. Untap that creature. It gains haste until end of turn."
const ACT_OF_AGGRESSION: &str = record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen granted-trigger witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

fn catalog() -> Catalog {
    catalog_with(lowered(DORMANT_SLIVER))
}

/// The witness catalog with `dormant` as Dormant Sliver's definition.
fn catalog_with(dormant: Definition) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(dormant);
    catalog.definitions.extend(
        [
            INFERNAL_SCARRING,
            KATAKI,
            RETALIATION,
            DIAMOND_PICK_AXE,
            CURIOUS_INQUIRY,
            OPALINE_SLIVER,
            MYSTIC_SUBDUAL,
            DISENCHANT,
            ORNITHOPTER,
            ACT_OF_AGGRESSION,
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
    game_in(catalog(), cards)
}

fn game_in(catalog: Catalog, cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::new(catalog, "granted-triggered-witness")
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

fn granted(ability: EffectiveTriggerAbility) -> Option<GrantedAbilityId<ObjectId>> {
    match ability {
        EffectiveTriggerAbility::Granted { grant, .. } => Some(grant),
        _ => None,
    }
}

/// The grants of the granted triggers on the stack, bottom first, with
/// their sources' controllers.
fn stacked(g: &Game) -> Vec<(GrantedAbilityId<ObjectId>, PlayerId)> {
    g.state
        .rules
        .stack
        .iter()
        .filter_map(|e| match &e.kind {
            StackKind::Triggered { ability, .. } => granted(*ability).map(|g| (g, e.controller)),
            _ => None,
        })
        .collect()
}

fn pending(g: &Game) -> Vec<(GrantedAbilityId<ObjectId>, Option<ObjectId>)> {
    g.state
        .rules
        .pending_triggers
        .iter()
        .filter_map(|p| granted(p.ability).map(|grant| (grant, p.source)))
        .collect()
}

fn top_triggered(g: &Game) -> bool {
    g.state
        .rules
        .stack
        .last()
        .is_some_and(|e| matches!(e.kind, StackKind::Triggered { .. }))
}

fn settled(g: &Game, d: &Decision<Rules>) -> bool {
    d.reason == Reason::Priority
        && g.state.rules.stack.is_empty()
        && g.state.rules.pending_triggers.is_empty()
}

/// Answer decisions until `stop` holds; `answer` overrides the defaults
/// (pass, declare no attackers or blockers, keep trigger order, accept).
fn drive(
    g: &mut Game,
    mut stop: impl FnMut(&Game, &Decision<Rules>) -> bool,
    mut answer: impl FnMut(&Game, &Decision<Rules>) -> Option<Answer>,
) -> Decision<Rules> {
    for _ in 0..400 {
        let d = Driver::request(g, u64::MAX);
        if stop(g, &d) {
            return d;
        }
        let a = answer(g, &d).unwrap_or_else(|| match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            Reason::OptionalEffect => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            other => panic!("unexpected decision {other:?}"),
        });
        g.respond(d.player, d.id, a).unwrap();
    }
    panic!("the stop condition never held");
}

fn settle(g: &mut Game) {
    drive(g, settled, |_, _| None);
}

fn cast_on(g: &mut Game, card: u32, target: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    let r = Driver::request(g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![target])).unwrap();
    Driver::pay(g, lands);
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

fn zone(g: &Game, card: u32) -> Zone {
    g.state.rules.objects[&CardId(card)].zone
}

/// The whole-archive tier audit checks each granted trigger's program as
/// its holder's trigger, so each consumer executes.
#[test]
fn granted_triggers_earn_the_executes_tier() {
    for raw in [
        INFERNAL_SCARRING,
        DORMANT_SLIVER,
        KATAKI,
        RETALIATION,
        DIAMOND_PICK_AXE,
        CURIOUS_INQUIRY,
        OPALINE_SLIVER,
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

/// CR 603.10a, 113.7a: Infernal Scarring's grant applied as its creature
/// died, so the leaves-the-battlefield trigger looks back to it; the Aura
/// is put into its owner's graveyard before the trigger resolves, and the
/// trigger still draws.
#[test]
fn infernal_scarring_draws_after_its_aura_has_gone() {
    let mut g = game(&[
        ("Infernal Scarring", 0, true),
        ("Swamp", 0, false),
        ("Swamp", 0, false),
        ("Grizzly Bears", 0, false),
        ("Murder", 0, true),
        ("Swamp", 0, false),
        ("Swamp", 0, false),
        ("Swamp", 0, false),
    ]);
    let bears = Driver::object(&g, 3);
    cast_on(&mut g, 0, bears, &[1, 2]);
    settle(&mut g);
    let grant = grant_of(&g, 0);
    cast_on(&mut g, 4, bears, &[5, 6, 7]);
    let before = hand(&g, 0);
    drive(&mut g, |g, _| top_triggered(g), |_, _| None);
    assert_eq!(stacked(&g), vec![(grant, P0)]);
    assert!(g.current(grant.grantor).is_err());
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
    checked(&g);
    settle(&mut g);
    assert_eq!(hand(&g, 0), before + 1);
    checked(&g);
}

/// CR 613.1f, 603.10a: a creature that lost all abilities (Mystic Subdual,
/// a later timestamp) or whose grant ended (Disenchant on the Aura) has no
/// dies trigger when it dies.
#[test]
fn a_lost_or_ended_grant_does_not_trigger() {
    for (answer, land, on_aura) in [
        ("Mystic Subdual", "Island", false),
        ("Disenchant", "Plains", true),
    ] {
        let mut g = game(&[
            ("Infernal Scarring", 0, true),
            ("Swamp", 0, false),
            ("Swamp", 0, false),
            ("Grizzly Bears", 0, false),
            (answer, 0, true),
            (land, 0, false),
            (land, 0, false),
            ("Lightning Bolt", 0, true),
            ("Mountain", 0, false),
        ]);
        let bears = Driver::object(&g, 3);
        cast_on(&mut g, 0, bears, &[1, 2]);
        settle(&mut g);
        let target = if on_aura {
            Driver::object(&g, 0)
        } else {
            bears
        };
        cast_on(&mut g, 4, target, &[5, 6]);
        settle(&mut g);
        cast_on(&mut g, 7, bears, &[8]);
        let before = hand(&g, 0);
        drive(&mut g, settled, |g, _| {
            assert!(stacked(g).is_empty() && pending(g).is_empty(), "{answer}");
            None
        });
        assert_eq!(zone(&g, 3), Zone::Graveyard { owner: P0 }, "{answer}");
        assert_eq!(hand(&g, 0), before, "{answer}");
        checked(&g);
    }
}

/// CR 113.2c, 603.2: two Dormant Slivers each grant the entering Sliver
/// its own ability, so it triggers twice, once per grant. Lightning Bolt
/// kills one grantor while both triggers are on the stack; the departed
/// grantor's trigger still resolves (CR 113.7a).
#[test]
fn dormant_slivers_trigger_once_per_grant() {
    let mut g = game(&[
        ("Dormant Sliver", 0, false),
        ("Dormant Sliver", 0, true),
        ("Forest", 0, false),
        ("Forest", 0, false),
        ("Island", 0, false),
        ("Island", 0, false),
        ("Lightning Bolt", 0, true),
        ("Mountain", 0, false),
    ]);
    let first = grant_of(&g, 0);
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    drive(
        &mut g,
        |_, d| d.reason == Reason::OrderTriggers,
        |_, _| None,
    );
    let entered = Driver::object(&g, 1);
    let own = grant_of(&g, 1);
    let mut grants = pending(&g);
    grants.sort();
    let mut expected = vec![(first, Some(entered)), (own, Some(entered))];
    expected.sort();
    assert_eq!(grants, expected);
    assert_recoverable_pending(&g);
    drive(
        &mut g,
        |g, d| d.reason == Reason::Priority && stacked(g).len() == 2,
        |_, _| None,
    );
    cast_on(&mut g, 6, first.grantor, &[7]);
    let before = hand(&g, 0);
    drive(
        &mut g,
        |g, d| d.reason == Reason::Priority && g.state.rules.stack.len() == 2,
        |_, _| None,
    );
    assert!(g.current(first.grantor).is_err());
    assert_eq!(stacked(&g).len(), 2);
    checked(&g);
    settle(&mut g);
    assert_eq!(hand(&g, 0), before + 2);
    checked(&g);
}

/// CR 603.10a, 613.1f: a Dormant Sliver that left before the other entered
/// grants nothing; the entering Sliver triggers once, from its own grant.
#[test]
fn a_departed_dormant_sliver_grants_no_trigger() {
    let mut g = game(&[
        ("Dormant Sliver", 0, false),
        ("Dormant Sliver", 0, true),
        ("Forest", 0, false),
        ("Forest", 0, false),
        ("Island", 0, false),
        ("Island", 0, false),
        ("Lightning Bolt", 0, true),
        ("Mountain", 0, false),
    ]);
    let first = Driver::object(&g, 0);
    cast_on(&mut g, 6, first, &[7]);
    settle(&mut g);
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    let before = hand(&g, 0);
    drive(&mut g, |g, _| top_triggered(g), |_, _| None);
    assert_eq!(stacked(&g), vec![(grant_of(&g, 1), P0)]);
    settle(&mut g);
    assert_eq!(hand(&g, 0), before + 1);
    checked(&g);
}

/// CR 113.10a, 503.1a: Kataki gives every artifact the upkeep trigger,
/// controlled by the artifact's controller and read on that player's
/// upkeep. Seat 1 declines for its noncreature Sol Ring, which is
/// sacrificed (CR 701.21a); seat 0 pays {1} for its Ornithopter.
#[test]
fn kataki_taxes_each_artifact_on_its_controllers_upkeep() {
    let mut g = game(&[
        ("Kataki, War's Wage", 0, false),
        ("Ornithopter", 0, false),
        ("Plains", 0, false),
        ("Sol Ring", 1, false),
    ]);
    let grant = grant_of(&g, 0);
    let ring = Driver::object(&g, 3);
    drive(&mut g, |g, _| top_triggered(g), |_, _| None);
    assert_eq!(g.state.rules.active, Some(P1));
    assert_eq!(g.state.rules.turn.step, TurnStep::Upkeep);
    assert_eq!(stacked(&g), vec![(grant, P1)]);
    checked(&g);
    let d = drive(
        &mut g,
        |_, d| d.reason == Reason::OptionalEffect,
        |_, _| None,
    );
    assert_eq!(d.player, P1);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag {
            flag: Flag::Decline,
        })
        .unwrap(),
    )
    .unwrap();
    drive(&mut g, |g, _| top_triggered(g), |_, _| None);
    assert_eq!(zone(&g, 3), Zone::Graveyard { owner: P1 });
    assert!(g.current(ring).is_err());
    assert_eq!(g.state.rules.active, Some(P0));
    assert_eq!(stacked(&g), vec![(grant, P0)]);
    let d = drive(
        &mut g,
        |_, d| d.reason == Reason::OptionalEffect,
        |_, _| None,
    );
    assert_eq!(d.player, P0);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
    )
    .unwrap();
    Driver::pay(&mut g, &[2]);
    settle(&mut g);
    assert_eq!(zone(&g, 1), Zone::Battlefield);
    checked(&g);
}

/// Attack seat 1 with `attacker`, blocked by `blocker` if any, and stop on
/// the first granted trigger on the stack.
fn attack_until_triggered(g: &mut Game, attacker: ObjectId, blocker: Option<ObjectId>) {
    drive(
        g,
        |g, _| top_triggered(g),
        |_, d| match d.reason {
            Reason::Attackers if d.player == P0 => Some(d.attack(vec![(attacker, P1)])),
            Reason::Blockers => Some(d.block(blocker.map(|b| (b, attacker)).into_iter().collect())),
            _ => None,
        },
    );
}

fn to_postcombat(g: &mut Game) {
    drive(
        g,
        |g, d| d.reason == Reason::Priority && g.state.rules.turn.step == TurnStep::PostcombatMain,
        |_, _| None,
    );
}

/// CR 509.1h, 611.2a: the granted Retaliation trigger's pump is an effect
/// of the grant, named in its origin; the 3/3 attacker survives its block.
#[test]
fn retaliation_pump_names_its_grant() {
    let mut g = game(&[
        ("Retaliation", 0, false),
        ("Grizzly Bears", 0, false),
        ("Grizzly Bears", 1, false),
    ]);
    let grant = grant_of(&g, 0);
    let (attacker, blocker) = (Driver::object(&g, 1), Driver::object(&g, 2));
    attack_until_triggered(&mut g, attacker, Some(blocker));
    assert_eq!(stacked(&g), vec![(grant, P0)]);
    drive(
        &mut g,
        |g, d| d.reason == Reason::Priority && !g.state.rules.effects.is_empty(),
        |_, _| None,
    );
    let origin = &g.state.rules.effects[0].origin;
    assert_eq!(origin.granted.map(|o| o.grant), Some(grant));
    let c = g.characteristics(attacker).unwrap();
    assert_eq!((c.power, c.toughness), (Some(3.into()), Some(3.into())));
    checked(&g);
    to_postcombat(&mut g);
    assert_eq!(zone(&g, 1), Zone::Battlefield);
    assert_eq!(zone(&g, 2), Zone::Graveyard { owner: P1 });
    checked(&g);
}

fn equip(g: &mut Game, gear: ObjectId, host: ObjectId) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object: gear,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let r = Driver::request(g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![host])).unwrap();
    mtg_witness::equipped::pay_and_resolve(g, u64::MAX, vec![]);
}

/// CR 111.10a, 701.16a: predefined tokens from granted triggers: Diamond
/// Pick-Axe's attack trigger creates a Treasure and Curious Inquiry's
/// combat-damage trigger investigates. The token's provenance is the
/// grant's program.
#[test]
fn granted_triggers_create_predefined_tokens() {
    let mut g = game(&[
        ("Diamond Pick-Axe", 0, false),
        ("Grizzly Bears", 0, false),
        ("Mountain", 0, false),
        ("Mountain", 0, false),
    ]);
    let (axe, bears) = (Driver::object(&g, 0), Driver::object(&g, 1));
    equip(&mut g, axe, bears);
    let grant = grant_of(&g, 0);
    attack_until_triggered(&mut g, bears, None);
    assert_eq!(stacked(&g), vec![(grant, P0)]);
    drive(
        &mut g,
        |g, d| d.reason == Reason::Priority && !g.state.rules.tokens.is_empty(),
        |_, _| None,
    );
    assert_eq!(g.state.rules.tokens.len(), 1);
    checked(&g);
    to_postcombat(&mut g);

    let mut g = game(&[
        ("Curious Inquiry", 0, true),
        ("Island", 0, false),
        ("Grizzly Bears", 0, false),
    ]);
    let bears = Driver::object(&g, 2);
    cast_on(&mut g, 0, bears, &[1]);
    settle(&mut g);
    let grant = grant_of(&g, 0);
    attack_until_triggered(&mut g, bears, None);
    assert_eq!(stacked(&g), vec![(grant, P0)]);
    to_postcombat(&mut g);
    assert_eq!(g.state.rules.tokens.len(), 1);
    assert_eq!(g.state.rules.players[1].life, Quantity::from(37));
    checked(&g);
}

/// CR 603.2, 115.1: an opponent's Lightning Bolt targeting Opaline Sliver
/// stages its granted trigger with the grantor during announcement; the
/// trigger is put on the stack above Bolt and draws.
#[test]
fn opaline_sliver_target_trigger_records_its_grantor() {
    let mut g = game(&[
        ("Opaline Sliver", 0, false),
        ("Lightning Bolt", 1, true),
        ("Mountain", 1, false),
    ]);
    let grant = grant_of(&g, 0);
    let sliver = grant.grantor;
    drive(
        &mut g,
        |_, d| d.reason == Reason::Priority && d.player == P1,
        |_, _| None,
    );
    Driver::cast(&mut g, CardId(1));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![sliver])).unwrap();
    // The announcement holds the staged draft and its grantor.
    assert_restorable(&g);
    Driver::pay(&mut g, &[2]);
    let before = hand(&g, 0);
    drive(&mut g, |g, _| top_triggered(g), |_, _| None);
    assert_eq!(stacked(&g), vec![(grant, P0)]);
    checked(&g);
    settle(&mut g);
    assert_eq!(hand(&g, 0), before + 1);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
    checked(&g);
}

/// Dormant Sliver whose granted trigger's draw reads its grantor: "When
/// this permanent enters, [Dormant Sliver]'s controller draws a card." The
/// compiler lowers that wording to this player
/// (`compose::quoted_trigger_tests`); the frozen row is edited here because
/// only pinned rows compile in witnesses.
fn grantor_reading_dormant() -> Definition {
    let mut value = serde_json::to_value(lowered(DORMANT_SLIVER)).unwrap();
    let player = &mut value["static_abilities"][1]["effect"]["continuous"]["changes"][0]["ability"]
        ["ability"]["program"]["instructions"][0]["node"]["do"]["player"];
    assert_eq!(
        *player,
        serde_json::json!({"player": "is", "who": {"ref": "controller", "role": "ability_controller"}})
    );
    *player = serde_json::json!({"player": "controller_of", "object": {"ref": "grantor"}});
    let mut definition: Definition = serde_json::from_value(value).unwrap();
    definition.capabilities = definition.requirements();
    definition.validate().unwrap();
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    definition
}

/// Cast Act of Aggression (`card`) on `object`, paying {R} for each
/// Phyrexian symbol with `lands`.
fn aggression(g: &mut Game, card: u32, object: ObjectId, lands: &[u32]) {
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
            Reason::Targets { .. } => d.pick_one(&Candidate::Object { object }).unwrap(),
            _ => break,
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    Driver::pay(g, lands);
}

/// CR 608.2h, 113.7a: a granted trigger that reads its grantor reads it as
/// it last existed. A second Dormant Sliver enters under seat 0 and
/// triggers once per grant. In response seat 1 takes the first Sliver, a
/// grantor, with Act of Aggression and Bolts it. That grant's trigger,
/// still controlled by seat 0 (CR 603.3a), makes the grantor's last
/// controller, seat 1, draw; the entering Sliver's own grant makes seat 0
/// draw.
#[test]
fn a_granted_trigger_reads_its_departed_grantor_as_last_known() {
    let mut g = game_in(
        catalog_with(grantor_reading_dormant()),
        &[
            ("Dormant Sliver", 0, false),
            ("Dormant Sliver", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Act of Aggression", 1, true),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Lightning Bolt", 1, true),
            ("Mountain", 1, false),
        ],
    );
    let stolen = grant_of(&g, 0);
    let grantor = stolen.grantor;
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    let responds = |g: &Game, d: &Decision<Rules>| {
        d.reason == Reason::Priority && d.player == P1 && stacked(g).len() == 2
    };
    drive(&mut g, responds, |_, _| None);
    let own = grant_of(&g, 1);
    aggression(&mut g, 6, grantor, &[7, 8, 9, 10, 11]);
    drive(
        &mut g,
        |g, d| responds(g, d) && g.current(grantor).unwrap().controller == P1,
        |_, _| None,
    );
    cast_on(&mut g, 12, grantor, &[13]);
    drive(
        &mut g,
        |g, d| d.reason == Reason::Priority && g.current(grantor).is_err() && stacked(g).len() == 2,
        |_, _| None,
    );
    let recorded: Vec<_> = g
        .state
        .rules
        .stack
        .iter()
        .filter_map(|e| match &e.kind {
            StackKind::Triggered {
                ability,
                grantor: Some(record),
                ..
            } => granted(*ability).map(|grant| (grant, e.controller, record.facts.controller)),
            _ => None,
        })
        .collect();
    assert!(recorded.contains(&(stolen, P0, P1)), "{recorded:?}");
    assert!(recorded.contains(&(own, P0, P0)), "{recorded:?}");
    checked(&g);
    let (seat0, seat1) = (hand(&g, 0), hand(&g, 1));
    settle(&mut g);
    assert_eq!((hand(&g, 0), hand(&g, 1)), (seat0 + 1, seat1 + 1));
    checked(&g);
}

/// CR 603.3a, 608.2h: a lone Dormant Sliver enters under seat 0 and grants
/// itself its enters trigger, which seat 0 controls. Seat 1 takes the
/// Sliver with Act of Aggression and Bolts it while the trigger waits. The
/// source and grantor facts now name seat 1, but the trigger stays seat
/// 0's, the board stays valid and recoverable, and seat 0 draws.
#[test]
fn a_stolen_granted_entering_trigger_keeps_its_controller() {
    let mut g = game(&[
        ("Dormant Sliver", 0, true),
        ("Forest", 0, false),
        ("Forest", 0, false),
        ("Island", 0, false),
        ("Island", 0, false),
        ("Act of Aggression", 1, true),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
        ("Lightning Bolt", 1, true),
        ("Mountain", 1, false),
    ]);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    let responds = |g: &Game, d: &Decision<Rules>| {
        d.reason == Reason::Priority && d.player == P1 && stacked(g).len() == 1
    };
    drive(&mut g, responds, |_, _| None);
    let grant = grant_of(&g, 0);
    let sliver = grant.grantor;
    aggression(&mut g, 5, sliver, &[6, 7, 8, 9, 10]);
    drive(
        &mut g,
        |g, d| {
            responds(g, d)
                && g.state.rules.stack.len() == 1
                && g.current(sliver).unwrap().controller == P1
        },
        |_, _| None,
    );
    cast_on(&mut g, 11, sliver, &[12]);
    drive(
        &mut g,
        |g, d| {
            d.reason == Reason::Priority
                && g.current(sliver).is_err()
                && g.state.rules.stack.len() == 1
        },
        |_, _| None,
    );
    assert_eq!(stacked(&g), [(grant, P0)]);
    let entry = &g.state.rules.stack[0];
    let StackKind::Triggered {
        grantor: Some(record),
        ..
    } = &entry.kind
    else {
        panic!("a granted trigger: {entry:?}");
    };
    assert_eq!(record.facts.controller, P1);
    assert_eq!(entry.source_facts.as_ref().unwrap().controller, P1);
    checked(&g);
    let (seat0, seat1) = (hand(&g, 0), hand(&g, 1));
    settle(&mut g);
    assert_eq!((hand(&g, 0), hand(&g, 1)), (seat0 + 1, seat1));
    checked(&g);
}
