use super::super::tests::{
    blockers, card_fixture as fx, changed, lowered_fixture as lowered, reject_reason as reason,
};
use super::*;
use crate::tests::CURRENT;
use serde_json::json;

#[test]
fn modal_spells_triggers_activations_conditional_and_validation() {
    let keys = |mp: &BTreeMap<u8, SpellProgram>| mp.keys().copied().collect::<Vec<_>>();
    let grixis = lowered(fx!("387ae7be-1cb5-4ae8-bb63-edf4941945a9"));
    grixis.validate().unwrap();
    let (m, base) = (
        grixis.modal_spell.as_ref().unwrap(),
        grixis.spell.as_ref().unwrap(),
    );
    assert!(base.targets.is_empty() && base.instructions.is_empty());
    assert!((m.min, m.max, m.labels.len()) == (1, 1, 3) && keys(&m.selections) == [1, 2, 4]);
    assert!([1, 2, 4].map(|k| m.selections[&k].targets.len()) == [1, 1, 0]);
    assert!(grixis.requirements().contains(&Capability::ModalChoiceV1));

    let aust = lowered(fx!("09cc8709-fe10-472a-b05c-e89f3523018d"))
        .modal_spell
        .unwrap();
    let ij = |k| {
        aust.selections[&k]
            .instructions
            .iter()
            .map(|i| serde_json::to_string(i).unwrap())
            .collect::<Vec<_>>()
    };
    assert!(keys(&aust.selections) == [3, 5, 6, 9, 10, 12]);
    assert!(ij(5) == [ij(3)[..1].to_vec(), ij(12)[..1].to_vec()].concat());
    let fare = lowered(fx!("4eb813fd-2d5a-4b02-8193-662681ef4e7d"))
        .modal_spell
        .unwrap();
    assert!((fare.min, fare.max, fare.selections.len()) == (1, 4, 15));

    let beh_raw = fx!("076cf4f1-b3d4-4175-b976-938ad851cc0e");
    let beh = lowered(beh_raw);
    beh.validate().unwrap();
    let t = &beh.triggered[0];
    let tm = t.modal.as_ref().unwrap();
    assert!(
        beh.modal_spell.is_none()
            && t.program.targets.is_empty()
            && t.program.instructions.is_empty()
    );
    assert!(t.condition == TriggerCondition::on(kir::EventPattern::self_enters()));
    assert!(
        keys(&tm.selections) == [1, 2]
            && [
                tm.selections[&1].targets.len(),
                tm.selections[&2].targets.len()
            ] == [1, 0]
    );
    let recount = changed(beh_raw, |r| {
        let ab = r["faces"][0]["result"]["abilities"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|a| a["kind"] == "triggered")
            .unwrap();
        ab["effects"][0]["steps"][0]["count"] = json!({"exactly": 2});
    });
    assert!(reason(&recount) == "verb:modal:count_disagrees_with_print");

    let crater = lowered(fx!("1962d9b3-f057-4d2c-9c5b-386d9a66148a"));
    let modes = &crater.activated[0].modal.as_ref().unwrap().selections;
    let [target] = modes[&2].targets.as_slice() else {
        panic!("expected one destruction target");
    };
    let filter = target.filter.as_ref().unwrap();
    assert!(
        keys(modes) == [1, 2]
            && matches!(modes[&1].instructions[0].verb(), Some(Verb::Damage { .. }))
    );
    assert!(matches!(
        modes[&2].instructions[0].verb(),
        Some(Verb::Destroy { .. })
    ));
    assert_eq!(filter.non_types, [CardKind::Land]);
    assert_eq!(
        filter.predicate.as_ref().unwrap().0,
        [Color::W, Color::U, Color::B, Color::R, Color::G]
            .map(|color| kir::Atom::NotColor { color })
    );

    let drown_raw = fx!("d3cec4b5-bc93-44a2-a29d-3478f0a5dac6");
    let drown = lowered(drown_raw);
    drown.validate().unwrap();
    let dm = drown.modal_spell.unwrap();
    let rc = dm.conditional_count.as_ref().unwrap();
    assert!(
        (
            dm.min,
            dm.max,
            rc.min,
            rc.max,
            dm.selections[&3].instructions.len()
        ) == (1, 1, 1, 2, 2)
    );
    assert!(!dm.allows_selection(3, false) && dm.allows_selection(3, true));
    let bad_f = changed(drown_raw, |r| {
        r["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0]["options"][1]["effects"]
            [0]["steps"][0]["amount"] = json!({"amount": "x"});
    });
    let r = blockers(accepted_manifest(CURRENT).unwrap(), &bad_f)
        .card
        .unwrap()
        .reason;
    assert!(r.starts_with("account:printed:count:"));

    for edit in [
        (|d: &mut Definition| {
            d.triggered[0].program = d.triggered[0].modal.as_ref().unwrap().selections[&2].clone()
        }) as fn(&mut Definition),
        |d| _ = d.triggered[0].modal.as_mut().unwrap().selections.remove(&2),
        |d| d.triggered[0].modal.as_mut().unwrap().source_block += 1,
    ] {
        let mut d = beh.clone();
        edit(&mut d);
        assert!(d.validate().is_err());
    }

    let as_act = |cost: Vec<CostTerm<mtg_contracts::ManaCost, kir::Amount>>, zone| {
        let mut d = beh.clone();
        let t = d.triggered.remove(0);
        d.activated.push(ActivatedAbility {
            keyword: None,
            name: None,
            functioning_zone: zone,
            x_mana: 0,
            hybrid_mana: vec![],
            restriction: None,
            cost: ActivationCost(cost),
            program: t.program,
            modal: t.modal,
            cost_changes: vec![],
        });
        if let Some(l) = &mut d.source_labels {
            l.activated = std::mem::take(&mut l.triggered);
        }
        d.capabilities = d.requirements();
        d.validate()
    };
    let mana = vec![CostTerm::Mana {
        cost: ManaCost {
            generic: 1.into(),
            colored: vec![],
        },
    }];
    let sac = CostTerm::Object {
        cost: ObjectCost::Source {
            action: ChosenCostAction::Sacrifice,
        },
    };
    let ch = CostTerm::Object {
        cost: ObjectCost::Chosen(ChosenObjectCost {
            action: ChosenCostAction::Sacrifice,
            count: CostQuantity::fixed(1),
            filter: Pred::default(),
            another: true,
            minimum_power: None,
        }),
    };
    assert!(as_act(mana.clone(), FunctioningZone::Battlefield).is_ok());
    assert!(as_act(mana, FunctioningZone::Hand).is_err());
    assert!(
        as_act(
            vec![
                CostTerm::TapSource,
                CostTerm::PayLife {
                    amount: kir::Amount::fixed(1)
                },
                sac.clone()
            ],
            FunctioningZone::Battlefield
        )
        .is_ok()
    );
    assert!(as_act(vec![sac.clone(), sac.clone()], FunctioningZone::Battlefield).is_err());
    assert!(as_act(vec![sac, ch], FunctioningZone::Battlefield).is_err());
}
