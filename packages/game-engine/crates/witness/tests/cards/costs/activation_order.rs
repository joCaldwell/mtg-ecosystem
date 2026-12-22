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
        exec(
            &mut g,
            "req; chk receipt 1=sacrifice:src|discard:~Grizzly Bears",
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

/// CR 113.7a, 201.5c, 601.2h, 602.1a: each printed term is paid by the
/// activator before the effect resolves, including a granted ability's costs.
#[test]
fn joined_named_and_quoted_activation_costs() {
    use crate::granted_activated::{act_grant, grant_of};

    run(
        &[record!("be6155de-c5b2-415c-ad83-142f9926462a")],
        "any; 0B Khalni Heart Expedition; 0H Forest*3; libs Island*6",
        "land 1; choice; chk prompt 0=Put a counter on it?; opt y; settle; to_main 0; land 2; choice; opt y; settle; chk ctr 0:quest=2; chk can_act 0=n; \
         to_main 0; land 3; choice; opt y; settle; chk ctr 0:quest=3; chk can_act 0=Remove 3 quest counters, sacrifice this: Search library=-; act 0; req; chk reason=0:Priority; chk zone 0=G0; chk receipt 1=sacrifice:src|remove:3 quest; choice",
        "reason=0:SearchLibrary",
    );
    run(
        &[
            record!("ac830812-2f33-4f9e-ba3a-ea665989011c"),
            record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
        ],
        "any; 0B Paladin Danse, Steel Maverick; 0B Ornithopter; 0B Kamahl, Pit Fighter; 0B Grizzly Bears",
        "chk can_act 0=Exile this: Give indestructible=-; act 0; req; chk stack=1; chk zone 0=E; chk receipt 1={exile:{from:battlefield}}:src; settle",
        "has_kw 1=indestructible; has_kw 2=indestructible; no_kw 3=indestructible",
    );
    // Glass-Cast Heart is no Blood token, so it needs thirteen beside itself.
    let mut g = setup(
        &[
            record!("3edd6272-20fa-4c3a-bf34-2f253cc8ac9e"),
            record!("abfa5753-8c02-4e2f-8f98-b0636907293a"),
        ],
        "any; 0B Glass-Cast Heart; 0H Blood Fountain*13; 0B Swamp*15",
    );
    for fountain in 1..=13 {
        check(&g, "can_act 0.1=n");
        exec(
            &mut g,
            &format!("play {fountain} pay={} check", fountain + 13),
        );
    }
    exec(
        &mut g,
        "act 0.1; pay 27,28; req; chk offer_count=13; recover; \
         pickc T0,T1,T2,T3,T4,T5,T6,T7,T8,T9,T10,T11,T12; req; chk reason=0:OrderCosts; pick 0; req; restore; settle",
    );
    check(&g, "zone 0=G0; tok 0=0; life 0=53; life 1=27; life 3=27");
    let mut g = setup(
        &[
            record!("739ad367-a4ff-4779-8888-3c27f0f60253"),
            record!("06e0459f-d691-4470-884a-27c09b6612d2"),
        ],
        "any; 0B Hollowhead Sliver; 0B Muscle Sliver; 0H Forest; 0H Unsummon; 0B Island; 0L Mountain",
    );
    let candidate = Candidate::Action {
        action: act_grant(g.obj(1), grant_of(&g, 0)),
    };
    let d = g.req();
    let index = d.index(&candidate).unwrap();
    let labels = g.observe_seat(0).decision_context.unwrap().candidates;
    assert_eq!(
        labels[index as usize].text,
        "{T}, discard a card: Draw a card"
    );
    answer_candidate(&mut g, &d, candidate);
    exec(
        &mut g,
        "pickc 2; req; chk stack=1; chk tap 1=y; chk zone 2=G0; restore; play 3 t=0 pay=4 prio; settle",
    );
    check(&g, "zone 0=H0; zone 5=H0");
}
