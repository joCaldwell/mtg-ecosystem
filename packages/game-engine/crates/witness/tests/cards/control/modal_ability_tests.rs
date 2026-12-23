//! CR 601.2b-c, 602.2b, 603.3c, 608.2c, 700.2a-b: modal triggered and activated abilities.
use super::*;
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_witness::{check, exec, record, setup};

const TRUFFLESNOUT: &str = record!("8a15841a-dcb6-454a-b865-43a067f42b4e");
const COLISEUM_BEHEMOTH: &str = record!("076cf4f1-b3d4-4175-b976-938ad851cc0e");
const FEROCIFICATION: &str = record!("814e06c0-9b61-4a64-8c67-73a8eb00a768");
const GLAMERMITE: &str = record!("a7b0d897-38c0-4f90-81e8-3c5b8d31a607");
const VINDICTIVE_LICH: &str = record!("6dc7f837-158f-4ccf-86a5-a07a20891ec5");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");

fn masks(d: &Decision<Rules>) -> Vec<u8> {
    crate::distinct_modes(d).into_keys().collect()
}

#[test]
fn modal_triggered_and_activated_abilities_selection_validation_and_removal() {
    // Trufflesnout: trigger chooses mode in placement frame, forged masks fail validate_state.
    for (mode, expected) in [
        ("0", "ctr 0:+1=1; life 0=40"),
        ("1", "ctr 0:+1=0; life 0=44"),
    ] {
        let mut g = setup(
            &[TRUFFLESNOUT],
            "0H Trufflesnout; 0B Forest*3; libs Island*4",
        );
        exec(
            &mut g,
            "cast 0; pay 1..=3; choice; chk reason=0:ChooseModes; restore",
        );
        assert_eq!(masks(&g.next_test_decision()), [0b01, 0b10]);
        for bad in [0b11, 0b100, 0b01] {
            let mut f = g.fork();
            f.state.rules.stack.last_mut().unwrap().declaration.modes = Some(bad);
            assert!(f.validate_state().is_err());
        }
        exec(
            &mut g,
            &format!("mode {mode}; restore; settle; to BeginCombat; recover"),
        );
        check(&g, expected);
    }

    // Coliseum Behemoth: only modes with legal targets offered; opponent sees announced mode_mask.
    let mut g = setup(
        &[COLISEUM_BEHEMOTH],
        "0H Coliseum Behemoth; 0B Forest*7; libs Island*4",
    );
    exec(&mut g, "cast 0; pay 1..=7; settle");

    let mut g = setup(
        &[COLISEUM_BEHEMOTH],
        "0H Coliseum Behemoth; 0B Forest*7; 1B Sol Ring; libs Island*4",
    );
    exec(
        &mut g,
        "cast 0; pay 1..=7; choice; chk reason=0:ChooseModes",
    );
    assert_eq!(masks(&g.next_test_decision()), [0b01, 0b10]);
    exec(
        &mut g,
        "mode 0; req; chk reason=Targets; chk offer_objs=8; restore",
    );
    assert_eq!(
        g.observe_seat(1).view.stack.last().unwrap().mode_mask,
        Some(0b01)
    );
    exec(
        &mut g,
        "t 8; settle; chk zone 8=G1; to BeginCombat; recover",
    );

    // Ferocification: unchoosable trigger removed with TriggeredAbilityNotPlaced; with creature pumps to 4/4.
    let mut g = setup(&[FEROCIFICATION], "0B Ferocification; libs Island*4");
    exec(
        &mut g,
        "to BeginCombat; chk reason=Priority; chk stack=0; recover",
    );
    assert!(g.trace().diagnostics().any(|e| matches!(
        e,
        Event::TriggeredAbilityNotPlaced {
            reason: TriggerPlacementFailure::NoLegalTargets,
            ..
        }
    )));

    let mut g = setup(
        &[FEROCIFICATION],
        "0B Ferocification; 0B Grizzly Bears; libs Island*4",
    );
    exec(
        &mut g,
        "to_choice; chk step=BeginCombat; chk reason=0:ChooseModes",
    );
    assert_eq!(masks(&g.next_test_decision()), [0b01, 0b10]);
    exec(
        &mut g,
        "mode 0; t 1; settle; chk pt 1=4/2; to Attackers; recover",
    );

    // Modal activated ability (from Glamermite): chooses modes before targets & mana; no target -> can't activate / fault.
    let mut def = mtg_witness::lower(GLAMERMITE);
    (def.oracle_id, def.name, def.characteristics.kind) = (
        "ffffffff-ffff-4fff-8fff-00000000c002".into(),
        "Private Modal Activator".into(),
        CardKind::Artifact,
    );
    def.characteristics.subtypes.clear();
    (def.characteristics.power, def.characteristics.toughness) = (None, None);
    def.keywords.clear();
    def.spell.as_mut().unwrap().timing = SpellTiming::MainPhase;
    let trig = def.triggered.remove(0);
    def.activated.push(ActivatedAbility {
        keyword: None,
        name: None,
        functioning_zone: FunctioningZone::Battlefield,
        x_mana: 0,
        tap_generic: false,
        hybrid_mana: vec![],
        restriction: None,
        cost: ActivationCost(vec![CostTerm::Mana {
            cost: ManaCost {
                generic: 1.into(),
                colored: vec![],
            },
        }]),
        program: trig.program,
        modal: trig.modal,
        cost_changes: vec![],
    });
    if let Some(l) = &mut def.source_labels {
        l.activated = std::mem::take(&mut l.triggered);
    }
    def.capabilities = def.requirements();
    assert_eq!(definition_tiers(&def).unwrap(), Tiers::EXECUTES);
    let cat = mtg_witness::catalog_defs([def]);

    let mut g = Board::from_catalog(cat.clone(), "witness")
        .battlefield(0, "Private Modal Activator")
        .battlefield(0, "Island")
        .battlefield(1, "Grizzly Bears")
        .libraries("Island", 4)
        .start();
    exec(&mut g, "act 0; req; chk reason=0:ChooseModes; restore");
    assert_eq!(masks(&g.next_test_decision()), [0b01, 0b10]);
    exec(&mut g, "mode 0; req; chk reason=Targets; restore");
    exec(
        &mut g,
        "t 2; pay 1; settle; chk tap 2=y; to BeginCombat; recover",
    );

    let g = Board::from_catalog(cat, "witness")
        .battlefield(0, "Private Modal Activator")
        .battlefield(0, "Island")
        .libraries("Island", 4)
        .start();
    check(&g, "can_act 0=n");
}

#[test]
fn modal_trigger_modes_target_different_players() {
    // Vindictive Lich: each chosen mode needs its own opponent; one opponent left gets one-mode selections.
    let lich = |out: &str| {
        let mut g = setup(
            &[VINDICTIVE_LICH, MURDER],
            "any; 0B Vindictive Lich; 0H Murder; 0B Swamp*3; 1B Grizzly Bears; libs Island*4",
        );
        exec(
            &mut g,
            &format!("{out}play 1 t=0 pay=2..=4 prio; choice; chk reason=0:ChooseModes"),
        );
        g
    };
    let mut g = lich("");
    assert_eq!(masks(&g.next_test_decision()), (1..=7).collect::<Vec<_>>());
    exec(&mut g, "mode 0,2; req; chk reason=Targets");
    let d = g.next_test_decision();
    let p1 = vec![
        d.index(&Candidate::Player {
            player: PlayerId(1),
        })
        .unwrap(),
    ];
    assert!(
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![p1.clone(), p1]
            }
        )
        .is_err()
    );
    // CR 601.2c, 700.2c: each slot and each announced target names its mode.
    let Reason::Targets { specs, .. } = &d.reason else {
        panic!("target decision")
    };
    let modes: Vec<_> = specs.iter().map(|spec| spec.mode).collect();
    assert_eq!(modes, [Some(0), Some(1)]);
    exec(&mut g, "t p1,p2; req");
    let view = g.observe_seat(0).view;
    let entry = view.stack.last().unwrap();
    let seats: Vec<Vec<_>> = entry
        .mode_targets
        .iter()
        .map(|refs| {
            refs.iter()
                .map(|&at| match entry.targets[at as usize] {
                    VisibleStackTarget::Player { player } => player,
                    _ => panic!("a target that is not a player"),
                })
                .collect()
        })
        .collect();
    assert_eq!(seats, [[PlayerId(1)], [PlayerId(2)]]);
    exec(&mut g, "settle; recover");
    check(&g, "zone 5=G1; life 1=40; life 2=35");

    let g = lich("concede 2; concede 3; ");
    assert_eq!(masks(&g.next_test_decision()), [0b001, 0b010, 0b100]);
}

#[test]
fn grenzo_casts_the_damaged_players_card() {
    // CR 603.3c: with no creature to goad, the trigger takes its other mode.
    mtg_witness::run(
        &[record!("80788290-1569-4c7f-b263-b4da7b31a9d1")],
        "0B Grenzo, Havoc Raiser; 0B Mountain*2; 1L Grizzly Bears; libs Island*4",
        "atk 0->1; blk -; to PostcombatMain; restore; cast 3; pay 1,2; settle; recover",
        "zone 3=B; ctrl 3=0",
    );
}
