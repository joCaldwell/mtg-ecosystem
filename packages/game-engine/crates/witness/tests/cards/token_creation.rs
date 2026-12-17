//! Counted/specified token creation (Treasures, resolution-time counts, tapped, X, landwalk) and verified
//! 256-token capacity truncation across replay, live journal, and pods. CR 111.1-4/10, 702.14c, 603.2c, 608.2h, 614.1c, 903.3.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

mod copies;
mod predefined;

/// CR 111.4, 603.6a, 614.5: both recipes double and the four same-named
/// entrants trigger Swarmkeeper once, retaining their separate abilities.
#[test]
fn simultaneous_token_recipes() {
    run(
        &[
            record!("d1a60f44-7696-49ee-91fb-cab5b3102962"), // Wurmcoil Engine
            record!("ef08d371-9d6c-4a2d-a444-d475fbf1b633"), // Bestial Menace
            record!("84dc94b2-95fb-4d53-aaa2-191cb645639f"), // Parallel Lives
            record!("61f09fcc-11cd-4999-a43a-54488b19861d"), // Cloakwood Swarmkeeper
        ],
        "any; 0B Wurmcoil Engine; 0B Parallel Lives; 0B Cloakwood Swarmkeeper; 0H Murder; 0B Swamp*3",
        "play 3 t=0 pay=4,5,6 prio; pass 8; chk triggers=1; restore; settle",
        "tok 0:Phyrexian Wurm Token=4; kw T0=deathtouch; kw T1=deathtouch; kw T2=lifelink; kw T3=lifelink; pt T0=3/3; pt T2=3/3; ctr 2:+1=1",
    );
}

/// CR 614.1a, 614.6, 616.1: an added row is replaced and doubled like any
/// other; the creator orders the augment before the others.
/// Each token names the card whose recipe made it, also once restored.
#[test]
fn token_rows_added_and_replaced() {
    let g = run(
        &[
            RAPACIOUS_DRAGON,
            STRIDEHANGAR_AUTOMATON,
            record!("5917216f-5b42-41fa-8976-401bdbeb782e"), // Divine Visitation
            record!("84dc94b2-95fb-4d53-aaa2-191cb645639f"), // Parallel Lives
        ],
        "any; 0H Rapacious Dragon; 0B Mountain*5; 0B Stridehangar Automaton; 0B Divine Visitation; 0B Parallel Lives",
        "play 0 pay=1,2,3,4,5 prio; choice; pickc 6; settle",
        "tok 0:Treasure Token=4; tok 0:Angel Token=2; tok 0:Thopter Token=0",
    );
    assert_creator(&g, "Angel Token", 7);
    assert_creator(&g, "Treasure Token", 0);
    let g = run(
        &[RAPACIOUS_DRAGON, STRIDEHANGAR_AUTOMATON],
        "any; 0H Rapacious Dragon; 0B Mountain*5; 0B Stridehangar Automaton",
        "play 0 pay=1,2,3,4,5 prio; settle",
        "tok 0:Treasure Token=2; tok 0:Thopter Token=1",
    );
    assert_creator(&g, "Thopter Token", 6);
}

fn token_row(g: &Game, seat: u8, obj: ObjectId) -> VisibleToken {
    let h = g.handle_for(PlayerId(seat), obj).unwrap();
    g.observe_seat(seat)
        .view
        .objects
        .into_iter()
        .find(|r| r.handle == h)
        .unwrap()
        .token
        .unwrap()
}

/// Every token of seat 0 called `name` names card `creator`, also once restored.
fn assert_creator(g: &Game, name: &str, creator: u32) {
    let creator = Some(&g.state.rules.cards[&CardId(creator)].oracle_id);
    for g in [g, &restore_snapshot(g, &g.snapshot().unwrap())] {
        for token in g.tokens(0, Some(name)) {
            assert_eq!(token_row(g, 1, token).creator_oracle_id.as_ref(), creator);
        }
    }
}

const STRIDEHANGAR_AUTOMATON: &str = record!("9070c98b-fd01-4eeb-a4ec-fc464946c7c0");
const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const GOBLIN_PIKER: &str = record!("50608184-90d3-43d2-a221-deb186c78323");
const KRENKO_MOB_BOSS: &str = record!("68418069-f615-40ef-ae0d-764192acae00");
const SECURE_THE_WASTES: &str = record!("b2347910-d6c6-4681-8316-7ef27056485c");
const OVERSEER_OF_THE_DAMNED: &str = record!("c1f085ce-5b52-45b3-aef0-f77f36b3da36");
const CAPACITY_FAULT: &str = "token capacity exceeded";

#[test]
fn token_creation_treasures_counts_tapped_and_x() {
    let mut g = setup(
        &[RAPACIOUS_DRAGON],
        "any; 0H Rapacious Dragon; 0H Lightning Bolt; 0B Mountain*5; 1B Grizzly Bears; libs Island*6",
    );
    exec(&mut g, "play 0 pay=2,3,4,5,6 check");
    let tr = g.tokens(0, Some("Treasure Token"));
    assert!(tr.len() == 2 && tr.iter().all(|&t| !g.current(t).unwrap().tapped));
    let c = g.characteristics(tr[0]).unwrap();
    assert!(c.kind == CardKind::Artifact && c.subtypes == ["Treasure"]);
    exec(
        &mut g,
        &format!(
            "cast 1; t 7; mana {}; col R; finish_undo; settle",
            tr[0].card.0
        ),
    );
    assert!(g.object_id(tr[0].card).is_none());
    check(&g, "tok 0:Treasure Token=1; zone 7=G1");

    for respond in [false, true] {
        let mut g = setup(
            &[KRENKO_MOB_BOSS, GOBLIN_PIKER],
            "any; 0H Lightning Bolt; 1>0B! Krenko, Mob Boss; 0B Goblin Piker; 0B Mountain; 0B Soul's Attendant; libs Island*6",
        );
        exec(
            &mut g,
            if respond {
                "act 1; play 0 t=2 pay=3 prio"
            } else {
                "act 1"
            },
        );
        let want = if respond { 1 } else { 2 };
        let trigs = loop {
            let d = g.req();
            if d.reason == Reason::OrderTriggers {
                break d.candidates.len();
            }
            if !g.tokens(0, Some("Goblin Token")).is_empty() {
                break g.state.rules.stack.len();
            }
            Driver::pass(&mut g);
        };
        let gobs = g.tokens(0, Some("Goblin Token"));
        assert!(
            trigs == want
                && gobs.len() == want
                && g.state.rules.cards[&CardId(1)].owner == PlayerId(1)
                && g.commander_ledger().history(CardId(1)).is_some()
        );
        assert!(
            gobs.iter()
                .all(|&id| g.state.rules.cards[&id.card].owner == PlayerId(0)
                    && g.commander_ledger().history(id.card).is_none())
        );
        let created = g
            .trace()
            .occurrences()
            .find_map(|o| o.actual.creation.as_ref().map(|c| &c.objects))
            .unwrap();
        let ch = g.characteristics(gobs[0]).unwrap();
        assert!(
            created == &gobs
                && ch.power == Some(1.into())
                && ch.toughness == Some(1.into())
                && ch.colors == [Color::R]
                && ch.subtypes == ["Goblin"]
        );
        g.checked_recoverable();
    }

    let g = run(
        &[OVERSEER_OF_THE_DAMNED],
        "any; 0H Lightning Bolt; 0B Overseer of the Damned; 0B Mountain; 1B Grizzly Bears; libs Island*6",
        "play 0 t=3 pay=2 check",
        "tok 0:Zombie Token=1",
    );
    let z = g.tokens(0, Some("Zombie Token"))[0];
    let ch = g.characteristics(z).unwrap();
    assert!(
        g.current(z).unwrap().tapped
            && ch.power == Some(2.into())
            && ch.toughness == Some(2.into())
            && ch.colors == [Color::B]
    );

    run(
        &[SECURE_THE_WASTES],
        "any; 0H Secure the Wastes; 0B Plains*3; libs Island*6",
        "cast 0; x 2; pay 1,2,3; settle",
        "tok 0:Warrior Token=2",
    );
    run(
        &[record!("87b55d99-badc-45e3-8364-173a400c4d7e")], // Goblin Scouts
        "any; 0H Goblin Scouts; 0B Mountain*5; libs Island*6",
        "cast 0; pay 1,2,3,4,5; settle",
        "tok 0:Goblin Scout Token=3; kw T0=mountainwalk",
    );
}

#[test]
fn krenko_capacity_truncation_verified_across_replay_live_journal_and_pods() {
    use mtg_sim::{
        play::{OutcomeClass, replay_live_admitted, run_prepared, verify_prepared},
        pods::testkit,
        policy::Policy,
    };
    use serde_json::{Value, json};
    let catalog = mtg_witness::catalog(&[KRENKO_MOB_BOSS, GOBLIN_PIKER]);
    let prepared = Board::from_catalog(catalog.clone(), "r5-token-capacity-witness")
        .battlefield(0, "Krenko, Mob Boss")
        .battlefield_n(0, "Goblin Piker", 256)
        .libraries("Mountain", 2)
        .seed([7; 32])
        .prepare();
    let mut live = Vec::new();
    let ev = run_prepared(
        *mtg_sim::SIM_BUILD,
        &catalog,
        prepared.clone(),
        (),
        PlayerId(0),
        false,
        Policy::Develop,
        [0; 4],
        1024,
        None,
        |r| {
            serde_json::to_writer(&mut live, r).map_err(|e| e.to_string())?;
            live.push(b'\n');
            Ok(())
        },
    )
    .unwrap();
    let trunc = format!("resource_truncation: {CAPACITY_FAULT}");
    assert!(ev.outcome == trunc && ev.turns == 1 && ev.winner.is_none());
    let recs: Vec<Value> = live
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice(l).unwrap())
        .collect();

    let replay_live = |inputs: &[Value], footer: &Value| {
        let mut bytes = Vec::new();
        for r in inputs.iter().chain([footer]) {
            serde_json::to_writer(&mut bytes, r).unwrap();
            bytes.push(b'\n');
        }
        replay_live_admitted(
            *mtg_sim::SIM_BUILD,
            std::io::Cursor::new(bytes),
            |(): ()| Ok(prepared.clone()),
        )
    };

    let verified = verify_prepared(prepared.clone(), &ev).unwrap();
    let fj = serde_json::to_value(&verified.resource_fault).unwrap();
    assert_eq!(
        fj,
        json!({"fault":"token_capacity_exceeded","capacity":256,"created":0,"requested":257})
    );
    assert_eq!(
        verified.report(&ev.final_state_sha256),
        json!({
            "status":"match_replay_verified","state_sha256":ev.final_state_sha256,
            "outcome_verification":"resource_truncation","resource_fault":fj,"losses":[],
        })
    );
    let (footer, inputs) = recs.split_last().unwrap();
    let rep = replay_live(inputs, footer).unwrap();
    assert!(
        rep["status"] == "live_journal_footer_verified"
            && rep["outcome_verification"] == "resource_truncation"
            && rep["diagnostic_stop_reason_verified"] == true
            && rep["resource_fault"] == fj
            && rep["accepted_inputs"] == ev.decisions
            && rep["rule_boundary"] == ev.rule_steps
            && rep["state_sha256"] == ev.final_state_sha256
    );

    let forged_val = json!(format!("fault: {CAPACITY_FAULT}"));
    let mut claimed = serde_json::to_value(&ev).unwrap();
    claimed["outcome"] = forged_val.clone();
    assert!(
        verify_prepared::<()>(prepared.clone(), &serde_json::from_value(claimed).unwrap()).is_err()
    );
    let mut ff = footer.clone();
    ff["outcome"] = forged_val;
    assert!(replay_live(inputs, &ff).is_err());

    let (_, prefix) = inputs.split_last().unwrap();
    let mut j = ev.journal.clone();
    j.decisions.pop();
    let stopped = Game::replay_with_trace(prepared.clone(), &j, TraceMode::Off).unwrap();
    let mut hf = footer.clone();
    hf["outcome"] = "host_limit".into();
    hf["state_sha256"] = stopped.state_digest().unwrap().into();
    hf["rule_boundary"] = stopped.rule_boundary().into();
    let hr = replay_live(prefix, &hf).unwrap();
    assert!(
        hr["outcome_verification"] == "nonterminal_stop_only"
            && hr["diagnostic_stop_reason_verified"] == false
            && hr["resource_fault"].is_null()
            && hr["accepted_inputs"] == ev.decisions - 1
    );
    hf["outcome"] = trunc.clone().into();
    assert!(replay_live(prefix, &hf).is_err());

    let t = testkit::truncate(&catalog, prepared.clone());
    assert!(
        t.detail() == CAPACITY_FAULT && t.game().state_digest().unwrap() == ev.final_state_sha256
    );
    let fault = t.game().typed_fault().unwrap();
    t.prove(&catalog, fault, CAPACITY_FAULT).unwrap();
    let mut moved = serde_json::to_value(fault).unwrap();
    moved["requested"] = 63.into();
    assert_eq!(
        t.prove(
            &catalog,
            &serde_json::from_value(moved).unwrap(),
            CAPACITY_FAULT
        ),
        Err("replayed resource fault diverged".into())
    );
    assert_eq!(
        t.prove(&catalog, fault, "stack capacity exceeded"),
        Err("replayed resource truncation diverged".into())
    );

    let short = Game::replay_to_boundary(
        prepared.clone(),
        &ev.journal,
        ev.rule_steps - 1,
        TraceMode::Off,
    )
    .unwrap();
    assert_eq!(testkit::verify_claim(&mut short.fork(), &trunc, None), None);
    let base =
        Game::replay_to_boundary(prepared, &ev.journal, ev.rule_steps, TraceMode::Off).unwrap();
    let mut end = base.fork();
    assert_eq!(
        testkit::verify_claim(&mut end, &trunc, None),
        Some(OutcomeClass::ResourceTruncation)
    );
    assert_eq!(end.state_digest().unwrap(), ev.final_state_sha256);
    for (o, w) in [
        (format!("fault: {CAPACITY_FAULT}"), None),
        ("resource_truncation: stack capacity exceeded".into(), None),
        ("host_limit".into(), None),
        ("advance_limit".into(), None),
        ("draw".into(), None),
        ("finished".into(), Some(PlayerId(0))),
        (trunc, Some(PlayerId(0))),
    ] {
        assert_eq!(
            testkit::verify_claim(&mut base.fork(), &o, w),
            None,
            "{o} {w:?}"
        );
    }
}

const HERO_OF_BLADEHOLD: &str = record!("454a8902-8120-4373-96ee-bbf352b04e8d");
const BEASTMASTER_ASCENSION: &str = record!("11b5308d-5bc0-4782-875f-a28be36e665d");

/// CR 508.4: Hero's Soldiers enter tapped and attacking the player their
/// controller picks, but never "attacked": Beastmaster Ascension triggers
/// for Hero only. Blockers and damage follow, and battle cry, resolving
/// after them, pumps both Soldiers: 3 + 2 + 2.
#[test]
fn tokens_enter_tapped_and_attacking() {
    run(
        &[HERO_OF_BLADEHOLD, BEASTMASTER_ASCENSION],
        "0B Hero of Bladehold; 0B Beastmaster Ascension",
        "atk 0->1; to_choice; pickp 1; pickp 1; to_choice; opt y; to PostcombatMain",
        "tok 0:Soldier Token=2; ctr 1:quest=1; life 1=33",
    );
}

const BEARS: &str = record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0");
const NINJA_OF_THE_DEEP_HOURS: &str = record!("1f3c2b00-0000-4ae1-9650-9553accac52e");

/// CR 702.49a, c: after no blocks, ninjutsu returns the unblocked Bears
/// and puts the revealed Ninja onto the battlefield tapped and attacking
/// the same player. It deals the only combat damage, and its trigger draws.
#[test]
fn ninjutsu_swaps_in_for_an_unblocked_attacker() {
    // CR 903.9b, 702.84a: restore the paid return while ninjutsu waits on the stack.
    let zombie = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
    for (card, attacker, prepare, redirect, result) in [
        (BEARS, "0B Grizzly Bears", "", "", "zone 0=H0; hand 0=2"),
        (
            BEARS,
            "0B! Grizzly Bears",
            "",
            "pick 0; flag cmd;",
            "zone 0=C0; hand 0=1",
        ),
        (
            zombie,
            "0G Dregscape Zombie",
            "act 0; pay 4; settle;",
            "",
            "zone 0=E; hand 0=1",
        ),
    ] {
        let mut g = run(
            &[card, NINJA_OF_THE_DEEP_HOURS],
            &format!("any; {attacker}; 0H Ninja of the Deep Hours; 0B Island*2; 0B Swamp"),
            &format!(
                "{prepare} atk 0->1; blk -; act 1; pay 2,3; req; pickc 0; {redirect} req; chk stack=1; restore"
            ),
            result,
        );
        let view = g.observe_seat(1).view;
        let paid = view.stack[0].paid_costs.as_ref().unwrap();
        let (_, name) = attacker.split_once(' ').unwrap();
        assert_eq!(paid.returned[0].name.as_deref(), Some(name));
        assert!(view.stack[0].bound.is_none());
        exec(
            &mut g,
            "settle; chk tap 1=y; to_choice; opt y; to PostcombatMain",
        );
        check(&g, "zone 1=B; life 1=38");
    }
}

const KAALIA: &str = record!("cb8d80c9-ed58-4f2d-aa8c-c383370c7f1a");
const LIGHTBRINGER: &str = record!("65ea7eb1-751b-4ecd-83cb-e9b6015ec194");
const ARCHANGEL: &str = record!("3a105959-dfce-4202-b37f-ae635dfcb30b");

/// CR 508.3a, 508.3e, 508.4: both entrants attack Kaalia's opponent
/// without another defender choice or another declaration trigger.
#[test]
fn entrants_attack_the_named_player() {
    run(
        &[KAALIA, LIGHTBRINGER, ARCHANGEL],
        "0B Kaalia of the Vast; 0B Soaring Lightbringer; 0H Empyrial Archangel",
        "atk 0->1; to_choice; pickc 2; to PostcombatMain",
        "tok 0:Glimmer Token=1; zone 2=B; life 1=32",
    );
}

const URZA: &str = record!("9deced63-80d0-419e-a5ac-71b06ba1459e");
const VERNAL_SOVEREIGN: &str = record!("bf30b8ae-0125-4a00-bae8-ac1aa7703a08");

/// CR 111.4, 604.3a, 613.4a, 613.4c: each token keeps its recipe's quoted
/// static. The Elemental's power and toughness CDA counts every creature,
/// the later Construct included; the Construct's pump counts itself, and its
/// printed text is public.
#[test]
fn tokens_keep_quoted_statics() {
    let g = run(
        &[URZA, VERNAL_SOVEREIGN],
        "0B Urza, Chief Artificer; 0B Vernal Sovereign",
        "atk 1->1; to End; settle",
        "tok 0:Elemental Token=1; tok 0:Construct Token=1; pt T0=4/4; pt T1=1/1",
    );
    let view = g.observe_seat(0).view;
    let construct = g.tokens(0, Some("Construct Token"))[0];
    let handle = g.handle_for(view.viewer, construct).unwrap();
    let row = view.objects.iter().find(|o| o.handle == handle).unwrap();
    let pump = "This token gets +1/+1 for each artifact you control.";
    assert_eq!(row.statics[0].text, pump);
}
