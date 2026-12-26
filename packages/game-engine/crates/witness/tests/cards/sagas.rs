//! Sagas: entry & precombat lore counters, proliferate, final-chapter sacrifice (ignoring
//! indestructible), multi-chapter crossings with simulator ordering, and source-LKI resolution.
//! CR 505.4, 603.3, 704.5s, 715.
use mtg_contracts::kir::{CounterKind, CounterPart, CounterPick, Node};
use mtg_core::testkit::*;
use mtg_sim::policy::{Policy, Strategy};
use mtg_witness::{check, exec, record, setup};

const HISTORY: &str = record!("c15bb7eb-aaaa-4468-9641-8f706d6137e8");
const WARCALLER: &str = record!("b44d3fe8-b1e2-4abb-ab82-7a516a1db1e5");
const BASTION: &str = record!("9fb8cd81-403a-4988-8f1c-b8eccf8abd9c");
const AVACYN: &str = record!("216cb26e-8da9-478b-bfbc-8030f7adee72");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");

fn chapter(g: &Game, src: ObjectId, idx: u32, prev: i64, cur: i64) {
    let e = g.state.rules.stack.last().expect("chapter on stack");
    assert_eq!(e.source, Some(src));
    assert!(matches!(&e.kind, StackKind::Triggered {
        ability: EffectiveTriggerAbility::Intrinsic { index: i },
        witness: TriggerEventWitness::CounterChanged { change, .. },
        ..
    } if *i == idx
        && matches!(change.holder, CounterHolder::Object { object, .. } if object == src)
        && change.previous == prev.into() && change.current == cur.into()));
}

/// CR 505.4, 704.5s, 715: History of Benalia entry lore (visible to opponent), turn-based precombat
/// lore (only controller's precombat main), Karn's Bastion proliferate across two Sagas, and
/// final-chapter sacrifice bypassing Avacyn's indestructible after Chapter III resolves.
#[test]
fn saga_entry_precombat_proliferate_and_sacrifice() {
    let oid = mtg_witness::lower(HISTORY).oracle_id;
    let mut g = setup(
        &[HISTORY, BASTION, AVACYN],
        "0H History of Benalia; 0B Plains*3; 0B Karn's Bastion; 0B Plains; 0B Avacyn, Angel of Hope; \
         1B History of Benalia; libs Plains*4",
    );
    exec(&mut g, "play 0 pay=1,2,3 prio");
    g.pass_until(|game, _| game.zone(game.obj(0)) == Some(Zone::Battlefield));
    let (saga, other) = (g.obj(0), g.obj(7));
    check(&g, "ctr 0:lore=1");
    chapter(&g, saga, 0, 0, 1);
    let vis = g
        .observe_seat(1)
        .view
        .objects
        .into_iter()
        .find(|o| o.oracle_id == oid && o.controller == PlayerId(0))
        .unwrap();
    assert!(
        vis.counters
            .iter()
            .any(|c| c.kind == "lore" && c.count == 1.into())
    );
    assert_recoverable_pending(&g);

    exec(&mut g, "to Main2");
    check(&g, "ctr 0:lore=1");
    g.pass_until(|game, _| {
        game.turn().step == TurnStep::PrecombatMain && game.state.rules.active == Some(PlayerId(1))
    });
    check(&g, "ctr 0:lore=1; ctr 7:lore=1");
    chapter(&g, other, 0, 0, 1);
    g.pass_until(|game, _| {
        game.turn().step == TurnStep::Upkeep && game.state.rules.active == Some(PlayerId(0))
    });
    check(&g, "ctr 0:lore=1");
    exec(&mut g, "to Main");
    check(&g, "ctr 0:lore=2");
    chapter(&g, saga, 1, 1, 2);
    exec(&mut g, "settle; use 4 pay=1,2,3,5 prio");
    crate::proliferate(&mut g, 0, &[(other, true), (saga, true)], None);
    assert_eq!(g.req().reason, Reason::Priority);
    check(
        &g,
        "ctr 0:lore=3; ctr 7:lore=2; stack=2; has_kw 0=indestructible",
    );
    chapter(&g, other, 1, 1, 2);
    g.pass_until(|game, _| game.state.rules.stack.len() == 1);
    chapter(&g, saga, 2, 2, 3);
    check(&g, "zone 0=B");
    assert_recoverable_pending(&g);
    exec(&mut g, "settle");
    check(&g, "zone 0=G0; ctr 0:lore=0");
}

/// Multi-chapter crossing (+3 lore via Keldon Warcaller) ordered by `Policy::Develop`, and a
/// chapter ability resolving via LKI after Naturalize destroys its Saga.
#[test]
fn saga_multi_chapter_crossing_and_source_lki() {
    let mut warcaller = mtg_witness::lower(WARCALLER);
    let [
        Instruction::Kernel {
            node: Node::Do(Verb::PutCounters { parts }),
            ..
        },
    ] = warcaller.triggered[0].program.instructions.as_mut_slice()
    else {
        panic!("Warcaller lore placement");
    };
    let [
        CounterPart {
            amount,
            counter: CounterPick::Named(CounterKind::Lore),
            ..
        },
    ] = parts.as_mut_slice()
    else {
        panic!()
    };
    *amount = Amount::Fixed { value: 3.into() };
    warcaller.source_labels = None;
    warcaller.capabilities = warcaller.requirements();
    let catalog = mtg_witness::catalog_defs([mtg_witness::lower(HISTORY), warcaller]);
    let mut g = Board::from_catalog(catalog.clone(), "saga-multi")
        .step(TurnStep::BeginningCombat)
        .battlefield(0, "History of Benalia")
        .battlefield(0, "Keldon Warcaller")
        .libraries("Plains", 4)
        .game(TraceMode::Detailed);
    let saga = g.obj(0);
    check(&g, "ctr 0:lore=0");
    exec(&mut g, "atk 1->1; t 0; choice");
    let d = g.req();
    assert_eq!((&d.reason, d.candidates.len()), (&Reason::OrderTriggers, 3));
    check(&g, "ctr 0:lore=3");
    assert_recoverable_pending(&g);
    let obs = g.observe_seat(d.player.0);
    let ans = Strategy::new(&catalog, Policy::Develop)
        .choose_with_game(&obs, &g)
        .unwrap();
    let QueryResult::Complete(QueryValue::Validated(receipt)) =
        g.check_player_response(d.player, obs.decision.unwrap().id, ans, Budget::unlimited())
    else {
        panic!("invalid chapter order");
    };
    g.submit(receipt).unwrap();
    assert_eq!(g.req().reason, Reason::Priority);
    check(&g, "stack=3");
    chapter(&g, saga, 2, 0, 3);
    g.pass_until(|game, _| game.state.rules.stack.len() == 2);
    chapter(&g, saga, 1, 0, 3);
    check(&g, "zone 0=B");
    exec(&mut g, "settle");
    check(&g, "zone 0=G0; tok 0=2");

    // Source destroyed in response to Chapter I: chapter still resolves creating 1 Knight.
    let mut g = setup(
        &[HISTORY, NATURALIZE],
        "0H History of Benalia; 0B Plains*3; 1H Naturalize; 1B Forest*2; libs Plains*4",
    );
    exec(&mut g, "play 0 pay=1,2,3 prio");
    g.pass_until(|game, _| game.zone(game.obj(0)) == Some(Zone::Battlefield));
    let saga = g.obj(0);
    chapter(&g, saga, 0, 0, 1);
    exec(&mut g, "pass; play 4 t=0 pay=5,6 prio");
    g.pass_until(|game, _| game.zone(saga).is_none());
    chapter(&g, saga, 0, 0, 1);
    assert_recoverable_pending(&g);
    exec(&mut g, "settle");
    check(&g, "tok 0=1");
}

/// CR 715.1a–4. Only the creature has lifelink from True Conviction (CR 120.3f).
#[test]
fn saga_creatures() {
    mtg_witness::run_cases(&[
        (
            "Ixion returns the exiled creature on sacrifice after III",
            &[record!(witness_only "1ccb8122-9135-4b8d-b1d1-18997fd7e9d2")],
            "any; 0H Summon: Ixion; 0B Plains*3; 1B Grizzly Bears",
            "play 0 pay=1..=3 prio; to_choice; recover; chk has_type 0=Creature; chk pt 0=3/3; \
             chk ctr 0:lore=1; chk kw 0=first strike; t 4; settle; chk zone 4=E; \
             to_choice; t 0; settle; chk pt 0=4/4; to_choice; chk ctr 0:lore=3; chk zone 4=E; t 0; settle",
            "life 0=44; zone 0=G0; zone 4=B",
        ),
        (
            "Ramuh deals chapter I damage as the creature",
            &[
                record!(witness_only "0d054301-8465-4a4c-91e7-9a28dda92e57"),
                record!("fc299c1c-50f3-492a-b6b8-a3664bb72ab7"),
            ],
            "any; 0H Summon: Esper Ramuh; 0B Mountain*4; 1B Grizzly Bears; 0B True Conviction; 0G Lightning Bolt",
            "play 0 pay=1..=4 prio; to_choice; recover; t 5; settle",
            "dmg 5=1; life 0=41",
        ),
    ]);
}
