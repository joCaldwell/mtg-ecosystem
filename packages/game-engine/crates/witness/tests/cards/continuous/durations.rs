//! CR 109.5, 303.4, 400.7, 608.2b, 611.2b, 613.7, 702.26d: "for as long as" durations.
use super::*;
use mtg_contracts::kir::{Amount, Change, Context, Node, PlayerExpr, SetExpr, Until, Verb};
use mtg_witness::{check, exec, setup};

const MASTER_THIEF: &str = mtg_witness::record!("a32b8502-7427-48a5-a880-14516ff2fe77");
const THRULL_CHAMPION: &str = mtg_witness::record!("728f0a3f-722d-4936-ade8-31883499f56d");
const ACT_OF_AGGRESSION: &str = mtg_witness::record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c");
const ROOTWATER_MATRIARCH: &str = mtg_witness::record!("1d260526-db57-486d-b0bc-d523139a0148");
const MATHAS: &str = mtg_witness::record!(witness_only "1e8d9d0c-185b-4149-9ec9-74a2f2fe8764");
const MANNEQUIN: &str = mtg_witness::record!(witness_only "d9dfdbbb-75b3-43d3-8ed6-371cb98a0124");
const BONE_SPLINTERS: &str = mtg_witness::record!("0c936582-d4c0-4da8-bc7e-49da5a433939");
const PACIFISM: &str = mtg_witness::record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");

fn as_long_as(g: &Game) -> Vec<&ResolvedEffect> {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.duration.until, Until::AsLongAs { .. }))
        .collect()
}

#[test]
fn master_thief_and_rootwater_as_long_as_durations() {
    // Master Thief: Act of Treason ends duration, artifact returns to owner, forged stale/pending rejected, regain doesn't restart.
    let mut g = setup(
        &[MASTER_THIEF, ACT_OF_TREASON],
        "0H Master Thief; 2B Sol Ring; 1H Act of Treason; 1B Mountain*3; 0B Island*4; libs Forest*6",
    );
    exec(
        &mut g,
        "cast 0; pay 6..=9; choice; t 1; settle; chk ctrl 1=0; recover",
    );
    assert!(
        g.visible_effects(PlayerId(3))
            .unwrap()
            .iter()
            .any(|e| e.kind == VisibleEffectKind::Continuous
                && matches!(e.duration, VisibleDuration::AsLongAs { pending: false, .. }))
    );
    let ended = as_long_as(&g)[0].clone();
    exec(
        &mut g,
        "to_main 1; play 2 t=0 pay=3..=5 check; chk ctrl 0=1; chk ctrl 1=2; chk zone 0=B; recover",
    );
    let mut stale = ended.clone();
    let ResolvedEffectKind::Continuous { changes, .. } = &mut stale.kind else {
        panic!("control")
    };
    *changes = vec![ResolvedChange::Controller {
        player: PlayerId(2),
    }];
    let mut f = g.fork();
    f.state.rules.effects.insert(0, stale);
    assert_eq!(
        f.validate_state().unwrap_err().to_string(),
        "ended duration invariant"
    );
    let mut f = g.fork();
    f.state.rules.pending_effects.push(ended);
    assert_eq!(
        f.validate_state().unwrap_err().to_string(),
        "pending duration invariant"
    );
    exec(&mut g, "next_turn; chk ctrl 0=0; chk ctrl 1=2; recover");

    // Phasing out Master Thief ends duration; phasing back in does not restart it.
    let mut g = setup(
        &[MASTER_THIEF],
        "0H Master Thief; 2B Sol Ring; 0B Island*4; libs Forest*6",
    );
    exec(
        &mut g,
        "cast 0; pay 2..=5; choice; t 1; settle; chk ctrl 1=0",
    );
    let thief = g.obj(0);
    g.phase_out_permanents(&[thief]).unwrap();
    check(&g, "ctrl 1=2");
    g.validate_state().unwrap();
    exec(
        &mut g,
        "next_turn; next_turn; next_turn; next_turn; chk phased 0=n; chk ctrl 1=2",
    );
    g.validate_state().unwrap();

    // Rootwater Matriarch: keeps control while any Aura remains, ends when last destroyed, new Aura doesn't restart.
    let mut g = setup(
        &[ROOTWATER_MATRIARCH, PACIFISM, DISENCHANT],
        "0B Rootwater Matriarch; 1B Grizzly Bears; 0H Pacifism*2; 0H Disenchant*2; 0H Pacifism; 0B Plains*10; libs Forest*6",
    );
    exec(
        &mut g,
        "play 2 t=1 pay=7,8 check; play 3 t=1 pay=9,10 check; use 0 t=1 check; chk ctrl 1=0",
    );
    exec(&mut g, "play 4 t=2 pay=11,12 check; chk ctrl 1=0");
    exec(&mut g, "play 5 t=3 pay=13,14 check; chk ctrl 1=1");
    exec(
        &mut g,
        "play 6 t=1 pay=15,16 check; chk attach 6=1; chk ctrl 1=1",
    );
}

/// CR 603.10a, 611.2b: the bounty ends as its creature dies, and still pays.
#[test]
fn a_trigger_lent_for_as_long_as_looks_back_from_the_death_that_ends_it() {
    mtg_witness::run(
        &[MATHAS],
        "any; 0B Mathas, Fiend Seeker; 1B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Forest*8",
        "to_choice; t 1; settle; chk ctr 1:bounty=1; cast 2; t 1; pay 3..=5; settle; recover",
        "zone 1=G1; life 0=42; life 1=40; life 2=42; life 3=42; hand 0=1; hand 1=0; hand 2=1; hand 3=1",
    );
}

/// CR 113.7a, 601.2c, 603.2: the creature becomes the target, then pays the
/// spell's cost, which ends the loan; its trigger still goes on the stack.
#[test]
fn a_trigger_lent_for_as_long_as_survives_the_cost_that_ends_it() {
    mtg_witness::run(
        &[MANNEQUIN, BONE_SPLINTERS],
        "any; 0H Makeshift Mannequin; 0H Bone Splinters; 0G Grizzly Bears; 0B Swamp*5; libs Forest*8",
        "cast 0; t 2; pay 3..=6; settle; chk zone 2=B; chk ctr 2:mannequin=1; cast 1; t 2; pay 7; recover; pickc 2; req; chk stack=2; recover; settle; recover",
        "zone 2=G0; zone 1=G0; stack=0",
    );
}

#[test]
fn a_pending_duration_starts_when_its_bound_holds_later_in_the_resolution() {
    let mut warden = mtg_witness::lower_tiers(THRULL_CHAMPION, Tiers::EXECUTES);
    (warden.name, warden.oracle_id) = (
        "Synthetic Thrull Warden".into(),
        "0d3f0c1e-5b8a-4f43-9d6b-2b2f7f0a6c11".into(),
    );
    let prog = &mut warden.activated[0].program;
    let Instruction::Kernel { source_block, .. } = prog.instructions[0];
    let you = PlayerExpr::you(Context::Activated);
    prog.instructions.extend([
        Instruction::Kernel {
            source_block,
            node: Node::Optional {
                chooser: you.clone(),
                up_to: false,
                node: Box::new(Node::Do(Verb::GainLife {
                    player: you.clone(),
                    amount: Amount::fixed(1),
                })),
            },
        },
        Instruction::Kernel {
            source_block,
            node: Node::Do(Verb::continuous(
                SetExpr::source(),
                Until::Indefinite,
                vec![Change::Controller { player: you }],
            )),
        },
    ]);
    warden.source_labels = None;
    warden.capabilities = warden.requirements();
    assert_eq!(definition_tiers(&warden).unwrap(), Tiers::EXECUTES);
    let cat = mtg_witness::catalog_defs([
        mtg_witness::lower_tiers(THRULL_CHAMPION, Tiers::EXECUTES),
        mtg_witness::lower_tiers(ACT_OF_AGGRESSION, Tiers::EXECUTES),
        warden,
    ]);
    let mut g = Board::from_catalog(cat, "r4-continuous-effects")
        .battlefield(0, "Synthetic Thrull Warden")
        .battlefield(2, "Thrull Champion")
        .hand(1, "Act of Aggression")
        .battlefield_n(1, "Mountain", 5)
        .libraries("Forest", 6)
        .start();
    exec(
        &mut g,
        "act 0; t 1; pass; cast 2; hyb R,R; t 0; pay 3..=7; choice; chk reason=0:OptionalEffect; chk ctrl 0=1; chk ctrl 1=2; leaves",
    );
    assert!(
        g.visible_effects(PlayerId(0))
            .unwrap()
            .iter()
            .any(|e| e.kind == VisibleEffectKind::Continuous
                && matches!(e.duration, VisibleDuration::AsLongAs { pending: true, .. }))
    );
    let snap = g.snapshot().unwrap();
    let mut resumed = restore_snapshot(&g, &snap);
    assert_eq!(resumed.snapshot().unwrap(), snap);
    exec(&mut g, "opt y; settle");
    exec(&mut resumed, "opt y; settle");
    assert_eq!(resumed.snapshot().unwrap(), g.snapshot().unwrap());
    check(&g, "ctrl 0=0; ctrl 1=0");
    exec(&mut g, "next_turn; chk ctrl 0=0; chk ctrl 1=0; recover");
}
