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
const KEEPER_OF_KOOKUS: &str = record!("97417270-e525-4261-b7d9-0dde3360e666");
const CRIMSON_ACOLYTE: &str = record!("969626f0-19d9-47ae-8766-4d59269e389c");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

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
