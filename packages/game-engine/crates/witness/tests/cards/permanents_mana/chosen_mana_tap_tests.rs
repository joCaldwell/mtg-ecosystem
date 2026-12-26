//! Chosen mana tap costs, cohort taps, Relic of Legends written taps, and Baylen reuse.
//! CR 302.6, 601.2g-h, 602.2b, 605.3a-b, 734.1.
use super::*;
use crate::payment_advice::advice;
use mtg_core::mana_advice::PaymentAdvice;
use mtg_witness::{check, exec, record, setup};

#[path = "chosen_mana_sacrifice_tests.rs"]
mod chosen_mana_sacrifice_tests;

const SENTINEL: &str = record!("e2f98813-4f39-4135-b05b-407e9eb797f6");
const RELIC: &str = record!("4d9554de-c005-41ab-a941-39328ebff9de");
const MINES: &str = record!("583cdebe-0195-45be-bd2e-5765f07cb902");
const HERITAGE: &str = record!("0b7f9c71-6f3c-4056-9bed-04b9f2296f3b");
const BAYLEN: &str = record!("73dc28a7-37ac-4b16-aa00-967c9c44d979");
const DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const COOKBOOK: &str = record!("37d5c720-d090-44bc-91df-0a7bab79a03e");
const FOUNTAIN: &str = record!("abfa5753-8c02-4e2f-8f98-b0636907293a");
const ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const EFFORT: &str = record!("a97e760a-99c8-47ea-a875-451aca913ee7");

fn choose_ability(g: &mut Game, index: u32) {
    let d = g.req();
    let ab = Candidate::ManaAbility {
        ability: mtg_core::ManaAbilityIdentity::Printed { index },
    };
    g.reply(&d, d.pick_one(&ab).unwrap());
}

fn offer_taps(g: &mut Game, objs: &[ObjectId]) {
    let d = g.req();
    assert_eq!(
        d.reason,
        Reason::ChosenObjectCost {
            action: CostChoiceAction::Tap
        }
    );
    assert_restorable(g);
    assert_eq!(
        d.candidates,
        objs.iter()
            .map(|&object| Candidate::Object { object })
            .collect::<Vec<_>>()
    );
}

fn forge_activation(g: &Game, edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut snap: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    edit(&mut snap["state"]["frame"]["activation"]);
    snap["state_sha256"] = mtg_contracts::digest(&snap["state"]).unwrap().into();
    Game::restore(g.prepared.as_ref().clone(), &snap.to_string())
        .err()
        .expect("forged restored")
}

fn forge_order(g: &Game, selected: &[ObjectId]) -> String {
    forge_activation(g, |a| {
        a["stage"] = serde_json::json!("order");
        a["order"] = serde_json::json!({"spending": [], "selected": selected, "order": null});
    })
}

fn forged_relic_receipts_reject(g: &Game, helper: ObjectId) {
    let edit = |forge: &dyn Fn(&mut mtg_core::ManaActivationReceipt), board: &dyn Fn(&mut Game)| {
        let mut f = g.fork();
        let (Frame::Mana { cast } | Frame::Payment { cast, .. }) = &mut f.state.rules.frame else {
            panic!()
        };
        let r = cast
            .mana_activations
            .iter_mut()
            .find(|a| a.written_taps.iter().any(|t| t.object == helper))
            .unwrap();
        assert_eq!(r.written_taps.len(), 1);
        forge(r);
        board(&mut f);
        let err = f.validate_state().unwrap_err();
        let mut snap: serde_json::Value = serde_json::from_str(&f.snapshot().unwrap()).unwrap();
        snap["state_sha256"] = mtg_contracts::digest(&snap["state"]).unwrap().into();
        assert_eq!(
            Game::restore(f.prepared.as_ref().clone(), &snap.to_string()).err(),
            Some(err.clone())
        );
        assert_eq!(err, "mana receipt ability evidence");
    };
    let (bears, before) = (g.obj(4), g.object_before(g.obj(4)).unwrap());
    edit(
        &|r| {
            r.written_taps[0].object = bears;
            r.written_taps[0].before = Some(Box::new(before.clone()));
        },
        &|g| {
            g.state.rules.objects.get_mut(&CardId(4)).unwrap().tapped = true;
            g.state.rules.objects.get_mut(&helper.card).unwrap().tapped = false;
        },
    );
    edit(
        &|r| r.ability = mtg_core::ManaAbilityIdentity::Printed { index: 0 },
        &|_| {},
    );
}

/// CR 302.6, 601.2h, 605.3b, 734.1: Jaspera Sentinel reversal & self-exclusion, Relic of Legends
/// written taps & forged receipts, Heritage Druid cohort, and Baylen token-tap reuse.
#[test]
fn chosen_mana_tap_reversal_relic_heritage_and_baylen() {
    let mut g = setup(
        &[SENTINEL],
        "any; 0B Jaspera Sentinel; 0H Llanowar Elves; 0B Forest; 1B Llanowar Elves; 0H Colossal Dreadmaw; libs Forest*4",
    );
    check(&g, "can_mana 0=n");
    exec(&mut g, "play 1 pay=2 check");
    assert!(!g.state.rules.objects[&CardId(1)].attack_ready);
    exec(&mut g, "cast 4; mana 0");
    let elf = g.obj(1);
    offer_taps(&mut g, &[elf]);
    check(&g, "tap 0=n; tap 1=n");
    exec(&mut g, "pickc 1; req; restore");
    check(&g, "tap 0=y; tap 1=y");
    exec(&mut g, "col G; req");
    check(&g, "mana 0=G:1");
    exec(&mut g, "finish_undo; req; recover");
    check(&g, "tap 0=n; tap 1=n; tap 2=y; stack=0; mana 0=-");

    let mut g = setup(
        &[SENTINEL],
        "any; 0B Jaspera Sentinel; 0B Llanowar Elves; libs Forest*4",
    );
    exec(&mut g, "mana 0");
    let elf = g.obj(1);
    offer_taps(&mut g, &[elf]);
    assert!(forge_order(&g, &[g.obj(0)]).contains("unpayable chosen mana cost"));

    for nested in [false, true] {
        let mut g = setup(
            &[RELIC, MINES],
            "any; empty; 0B Relic of Legends; 0H Isamaru, Hound of Konda; 0B Plains; 0B Mines of Moria; 0B Grizzly Bears; 1B Isamaru, Hound of Konda; 0H Colossal Dreadmaw",
        );
        exec(&mut g, "play 1 pay=2 check");
        let helper = g.obj(1);
        assert!(!g.current(helper).unwrap().attack_ready);
        exec(&mut g, "mana 0");
        choose_ability(&mut g, 0);
        exec(&mut g, "col G");
        if nested {
            exec(&mut g, "cast 6");
        }
        exec(&mut g, "mana 0");
        choose_ability(&mut g, 1);
        offer_taps(&mut g, &[helper]);
        check(&g, "tap 0=y");
        exec(&mut g, "pickc 1; restore; col U; req");
        check(&g, "tap 1=y; mana 0=G:1,U:1; can_mana 0=n");
        if nested {
            forged_relic_receipts_reject(&g, helper);
            exec(&mut g, "finish_undo; req");
            check(&g, "tap 0=y; tap 1=n; mana 0=G:1");
        }
        exec(&mut g, "recover");
    }

    // Heritage Druid takes its three Elves in one pick, in any order; forged stages and orders
    // are refused, and a concession asks again.
    let mut g = setup(
        &[HERITAGE],
        "any; 0B Heritage Druid; 1>0B Llanowar Elves; 0B Llanowar Elves; 0H Llanowar Elves; 0B Forest; 2B Llanowar Elves; 0B Llanowar Elves; libs Forest*4",
    );
    exec(&mut g, "mana 6; play 3 pay=- check");
    let [src, stolen, ready, new_elf] = [0, 1, 2, 3].map(|i| g.obj(i));
    assert!(!g.current(new_elf).unwrap().attack_ready);
    exec(&mut g, "mana 0");
    offer_taps(&mut g, &[new_elf, src, stolen, ready]);
    forge_activation(&g, |a| a["stage"] = serde_json::json!("payment"));
    for selected in [&[stolen][..], &[ready, stolen, src]] {
        assert!(forge_order(&g, selected).contains("unpayable chosen mana cost"));
    }

    let mut done = g.fork();
    exec(&mut done, "pickc 2,3,1; req; restore");
    check(&done, "mana 0=G:3; tap 1=y; tap 3=y; tap 0=n");

    exec(&mut g, "concede 1");
    offer_taps(&mut g, &[new_elf, src, ready]);
    exec(&mut g, "pickc 0,2,3; req; restore");
    check(&g, "mana 0=G:3; tap 0=y");

    // Baylen token taps across draw (3), counters (4), and mana (2+2, the last two by Auto).
    let mut g = setup(
        &[BAYLEN, DRAGON, COOKBOOK, FOUNTAIN],
        "any; 0B Baylen, the Haymaker; 0H Rapacious Dragon; 0B The Underworld Cookbook; 0H Grizzly Bears; 0H Blood Fountain; 0B Swamp; 0H Llanowar Elves; 0H Colossal Dreadmaw; 0B Mountain*5; libs Forest*4",
    );
    exec(
        &mut g,
        "act 2; pickc 3; settle; play 1 pay=8,9,10,11,12 check; play 4 pay=5 check",
    );

    let mut draw = g.fork();
    exec(&mut draw, "act 0.0; req; restore; pickc T0,T1,T2; settle");
    check(&draw, "lib 0=3; can_mana 0=n");

    let mut ctrs = g.fork();
    exec(
        &mut ctrs,
        "act 0.1; req; restore; pickc T0,T1,T2,T3; settle",
    );
    check(&ctrs, "ctr 0:+1=3; has_kw 0=trample");

    let mut adv = g.fork();
    exec(&mut adv, "mana 0; pickc T1,T2; col U; req; cast 6; req");
    // Auto taps the two tokens that are left.
    let view = adv.observe_seat(0);
    let Some(PaymentAdvice::Plan { activations, .. }) = advice(&adv, &view) else {
        panic!("expected plan")
    };
    assert!(matches!(&activations[..], [baylen] if baylen.takes.len() == 2));
    exec(&mut adv, "mana 0; pickc T0,T3; col G; req; pay -; settle");
    check(&adv, "zone 6=B");

    // CR 601.2g-h: escalating twice still needs two of Baylen and the two Soldiers untapped, so
    // his mana may tap one Soldier beside the Food, never both.
    let mut g = setup(
        &[BAYLEN, COOKBOOK, ALARM, EFFORT],
        "any; 0B Baylen, the Haymaker; 0H Raise the Alarm; 0B The Underworld Cookbook; 0H Grizzly Bears; 0H Collective Effort; 1B Colossal Dreadmaw; 1B Glorious Anthem; 0B Plains*4; libs Forest*4",
    );
    exec(
        &mut g,
        "act 2; pickc 3; settle; play 1 pay=7,8 check; cast 4; mode 0,1,2; t 5 | 6 | p0; mana 9; mana 10; mana 0; req; restore",
    );
    let d = g.req();
    let Shape::Pick { slots, rules } = &d.shape else {
        panic!("{:?}", d.shape)
    };
    assert_eq!((slots[0].min, slots[0].max), (2, 2));
    assert_eq!(
        rules[..],
        [JointRule::WeightAtLeast {
            weights: [0, -1, -1].map(Quantity::from).into(),
            min: Quantity::from(-1),
        }]
    );
    let both = Answer::Pick {
        picks: vec![vec![1, 2]],
    };
    assert!(d.check(&both).is_err());
    exec(
        &mut g,
        "pickc T2,T0; col W; req; finish; pickc 0,T1; settle",
    );
    check(&g, "zone 4=G0; zone 5=G1; zone 6=G1");
}
