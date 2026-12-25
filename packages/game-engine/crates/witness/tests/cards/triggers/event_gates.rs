//! Trigger event gates ("while"): single check at match (not rechecked on resolution), intervening
//! "if" recheck contrast, forged match_condition proof rejection, and grouped-damage per-group reads.
//! CR 301.7b, 509.3a, 510.3a, 603.2, 603.4, 603.10.
use super::*;
use mtg_witness::{check, exec, record, reject_forged, setup};

const RAVENING_WARG: &str = record!("8060d231-7477-441d-b249-8e75aa1d7791");
const HEIR_OF_THE_WILDS: &str = record!("35cb88aa-6ed9-4a2d-9bbc-5937e1df4f4a");
const BURNING_SUN_CAVALRY: &str = record!("9da7e8b5-887d-4174-b7aa-982fd052fcd1");
const SKYBOX_FERRY: &str = record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");
const EMBERWILDE_CAPTAIN: &str = record!("4f4ec0fa-fcaf-4dc2-9c67-ee7881f5f77d");
const THRONE_OF_THE_HIGH_CITY: &str = record!("9684447a-5955-4bc7-8ad0-8bb8b316873b");
const THORN: &str = record!("a7894a81-8c0a-4015-8bc1-2698cf5306d1");
const HEROES: &str = record!("9f2f12cc-0adb-482d-bbce-05e4ce8850c4");
const AUTOMATON: &str = record!("d50b1d2e-1825-432a-ab73-068fdc356f50");

fn assert_forged_match_refused(g: &Game, source: u32) {
    for clear in [false, true] {
        let tamper = |s: &mut serde_json::Value| {
            let stack = s["stack"].as_array_mut().unwrap();
            let e = stack.iter_mut().find(|e| e["source"]["card"] == source);
            let ck = &mut e.expect("match evidence")["kind"]["match_condition"];
            ck["passed"] = clear.into();
            if clear {
                ck["observed"] = serde_json::json!([]);
            }
        };
        reject_forged(g, tamper, "invalid trigger match condition proof");
    }
}

#[test]
fn event_gates_match_once_contrast_intervening_if_and_monarch_changes() {
    // Ravening Warg: Dreadmaw passes gate; none or uncrewed Skybox Ferry fails; never re-checked.
    for (support, fires) in [
        ("; 0B Colossal Dreadmaw", true),
        ("", false),
        ("; 0B Skybox Ferry", false),
    ] {
        let mut g = setup(
            &[RAVENING_WARG, SKYBOX_FERRY],
            &format!("any; step=BeginCombat; 0B Ravening Warg{support}; libs Island*6"),
        );
        let warg = g.obj(0);
        exec(&mut g, "atk 0->1; req");
        assert_eq!(
            (triggered(&g), intervening(&g, warg)),
            (fires, vec![(true, fires)])
        );
        exec(&mut g, "settle");
        check(&g, &format!("life 0={}", if fires { 42 } else { 40 }));
        assert_eq!(intervening(&g, warg), [(true, fires)]);
    }

    // Ravening Warg ("while") vs Heir of the Wilds ("if") when Dreadmaw is murdered in response.
    let mut g = setup(
        &[RAVENING_WARG, HEIR_OF_THE_WILDS],
        "step=BeginCombat; 0B Ravening Warg; 0B Heir of the Wilds; 0B Colossal Dreadmaw; \
         0H Murder; 0B Swamp*3; libs Island*6",
    );
    let (warg, heir) = (g.obj(0), g.obj(1));
    exec(&mut g, "atk 0->1,1->1; order 0,1; req");
    check(&g, "stack=2");
    exec(&mut g, "play 3 t=2 pay=4,5,6 prio");
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 2 && matches!(g.state.rules.frame, Frame::Priority)
    });
    check(&g, "zone 2=G0");
    assert_forged_match_refused(&g, 0);
    exec(&mut g, "recover; settle");
    check(&g, "life 0=42; pt 1=2/2");
    assert_eq!(intervening(&g, warg), [(true, true)]);
    assert_eq!(intervening(&g, heir), [(true, true), (false, false)]);

    // Burning Sun Cavalry: single gate over attack/block checked as it blocks (with/without Dinosaur).
    for (dino, fires) in [("; 1B Colossal Dreadmaw", true), ("", false)] {
        let mut g = setup(
            &[BURNING_SUN_CAVALRY],
            &format!(
                "step=BeginCombat; 0B Grizzly Bears; 1B Burning Sun Cavalry{dino}; libs Island*6"
            ),
        );
        let cav = g.obj(1);
        exec(&mut g, "atk 0->1; blk 1->0; req");
        assert_eq!(
            (triggered(&g), intervening(&g, cav)),
            (fires, vec![(true, fires)])
        );
        exec(&mut g, "restore; settle");
        check(&g, if fires { "pt 1=3/3" } else { "pt 1=2/2" });
    }

    // Emberwilde Captain: Throne steals monarch in response -> gate not rechecked, still deals hand damage.
    let mut g = setup(
        &[EMBERWILDE_CAPTAIN, THRONE_OF_THE_HIGH_CITY, THORN],
        "any; 0B Emberwilde Captain; 0H Thorn of the Black Rose; 0B Swamp*4; \
         1B Grizzly Bears; 1B Throne of the High City; 1B Mountain*4; libs Island*6",
    );
    let captain = g.obj(0);
    exec(&mut g, "play 1 pay=2,3,4,5 check; to_main 1; atk 6->0; req");
    assert_eq!(intervening(&g, captain), [(true, true)]);
    exec(&mut g, "use 7 pay=8,9,10,11 prio");
    drive(&mut g, &[], |g| {
        mtg_witness::player_with(g, MarkName::Monarch) == Some(PlayerId(1))
            && matches!(g.state.rules.frame, Frame::Priority)
    });
    assert!(triggered(&g));
    assert_recoverable_pending(&g);
    assert_forged_match_refused(&g, 0);
    let hand1 = g.hand_cards(1).len() as i64;
    exec(&mut g, "settle");
    check(&g, &format!("life 1={}", 40 - hand1));
    assert_eq!(intervening(&g, captain), [(true, true)]);

    // Grouped damage gate (Heroes in a Half Shell + grafted Monarch gate): read once per damaged-player group.
    for monarch in [true, false] {
        let mut heroes = mtg_witness::lower(HEROES);
        let mtg_contracts::TriggerCondition::Event { match_if, .. } =
            &mut heroes.triggered[0].condition
        else {
            unreachable!("Heroes in a Half Shell prints an event trigger")
        };
        *match_if = Some(mtg_contracts::kir::Cond::Marked {
            players: mtg_contracts::kir::PlayerExpr::you(mtg_contracts::kir::Context::Triggered),
            name: MarkName::Monarch,
            is: None,
        });
        heroes.capabilities = heroes.requirements();
        let mut defs = vec![heroes];
        defs.extend(compiled(&[AUTOMATON, THORN], false));
        let mut g = mtg_witness::board_defs(defs)
            .battlefield(0, "Heroes in a Half Shell")
            .battlefield(0, "Universal Automaton")
            .hand(0, "Thorn of the Black Rose")
            .battlefield_n(0, "Swamp", 4)
            .libraries("Island", 6)
            .game(TraceMode::Detailed);
        let heroes_id = g.obj(0);
        if monarch {
            exec(&mut g, "play 2 pay=3,4,5,6 check");
            check(&g, "monarch=0");
        }
        let before = g.hand_cards(0).len();
        exec(&mut g, "atk 0->1,1->2; blk -; blk -; to CombatDamage; req");
        assert_eq!(intervening(&g, heroes_id), [(true, monarch); 2]);
        check(&g, &format!("stack={}", 2 * usize::from(monarch)));
        if monarch {
            assert_recoverable_pending(&g);
        }
        exec(&mut g, "restore; settle");
        assert_eq!(intervening(&g, heroes_id), [(true, monarch); 2]);
        check(&g, &format!("hand 0={}", before + 2 * usize::from(monarch)));
    }
}

// CR 702.131b–d, 602.5. The entering Saproling is already 3/3 when
// Elemental Bond looks, and sacrificing the Throne leaves only nine.
#[test]
fn ascend_before_triggers_and_activation() {
    mtg_witness::run_cases(&[
        (
            "the tenth permanent triggers Bond and the bonus persists below ten",
            &[
                record!("a336c10a-b5bd-47ff-ba2d-31e27af1e15a"),
                ELEMENTAL_BOND,
                THRONE_OF_THE_HIGH_CITY,
            ],
            "any; step=Untap; 0B Tendershoot Dryad; 0B Elemental Bond; 0B Throne of the High City; 0B Forest*6; libs Island*6",
            "to Upkeep; settle; chk hand 0=1; chk pt T0=3/3; chk monarch=-; use 2 pay=3..=6 prio; recover; settle",
            "zone 2=G0; pt T0=3/3; monarch=0",
        ),
        (
            "the Arch offers its draw only once the activator has the blessing",
            &[record!("3bb518ff-399b-4ce7-b9ad-a1d563dd7792")],
            "any; 0B Arch of Orazca; 0B Forest*8; 0H Forest; libs Island*6",
            "chk can_act 0=n; land 9; req; chk can_act 0=y; act 0; recover; pay 1..=5; settle",
            "hand 0=1; tap 0=y; monarch=-",
        ),
    ]);
}
