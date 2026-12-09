//! Quoted triggered abilities granted by statics: Infernal Scarring, Dormant
//! Sliver, Kataki, War's Wage, Retaliation, Diamond Pick-Axe, Curious Inquiry
//! and Opaline Sliver from exact current-cut source, and keywords with a
//! cost or number granted by Winged Boots, Bronze Guardian and Cyberman
//! Patrol (CR 702.21a, 702.130a). The recipient has the
//! ability and its controller controls the trigger (CR 113.10a, 603.3a);
//! each grant is its own ability, so two grantors give two triggers (CR
//! 113.2c, 613.1f). A trigger that has triggered is independent of its
//! grantor (CR 113.7a); an ability lost or a grant ended before the event
//! does not trigger (CR 603.10, 613.1f). Pinned CR 113.2c, 113.7a, 113.10a,
//! 603.2, 603.3a, 603.6a, 603.10a, 613.1f, 701.21a, 702.3b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Change, GrantedAbility, StaticEffect, Tiers, definition_tiers};
use mtg_core::GrantedAbilityId;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

use crate::token_controllers::{ACT_OF_AGGRESSION, aggression};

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
/// "Equipped creature has flying and ward {4}. / Equip {1}"
const WINGED_BOOTS: &str = record!("a178a789-1f5f-46ca-a90b-574bd236a671");
/// "Double strike / Ward {2} / Other artifacts you control have ward {2}.
/// / Bronze Guardian's power is equal to the number of artifacts you
/// control."
const BRONZE_GUARDIAN: &str = record!("922a030c-857b-4c61-93df-b70ebb32abd3");
/// "Artifact creatures you control have afflict 3."
const CYBERMAN_PATROL: &str = record!("1e51fab7-3ca5-4fbb-a1e9-b39c842895e8");
/// "Flying"
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

const RECORDS: &[&str] = &[
    DORMANT_SLIVER,
    INFERNAL_SCARRING,
    KATAKI,
    RETALIATION,
    DIAMOND_PICK_AXE,
    CURIOUS_INQUIRY,
    OPALINE_SLIVER,
    ORNITHOPTER,
    ACT_OF_AGGRESSION,
    WINGED_BOOTS,
    BRONZE_GUARDIAN,
    CYBERMAN_PATROL,
];

fn catalog_with(dormant: Definition) -> Catalog {
    mtg_witness::catalog_defs(
        RECORDS
            .iter()
            .map(|raw| mtg_witness::lower(raw))
            .chain([dormant]),
    )
}

fn game_in(catalog: Catalog, cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::from_catalog(catalog, "granted-triggered-witness");
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    let mut g = board.libraries("Forest", 6).game(TraceMode::Detailed);
    exec(&mut g, "req");
    g
}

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

fn granted(
    ability: EffectiveTriggerAbility,
) -> Option<GrantedAbilityId<ObjectId, mtg_core::EffectKey>> {
    match ability {
        EffectiveTriggerAbility::Granted { grant, .. } => Some(grant),
        _ => None,
    }
}

/// The grants of the granted triggers on the stack, bottom first, with
/// their sources' controllers.
fn stacked(g: &Game) -> Vec<(GrantedAbilityId<ObjectId, mtg_core::EffectKey>, PlayerId)> {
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

fn pending(
    g: &Game,
) -> Vec<(
    GrantedAbilityId<ObjectId, mtg_core::EffectKey>,
    Option<ObjectId>,
)> {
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
        let d = g.req();
        if stop(g, &d) {
            return d;
        }
        let a = answer(g, &d).unwrap_or_else(|| match &d.reason {
            Reason::Priority => default_answer(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            Reason::OptionalEffect => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            other => panic!("unexpected decision {other:?}"),
        });
        g.reply(&d, a);
    }
    panic!("the stop condition never held");
}

fn settle(g: &mut Game) {
    drive(g, settled, |_, _| None);
}

/// CR 603.10a, 113.7a: Infernal Scarring's grant applied as its creature
/// died, so the leaves-the-battlefield trigger looks back to it; the Aura
/// is put into its owner's graveyard before the trigger resolves, and the
/// trigger still draws.
#[test]
fn infernal_scarring_draws_after_its_aura_has_gone() {
    let mut g = setup(
        &[INFERNAL_SCARRING],
        "any; 0H Infernal Scarring; 0B Swamp*2; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Forest*6",
    );
    let bears = g.obj(3);
    g.play_spell(0).target_obj(bears).pay(&[1, 2]).to_priority();
    settle(&mut g);
    let grant = grant_of(&g, 0);
    g.play_spell(4)
        .target_obj(bears)
        .pay(&[5, 6, 7])
        .to_priority();
    let before = g.hand_cards(0).len();
    drive(&mut g, |g, _| top_triggered(g), |_, _| None);
    assert_eq!(stacked(&g), vec![(grant, P0)]);
    assert!(g.current(*grant.grantor().unwrap()).is_err());
    check(&g, "zone 0=G0");
    g.checked_recoverable();
    settle(&mut g);
    assert_eq!(g.hand_cards(0).len(), before + 1);
    g.checked_recoverable();
}

/// CR 113.2c, 603.2: two Dormant Slivers each grant the entering Sliver
/// its own ability, so it triggers twice, once per grant. Lightning Bolt
/// kills one grantor while both triggers are on the stack; the departed
/// grantor's trigger still resolves (CR 113.7a).
#[test]
fn dormant_slivers_trigger_once_per_grant() {
    let mut g = setup(
        &[DORMANT_SLIVER],
        "any; 0B Dormant Sliver; 0H Dormant Sliver; 0B Forest*2; 0B Island*2; 0H Lightning Bolt; 0B Mountain; libs Forest*6",
    );
    let first = grant_of(&g, 0);
    exec(&mut g, "cast 1; pay 2,3,4,5");
    drive(
        &mut g,
        |_, d| d.reason == Reason::OrderTriggers,
        |_, _| None,
    );
    let entered = g.obj(1);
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
    g.play_spell(6)
        .target_obj(*first.grantor().unwrap())
        .pay(&[7])
        .to_priority();
    let before = g.hand_cards(0).len();
    drive(
        &mut g,
        |g, d| d.reason == Reason::Priority && g.state.rules.stack.len() == 2,
        |_, _| None,
    );
    assert!(g.current(*first.grantor().unwrap()).is_err());
    assert_eq!(stacked(&g).len(), 2);
    g.checked_recoverable();
    settle(&mut g);
    assert_eq!(g.hand_cards(0).len(), before + 2);
    g.checked_recoverable();
}

/// CR 113.10a, 503.1a: Kataki gives every artifact the upkeep trigger,
/// controlled by the artifact's controller and read on that player's
/// upkeep. Seat 1 declines for its noncreature Sol Ring, which is
/// sacrificed (CR 701.21a); seat 0 pays {1} for its Ornithopter.
#[test]
fn kataki_taxes_each_artifact_on_its_controllers_upkeep() {
    let mut g = setup(
        &[KATAKI, ORNITHOPTER],
        "any; 0B Kataki, War's Wage; 0B Ornithopter; 0B Plains; 1B Sol Ring; libs Forest*6",
    );
    let grant = grant_of(&g, 0);
    let ring = g.obj(3);
    drive(&mut g, |g, _| top_triggered(g), |_, _| None);
    assert_eq!(g.state.rules.active, Some(P1));
    assert_eq!(g.state.rules.turn.step, TurnStep::Upkeep);
    assert_eq!(stacked(&g), vec![(grant, P1)]);
    g.checked_recoverable();
    let d = drive(
        &mut g,
        |_, d| d.reason == Reason::OptionalEffect,
        |_, _| None,
    );
    assert_eq!(d.player, P1);
    g.reply(
        &d,
        d.pick_one(&Candidate::Flag {
            flag: Flag::Decline,
        })
        .unwrap(),
    );
    drive(&mut g, |g, _| top_triggered(g), |_, _| None);
    check(&g, "zone 3=G1");
    assert!(g.current(ring).is_err());
    assert_eq!(g.state.rules.active, Some(P0));
    assert_eq!(stacked(&g), vec![(grant, P0)]);
    let d = drive(
        &mut g,
        |_, d| d.reason == Reason::OptionalEffect,
        |_, _| None,
    );
    assert_eq!(d.player, P0);
    g.reply(
        &d,
        d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
    );
    exec(&mut g, "pay 2");
    settle(&mut g);
    check(&g, "zone 1=B");
    g.checked_recoverable();
}

/// Dormant Sliver whose granted trigger's draw reads its grantor: "When
/// this permanent enters, [Dormant Sliver]'s controller draws a card." The
/// compiler lowers that wording to this player
/// (`compose::quoted_trigger_tests`); the frozen row is edited here because
/// only pinned rows compile in witnesses.
fn grantor_reading_dormant() -> Definition {
    let mut value = serde_json::to_value(mtg_witness::lower(DORMANT_SLIVER)).unwrap();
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
    let grantor = *stolen.grantor().unwrap();
    exec(&mut g, "cast 1; pay 2,3,4,5");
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
    g.play_spell(12)
        .target_obj(grantor)
        .pay(&[13])
        .to_priority();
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
            } => granted(*ability)
                .map(|grant| (grant, e.controller, record.facts().unwrap().controller)),
            _ => None,
        })
        .collect();
    assert!(recorded.contains(&(stolen, P0, P1)), "{recorded:?}");
    assert!(recorded.contains(&(own, P0, P0)), "{recorded:?}");
    g.checked_recoverable();
    let (seat0, seat1) = (g.hand_cards(0).len(), g.hand_cards(1).len());
    settle(&mut g);
    assert_eq!(
        (g.hand_cards(0).len(), g.hand_cards(1).len()),
        (seat0 + 1, seat1 + 1)
    );
    g.checked_recoverable();
}

/// The ability card `grantor`'s first grant gives (CR 113.10).
fn granted_ability(g: &Game, grantor: u32) -> GrantedAbility {
    let GrantedAbilityId::Static {
        static_ability,
        change,
        ..
    } = grant_of(g, grantor)
    else {
        unreachable!()
    };
    let d = g.definition(CardId(grantor)).unwrap();
    let StaticEffect::Continuous { changes, .. } =
        &d.static_abilities[static_ability as usize].effect
    else {
        unreachable!()
    };
    let Change::GrantAbility { ability } = &changes[change as usize] else {
        unreachable!()
    };
    ability.clone()
}

/// CR 702.21a, 113.10, 702.130a: a keyword with a cost or number that a
/// static grants is the ability its rule defines. Bronze Guardian gives
/// Ornithopter ward {2} and equipped Winged Boots give it ward {4}; seat 1's
/// Lightning Bolt triggers each ward once, both controlled by seat 0 (CR
/// 113.2c, 603.3a), and seat 1 pays each cost separately. Every seat sees
/// each granted ward with its own cost on Ornithopter. Cyberman Patrol gives
/// itself afflict 3: blocked, it makes the defending player lose 3 life.
#[test]
fn granted_keywords_carry_their_cost_or_number() {
    let mut g = setup(
        &[BRONZE_GUARDIAN, WINGED_BOOTS, ORNITHOPTER],
        "any; 0B Bronze Guardian; 0B Winged Boots; 0B Ornithopter; 0B Island; 1H Lightning Bolt; 1B Mountain*7; libs Forest*6",
    );
    let (boots, thopter) = (g.obj(1), g.obj(2));
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: boots,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut g, thopter);
    exec(&mut g, "pay 3");
    settle(&mut g);
    let (guardian, boots) = (grant_of(&g, 0), grant_of(&g, 1));
    let wards = [granted_ability(&g, 0), granted_ability(&g, 1)];
    assert_ne!(wards[0], wards[1]);
    for seat in [P0, P1] {
        let QueryResult::Complete(QueryValue::Observation(view)) =
            g.observe(seat, Budget::unlimited())
        else {
            panic!("observation");
        };
        let handle = g
            .visible_object(seat, g.current(thopter).unwrap())
            .unwrap()
            .unwrap()
            .handle;
        let seen = &view
            .view
            .objects
            .iter()
            .find(|o| o.handle == handle)
            .unwrap()
            .granted_abilities;
        let mut seen: Vec<_> = seen.iter().map(|a| a.ability.clone()).collect();
        seen.sort_by_key(|a| a != &wards[0]);
        assert_eq!(seen, wards.to_vec());
    }
    exec(&mut g, "pass");
    g.play_spell(4).target_obj(thopter).pay(&[5]).to_priority();
    let mut lands = vec![6, 7, 8, 9, 10, 11];
    let mut paid = vec![];
    for _ in 0..2 {
        let d = drive(
            &mut g,
            |_, d| d.reason == Reason::OptionalEffect,
            |_, _| None,
        );
        assert_eq!(d.player, P1);
        let (grant, controller) = *stacked(&g).last().unwrap();
        assert_eq!(controller, P0);
        let cost = if grant == guardian { 2 } else { 4 };
        g.reply(
            &d,
            d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
        );
        let pay: Vec<u32> = lands.drain(..cost).collect();
        Driver::pay(&mut g, &pay);
        paid.push(grant);
    }
    paid.sort();
    let mut both = vec![guardian, boots];
    both.sort();
    assert_eq!(paid, both);
    settle(&mut g);
    check(&g, "zone 2=G0");
    g.checked_recoverable();

    let mut g = setup(
        &[CYBERMAN_PATROL],
        "any; 0B Cyberman Patrol; 1B Grizzly Bears; libs Forest*6",
    );
    let (patrol, bears) = (g.obj(0), g.obj(1));
    drive(
        &mut g,
        |g, d| settled(g, d) && g.state.rules.players[1].life == Quantity::from(37),
        |_, d| match d.reason {
            Reason::Attackers => Some(d.attack(vec![(patrol, P1)])),
            Reason::Blockers => Some(d.block(vec![(bears, patrol)])),
            _ => None,
        },
    );
    g.checked_recoverable();
}
