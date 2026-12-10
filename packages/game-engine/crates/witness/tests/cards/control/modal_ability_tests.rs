//! CR 601.2b-c, 602.2b, 603.3c, 608.2c, 700.2a-b: modal triggered and activated abilities.
use super::*;
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_witness::{check, exec, record, setup};

const TRUFFLESNOUT: &str = record!("8a15841a-dcb6-454a-b865-43a067f42b4e");
const COLISEUM_BEHEMOTH: &str = record!("076cf4f1-b3d4-4175-b976-938ad851cc0e");
const FEROCIFICATION: &str = record!("814e06c0-9b61-4a64-8c67-73a8eb00a768");
const GLAMERMITE: &str = record!("a7b0d897-38c0-4f90-81e8-3c5b8d31a607");

fn masks(d: &Decision<Rules>) -> Vec<u8> {
    d.candidates
        .iter()
        .map(|c| match c {
            Candidate::Modes { mask, .. } => *mask,
            o => panic!("{o:?}"),
        })
        .collect()
}

#[test]
fn modal_triggered_and_activated_abilities_selection_validation_and_removal() {
    for raw in [TRUFFLESNOUT, COLISEUM_BEHEMOTH, FEROCIFICATION, GLAMERMITE] {
        let d = mtg_witness::lower_tiers(raw, Tiers::EXECUTES);
        assert!(
            d.activated.iter().any(|a| a.modal.is_some())
                || d.triggered.iter().any(|t| t.modal.is_some())
        );
    }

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
        assert!(
            matches!(g.state.rules.frame, Frame::TriggerTargets { .. })
                && masks(&g.next_test_decision()) == [0b01, 0b10]
        );
        let top = g.state.rules.stack.last().unwrap();
        assert!(
            matches!(top.kind, StackKind::Triggered { .. })
                && top.mode_mask.is_none()
                && top.paid.is_none()
        );
        for bad in [0b11, 0b100, 0b01] {
            let mut f = g.fork();
            f.state.rules.stack.last_mut().unwrap().mode_mask = Some(bad);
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
    exec(
        &mut g,
        "cast 0; pay 1..=7; choice; chk reason=0:ChooseModes",
    );
    assert_eq!(masks(&g.next_test_decision()), [0b10]);
    exec(&mut g, "mode 1; settle");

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
        functioning_zone: FunctioningZone::Battlefield,
        x_mana: 0,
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
    assert!(
        matches!(g.state.rules.frame, Frame::ChooseModes { .. })
            && masks(&g.next_test_decision()) == [0b01, 0b10]
    );
    let mut empty = g.fork();
    empty.state.rules.objects.get_mut(&CardId(2)).unwrap().zone = Zone::Exile;
    assert!(
        empty
            .decision_for(PlayerId(0))
            .is_err_and(|e| e.contains("no offerable mode"))
    );
    exec(&mut g, "mode 0; req; chk reason=Targets; restore");
    assert_eq!(g.state.rules.stack.last().unwrap().mode_mask, Some(0b01));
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
