//! CR 404.2, 601.2h, 608.2h, 616.1: activation cost ordering, coalescing, graveyard order, and replacement suspension.
use super::*;
use mtg_contracts::kir::{Amount, PlayerExpr, Verb};
use mtg_contracts::{
    ActivatedAbility, ActivationCost, ChosenCostAction, ChosenObjectCost, CostTerm,
    FunctioningZone, Instruction, ObjectCost, SpellProgram, SpellResolution, SpellTiming,
};
use mtg_witness::{check, exec, setup};

const SENTINEL: &str = record!("e2f98813-4f39-4135-b05b-407e9eb797f6");
const EMMARA: &str = record!("c65ba242-3369-48a9-864f-1b1f85238f67");
const POACHER: &str = record!("0287d541-3f73-4c8b-9a77-87f99898758d");
const MARAXUS: &str = record!("af4b67c5-53dc-4e4d-9ec4-fa51cc3cd49a");
const KRESH: &str = record!("6343cf6f-b1e3-49ce-8933-8fe6c9dc83f3");
const SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");
const SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");

fn order_costs(g: &mut Game, sac_first: bool) {
    let d = g.expect_decision(0, Reason::OrderCosts);
    assert_eq!(
        d.candidates,
        [
            Candidate::CostTerm { order: vec![0, 1] },
            Candidate::CostTerm { order: vec![1, 0] }
        ]
    );
    assert_recoverable((&*g).into());
    answer_candidate(g, &d, d.candidates[usize::from(sac_first)].clone());
}

#[test]
fn cost_ordering_changes_kresh_capture_coalesces_bears_and_replays_replacement() {
    // Quagmire Druid + Maraxus + Kresh: tap-then-sac vs sac-then-tap changes Maraxus's power captured by Kresh.
    for sac_first in [false, true] {
        let mut g = setup(
            &[QUAGMIRE_DRUID, MARAXUS, KRESH],
            "any; profile=r4-cost-witness; unstarted; 0B Quagmire Druid; 0B Forest; 0B Maraxus of Keld; 1B Kresh the Bloodbraided; 1B Glorious Anthem; empty",
        );
        exec(
            &mut g,
            "act 0; t 4; pay 1; req; chk reason=0:SacrificeCost; chk has_offer=2; pickc 2",
        );
        order_costs(&mut g, sac_first);
        check(&g, "tap 0=n; zone 2=B");
        exec(
            &mut g,
            "to_choice; chk reason=1:OptionalEffect; flag y; settle; recover",
        );
        check(&g, &format!("ctr 3:+1={}", if sac_first { 2 } else { 1 }));
    }

    // Bushmeat Poacher + Grizzly Bears: equivalent orders coalesce without OrderCosts prompt.
    let mut g = setup(
        &[POACHER, MARAXUS],
        "any; unstarted; 0B Bushmeat Poacher; 0B Forest; 0B Grizzly Bears; libs Island*2",
    );
    exec(
        &mut g,
        "act 0; pay 1; req; chk reason=0:SacrificeCost; chk has_offer=2; pickc 2; settle; recover; chk life 0=42; chk hand 0=1",
    );

    run(
        &[SENTINEL, EMMARA],
        "any; 0B Jaspera Sentinel; 0B Emmara, Soul of the Accord",
        "mana 0; pickc 1; chk reason=ManaColor; col G; req; chk mana 0=G:1; settle",
        "tok 0:Soldier Token=1",
    );
    // Kresh sees the same 2/2 Bears die in either order.
    run(
        &[QUAGMIRE_DRUID, KRESH],
        "any; unstarted; 0B Quagmire Druid; 0B Forest; 0B Grizzly Bears; 1B Kresh the Bloodbraided; 1B Glorious Anthem; empty",
        "act 0; t 4; pay 1; req; chk reason=0:SacrificeCost; pickc 2; to_choice; chk reason=1:OptionalEffect; flag y; settle",
        "ctr 3:+1=2",
    );

    // Synthetic discard + sacrifice: CR 601.2h/404.2 distinct graveyard orders.
    let mut cat = FixtureCatalog::Witness.get().clone();
    let art = cat
        .definitions
        .iter_mut()
        .find(|d| d.name == "Sol Ring")
        .unwrap();
    (art.source_labels, art.mana_abilities) = (None, vec![]);
    art.activated = vec![ActivatedAbility {
        keyword: None,
        name: None,
        x_mana: 0,
        functioning_zone: FunctioningZone::Battlefield,
        hybrid_mana: vec![],
        restriction: None,
        cost: ActivationCost(vec![
            CostTerm::Mana {
                cost: ManaCost {
                    generic: 1.into(),
                    colored: vec![],
                },
            },
            CostTerm::TapSource,
            CostTerm::Object {
                cost: ObjectCost::Chosen(ChosenObjectCost {
                    action: ChosenCostAction::Discard,
                    filter: Default::default(),
                    count: mtg_contracts::CostQuantity::fixed(1),
                    minimum_power: None,
                    another: false,
                }),
            },
            CostTerm::Object {
                cost: ObjectCost::Source {
                    action: ChosenCostAction::Sacrifice,
                },
            },
        ]),
        program: SpellProgram {
            functioning_zone: FunctioningZone::Stack,
            timing: SpellTiming::Instant,
            resolution: SpellResolution::Instructions,
            optional_additional_costs: vec![],
            additional_costs: vec![],
            variable_target_count: None,
            division: None,
            targets: vec![],
            instructions: vec![Instruction::act(
                Verb::Draw {
                    player: PlayerExpr::you(Context::Activated),
                    amount: Amount::fixed(1),
                },
                0,
            )],
        },
        modal: None,
        cost_changes: vec![],
    }];
    art.capabilities = art.requirements();
    art.validate().unwrap();
    let base = Board::from_catalog(cat, "r4-cost-witness")
        .battlefield(0, "Sol Ring")
        .battlefield(0, "Forest")
        .hand(0, "Grizzly Bears")
        .libraries("Island", 2)
        .start();
    for (order, pile) in [(vec![0, 1, 2], [2, 0]), (vec![0, 2, 1], [0, 2])] {
        let mut g = base.fork();
        exec(
            &mut g,
            "act 0; pay 1; req; chk reason=0:ChosenObjectCost; chk has_offer=2; pickc 2",
        );
        let d = g.expect_decision(0, Reason::OrderCosts);
        let ans = d.pick_one(&Candidate::CostTerm { order }).unwrap();
        g.reply(&d, ans);
        exec(&mut g, "req");
        let view = g.observe_seat(0).view;
        assert!(
            matches!(view.stack[0].paid_costs.as_ref().unwrap().sacrificed.as_slice(), [ring] if ring.name.as_deref() == Some("Sol Ring"))
        );
        exec(&mut g, "settle; recover; chk hand 0=1");
        assert_eq!(g.state.rules.graveyards[0], pile.map(|c| g.obj(c)));
    }

    // CR 616.1: replacement suspension mid-sacrifice keeps source untapped, Maraxus on battlefield, mana unspent, and replays after restore.
    let mut g = setup(
        &[POACHER, MARAXUS, SCALES, SEASON],
        "any; profile=r4-cost-witness; unstarted; 0B Bushmeat Poacher; 0B Forest; 0B Maraxus of Keld; 0B Hardened Scales; 0B Doubling Season; libs Island*2",
    );
    let subject = g.obj(2);
    with_sacrifice_replacement(subject, || {
        exec(
            &mut g,
            "act 0; pay 1; req; chk reason=0:SacrificeCost; chk has_offer=2; pickc 2",
        );
        order_costs(&mut g, false);
        let d = g.expect_decision(
            0,
            Reason::Replacement {
                affected: Some(TargetEntity::Object { object: subject }),
            },
        );
        exec(&mut g, "recover; chk tap 0=n; chk zone 2=B; chk mana 0=G:1");
        g = restore_snapshot(&g, &g.snapshot().unwrap());
        let scales = g.obj(3);
        answer_candidate(
            &mut g,
            &d,
            Candidate::Replacement {
                choice: ReplacementOption::Source { object: scales },
            },
        );
        exec(
            &mut g,
            "settle; recover; chk tap 0=y; chk zone 2=G0; chk life 0=41; chk hand 0=1; chk mana 0=-",
        );
    });
}
