//! Live layered static rule conditions (cost reductions, combat restrictions) and cost locking.
//! CR 508.1c, 601.2c/f, 604.1, 611.3a, 613.
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

const BOLT_BEND: &str = record!("c20a96f7-aa5a-4c15-b8b1-806685c99b27");
const WINGED_WORDS: &str = record!("c623aeb1-e6d4-48fe-bd2a-a7a6729aa4df");
const TIGER_DILLO: &str = record!("b6e82d4f-4fbf-495c-bebd-982d2a855ad0");
const BONE_PICKER: &str = record!("2edf106d-f504-430e-ad9c-50fc95b0ad9c");
const ASHNODS_ALTAR: &str = record!("4d18bcba-a346-445e-a182-6cc30b7e066d");
const BEASTMASTER_ASCENSION: &str = record!("11b5308d-5bc0-4782-875f-a28be36e665d");

fn mana(generic: i64, colored: &[Color]) -> ManaCost {
    ManaCost {
        generic: Quantity::from(generic),
        colored: colored.to_vec(),
    }
}

fn quote_cost(g: &Game, oid: &str) -> ManaCost {
    let obs = g.observe_seat(0);
    let card = obs
        .view
        .objects
        .iter()
        .find(|o| o.oracle_id == oid)
        .unwrap();
    g.quote_cast_cost(PlayerId(0), &card.handle, None).unwrap()
}

/// CR 508.1c, 601.2f, 604.1, 613: live static rule conditions on Bolt Bend (layer-7c power),
/// Winged Words (flyer control), Tiger-Dillo ("another" power>=4 attacker check), Bone Picker
/// (death this turn), and cost locking when sacrificing the flyer to Ashnod's Altar during payment.
#[test]
fn static_rule_conditions_and_locked_cost_during_payment() {
    // Cost reduction rows: (card, board, change_script, stack_script, oid, before, after).
    for (rec, board, change, stack, oid, before, after) in [
        (
            BOLT_BEND,
            "any; seed=29; 0H Bolt Bend; 0B Grizzly Bears; 0H Giant Growth; 0B Forest; 0H Giant Growth; 0B Forest; libs Island*8",
            "play 2 t=1 pay=3 check",
            "play 4 t=1 pay=5 prio; recover",
            "c20a96f7-aa5a-4c15-b8b1-806685c99b27",
            mana(3, &[Color::R]),
            mana(0, &[Color::R]),
        ),
        (
            WINGED_WORDS,
            "any; seed=29; 0H Winged Words; 0B Storm Crow; 0H Murder; 0B Swamp*3; libs Island*8",
            "play 2 t=1 pay=3,4,5 check",
            "",
            "c623aeb1-e6d4-48fe-bd2a-a7a6729aa4df",
            mana(1, &[Color::U]),
            mana(2, &[Color::U]),
        ),
        (
            BONE_PICKER,
            "any; seed=29; 0H Bone Picker; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Island*8",
            "play 2 t=1 pay=3,4,5 check",
            "",
            "2edf106d-f504-430e-ad9c-50fc95b0ad9c",
            mana(3, &[Color::B]),
            mana(0, &[Color::B]),
        ),
    ] {
        for (changed, expected) in [(false, before), (true, after)] {
            let mut g = setup(&[rec], board);
            if changed {
                exec(&mut g, change);
            }
            exec(&mut g, stack);
            assert_eq!(quote_cost(&g, oid), expected, "{oid} changed={changed}");
        }
    }

    // Tiger-Dillo (4/3) can't attack alongside 2/2 Bears until Giant Growth boosts Bears to 5/5.
    for pumped in [false, true] {
        let mut g = setup(
            &[TIGER_DILLO],
            "any; seed=29; 0B Tiger-Dillo; 0B Grizzly Bears; 0H Giant Growth; 0B Forest; libs Island*8",
        );
        if pumped {
            exec(&mut g, "play 2 t=1 pay=3 check");
        }
        exec(&mut g, "to Attackers; recover");
        let d = g.req();
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("{d:?}")
        };
        let subj = d.index(&Candidate::Object { object: g.obj(0) });
        assert_eq!(
            subj.is_some() && slots.iter().any(|s| s.subject == subj),
            pumped
        );
    }

    // CR 601.2f: Winged Words locks {1}{U}; sacrificing Storm Crow to Ashnod's Altar keeps {1}{U}.
    let mut g = setup(
        &[WINGED_WORDS, ASHNODS_ALTAR],
        "any; seed=29; 0H Winged Words; 0B Storm Crow; 0B Ashnod's Altar; 0B Island; libs Island*8",
    );
    let locked = mana(1, &[Color::U]);
    exec(&mut g, "cast 0; req");
    assert_eq!(g.state.rules.stack.last().unwrap().total_cost, locked);
    exec(&mut g, "mana 2");
    assert_eq!(g.req().reason, Reason::SacrificeCost);
    exec(&mut g, "pickc 1; recover; pay 3");
    let entry = g.state.rules.stack.last().unwrap();
    assert_eq!(
        (&entry.total_cost, &entry.paid),
        (&locked, &Some(locked.clone()))
    );
    exec(&mut g, "settle");
}

/// CR 122.1, 611.3a: "as long as this has seven or more quest counters" is
/// read whenever the effect is; the seventh counter turns the pump on.
#[test]
fn source_counter_count_condition() {
    let accept = |n: usize| "to_choice; opt y; ".repeat(n);
    mtg_witness::run(
        &[BEASTMASTER_ASCENSION],
        "0B Beastmaster Ascension; 0B Grizzly Bears*6",
        &format!(
            "atk 1->1,2->1,3->1,4->1,5->1,6->1; {}to PostcombatMain; chk ctr 0:quest=6; chk pt 1=2/2; \
             next_turn; to_turn 0; atk 1->1; {}to PostcombatMain",
            accept(6),
            accept(1)
        ),
        "ctr 0:quest=7; pt 1=7/7; pt 6=7/7",
    );
}
