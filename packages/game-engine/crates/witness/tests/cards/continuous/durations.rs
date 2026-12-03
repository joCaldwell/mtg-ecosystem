//! "For as long as" durations (CAP-7 PR 3): an effect bounded by a
//! condition on its source ends after the event batch that makes the
//! condition false and never starts again. One created while its condition
//! is false waits, applying nothing, until the end of its resolution.
//! CR 109.5, 400.7, 608.2b, 611.2b, 613.7, 702.26d.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Amount, Change, Context, Node, PlayerExpr, SetExpr, Until, Verb};

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const MASTER_THIEF: &str = fixture!("a32b8502-7427-48a5-a880-14516ff2fe77");
const SILUMGAR: &str = fixture!("44581d4f-746b-43b8-a34d-16dc383ab70e");
const THRULL_CHAMPION: &str = fixture!("728f0a3f-722d-4936-ade8-31883499f56d");
const ACT_OF_AGGRESSION: &str = fixture!("9d7624ea-ffff-470b-928b-bbac66ddbd1c");
const TURN_TO_FROG: &str = fixture!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");

fn controller(g: &Game, object: ObjectId) -> PlayerId {
    g.current(object).unwrap().controller
}

/// Validation, journal recovery and an exact snapshot round trip.
fn restored(g: &Game) {
    checked(g);
    let snapshot = g.snapshot().unwrap();
    let restored = restore_snapshot(g, &snapshot);
    assert_eq!(restored.snapshot().unwrap(), snapshot);
}

fn as_long_as(g: &Game) -> Vec<&ResolvedEffect> {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.duration.until, Until::AsLongAs { .. }))
        .collect()
}

/// Pass priority to seat 1's precombat main phase.
fn to_next_main(g: &mut Game) {
    next_turn(g);
    while g.state.rules.turn.step != TurnStep::PrecombatMain {
        Driver::pass(g);
        Driver::request(g, u64::MAX);
    }
}

/// `stealer` (card 0) enters for seat 0 and takes `stolen` (card 1, owned
/// by seat 2). On seat 1's turn, Act of Treason (card 2) takes the stealer:
/// the duration ends inside Act's resolution and the stolen permanent
/// returns to its owner, not to Act's caster. When the stealer comes back
/// at cleanup the effect stays ended.
fn lose_then_regain(raw: &str, stealer: &str, stolen: &str, lands: &[&str]) {
    let mut cards = vec![
        (stealer, 0, true),
        (stolen, 2, false),
        ("Act of Treason", 1, true),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
        ("Mountain", 1, false),
    ];
    cards.extend(lands.iter().map(|&land| (land, 0, false)));
    let mut g = with(board(&[raw, ACT_OF_TREASON]), &cards);
    let paid: Vec<u32> = (6..6 + lands.len() as u32).collect();
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &paid);
    let target_object = object(&g, 1);
    settle(&mut g, &[target(target_object)]);
    let (source, taken) = (object(&g, 0), object(&g, 1));
    assert_eq!(controller(&g, taken), PlayerId(0));
    assert_eq!(as_long_as(&g).len(), 1);
    let visible = g.visible_effects(PlayerId(3)).unwrap();
    assert!(visible.iter().any(|e| matches!(
        e,
        VisibleEffect::Continuous {
            duration: VisibleDuration::AsLongAs { pending: false, .. },
            ..
        }
    )));
    restored(&g);
    let ended = as_long_as(&g)[0].clone();

    to_next_main(&mut g);
    cast_on(&mut g, 2, &[target(source)], &[3, 4, 5]);
    assert_eq!(controller(&g, source), PlayerId(1));
    assert_eq!(controller(&g, taken), PlayerId(2));
    assert_eq!(g.current(source).unwrap().zone, Zone::Battlefield);
    assert!(as_long_as(&g).is_empty());
    assert!(
        g.state
            .rules
            .effects
            .iter()
            .all(|e| e.duration.until == Until::EndOfTurn)
    );
    restored(&g);

    // A started effect whose bound is false is refused, even when its
    // change agrees with the current controller.
    let mut stale = ended.clone();
    let ResolvedEffectKind::Continuous { changes, .. } = &mut stale.kind else {
        panic!("control effect");
    };
    *changes = vec![ResolvedChange::Controller {
        player: PlayerId(2),
    }];
    let mut forged = g.fork();
    forged.state.rules.effects.insert(0, stale);
    assert_eq!(
        forged.validate_state().unwrap_err().to_string(),
        "ended duration invariant"
    );
    // A pending effect outside the resolution that created it is refused.
    let mut forged = g.fork();
    forged.state.rules.pending_effects.push(ended);
    assert_eq!(
        forged.validate_state().unwrap_err().to_string(),
        "pending duration invariant"
    );

    next_turn(&mut g);
    assert_eq!(controller(&g, source), PlayerId(0));
    assert_eq!(controller(&g, taken), PlayerId(2));
    assert!(g.state.rules.effects.is_empty());
    restored(&g);
}

// CR 611.2b: "for as long as you control this creature" ends when its
// controller changes, though Master Thief never leaves the battlefield.
#[test]
fn master_thief_returns_the_artifact_when_its_controller_loses_it() {
    lose_then_regain(
        MASTER_THIEF,
        "Master Thief",
        "Sol Ring",
        &["Island", "Island", "Island", "Island"],
    );
}

// CR 611.2b: getting Dragonlord Silumgar back does not restart the ended
// effect, so the creature stays with its owner.
#[test]
fn silumgar_regained_does_not_take_the_creature_back() {
    lose_then_regain(
        SILUMGAR,
        "Dragonlord Silumgar",
        "Grizzly Bears",
        &["Island", "Island", "Island", "Island", "Swamp", "Swamp"],
    );
}

// CR 702.26d, 611.2b: a phased-out Master Thief is treated as though it
// doesn't exist, so the duration ends; phasing in does not restart it.
#[test]
fn master_thief_phasing_out_ends_the_duration() {
    let mut g = with(
        board(&[MASTER_THIEF]),
        &[
            ("Master Thief", 0, true),
            ("Sol Ring", 2, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
        ],
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    let ring = object(&g, 1);
    settle(&mut g, &[target(ring)]);
    assert_eq!(controller(&g, ring), PlayerId(0));
    let thief = object(&g, 0);
    g.phase_out_permanents(phasing::PhaseSelection::Target(thief))
        .unwrap();
    assert_eq!(controller(&g, ring), PlayerId(2));
    assert!(g.state.rules.effects.is_empty());
    g.validate_state().unwrap();
    for _ in 0..4 {
        next_turn(&mut g);
    }
    assert!(g.current(thief).unwrap().phased_out.is_none());
    assert_eq!(controller(&g, ring), PlayerId(2));
    g.validate_state().unwrap();
}

// CR 611.2b: Act of Aggression takes Master Thief in response to its enter
// trigger. The effect is created while its controller doesn't control the
// Thief, never starts, and is gone after the resolution, so the artifact
// never changes controller, even when the Thief comes back.
#[test]
fn master_thief_stolen_in_response_never_takes_the_artifact() {
    let mut g = with(
        board(&[MASTER_THIEF, ACT_OF_AGGRESSION]),
        &[
            ("Master Thief", 0, true),
            ("Sol Ring", 2, false),
            ("Act of Aggression", 1, true),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
        ],
    );
    let ring = object(&g, 1);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4, 5, 6]);
    respond_to_trigger(&mut g, &[target(ring)]);
    let thief = object(&g, 0);
    cast_aggression(&mut g, 2, thief, &[7, 8, 9, 10, 11]);
    settle(&mut g, &[]);
    assert_eq!(controller(&g, thief), PlayerId(1));
    assert_eq!(controller(&g, ring), PlayerId(2));
    assert!(as_long_as(&g).is_empty());
    assert!(g.state.rules.pending_effects.is_empty());
    restored(&g);
    next_turn(&mut g);
    assert_eq!(controller(&g, thief), PlayerId(0));
    assert_eq!(controller(&g, ring), PlayerId(2));
    restored(&g);
}

/// Cast Act of Aggression (`card`) on `object`, paying {R} for each
/// Phyrexian symbol with `lands`.
fn cast_aggression(g: &mut Game, card: u32, object: ObjectId, lands: &[u32]) {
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
            Reason::Targets { .. } => d.entity_targets(vec![target(object)]),
            _ => break,
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    Driver::pay(g, lands);
}

/// Pass priority until seat 1 may respond to an ability of card 0 on the
/// stack, answering its targets with `targets`.
fn respond_to_trigger(g: &mut Game, targets: &[TargetEntity]) {
    for _ in 0..20 {
        let r = Driver::request(g, u64::MAX);
        let source = object(g, 0);
        let waiting =
            g.current(source).unwrap().zone == Zone::Battlefield && !g.state.rules.stack.is_empty();
        let answer = match r.reason {
            Reason::Targets { .. } => r.entity_targets(targets.to_vec()),
            Reason::Priority if r.player == PlayerId(1) && waiting => return,
            Reason::Priority => mtg_witness::temporary::pass(&r),
            ref x => panic!("trigger {x:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("no response window");
}

// CR 608.2b, 611.2b: Thrull Champion's duration reads only whether its
// controller controls the Champion. The stolen Thrull becoming a Frog does
// not end it; losing the Champion does.
#[test]
fn thrull_champion_keeps_a_thrull_that_stops_being_one() {
    let mut g = with(
        board(&[THRULL_CHAMPION, TURN_TO_FROG, ACT_OF_TREASON]),
        &[
            ("Thrull Champion", 0, false),
            ("Thrull Champion", 2, false),
            ("Turn to Frog", 0, true),
            ("Act of Treason", 1, true),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
        ],
    );
    let (champion, thrull) = (object(&g, 0), object(&g, 1));
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: champion,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    settle(&mut g, &[target(thrull)]);
    assert_eq!(controller(&g, thrull), PlayerId(0));
    cast_on(&mut g, 2, &[target(thrull)], &[4, 5]);
    let facts = g.characteristics(thrull).unwrap();
    assert!(facts.has_subtype("Frog") && !facts.has_subtype("Thrull"));
    assert_eq!(controller(&g, thrull), PlayerId(0));
    assert_eq!(as_long_as(&g).len(), 1);
    restored(&g);
    to_next_main(&mut g);
    cast_on(&mut g, 3, &[target(champion)], &[6, 7, 8]);
    assert_eq!(controller(&g, champion), PlayerId(1));
    assert_eq!(controller(&g, thrull), PlayerId(2));
    restored(&g);
}

/// Thrull Champion's ability, then "you may gain 1 life", then "gain control
/// of this permanent": a synthetic program from lowered faces whose bound
/// starts false and becomes true within one resolution.
fn warden() -> Definition {
    let mut warden = lowered(THRULL_CHAMPION);
    warden.name = "Synthetic Thrull Warden".into();
    warden.oracle_id = "0d3f0c1e-5b8a-4f43-9d6b-2b2f7f0a6c11".into();
    let program = &mut warden.activated[0].program;
    let Instruction::Kernel { source_block, .. } = program.instructions[0];
    let you = PlayerExpr::you(Context::Activated);
    program.instructions.extend([
        Instruction::Kernel {
            source_block,
            node: Node::Optional {
                chooser: you.clone(),
                node: Box::new(Node::Do(Verb::GainLife {
                    player: you.clone(),
                    amount: Amount::fixed(1),
                })),
            },
        },
        Instruction::Kernel {
            source_block,
            node: Node::Do(Verb::Continuous {
                what: SetExpr::source(),
                changes: vec![Change::Controller { player: you }],
                until: Until::Indefinite,
            }),
        },
    ]);
    warden.source_labels = None;
    warden.capabilities = warden.requirements();
    warden.validate().unwrap();
    assert_eq!(definition_tiers(&warden).unwrap(), Tiers::EXECUTES);
    warden
}

// CR 611.2b, 613.7: the Warden is stolen in response. Its effect is created
// pending, is visible as pending at the optional choice, and starts at the
// end of the batch that gives the Warden back, keeping its creation order.
#[test]
fn a_pending_duration_starts_when_its_bound_holds_later_in_the_resolution() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend([
        lowered(THRULL_CHAMPION),
        lowered(ACT_OF_AGGRESSION),
        warden(),
    ]);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let board = Board::new(catalog, "r4-continuous-effects").step(TurnStep::PrecombatMain);
    let mut g = with(
        board,
        &[
            ("Synthetic Thrull Warden", 0, false),
            ("Thrull Champion", 2, false),
            ("Act of Aggression", 1, true),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
            ("Mountain", 1, false),
        ],
    );
    let (warden, thrull) = (object(&g, 0), object(&g, 1));
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: warden,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    respond_to_trigger(&mut g, &[target(thrull)]);
    cast_aggression(&mut g, 2, warden, &[3, 4, 5, 6, 7]);
    let choice = loop {
        let r = Driver::request(&mut g, u64::MAX);
        if r.reason == Reason::OptionalEffect {
            break r;
        }
        assert_eq!(r.reason, Reason::Priority);
        g.respond(r.player, r.id, mtg_witness::temporary::pass(&r))
            .unwrap();
    };
    assert_eq!(controller(&g, warden), PlayerId(1));
    assert_eq!(controller(&g, thrull), PlayerId(2));
    assert_eq!(g.state.rules.pending_effects.len(), 1);
    assert!(as_long_as(&g).is_empty());
    let visible = g.visible_effects(PlayerId(0)).unwrap();
    assert!(visible.iter().any(|e| matches!(
        e,
        VisibleEffect::Continuous {
            duration: VisibleDuration::AsLongAs { pending: true, .. },
            ..
        }
    )));
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let mut resumed = restore_snapshot(&g, &snapshot);
    assert_eq!(resumed.snapshot().unwrap(), snapshot);

    let accept = choice
        .pick_one(&Candidate::Flag { flag: Flag::Accept })
        .unwrap();
    g.respond(choice.player, choice.id, accept.clone()).unwrap();
    settle(&mut g, &[]);
    let r = Driver::request(&mut resumed, u64::MAX);
    assert_eq!(r.id, choice.id);
    resumed.respond(r.player, r.id, accept).unwrap();
    settle(&mut resumed, &[]);
    assert_eq!(resumed.snapshot().unwrap(), g.snapshot().unwrap());

    assert_eq!(controller(&g, warden), PlayerId(0));
    assert_eq!(controller(&g, thrull), PlayerId(0));
    assert!(g.state.rules.pending_effects.is_empty());
    let ids: Vec<_> = g.state.rules.effects.iter().map(|e| e.id).collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(as_long_as(&g).len(), 1);
    restored(&g);

    next_turn(&mut g);
    assert_eq!(controller(&g, warden), PlayerId(0));
    assert_eq!(controller(&g, thrull), PlayerId(0));
    restored(&g);
}
