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
    ManaCost::new(Quantity::from(generic), colored.to_vec())
}

/// CR 508.1c, 601.2f, 604.1, 613: live static rule conditions on Bolt Bend (layer-7c power),
/// Winged Words (flyer control), Tiger-Dillo ("another" power>=4 attacker check), Bone Picker
/// (death this turn), and cost locking when sacrificing the flyer to Ashnod's Altar during payment.
#[test]
fn static_rule_conditions_and_locked_cost_during_payment() {
    // Cost reduction rows: (card, board, change_script, stack_script, before, after).
    for (rec, board, change, stack, before, after) in [
        (
            BOLT_BEND,
            "any; seed=29; 0H Bolt Bend; 0B Grizzly Bears; 0H Giant Growth; 0B Forest; 0H Giant Growth; 0B Forest; libs Island*8",
            "play 2 t=1 pay=3 check",
            "play 4 t=1 pay=5 prio; recover",
            mana(3, &[Color::R]),
            mana(0, &[Color::R]),
        ),
        (
            WINGED_WORDS,
            "any; seed=29; 0H Winged Words; 0B Storm Crow; 0H Murder; 0B Swamp*3; libs Island*8",
            "play 2 t=1 pay=3,4,5 check",
            "",
            mana(1, &[Color::U]),
            mana(2, &[Color::U]),
        ),
        (
            BONE_PICKER,
            "any; seed=29; 0H Bone Picker; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Island*8",
            "play 2 t=1 pay=3,4,5 check",
            "",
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
            assert_eq!(g.own_price(0), Some(expected), "{board} changed={changed}");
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
        assert_eq!(g.req().subjects().contains(&g.obj(0)), pumped);
    }

    // CR 601.2f: Winged Words locks {1}{U}; sacrificing Storm Crow to Ashnod's Altar keeps {1}{U}.
    let mut g = setup(
        &[WINGED_WORDS, ASHNODS_ALTAR],
        "any; seed=29; 0H Winged Words; 0B Storm Crow; 0B Ashnod's Altar; 0B Island; libs Island*8",
    );
    exec(
        &mut g,
        "cast 0; req; chk cost=1+U; mana 2; chk reason=SacrificeCost; pickc 1; recover; pay 3; \
         chk cost=1+U; chk paid=1+U; settle",
    );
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

/// CR 103.4, 611.3a: "at least 7 life more than your starting life total" is
/// read whenever the effect is.
#[test]
fn life_above_starting_condition() {
    mtg_witness::run(
        &[
            record!(witness_only "891d2690-7144-4f87-b6ef-96f2469780a9"), // Righteous Valkyrie
            record!("236f318e-9bd1-4eb0-8b19-af015b3a74ea"),              // Marble Chalice
            record!("30870ee5-6ad7-48a9-983e-d3b018f2344f"),              // Sacred Nectar
        ],
        "any; 0B Righteous Valkyrie; 0B Marble Chalice*3; 0H Sacred Nectar; 0H Lightning Bolt; 0B Plains*2; 0B Mountain; 1B Grizzly Bears",
        "play 4 pay=6,7 check; act 1; settle; act 2; settle; chk life 0=46; chk pt 0=2/4; act 3; settle; \
         chk life 0=47; chk pt 0=4/6; chk pt 9=2/2; play 5 t=p0 pay=8 check",
        "life 0=44; pt 0=2/4",
    );
}

/// CR 603.4, 603.10a, 608.2h: a dead creature's trigger asks whether it was
/// enchanted as it last was; an "if" is asked again on resolving, where an
/// answer that has turned false does nothing; and "an opponent has ten or
/// more" is said of one opponent, not of all together.
#[test]
fn one_question_at_each_of_its_moments() {
    let gunner = &[
        record!(witness_only "f3d3ed94-f32c-4a67-8e2a-765e454a80df"),
        record!("9d2d6479-531c-4ce1-b52b-00e36fa63b64"), // Rancor
    ][..];
    let reaper = &[
        record!(witness_only "d40e5a76-6c9a-47eb-b412-d3056cf36b3f"),
        record!("6d42dff5-97ec-4768-b112-84a3584d0b87"), // Vision Skeins
    ][..];
    let phantasm = &[record!(witness_only "ab56df8f-0ba3-4d66-bde2-4c9b4acf07e5")][..];
    let narcolepsy = &[
        record!(witness_only "3da1412e-a72c-4da1-8848-37145ca6614a"),
        record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a"), // Disenchant
    ][..];
    let golem = &[
        record!(witness_only "2feca0cd-6bd3-4e19-8cfd-81d7bd1118ee"),
        record!(witness_only "3088ee75-3b51-4cbc-8987-76cb93f416b1"), // Bladed Ambassador
    ][..];
    let grave = "any; 0B Gunner Conscript; 0H Rancor; 0H Murder; 0B Forest; 0B Swamp*3";
    let attack =
        "any; 0B Reaper of Night; 0H Vision Skeins; 0B Island*2; 1H Forest*2; libs Forest*9";
    mtg_witness::run_cases(&[
        (
            "enchanted",
            gunner,
            grave,
            "play 1 t=0 pay=3 check; play 2 t=0 pay=4,5,6 prio; settle_order; settle",
            "tok 0=1",
        ),
        (
            "bare",
            gunner,
            grave,
            "play 2 t=0 pay=4,5,6 check; settle",
            "tok 0=0",
        ),
        (
            "still two cards",
            reaper,
            attack,
            "atk 0->1; settle_stack",
            "has_kw 0=flying",
        ),
        (
            "four by then",
            reaper,
            attack,
            "atk 0->1; play 1 pay=2,3 check; settle_stack",
            "hand 1=4; no_kw 0=flying",
        ),
        (
            "fifteen between two",
            phantasm,
            "any; 0B Jace's Phantasm; 1G Forest*6; 2G Forest*9",
            "",
            "pt 0=1/1",
        ),
        (
            "one has ten",
            phantasm,
            "any; 0B Jace's Phantasm; 1G Forest; 2G Forest*10",
            "",
            "pt 0=5/5",
        ),
        (
            "the Aura left while its trigger waited",
            narcolepsy,
            "any; 0H Narcolepsy; 1B Grizzly Bears; 1H Disenchant; 0B Island*2; 1B Plains*2; libs Forest*9",
            "play 0 t=1 pay=3,4 check; to Upkeep; play 2 t=0 pay=5,6 prio; pass 4; req; restore; chk zone 0=G0; \
             chk tap 1=n; settle_stack",
            "tap 1=y",
        ),
        (
            "entered with one",
            golem,
            "any; 0B Ichorplate Golem; 0H Bladed Ambassador; 0B Plains*2",
            "play 1 pay=2,3 check; settle",
            "ctr 1:oil=2; pt 1=4/2",
        ),
        (
            "asking what entered this turn reads no power, so {1} is known unpayable",
            &[
                record!(witness_only "2be9c1e6-0226-497a-b548-21bf1cfbc286"), // Scuttletide
                record!(witness_only "5502741a-e3b9-454e-8121-4360a6db6750"), // Mirrex
            ],
            "any; 0B Scuttletide; 1B Mirrex; 0H Forest*2",
            "",
            "can_act 0=n",
        ),
    ]);
}
