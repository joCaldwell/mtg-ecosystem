//! CR 111.7, 302.6, 400.2–3, 601.2c/g–h, 602.2b, 701.9/13/26: chosen-object payments and receipts.
use super::*;
use mtg_witness::{check, exec, reject_forged, setup};

const HOUNDS: &str = record!("0184d74b-e9aa-4b5a-8db0-b15cecbc17fb");
const CLOCK: &str = record!("5d0f4665-aa10-4251-b590-129b59274fb3");
const MINES: &str = record!("583cdebe-0195-45be-bd2e-5765f07cb902");
const EVANGEL: &str = record!("4a2fea39-99d6-4766-9f2c-0a63925349cb");
const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const INFESTATION: &str = record!("bdce1af0-3643-4e77-88f9-320206a191d4");

fn reason(action: ChosenCostAction) -> Reason<Rules> {
    Reason::ChosenObjectCost {
        action: action.into(),
    }
}

#[test]
fn chosen_discard_costs_stay_private_until_completion_and_reject_forged_order() {
    // Vampire Hounds: needs creature card; choice stays private until paid, rejects wrong seat, pumps to 4/4.
    for with_creature in [false, true] {
        let mut g = setup(
            &[HOUNDS],
            &format!(
                "profile=r4-cost-witness; 0B Vampire Hounds; 0H Island; 1H Grizzly Bears{}; empty",
                if with_creature {
                    "; 0H Colossal Dreadmaw"
                } else {
                    ""
                }
            ),
        );
        if !with_creature {
            check(&g, "can_act 0=n");
            continue;
        }
        let discard = g.obj(3);
        let id = g.state.rules.cards[&discard.card].oracle_id.clone();
        let shown = |g: &Game| {
            g.observe_seat(1)
                .view
                .objects
                .iter()
                .any(|o| o.oracle_id == id)
        };
        exec(&mut g, "act 0");
        let d = g.expect_decision(0, reason(ChosenCostAction::Discard));
        assert!(
            d.objects_offered() == [discard] && g.observe_seat(1).decision.is_none() && !shown(&g)
        );
        let ans = d.pick_one(&Candidate::Object { object: discard }).unwrap();
        assert!(g.respond(PlayerId(1), d.id, ans.clone()).is_err());
        g.reply(&d, ans);
        assert!(!shown(&g));
        exec(
            &mut g,
            "req; chk reason=0:Priority; chk zone 3=G0; chk zone 1=H0",
        );
        assert!(shown(&g));
        exec(&mut g, "recover; settle; recover; chk pt 0=4/4");
    }

    // Zombie Infestation: discard 2 sequentially, prefix private, rejects forged progress & stack chosen_payment swap.
    {
        let mut g = setup(
            &[INFESTATION],
            "profile=r4-cost-witness; 0B Zombie Infestation; 0H Forest*3; empty",
        );
        let source = serde_json::to_value(g.obj(0)).unwrap();
        exec(
            &mut g,
            "act 0; req; chk reason=0:ChosenObjectCost; chk offer_objs=1,2,3; pickc 2; req; chk reason=0:ChosenObjectCost; chk offer_objs=1,3; chk hand 0=3; chk private 0=0",
        );
        let tamper = |s: &mut serde_json::Value| s["frame"]["selected"] = vec![source].into();
        reject_forged(&g, tamper, "chosen-object cost progress");
        exec(
            &mut g,
            "recover; pickc 3; req; chk reason=0:Priority; chk hand 0=1; chk zone 2=G0; chk zone 3=G0",
        );
        let swap = |s: &mut serde_json::Value| {
            s["stack"][0]["chosen_payment"]
                .as_array_mut()
                .unwrap()
                .swap(0, 1)
        };
        reject_forged(&g, swap, "count or order");
        exec(&mut g, "settle; recover; chk tok 0=1");
    }
}

#[test]
fn chosen_tap_and_graveyard_exile_costs_and_outcome_validation() {
    // Clock of Omens: targets first, taps 2 artifacts, rejects forged untap, second activation untaps paid object.
    let mut g = setup(
        &[CLOCK],
        "profile=r4-cost-witness; unstarted; 0B Clock of Omens; 0B Wooden Sphere; 0B Pristine Talisman; 0B Sol Ring; 1B Wooden Sphere; empty",
    );
    exec(
        &mut g,
        "act 0; req; chk reason=Targets; t 4; req; chk reason=0:ChosenObjectCost; chk offer_objs=0,1,2,3; pickc 1; req; chk offer_objs=0,2,3; chk tap 1=n; pickc 2; req; chk reason=0:Priority; chk tap 1=y; chk tap 2=y",
    );
    let untap = |s: &mut serde_json::Value| s["objects"]["1"]["tapped"] = false.into();
    reject_forged(&g, untap, "chosen-object cost outcome");
    exec(
        &mut g,
        "act 0; t 1; req; chk offer_objs=0,3; pickc 0; req; chk offer_objs=3; pickc 3; req; chk can_act 0=n; pass 4; req; chk stack=1; chk tap 1=n; restore; settle",
    );

    // Selesnya Evangel: {T} + tap another creature must be distinct and recheck after mana payment.
    for mana_uses_elves in [false, true] {
        let mut g = setup(
            &[EVANGEL],
            "profile=r4-cost-witness; unstarted; 0B Selesnya Evangel; 0B Forest; 0B Llanowar Elves; empty",
        );
        exec(
            &mut g,
            if mana_uses_elves {
                "act 0; pay 2; req; chk reason=0:Priority; chk stack=0; chk tap 2=n; chk tap 0=n; chk mana 0=-; recover; chk tok 0=0"
            } else {
                "act 0; pay 1; req; chk reason=0:ChosenObjectCost; chk offer_objs=2; chk tap 0=n; chk tap 1=y; pickc 2; req; chk reason=0:Priority; chk tap 2=y; chk tap 0=y; settle; recover; chk tok 0=1"
            },
        );
    }

    // Mines of Moria: exile 3 own graveyard cards after mana, rejects forged progress & outcome.
    let mut g = setup(
        &[MINES],
        "profile=r4-cost-witness; 0B Mines of Moria; 0B Mountain*4; 0G Island; 0G Forest; 0G Plains; 1G Swamp; empty",
    );
    exec(
        &mut g,
        "act 0; pay 1..=4; req; chk reason=0:ChosenObjectCost; chk offer_objs=5,6,7; chk zone 5=G0; pickc 5; req; chk offer_objs=6,7; chk zone 5=G0; pickc 6; req; chk offer_objs=7; chk zone 5=G0",
    );
    let swap =
        |s: &mut serde_json::Value| s["frame"]["selected"].as_array_mut().unwrap().swap(0, 1);
    reject_forged(&g, swap, "chosen-object cost progress");
    exec(
        &mut g,
        "pickc 7; req; chk reason=0:Priority; chk tap 0=y; chk zone 5=E; chk zone 6=E; chk zone 7=E; chk zone 8=G1; chk tok 0=0",
    );
    let moved = serde_json::to_value(g.obj(5)).unwrap();
    let zone = serde_json::to_value(Zone::Graveyard { owner: PlayerId(0) }).unwrap();
    let unexile = |s: &mut serde_json::Value| {
        s["objects"]["5"]["zone"] = zone;
        s["graveyards"][0].as_array_mut().unwrap().push(moved);
    };
    reject_forged(&g, unexile, "chosen-object cost outcome");
    exec(&mut g, "settle; recover; chk tok 0=2");

    let g = run(
        &[record!("79b56cf8-d573-40cf-b797-6b4eef2bed23")],
        "any; 0B Sigarda, Heron's Grace; 0G Grizzly Bears; 0B Island*2; libs Forest*8",
        "act 0; pay 2,3; req; pickc 1; req",
        "zone 1=E",
    );
    let view = g.observe_seat(1).view;
    let bound = view.stack[0].bound.as_ref().unwrap();
    let exile = ChosenCostAction::EXILE_FROM_GRAVEYARD;
    assert_eq!(bound.action, Some(exile.into()));
    let bears = g.handle_for(PlayerId(1), g.obj(1)).unwrap();
    assert_eq!(bound.objects[0].current, Some(bears));

    // CR 111.7: the returned Treasure is gone when the pending activation is restored.
    let transmuter = record!("da46786e-28df-4638-ab3d-121011d2f150");
    for (returned, name, put, treasures) in [
        ("T0", "Treasure Token", 2, 1),
        ("0", "Master Transmuter", 0, 2),
    ] {
        let mut g = run(
            &[transmuter, RAPACIOUS_DRAGON],
            "0B Master Transmuter; 0H Rapacious Dragon; 0H Sol Ring; 0B Island; 0B Mountain*5; libs Island*6",
            &format!(
                "play 1 pay=4,5,6,7,8 check; chk can_act 0={{U}}, {{T}}, return an artifact: Put into play=-; act 0; pay 3; req; chk reason=0:ChosenObjectCost; pickc {returned}; req; chk reason=0:Priority"
            ),
            &format!("tok 0:Treasure Token={treasures}; zone {put}=H0"),
        );
        for step in ["", "restore"] {
            exec(&mut g, step);
            let view = g.observe_seat(1).view;
            let paid = view.stack[0].paid_costs.as_ref().unwrap();
            assert!(matches!(&paid.returned[..], [t] if t.name.as_deref() == Some(name)));
            assert!(view.stack[0].bound.is_none());
        }
        exec(&mut g, "choice; chk reason=0:ResolveCardChoice");
        exec(&mut g, &format!("pickc {put}; settle; chk zone {put}=B"));
    }
    // Both moves are costs. The targeted card returns only on resolution.
    let mut g = run(
        &[record!("a6708b11-1bcd-4208-a967-fe91f2e3313c")],
        "0B Recurring Nightmare; 0B Grizzly Bears; 0G Colossal Dreadmaw; libs Island*6",
        "act 0; t 2; req; chk reason=0:SacrificeCost; pickc 1; req; chk reason=0:Priority; \
         chk zone 0=H0; chk zone 1=G0",
        "zone 2=G0",
    );
    let view = g.observe_seat(1).view;
    let paid = view.stack[0].paid_costs.as_ref().unwrap();
    let returned = &paid.returned[0];
    assert_eq!(returned.name.as_deref(), Some("Recurring Nightmare"));
    assert_eq!(paid.sacrificed[0].name.as_deref(), Some("Grizzly Bears"));
    exec(&mut g, "settle; chk zone 2=B");
}

#[test]
fn announced_x_counts_chosen_object_costs() {
    // CR 107.3a, 601.2b, 602.2b: X counts the sacrificed objects, capped at the eligible ones.
    // Grim Hireling: no {X} mana; two Treasures from Rapacious Dragon pay X=2.
    let mut g = setup(
        &[
            record!("89738595-dafb-400a-bfba-91a53a37e717"),
            RAPACIOUS_DRAGON,
        ],
        "0B Grim Hireling; 0H Rapacious Dragon; 0B Mountain*5; 0B Swamp; 1B Grizzly Bears; libs Island*6",
    );
    exec(&mut g, "play 1 pay=2,3,4,5,6 check; act 0");
    let d = g.expect_decision(0, Reason::AnnounceX);
    assert!(matches!(&d.shape, Shape::Number { max: Some(max), .. } if *max == 2.into()));
    exec(
        &mut g,
        "x 2; t 8; pay 7; req; chk reason=0:SacrificeCost; pickc T0; req; pickc T1; req; chk reason=0:Priority; chk tok 0:Treasure Token=0; settle; chk zone 8=G1",
    );
    // Chatterfang adds a Squirrel per Treasure. The cost picks one at a time.
    run(
        &[
            record!("f15b3b76-d38a-48db-bb44-3296183c8641"),
            RAPACIOUS_DRAGON,
        ],
        "0B Chatterfang, Squirrel General; 0H Rapacious Dragon; 0B Mountain*5; 0B Swamp; 1B Grizzly Bears; libs Island*6",
        "play 1 pay=2..=6 check; act 0; x 2; t 8; pay 7; req",
        "reason=0:SacrificeCost; prompt 0=Sacrifice a Squirrel",
    );
    // Eliminate the Competition: an additional cost; X=2 sacrifices both own Bears, destroys two.
    let mut g = setup(
        &[record!("26e549c0-a08b-475b-9138-6dde175cdf55")],
        "0H Eliminate the Competition; 0B Swamp*5; 0B Grizzly Bears*3; 1B Grizzly Bears*2; libs Island*6",
    );
    // CR 601.2h: each step offers every unchosen Bear and counts the chosen ones.
    exec(
        &mut g,
        r#"cast 0; x 2; t 9,10; pay 1..=5; req; chk reason=0:SacrificeCost; chk offer_objs=6,7,8; chk progress 0={"chosen":0,"total":2}; pickc 8; req; chk offer_objs=6,7; chk progress 0={"chosen":1,"total":2}; pickc 6; req; chk reason=0:Priority; chk zone 6=G0; chk zone 7=B; chk zone 8=G0; settle; chk zone 9=G1; chk zone 10=G1"#,
    );
}
