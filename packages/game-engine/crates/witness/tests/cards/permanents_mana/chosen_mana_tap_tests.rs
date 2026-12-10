//! Chosen mana tap costs, cohort taps, Relic of Legends written taps, and Baylen reuse.
//! CR 302.6, 601.2h, 602.2b, 605.3a-b, 734.1.
use super::*;
use mtg_contracts::{Capability, ChosenCostAction};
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

fn begin(g: &mut Game, payment: bool) {
    let obj = g.obj(0);
    let d = g.req();
    let ans = if payment {
        let source = d
            .index(&Candidate::Action {
                action: Action::ActivateMana { object: obj },
            })
            .unwrap();
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        }
    } else {
        d.activate_mana(obj)
    };
    g.reply(&d, ans);
}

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
            action: ChosenCostAction::Tap.into()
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

fn pick_taps(g: &mut Game, objs: &[ObjectId]) {
    for &obj in objs {
        assert_eq!(
            g.req().reason,
            Reason::ChosenObjectCost {
                action: ChosenCostAction::Tap.into()
            }
        );
        assert_restorable(g);
        Driver::pick_object(g, obj);
    }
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
        a.as_object_mut().unwrap().remove("chosen_prefix");
        a["stage"] = serde_json::json!("order");
        a["order"] = serde_json::json!({"spending": {}, "restricted": [], "selected": selected, "order": null});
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
    let def = mtg_witness::lower(SENTINEL);
    assert!(
        def.capabilities.contains(&Capability::ChosenObjectCostV1)
            && def
                .mana_abilities
                .iter()
                .any(|a| a.costs.chosen().is_some())
    );

    let mut g = setup(
        &[SENTINEL],
        "any; 0B Jaspera Sentinel; 0H Llanowar Elves; 0B Forest; 1B Llanowar Elves; 0H Colossal Dreadmaw; libs Forest*4",
    );
    check(&g, "can_mana 0=n");
    exec(&mut g, "play 1 pay=2 check");
    assert!(!g.state.rules.objects[&CardId(1)].attack_ready);
    exec(&mut g, "cast 4");
    begin(&mut g, true);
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
    begin(&mut g, false);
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
        begin(&mut g, false);
        choose_ability(&mut g, 0);
        exec(&mut g, "col G");
        if nested {
            exec(&mut g, "cast 6");
        }
        begin(&mut g, nested);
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

    // Heritage Druid fixed 3-Elf cohort, forged prefix/stage/order rejections, and restart on concession.
    let mut g = setup(
        &[HERITAGE],
        "any; 0B Heritage Druid; 1>0B Llanowar Elves; 0B Llanowar Elves; 0H Llanowar Elves; 0B Forest; 2B Llanowar Elves; 0B Llanowar Elves; libs Forest*4",
    );
    exec(&mut g, "mana 6; play 3 pay=- check");
    let [src, stolen, ready, new_elf] = [0, 1, 2, 3].map(|i| g.obj(i));
    assert!(!g.current(new_elf).unwrap().attack_ready);
    begin(&mut g, false);
    offer_taps(&mut g, &[src, stolen]);
    Driver::pick_object(&mut g, stolen);
    offer_taps(&mut g, &[ready]);
    forge_activation(&g, |a| {
        a["chosen_prefix"] = serde_json::json!([stolen, ready, new_elf])
    });
    forge_activation(&g, |a| a["chosen_prefix"] = serde_json::json!([g.obj(5)]));
    forge_activation(&g, |a| {
        a["chosen_prefix"][0]["incarnation"] = serde_json::json!(99)
    });
    forge_activation(&g, |a| a["stage"] = serde_json::json!("payment"));
    forge_activation(
        &g,
        |a| a["order"] = serde_json::json!({"spending": {}, "restricted": [], "selected": [stolen], "order": null}),
    );
    assert!(forge_order(&g, &[stolen]).contains("unpayable chosen mana cost"));

    let mut done = g.fork();
    exec(&mut done, "pickc 2");
    offer_taps(&mut done, &[new_elf]);
    exec(&mut done, "pickc 3; req; restore");
    check(&done, "mana 0=G:3; tap 1=y; tap 3=y; tap 0=n");

    exec(&mut g, "concede 1");
    for (o, c) in [(src, 0), (ready, 2), (new_elf, 3)] {
        offer_taps(&mut g, &[o]);
        exec(&mut g, &format!("pickc {c}"));
    }
    exec(&mut g, "req; restore");
    check(&g, "mana 0=G:3; tap 0=y");

    // Baylen token taps across draw (3), counters (4), and mana (2+2 + no advice).
    let mut g = setup(
        &[BAYLEN, DRAGON, COOKBOOK, FOUNTAIN],
        "any; 0B Baylen, the Haymaker; 0H Rapacious Dragon; 0B The Underworld Cookbook; 0H Grizzly Bears; 0H Blood Fountain; 0B Swamp; 0H Llanowar Elves; 0H Colossal Dreadmaw; 0B Mountain*5; libs Forest*4",
    );
    exec(
        &mut g,
        "act 2; pickc 3; settle; play 1 pay=8,9,10,11,12 check; play 4 pay=5 check",
    );
    let toks: [ObjectId; 4] = g
        .state
        .rules
        .tokens
        .keys()
        .map(|&c| g.object_id(c).unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();

    let mut draw = g.fork();
    let lib0 = draw.state.rules.libraries[&PlayerId(0)].len();
    exec(&mut draw, "act 0.0");
    pick_taps(&mut draw, &toks[..3]);
    exec(&mut draw, "settle");
    assert_eq!(draw.state.rules.libraries[&PlayerId(0)].len() + 1, lib0);
    check(&draw, "can_mana 0=n");

    let mut ctrs = g.fork();
    exec(&mut ctrs, "act 0.1");
    pick_taps(&mut ctrs, &toks);
    exec(&mut ctrs, "settle");
    check(&ctrs, "ctr 0:+1=3; has_kw 0=trample");

    let mut adv = g.fork();
    begin(&mut adv, false);
    pick_taps(&mut adv, &toks[1..3]);
    exec(&mut adv, "col U; req; cast 6; req");
    crate::payment_advice::assert_no_advice(&adv, PlayerId(0));
    begin(&mut adv, true);
    pick_taps(&mut adv, &[toks[0], toks[3]]);
    exec(&mut adv, "col G; req; pay -; settle");
    check(&adv, "zone 6=B");
}
