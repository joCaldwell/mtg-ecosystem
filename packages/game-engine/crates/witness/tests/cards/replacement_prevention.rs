//! current-cut witnesses for damage prevention and damage replacement:
//! static and resolved prevention, CR 615.7 shields, CR 615.12
//! unpreventable damage and the CR 616.1 affected-recipient order.
//! CR 120.4b, 120.8, 609.7a, 614.1a, 615.1, 615.7, 615.10, 615.12, 616.1e-f.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::HistoryFact;
use mtg_core::testkit::*;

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

mod redirection;

const FOG_BANK: &str = record!("3a2bb47d-228d-499e-a34b-9e10d99e9b2c");
const FOG: &str = record!("27e9db49-7af7-4bef-ad4c-bf5dfb92030d");
const FRENZIED_BALOTH: &str = record!("6a4ef075-9254-4d36-9572-622833fae54e");
const DICTATE: &str = record!("3d960d33-623a-4415-ae00-f8cffbc15f5a");
const URZAS_ARMOR: &str = record!("e5fa232a-c8f2-4532-88bf-60d1223181b0");
const SHIELDMATES_BLESSING: &str = record!("4ed55e9c-84ea-42a3-a32f-469da56b3eb5");
const GUARD_GOMAZOA: &str = record!("7c565975-aebc-4599-ac32-5594c718e2cb");
const GALADHRIM_AMBUSH: &str = record!("3b22d21f-e19a-40df-840b-a2b7f11f79c2");
const VODALIAN_ZOMBIE: &str = record!("58e4f299-bb32-4727-8498-a364166adc38");
const KING_TCHALLA: &str = record!("fe00278d-4385-4e3f-919c-12a794fd86f5");
const JACE_BELEREN: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const ARGIVIAN_BLACKSMITH: &str = record!("80240b6b-d20d-4dfb-a2c5-c272c3b43a70");
const JUGGERNAUT: &str = record!("4ac9116f-36bc-4d71-b696-d6ee064e1d58");
const SKILLED_ANIMATOR: &str = record!("6e51a0b2-e07f-4c9d-b055-dd1dcd2e29d4");
const KEEPER_OF_KOOKUS: &str = record!("97417270-e525-4261-b7d9-0dde3360e666");
const CRIMSON_ACOLYTE: &str = record!("969626f0-19d9-47ae-8766-4d59269e389c");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen prevention witness failed: {result:?}");
    };
    definition.validate().unwrap();
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    *definition
}

/// Seat 0's first main phase; `cards` are (name, seat, zone)
/// in board-id order.
fn game(cards: &[(&str, u8, Zone)]) -> Game {
    seated(cards)
}

fn seated(cards: &[(&str, u8, Zone)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        FOG_BANK,
        FOG,
        FRENZIED_BALOTH,
        DICTATE,
        URZAS_ARMOR,
        SHIELDMATES_BLESSING,
        GUARD_GOMAZOA,
        GALADHRIM_AMBUSH,
        VODALIAN_ZOMBIE,
        KING_TCHALLA,
        JACE_BELEREN,
        KEEPER_OF_KOOKUS,
        CRIMSON_ACOLYTE,
    ] {
        catalog.definitions.push(lowered(raw));
    }
    with_catalog(catalog, cards)
}

fn with_catalog(mut catalog: Catalog, cards: &[(&str, u8, Zone)]) -> Game {
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "replacement-prevention").step(TurnStep::PrecombatMain);
    for &(name, seat, zone) in cards {
        board = board.card(name, seat, seat, zone);
    }
    Game::with_trace(board.libraries("Forest", 6).prepare(), TraceMode::Detailed)
}

fn bf() -> Zone {
    Zone::Battlefield
}

fn hand(seat: PlayerId) -> Zone {
    Zone::Hand { owner: seat }
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_recoverable(g.into());
}

fn object(g: &Game, id: u32) -> ObjectId {
    Driver::object(g, id)
}

fn life(g: &Game, seat: PlayerId) -> Quantity {
    g.state.rules.players[seat.0 as usize].life.clone()
}

fn damage(g: &Game, id: u32) -> Quantity {
    g.current(object(g, id)).unwrap().marked_damage.clone()
}

fn zone(g: &Game, id: u32) -> Zone {
    g.state.rules.objects[&CardId(id)].zone
}

/// Cast board card `id` with `targets`, pay and resolve it.
fn cast(g: &mut Game, id: u32, targets: Vec<TargetEntity>) {
    Driver::cast(g, CardId(id));
    mtg_witness::equipped::pay_to_priority(g, u64::MAX, targets);
    resolve(g, None);
}

fn resolve(g: &mut Game, mut trigger_target: Option<ObjectId>) {
    for _ in 0..40 {
        let r = Driver::request(g, u64::MAX);
        let answer = match r.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => {
                assert!(trigger_target.is_none());
                return checked(g);
            }
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Targets { .. } => r.entity_targets(vec![TargetEntity::Object {
                object: trigger_target.take().expect("trigger target"),
            }]),
            ref reason => panic!("resolution request {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("stack did not resolve");
}

/// Seat 0 attacks seat 1 with `attackers`; seat 1 declares `blocks`
/// (blocker, attacker). Damage-effect choices go to `choose`, which picks
/// a candidate index; the walk stops at seat 0's postcombat main phase.
fn combat(
    g: &mut Game,
    attackers: &[u32],
    blocks: &[(u32, u32)],
    mut choose: impl FnMut(&Game, &Decision<Rules>) -> usize,
) -> usize {
    let mut choices = 0;
    for _ in 0..80 {
        let r = Driver::request(g, u64::MAX);
        let answer = match &r.reason {
            Reason::Attackers => r.attack(attackers.iter().map(|a| (object(g, *a), P1)).collect()),
            Reason::Blockers => r.block(
                blocks
                    .iter()
                    .map(|(b, a)| (object(g, *b), object(g, *a)))
                    .collect(),
            ),
            Reason::Replacement { .. } => {
                // The pending choice and its applied prefix recover.
                checked(g);
                choices += 1;
                let pick = choose(g, &r);
                r.select(r.candidates[pick].clone())
            }
            Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => {
                checked(g);
                return choices;
            }
            Reason::Priority => mtg_witness::temporary::pass(&r),
            other => panic!("combat {other:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
        if matches!(r.reason, Reason::Replacement { .. }) {
            checked(g);
        }
    }
    panic!("combat did not finish");
}

fn no_choice(_: &Game, d: &Decision<Rules>) -> usize {
    panic!("unexpected damage-effect choice {:?}", d.candidates)
}

/// CR 615.1: "Prevent all combat damage that would be dealt to and dealt
/// by this creature" applies to both blocks; an unblocked attacker still
/// deals its damage.
#[test]
fn replacement_prevention_fog_bank_prevents_damage_to_and_by_itself() {
    let mut g = game(&[
        ("Grizzly Bears", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Fog Bank", 1, bf()),
        ("Guard Gomazoa", 1, bf()),
    ]);
    // Fog Bank (0/2) blocks Bears 0; Guard Gomazoa (1/3) blocks Bears 1:
    // only damage to Gomazoa is prevented, Gomazoa's own damage is dealt.
    combat(&mut g, &[0, 1], &[(2, 0), (3, 1)], no_choice);
    assert_eq!(damage(&g, 0), Quantity::zero());
    assert_eq!(damage(&g, 2), Quantity::zero());
    assert_eq!(damage(&g, 3), Quantity::zero());
    assert_eq!(damage(&g, 1), 1.into());
    assert_eq!(life(&g, P1), 40.into());
}

/// CR 615.12: with Frenzied Baloth, combat damage can't be prevented, so
/// Fog Bank's shield doesn't apply to the Bears' damage and Fog Bank is
/// destroyed (CR 704.5g).
#[test]
fn replacement_prevention_unpreventable_damage_bypasses_static_prevention() {
    let mut g = game(&[
        ("Frenzied Baloth", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Fog Bank", 1, bf()),
    ]);
    combat(&mut g, &[0, 1], &[(2, 1)], no_choice);
    assert_eq!(zone(&g, 2), Zone::Graveyard { owner: P1 });
    assert_eq!(life(&g, P1), 37.into());
}

/// CR 615.1, 514.2: Fog prevents every combat damage event this turn, the
/// caster's included, then expires in cleanup.
#[test]
fn replacement_prevention_fog_prevents_combat_damage_this_turn() {
    let mut g = game(&[
        ("Fog", 0, hand(P0)),
        ("Forest", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Grizzly Bears", 0, bf()),
    ]);
    cast(&mut g, 0, vec![]);
    assert_eq!(g.state.rules.effects.len(), 1);
    g.actual_journal = Some(Box::default());
    combat(&mut g, &[2, 3], &[], no_choice);
    assert_eq!(life(&g, P1), 40.into());
    let journal = g.actual_journal.take().unwrap();
    assert!(
        journal
            .actuals
            .iter()
            .all(|member| member.facet(FacetKind::Damage).is_none())
    );
    assert!(
        !turn_history(&g, 1).any(|fact| matches!(fact, HistoryFact::Damaged { combat: true, .. }))
    );
    // The effect survives combat and is removed in this turn's cleanup.
    assert_eq!(g.state.rules.effects.len(), 1);
    for _ in 0..40 {
        if g.state.rules.turn_owner == P1 {
            break;
        }
        let r = Driver::request(&mut g, u64::MAX);
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    }
    assert!(g.state.rules.effects.is_empty());
    checked(&g);
}

/// CR 615.12: Fog applies to no combat damage while Frenzied Baloth says
/// it can't be prevented.
#[test]
fn replacement_prevention_unpreventable_damage_bypasses_resolved_prevention() {
    let mut g = game(&[
        ("Fog", 0, hand(P0)),
        ("Forest", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Frenzied Baloth", 0, bf()),
    ]);
    cast(&mut g, 0, vec![]);
    combat(&mut g, &[2, 3], &[], no_choice);
    assert_eq!(life(&g, P1), 35.into());
}

/// CR 615.7: "the next 3 damage" is one shield across simultaneous events.
/// With two applicable damage events the shielded player chooses which
/// one it prevents first; the shield then prevents the remainder of 3 from
/// the other and is used up.
#[test]
fn replacement_prevention_shield_depletes_across_simultaneous_events() {
    for first in [0u32, 1] {
        let mut g = game(&[
            ("Shieldmate's Blessing", 0, hand(P0)),
            ("Plains", 0, bf()),
            ("Grizzly Bears", 0, bf()),
            ("Grizzly Bears", 0, bf()),
        ]);
        cast(&mut g, 0, vec![TargetEntity::Player { player: P1 }]);
        assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
        let choices = combat(&mut g, &[2, 3], &[], |g, d| {
            assert_eq!(d.player, P1);
            assert_eq!(d.candidates.len(), 2);
            let seen = crate::checked_decision_labels(g, d);
            for (candidate, label) in d
                .candidates
                .iter()
                .zip(seen.decision_context.unwrap().candidates)
            {
                let Candidate::Replacement {
                    choice: ReplacementOption::Damage { effect, damage },
                } = candidate
                else {
                    panic!("{candidate:?}");
                };
                let published = g
                    .visible_damage_effect_candidate(
                        P1,
                        &DamageEffectCandidate {
                            effect: effect.clone(),
                            damage: *damage,
                        },
                    )
                    .unwrap();
                assert_eq!(published.effect_source.current, None);
                assert_eq!(published.label.as_deref(), Some(label.text.as_str()));
                assert_eq!(
                    label.text,
                    "Prevent the next 3 damage that would be dealt to any target this turn."
                );
            }
            let tx = g.pending_damage().unwrap();
            d.candidates
                .iter()
                .position(|c| {
                    matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage { damage, .. } }
                        if tx.entries[damage.0 as usize].source.object.card == CardId(2 + first))
                })
                .unwrap()
        });
        assert_eq!(choices, 1);
        assert_eq!(life(&g, P1), 39.into());
        assert!(
            g.state.rules.effects.is_empty(),
            "the used-up shield is gone"
        );
    }
}

/// CR 615.7: a partly used shield keeps its remainder for later damage
/// this turn; a forged larger remainder is rejected on restore.
#[test]
fn replacement_prevention_shield_keeps_remainder_and_rejects_forgery() {
    let mut g = game(&[
        ("Shieldmate's Blessing", 0, hand(P0)),
        ("Plains", 0, bf()),
        ("Grizzly Bears", 0, bf()),
    ]);
    cast(&mut g, 0, vec![TargetEntity::Player { player: P1 }]);
    combat(&mut g, &[2], &[], no_choice);
    assert_eq!(life(&g, P1), 40.into());
    let [effect] = g.state.rules.effects.as_slice() else {
        panic!("shield remains")
    };
    assert!(matches!(&effect.kind,
        ResolvedEffectKind::PreventDamage { remaining: Some(r), .. } if *r == 1.into()));
    let mut forged: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    forged["state"]["effects"][0]["kind"]["remaining"] = "4".into();
    forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
    let error = Game::restore(g.prepared.as_ref().clone(), &forged.to_string())
        .err()
        .expect("forged shield restored");
    assert!(
        error.contains("effect definition/provenance invariant"),
        "{error}"
    );
}

/// CR 615.1a: a shield's view sends its player recipients as one list, or
/// one object recipient, and one named source object; its 4 saved handles
/// follow one object. Rows the checker never admits are refused by their
/// own invariant before provenance is read: two object recipients, a
/// player with an object, and an object recipient with a named source.
#[test]
fn replacement_prevention_shield_names_at_most_one_object() {
    let mut g = game(&[
        ("Shieldmate's Blessing", 0, hand(P0)),
        ("Plains", 0, bf()),
        ("Grizzly Bears", 0, bf()),
    ]);
    cast(&mut g, 0, vec![TargetEntity::Player { player: P1 }]);
    let [effect] = g.state.rules.effects.as_slice() else {
        panic!("one shield")
    };
    let (plains, bears) = (object(&g, 1), object(&g, 2));
    let entity = |entity: TargetEntity| serde_json::to_value(entity).unwrap();
    let (plains, bears, player) = (
        entity(TargetEntity::Object { object: plains }),
        entity(TargetEntity::Object { object: bears }),
        entity(TargetEntity::Player { player: P1 }),
    );
    let one_source = serde_json::json!({ "sources": "one", "object": bears["object"] });
    let rows = [
        (vec![plains.clone(), bears.clone()], None),
        (vec![player, plains.clone()], None),
        (vec![plains], Some(one_source)),
    ];
    let snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let mut kind = serde_json::to_value(&effect.kind).unwrap();
    for (to, by) in rows {
        kind["to"] = to.into();
        if let Some(by) = by {
            kind["by"] = by;
        }
        let mut forged = snapshot.clone();
        forged["state"]["effects"][0]["kind"] = kind.clone();
        forged["state_sha256"] = mtg_contracts::digest(&forged["state"]).unwrap().into();
        let error = Game::restore(g.prepared.as_ref().clone(), &forged.to_string())
            .err()
            .expect("forged shield restored");
        assert!(
            error.contains(
                "prevention shield invariant: the view sends to_players, to_object and \
                 by_object, and 4 handles capture one object"
            ),
            "{error}"
        );
    }
}

/// CR 601.2c, 608.2b, 615.7: Argivian Blacksmith's recipient must be an
/// artifact creature. Its shield absorbs two of Lightning Bolt's three damage.
#[test]
fn replacement_prevention_qualified_shield_absorbs_two_damage() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .extend([ARGIVIAN_BLACKSMITH, JUGGERNAUT].map(lowered));
    let mut g = with_catalog(
        catalog,
        &[
            ("Argivian Blacksmith", 0, bf()),
            ("Juggernaut", 1, bf()),
            ("Sol Ring", 1, bf()),
            ("Grizzly Bears", 1, bf()),
            ("Lightning Bolt", 0, hand(P0)),
            ("Mountain", 0, bf()),
        ],
    );
    let blacksmith = object(&g, 0);
    let juggernaut = object(&g, 1);
    let target = TargetEntity::Object { object: juggernaut };
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: blacksmith,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let choose = Driver::request(&mut g, u64::MAX);
    assert!(matches!(choose.reason, Reason::Targets { .. }));
    assert_eq!(choose.objects_offered(), [juggernaut]);
    g.respond(
        choose.player,
        choose.id,
        choose.entity_targets(vec![target]),
    )
    .unwrap();
    resolve(&mut g, None);
    let [effect] = g.state.rules.effects.as_slice() else {
        panic!("expected one damage shield");
    };
    assert!(matches!(
        &effect.kind,
        ResolvedEffectKind::PreventDamage { to: Some(to), remaining: Some(remaining), .. }
            if *to == [target] && *remaining == 2.into()
    ));

    cast(&mut g, 4, vec![target]);
    assert_eq!(damage(&g, 1), 1.into());
    assert!(g.state.rules.effects.is_empty());
}

/// CR 120.1, 400.7, 615.7: a shield installed on a noncreature artifact
/// can prevent damage after that same permanent becomes a creature.
#[test]
fn replacement_prevention_noncreature_shield_survives_restore_and_animation() {
    // Exercise the checked permanent domain with a synthetic printed filter.
    let mut shield = lowered(SHIELDMATES_BLESSING);
    let target = &mut shield.spell.as_mut().unwrap().targets[0];
    target.domain = TargetDomain::BattlefieldPermanent;
    target.filter = Some(PermanentFilter::any().with_types([CardKind::Artifact]));
    shield.source_labels = None;
    shield.capabilities = shield.requirements();
    assert_eq!(definition_tiers(&shield).unwrap(), Tiers::EXECUTES);
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .extend([shield, lowered(SKILLED_ANIMATOR)]);
    let mut g = with_catalog(
        catalog,
        &[
            ("Shieldmate's Blessing", 0, hand(P0)),
            ("Sol Ring", 0, bf()),
            ("Skilled Animator", 0, hand(P0)),
            ("Lightning Bolt", 0, hand(P0)),
            ("Plains", 0, bf()),
            ("Island", 0, bf()),
            ("Forest", 0, bf()),
            ("Forest", 0, bf()),
            ("Mountain", 0, bf()),
        ],
    );
    let ring = object(&g, 1);
    let target = TargetEntity::Object { object: ring };
    assert!(
        !g.characteristics(ring)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    cast(&mut g, 0, vec![target]);
    let mut g = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
    assert_eq!(object(&g, 1), ring);
    assert!(
        !g.characteristics(ring)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    let [effect] = g.state.rules.effects.as_slice() else {
        panic!("expected one restored damage shield");
    };
    assert!(matches!(
        &effect.kind,
        ResolvedEffectKind::PreventDamage { to: Some(to), remaining: Some(remaining), .. }
            if *to == [target] && *remaining == 3.into()
    ));
    Driver::cast(&mut g, CardId(2));
    Driver::pay(&mut g, &[5, 6, 7]);
    resolve(&mut g, Some(ring));
    assert_eq!(object(&g, 1), ring);
    assert!(
        g.characteristics(ring)
            .unwrap()
            .has_type(CardKind::Creature)
    );

    cast(&mut g, 3, vec![target]);
    assert_eq!(damage(&g, 1), Quantity::zero());
    assert!(
        g.state
            .rules
            .effects
            .iter()
            .all(|effect| { !matches!(effect.kind, ResolvedEffectKind::PreventDamage { .. }) })
    );
}

/// CR 616.1e-f: Dictate of the Twin Gods (double) and Urza's Armor
/// (prevent 1) both apply to the Bears' 2 damage to Urza's Armor's
/// controller, who chooses their order: doubling first loses 3, prevention
/// first loses 2. Each applies once (CR 614.5).
#[test]
fn replacement_prevention_affected_player_orders_replacement_and_prevention() {
    for (double_first, lost) in [(true, 3), (false, 2)] {
        let mut g = game(&[
            ("Grizzly Bears", 0, bf()),
            ("Dictate of the Twin Gods", 0, bf()),
            ("Urza's Armor", 1, bf()),
        ]);
        let bears = object(&g, 0);
        let dictate = object(&g, 1);
        let armor = object(&g, 2);
        g.actual_journal = Some(Box::default());
        let choices = combat(&mut g, &[0], &[], |g, d| {
            assert_eq!(d.player, P1);
            assert_eq!(d.candidates.len(), 2);
            let seen = crate::checked_decision_labels(g, d);
            let labels = seen.decision_context.unwrap().candidates;
            for (candidate, label) in d.candidates.iter().zip(labels) {
                let Candidate::Replacement {
                    choice:
                        ReplacementOption::Damage {
                            effect: EffectKey::StaticAbility { source, .. },
                            ..
                        },
                } = candidate
                else {
                    panic!("{candidate:?}");
                };
                let text = if *source == dictate {
                    "If a source would deal damage to a permanent or player, it deals double that damage to that permanent or player instead."
                } else {
                    assert_eq!(*source, armor);
                    "If a source would deal damage to you, prevent 1 of that damage."
                };
                assert_eq!(label.text, text);
                assert_eq!(
                    label.source.unwrap().object,
                    Some(g.handle_for(P1, *source).unwrap())
                );
            }
            let dictate = object(g, 1);
            d.candidates
                .iter()
                .position(|c| {
                    matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage {
                        effect: EffectKey::StaticAbility { source, .. }, ..
                    } } if (*source == dictate) == double_first)
                })
                .unwrap()
        });
        assert_eq!(choices, 1);
        assert_eq!(life(&g, P1), (40 - lost).into());
        let journal = g.actual_journal.take().unwrap();
        let hits: Vec<_> = journal
            .actuals
            .iter()
            .filter_map(|member| member.facet(FacetKind::Damage))
            .collect();
        let [
            Facet::Damage {
                kind,
                hit,
                assigned,
                replacements,
                ..
            },
        ] = hits.as_slice()
        else {
            panic!("expected one positive damage member");
        };
        assert_eq!(*kind, DamageKind::Combat);
        assert_eq!(hit.source.object, bears);
        assert_eq!(hit.amount, lost.into());
        assert_eq!(*assigned, 2.into());
        let sources: Vec<_> = replacements
            .iter()
            .map(|effect| match effect {
                EffectKey::StaticAbility { source, .. } => *source,
                _ => panic!("expected a static effect"),
            })
            .collect();
        assert_eq!(
            sources,
            if double_first {
                [dictate, armor]
            } else {
                [armor, dictate]
            }
        );
    }
}

/// CR 614.1a, 120.8: a doubled first damage event; Fog Bank's prevention
/// removes the event, so the doubling has nothing left to modify.
#[test]
fn replacement_prevention_doubling_has_no_event_after_full_prevention() {
    let mut g = game(&[
        ("Grizzly Bears", 0, bf()),
        ("Dictate of the Twin Gods", 0, bf()),
        ("Fog Bank", 1, bf()),
    ]);
    let choices = combat(&mut g, &[0], &[(2, 0)], |g, d| {
        // Prevent first: doubling then has no event (CR 120.8).
        let bank = object(g, 2);
        d.candidates
            .iter()
            .position(|c| {
                matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage {
                    effect: EffectKey::StaticAbility { source, .. }, ..
                } } if *source == bank)
            })
            .unwrap()
    });
    assert_eq!(choices, 1);
    assert_eq!(damage(&g, 2), Quantity::zero());
    assert_eq!(zone(&g, 2), Zone::Battlefield);
}

/// CR 609.7a: "by non-Elf creatures" reads each source when the damage
/// would be dealt, so the attacking Bears cast before it resolved are
/// covered.
#[test]
fn replacement_prevention_resolved_source_filter_reads_damage_time_facts() {
    let mut g = game(&[
        ("Galadhrim Ambush", 1, hand(P1)),
        ("Forest", 1, bf()),
        ("Forest", 1, bf()),
        ("Forest", 1, bf()),
        ("Forest", 1, bf()),
        ("Grizzly Bears", 0, bf()),
    ]);
    let definition = g
        .prepared
        .catalog
        .definition_by_oracle_id(&lowered(GALADHRIM_AMBUSH).oracle_id)
        .unwrap()
        .clone();
    assert!(
        definition
            .capabilities
            .contains(&Capability::DamagePreventionV1)
    );
    // Seat 1 casts the Ambush in seat 0's declare-blockers step.
    for _ in 0..60 {
        let r = Driver::request(&mut g, u64::MAX);
        let answer = match &r.reason {
            Reason::Attackers => r.attack(vec![(object(&g, 5), P1)]),
            Reason::Blockers => r.block(vec![]),
            Reason::Priority
                if r.player == P1 && g.state.rules.turn.step == TurnStep::DeclareBlockers =>
            {
                break;
            }
            Reason::Priority => mtg_witness::temporary::pass(&r),
            other => panic!("ambush {other:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    Driver::cast(&mut g, CardId(0));
    mtg_witness::equipped::pay_to_priority(&mut g, u64::MAX, vec![]);
    combat(&mut g, &[], &[], no_choice);
    assert_eq!(life(&g, P1), 40.into());
    assert_eq!(g.state.rules.effects.len(), 1);
}

/// CR 616.1f, 615.7: after each application only the effects that still
/// apply are offered again. Seat 1's shield prevents one Bears' 2 damage;
/// Urza's Armor and the rest of the shield then compete for the other's,
/// and the choice is taken with the applied shield prefix pending.
#[test]
fn replacement_prevention_reoffers_applicable_effects_after_each_choice() {
    let mut g = game(&[
        ("Shieldmate's Blessing", 0, hand(P0)),
        ("Plains", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Urza's Armor", 1, bf()),
    ]);
    cast(&mut g, 0, vec![TargetEntity::Player { player: P1 }]);
    let armor = object(&g, 4);
    let mut seen = vec![];
    let choices = combat(&mut g, &[2, 3], &[], |g, d| {
        seen.push(d.candidates.len());
        let tx = g.pending_damage().unwrap();
        assert_eq!(life(g, P1), 40.into());
        assert!(g.trace.batches().all(|batch| batch.occurrences.iter().all(
            |occurrence| !matches!(&occurrence.proposed, ProposedEvent::Damage { group } if group.id == tx.id)
        )));
        let from = |c: &Candidate<Rules>, card: u32, armor_effect: bool| {
            matches!(c, Candidate::Replacement { choice: ReplacementOption::Damage { effect, damage } }
                if tx.entries[damage.0 as usize].source.object.card == CardId(card)
                    && matches!(effect, EffectKey::StaticAbility { source, .. } if *source == armor) == armor_effect)
        };
        if tx.applications.is_empty() {
            d.candidates.iter().position(|c| from(c, 2, false)).unwrap()
        } else {
            d.candidates.iter().position(|c| from(c, 3, true)).unwrap()
        }
    });
    assert_eq!((choices, seen), (2, vec![4, 2]));
    assert_eq!(life(&g, P1), 40.into());
    let damage = g
        .trace
        .batches()
        .flat_map(|batch| &batch.occurrences)
        .filter_map(|occurrence| match &occurrence.proposed {
            ProposedEvent::Damage { group } => Some((group, &occurrence.actual)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(group, actual)] = damage.as_slice() else {
        panic!("expected one committed damage group");
    };
    assert_eq!(group.entries.len(), 2);
    assert_eq!(group.applications.len(), 3);
    assert!(actual.damage.as_ref().unwrap().hits.is_empty());
    assert!(
        g.state.rules.effects.is_empty(),
        "2 + 1 used the whole shield"
    );
}

/// CR 615.12, 702.16e: protection is a prevention effect, so it prevents
/// nothing while Frenzied Baloth says combat damage can't be prevented;
/// without Baloth the green Bears' damage to the Zombie is prevented.
#[test]
fn replacement_prevention_unpreventable_damage_ignores_protection() {
    for baloth in [false, true] {
        let mut cards = vec![("Grizzly Bears", 0, bf()), ("Vodalian Zombie", 1, bf())];
        if baloth {
            cards.push(("Frenzied Baloth", 0, bf()));
        }
        let mut g = game(&cards);
        combat(&mut g, &[0], &[(1, 0)], no_choice);
        if baloth {
            assert_eq!(zone(&g, 1), Zone::Graveyard { owner: P1 });
        } else {
            assert_eq!(damage(&g, 1), Quantity::zero());
        }
        // The Zombie's own lethal damage to the Bears is never prevented.
        assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
    }
}

/// CR 712.8d, 800.4a: Black Panther (King T'Challa's back face, cast
/// with flash) prevents the damage dealt to it as it blocks; its owner then
/// concedes while another recipient's choice in the same simultaneous
/// damage is pending. The applied prefix still names the ability of the
/// face its holder had up when it applied (CR 712.18), and recovers.
#[test]
fn replacement_prevention_departed_holder_prefix_survives_concession() {
    let mut g = seated(&[
        ("King T'Challa", 1, hand(P1)),
        ("Yargle and Multani", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Shieldmate's Blessing", 0, hand(P0)),
        ("Plains", 0, bf()),
        ("Plains", 1, bf()),
        ("Island", 1, bf()),
        ("Forest", 1, bf()),
        ("Forest", 1, bf()),
        ("Forest", 1, bf()),
        ("Forest", 1, bf()),
        ("Urza's Armor", 2, bf()),
    ]);
    cast(&mut g, 3, vec![TargetEntity::Player { player: P2 }]);
    let (mut flashed, mut conceded, mut after) = (false, false, 0);
    for _ in 0..120 {
        let r = Driver::request(&mut g, u64::MAX);
        let answer = match &r.reason {
            Reason::Priority if r.player == P1 && !flashed => {
                flashed = true;
                let card = object(&g, 0);
                let answer = r
                    .pick_one(&Candidate::Action {
                        action: Action::CastBackFace { card },
                    })
                    .unwrap();
                g.respond(r.player, r.id, answer).unwrap();
                Driver::pay(&mut g, &[5, 6, 7, 8, 9, 10]);
                continue;
            }
            Reason::Attackers => r.attack(vec![(object(&g, 1), P1), (object(&g, 2), P2)]),
            Reason::Blockers if r.player == P1 => r.block(vec![(object(&g, 0), object(&g, 1))]),
            Reason::Blockers => r.block(vec![]),
            Reason::Replacement { .. } if !conceded => {
                assert_eq!(r.player, P2);
                let panther = object(&g, 0);
                let tx = g.pending_damage().unwrap();
                assert!(tx.applications.iter().any(|a| matches!(a.effect,
                    EffectKey::StaticAbility { source, .. } if source == panther)));
                g.concede(P1).unwrap();
                conceded = true;
                continue;
            }
            Reason::Replacement { .. } => {
                // The departed holder's applied prefix is still pending.
                assert!(!g.pending_damage().unwrap().applications.is_empty());
                checked(&g);
                after += 1;
                r.select(r.candidates[0].clone())
            }
            Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => break,
            Reason::Priority => mtg_witness::temporary::pass(&r),
            other => panic!("concession {other:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    assert!(flashed && conceded && after == 1 && !g.is_live(P1));
    // CR 800.4a: the conceding player's Black Panther has left the game.
    assert!(
        g.state
            .rules
            .objects
            .get(&CardId(0))
            .is_none_or(|o| o.zone == Zone::Exile)
    );
    assert_eq!(life(&g, P2), 40.into());
    checked(&g);
}

fn loyalty(g: &Game, id: u32) -> Quantity {
    g.current(object(g, id)).unwrap().loyalty_counters.clone()
}

/// CR 115.4, 615.7: "any target" admits a planeswalker, and the shield the
/// spell creates is on that planeswalker. Two Bears attack Jace Beleren
/// (loyalty 3) for 4; Jace's controller orders the two applicable events,
/// the shield prevents 3 of them and is used up, and Jace loses 1 loyalty
/// (CR 120.3c). The live shield survives restore twice: in `cast`, whose
/// `checked` runs once the spell resolves, and at the damage-order choice,
/// where `checked` runs with both events waiting on the shield.
#[test]
fn replacement_prevention_shield_on_a_planeswalker_is_created_and_used_up() {
    let mut g = game(&[
        ("Shieldmate's Blessing", 0, hand(P0)),
        ("Plains", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Jace Beleren", 1, bf()),
    ]);
    let jace = object(&g, 4);
    cast(&mut g, 0, vec![TargetEntity::Object { object: jace }]);
    let [effect] = g.state.rules.effects.as_slice() else {
        panic!("the shield on Jace is created")
    };
    assert!(matches!(&effect.kind,
        ResolvedEffectKind::PreventDamage { to: Some(to), remaining: Some(r), .. }
            if *to == [TargetEntity::Object { object: jace }] && *r == 3.into()));
    let mut choices = 0;
    for _ in 0..80 {
        let r = Driver::request(&mut g, u64::MAX);
        let answer = match &r.reason {
            Reason::Attackers => {
                let Shape::Pick { slots, .. } = &r.shape else {
                    panic!("expected pick")
                };
                let target = r.index(&Candidate::Object { object: jace }).unwrap();
                let attackers = [2, 3].map(|id| {
                    r.index(&Candidate::Object {
                        object: object(&g, id),
                    })
                    .unwrap()
                });
                Answer::Pick {
                    picks: slots
                        .iter()
                        .map(|s| match s.subject {
                            Some(subject) if attackers.contains(&subject) => vec![target],
                            _ => vec![],
                        })
                        .collect(),
                }
            }
            Reason::Blockers => r.block(vec![]),
            Reason::Replacement { .. } => {
                assert_eq!(r.player, P1);
                assert_eq!(r.candidates.len(), 2);
                checked(&g);
                choices += 1;
                r.select(r.candidates[0].clone())
            }
            Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => break,
            Reason::Priority => mtg_witness::temporary::pass(&r),
            other => panic!("combat {other:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    assert_eq!(g.state.rules.turn.step, TurnStep::PostcombatMain);
    assert_eq!(choices, 1);
    assert_eq!(loyalty(&g, 4), 2.into());
    assert_eq!(life(&g, P1), 40.into());
    assert!(
        g.state.rules.effects.is_empty(),
        "the used-up shield is gone"
    );
    checked(&g);
}

/// CR 615.7: the creature recipient is unchanged. The shield on seat 1's
/// blocking Bears prevents the attacker's 2 damage and keeps 1.
#[test]
fn replacement_prevention_shield_on_a_creature_prevents_combat_damage() {
    let mut g = game(&[
        ("Shieldmate's Blessing", 0, hand(P0)),
        ("Plains", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Grizzly Bears", 1, bf()),
    ]);
    let blocker = object(&g, 3);
    cast(&mut g, 0, vec![TargetEntity::Object { object: blocker }]);
    combat(&mut g, &[2], &[(3, 2)], no_choice);
    assert_eq!(damage(&g, 3), Quantity::zero());
    assert_eq!(zone(&g, 2), Zone::Graveyard { owner: P0 });
    let [effect] = g.state.rules.effects.as_slice() else {
        panic!("shield remains")
    };
    assert!(matches!(&effect.kind,
        ResolvedEffectKind::PreventDamage { remaining: Some(r), .. } if *r == 1.into()));
}

/// Restores `g` with its one pending fixed-colour protection row moved under
/// the protection-from-everything key and edited by `forge`, and returns the
/// refusal.
fn forged_everything_row(g: &Game, forge: impl Fn(&mut serde_json::Value)) -> String {
    let mut snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let group = &mut snapshot["state"]["frame"]["batch"]["occurrences"][0]["group"];
    let rows = group["applications"].as_array_mut().unwrap();
    let mut colour = rows
        .iter_mut()
        .filter(|row| row["effect"]["effect"] == "intrinsic_protection_from_color");
    let row = colour.next().expect("a fixed-colour row");
    assert!(colour.next().is_none());
    let source = row["effect"]["source"].clone();
    row["effect"] =
        serde_json::json!({"effect": "intrinsic_protection_from_everything", "source": source});
    forge(row);
    snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
    match Game::restore(g.prepared.as_ref().clone(), &snapshot.to_string()) {
        Ok(_) => panic!("forged everything row restored"),
        Err(refusal) => refusal,
    }
}

/// CR 615, 702.16e, 702.16j, 800.4a: reader test. No admitted definition
/// has protection from everything (the executes tier admits it on no card
/// kind and the testkit validates every catalog), so no game holds the
/// everything row. Seat 1's Vodalian Zombie blocks a green Bears and its
/// protection from green prevents the damage while seat 2 still orders
/// Shieldmate's Blessing and Urza's Armor in the same simultaneous damage;
/// seat 1 then concedes. That kept colour row, moved under the everything
/// key, is refused on restore: with no kept protector facts, with the colour
/// row's facts as they are, and with the kept keywords naming protection
/// from everything that the protector's definition does not print.
#[test]
fn replacement_prevention_everything_row_reads_its_kept_protector() {
    let mut g = seated(&[
        ("Vodalian Zombie", 1, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Shieldmate's Blessing", 0, hand(P0)),
        ("Plains", 0, bf()),
        ("Urza's Armor", 2, bf()),
    ]);
    cast(&mut g, 3, vec![TargetEntity::Player { player: P2 }]);
    let zombie = object(&g, 0);
    let (mut conceded, mut after) = (false, 0);
    for _ in 0..120 {
        let r = Driver::request(&mut g, u64::MAX);
        let answer = match &r.reason {
            Reason::Attackers => r.attack(vec![(object(&g, 1), P1), (object(&g, 2), P2)]),
            Reason::Blockers if r.player == P1 => r.block(vec![(zombie, object(&g, 1))]),
            Reason::Blockers => r.block(vec![]),
            Reason::Replacement { .. } if !conceded => {
                assert_eq!(r.player, P2);
                let tx = g.pending_damage().unwrap();
                assert!(tx.applications.iter().any(|a| matches!(a.effect,
                    EffectKey::IntrinsicProtectionFromColor { source, .. } if source == zombie)));
                checked(&g);
                g.concede(P1).unwrap();
                conceded = true;
                continue;
            }
            Reason::Replacement { .. } => {
                assert!(g.state.rules.objects.get(&zombie.card).is_none());
                checked(&g);
                let missing = forged_everything_row(&g, |row| {
                    row.as_object_mut()
                        .unwrap()
                        .remove("qualification")
                        .unwrap();
                });
                assert!(
                    missing.contains("missing consumed protection-from-everything facts"),
                    "{missing}"
                );
                let reused = forged_everything_row(&g, |_| {});
                assert!(
                    reused.contains("invalid intrinsic prevention prefix"),
                    "{reused}"
                );
                let unprinted = forged_everything_row(&g, |row| {
                    row["qualification"]["effect_source"]["keywords"]
                        .as_array_mut()
                        .unwrap()
                        .push("protection_from_everything".into());
                });
                assert!(
                    unprinted.contains("invalid intrinsic prevention prefix"),
                    "{unprinted}"
                );
                after += 1;
                r.select(r.candidates[0].clone())
            }
            Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => break,
            Reason::Priority => mtg_witness::temporary::pass(&r),
            other => panic!("everything row {other:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    assert!(conceded && after == 1 && !g.is_live(P1));
    // The Zombie's own damage to the blocked Bears is never prevented.
    assert_eq!(zone(&g, 1), Zone::Graveyard { owner: P0 });
    assert_eq!(life(&g, P2), 40.into());
    for seat in [P0, P2, PlayerId(3)] {
        assert!(g.is_live(seat));
    }
    checked(&g);
}

/// Decodes `g`'s snapshot, edited by `forge`, under `prepared` through
/// `Game::read_snapshot`: strict decode, identity and hash, then
/// `validate_state` (whose pending-batch check reads every damage row), but
/// no replay of accepted inputs.
fn read_forged(
    g: &Game,
    prepared: &Prepared,
    forge: impl FnOnce(&mut serde_json::Value),
) -> Result<Game, String> {
    let mut snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    forge(&mut snapshot);
    snapshot["catalog_digest"] = prepared.catalog_digest().into();
    snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
    Game::read_snapshot(prepared.clone(), &snapshot.to_string()).map(|(game, _)| game)
}

/// CR 120.1, 120.3c, 615, 702.16e: constructed-state reader test, not a
/// card witness. No admitted card at the R7 cut gives a noncreature
/// permanent protection from a colour, so Crimson Acolyte's resolved
/// "target creature gains protection from red" is moved by hand from the
/// Acolyte onto seat 1's Jace Beleren. Keeper of Kookus (red) attacks Jace
/// and Grizzly Bears attacks seat 2, whose Urza's Armor and Shieldmate's
/// Blessing make seat 2 order its damage, so the batch waits with Jace's
/// protection row already applied. Entry points: `Game::validate_state` on
/// the live game (the pending-batch check) and `Game::read_snapshot` of its
/// snapshot (decode, hash, `validate_state`), with Jace present and, on the
/// second pass, after seat 1 concedes and Jace has left; then the batch
/// settles through `PendingBatch::authorize`. Jace keeps all 3 loyalty.
/// `Game::restore`, which replays the accepted inputs, refuses the snapshot:
/// the replay never moves the grant. Journal recovery is not run for the same
/// reason.
#[test]
fn replacement_prevention_protection_on_a_planeswalker_reads_its_kept_facts() {
    for concede in [false, true] {
        let mut g = seated(&[
            ("Crimson Acolyte", 0, bf()),
            ("Keeper of Kookus", 0, bf()),
            ("Grizzly Bears", 0, bf()),
            ("Shieldmate's Blessing", 0, hand(P0)),
            ("Plains", 0, bf()),
            ("Plains", 0, bf()),
            ("Jace Beleren", 1, bf()),
            ("Urza's Armor", 2, bf()),
        ]);
        let [acolyte, keeper, bears, jace] = [0, 1, 2, 6].map(|id| object(&g, id));
        cast(&mut g, 3, vec![TargetEntity::Player { player: P2 }]);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: acolyte,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        let r = Driver::request(&mut g, u64::MAX);
        g.respond(r.player, r.id, r.targets(vec![acolyte])).unwrap();
        mtg_witness::equipped::pay_and_resolve(&mut g, u64::MAX, vec![]);
        let handles: Vec<_> = (0..4)
            .map(|viewer| g.stored_handle_for(PlayerId(viewer), jace).unwrap())
            .collect();
        let grant = g
            .state
            .rules
            .effects
            .iter_mut()
            .find(|e| matches!(e.kind, ResolvedEffectKind::Continuous { .. }))
            .expect("the Acolyte's grant resolved");
        let ResolvedEffectKind::Continuous {
            targets, changes, ..
        } = &mut grant.kind
        else {
            unreachable!()
        };
        assert!(
            changes
                .iter()
                .any(|c| matches!(c, ResolvedChange::AddKeywords { keywords }
            if keywords.contains(&KeywordAbility::ProtectionFromRed)))
        );
        assert_eq!(*targets, vec![acolyte]);
        *targets = vec![jace];
        grant.target_handles = handles;
        g.validate_state().unwrap();
        let row = EffectKey::IntrinsicProtectionFromColor {
            source: jace,
            color: Color::R,
        };
        let mut choices = 0;
        for _ in 0..120 {
            let r = Driver::request(&mut g, u64::MAX);
            let answer = match &r.reason {
                Reason::Attackers => {
                    let Shape::Pick { slots, .. } = &r.shape else {
                        panic!("expected pick")
                    };
                    let index = |c| r.index(&c).unwrap();
                    let [k, b] = [keeper, bears].map(|object| index(Candidate::Object { object }));
                    let [at_jace, at_p2] = [
                        index(Candidate::Object { object: jace }),
                        index(Candidate::Player { player: P2 }),
                    ];
                    Answer::Pick {
                        picks: slots
                            .iter()
                            .map(|s| match s.subject {
                                Some(x) if x == k => vec![at_jace],
                                Some(x) if x == b => vec![at_p2],
                                _ => vec![],
                            })
                            .collect(),
                    }
                }
                Reason::Blockers => r.block(vec![]),
                Reason::Replacement { .. } => {
                    assert_eq!(r.player, P2);
                    let tx = g.pending_damage().unwrap();
                    assert!(tx.applications.iter().any(|a| a.effect == row));
                    g.validate_state().unwrap();
                    read_forged(&g, &g.prepared, |_| {}).unwrap();
                    // The replay of the accepted inputs never moves the grant.
                    assert!(
                        Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).is_err()
                    );
                    assert_eq!(
                        g.state.rules.objects.get(&jace.card).is_none(),
                        concede && choices == 1
                    );
                    if concede && choices == 0 {
                        g.concede(P1).unwrap();
                        choices += 1;
                        continue;
                    }
                    choices += 1;
                    r.select(r.candidates[0].clone())
                }
                Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => break,
                Reason::Priority => mtg_witness::temporary::pass(&r),
                other => panic!("planeswalker protection {other:?}"),
            };
            g.respond(r.player, r.id, answer).unwrap();
        }
        assert_eq!(g.state.rules.turn.step, TurnStep::PostcombatMain);
        assert_eq!(choices, if concede { 2 } else { 1 });
        if !concede {
            assert_eq!(loyalty(&g, 6), 3.into());
        }
        g.validate_state().unwrap();
    }
}

/// CR 615, 702.16e, 702.16j, 800.4a: the accepting side of the
/// protection-from-everything row, a constructed-state reader test. No
/// admitted definition prints protection from everything, so the colour row
/// of `replacement_prevention_everything_row_reads_its_kept_protector` is
/// moved under the everything key with that keyword added to its kept
/// facts, and decoded (`Game::read_snapshot`) under a catalog whose Vodalian
/// Zombie prints it (`unadmitted_definition`, never admitted). It is
/// accepted with the Zombie present and again after seat 1 concedes and the
/// Zombie has left. The arm has no creature test of its own; it shares
/// `kept_protector` with the colour row. The first admitted card with
/// protection from everything still owes its card witness.
#[test]
fn replacement_prevention_everything_row_accepts_its_kept_protector() {
    let mut g = seated(&[
        ("Vodalian Zombie", 1, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Grizzly Bears", 0, bf()),
        ("Shieldmate's Blessing", 0, hand(P0)),
        ("Plains", 0, bf()),
        ("Urza's Armor", 2, bf()),
    ]);
    cast(&mut g, 3, vec![TargetEntity::Player { player: P2 }]);
    let zombie = object(&g, 0);
    let oracle_id = lowered(VODALIAN_ZOMBIE).oracle_id;
    let printed = unadmitted_definition(&g.prepared, &oracle_id, |d| {
        d.keywords.push(KeywordAbility::ProtectionFromEverything);
    });
    let everything = |snapshot: &mut serde_json::Value| {
        let group = &mut snapshot["state"]["frame"]["batch"]["occurrences"][0]["group"];
        // The Zombie's kept facts as a damage source print it too.
        for entry in group["entries"].as_array_mut().unwrap() {
            if entry["source"]["object"]["card"] == zombie.card.0 {
                entry["source"]["keywords"]
                    .as_array_mut()
                    .unwrap()
                    .push("protection_from_everything".into());
            }
        }
        let rows = group["applications"].as_array_mut().unwrap();
        let row = rows
            .iter_mut()
            .find(|row| row["effect"]["effect"] == "intrinsic_protection_from_color")
            .expect("a fixed-colour row");
        let source = row["effect"]["source"].clone();
        let colour = std::mem::replace(
            &mut row["effect"],
            serde_json::json!({"effect": "intrinsic_protection_from_everything", "source": source}),
        );
        let key = row["effect"].clone();
        let damage = row["damage"].clone();
        row["qualification"]["effect_source"]["keywords"]
            .as_array_mut()
            .unwrap()
            .push("protection_from_everything".into());
        for entry in group["entries"].as_array_mut().unwrap() {
            if entry["id"] == damage {
                for applied in entry["applied"].as_array_mut().unwrap() {
                    if *applied == colour {
                        *applied = key.clone();
                    }
                }
            }
        }
    };
    let (mut conceded, mut accepted) = (false, 0);
    for _ in 0..120 {
        let r = Driver::request(&mut g, u64::MAX);
        let answer =
            match &r.reason {
                Reason::Attackers => r.attack(vec![(object(&g, 1), P1), (object(&g, 2), P2)]),
                Reason::Blockers if r.player == P1 => r.block(vec![(zombie, object(&g, 1))]),
                Reason::Blockers => r.block(vec![]),
                Reason::Replacement { .. } => {
                    assert_eq!(r.player, P2);
                    assert_eq!(g.state.rules.objects.get(&zombie.card).is_some(), !conceded);
                    let read = read_forged(&g, &printed, everything).unwrap();
                    let tx = read.pending_damage().unwrap();
                    assert!(tx.applications.iter().any(|a| a.effect
                        == EffectKey::IntrinsicProtectionFromEverything { source: zombie }));
                    accepted += 1;
                    if !conceded {
                        g.concede(P1).unwrap();
                        conceded = true;
                        continue;
                    }
                    r.select(r.candidates[0].clone())
                }
                Reason::Priority if g.state.rules.turn.step == TurnStep::PostcombatMain => break,
                Reason::Priority => mtg_witness::temporary::pass(&r),
                other => panic!("everything row {other:?}"),
            };
        g.respond(r.player, r.id, answer).unwrap();
    }
    assert!(conceded && accepted == 2 && !g.is_live(P1));
    checked(&g);
}
