//! CR 601.2b–c, 608.2c, 118.12, 700.2a/c–d: fixed-count, target-filtered, one-or-more, and modes-before-X modal spells.
use mtg_core::testkit::*;
use mtg_sim::policy::{Policy, Strategy};
use mtg_witness::{check, exec, record, setup};

const AUSTERE_COMMAND: &str = record!("09cc8709-fe10-472a-b05c-e89f3523018d");
const INVOKE_THE_FIREMIND: &str = record!("2037659f-2efe-4321-afaf-961bbec35e9e");
const GRIXIS_CHARM: &str = record!("387ae7be-1cb5-4ae8-bb63-edf4941945a9");
const FAREWELL: &str = record!("4eb813fd-2d5a-4b02-8193-662681ef4e7d");
const CLEANSING_NOVA: &str = record!("aff34f28-f707-4458-8af3-1bd5b13a6b10");
const WITHERBLOOM_CHARM: &str = record!("ee1db746-f5c1-4dce-82eb-24b273cc9507");

fn cast_modes(g: &mut Game, masks: &[u8], mask: u8) {
    exec(g, "cast 0");
    let d = g.expect_decision(0, Reason::ChooseModes);
    let mut answers = crate::distinct_modes(&d);
    assert!(answers.keys().copied().eq(masks.iter().copied()));
    g.reply(&d, answers.remove(&mask).unwrap());
}

#[test]
fn fixed_count_target_filtered_farewell_and_x_modal_spells() {
    let nova = "0H Cleansing Nova; 0B Plains*5; 1B Grizzly Bears; 1B Sol Ring; libs Island*2";
    for (raw, board, masks, mask, pay, want) in [
        (
            CLEANSING_NOVA,
            nova,
            &[1, 2][..],
            1,
            "1..=5",
            "zone 0=G0; zone 6=G1; zone 7=B",
        ),
        (
            CLEANSING_NOVA,
            nova,
            &[1, 2],
            2,
            "1..=5",
            "zone 0=G0; zone 6=B; zone 7=G1",
        ),
        (
            AUSTERE_COMMAND,
            "0H Austere Command; 0B Plains*6; 1B Sol Ring; 1B Glorious Anthem; 1B Grizzly Bears; 1B Colossal Dreadmaw; libs Island*2",
            &[3, 5, 6, 9, 10, 12],
            5,
            "1..=6",
            "zone 7=G1; zone 8=B; zone 9=G1; zone 10=B",
        ),
        // CR 118.12: "you may sacrifice. If you do, draw" pays inside its mode.
        (
            WITHERBLOOM_CHARM,
            "0H Witherbloom Charm; 0B Swamp; 0B Forest; 0B Grizzly Bears; libs Island*2",
            &[1, 2, 4],
            1,
            "1,2; pass 4; req; pickc 3; settle",
            "zone 3=G0; lib 0=0",
        ),
    ] {
        let mut g = setup(&[raw], board);
        cast_modes(&mut g, masks, mask);
        exec(&mut g, &format!("pay {pay}; settle"));
        check(&g, want);
    }

    // Grixis Charm: omits untargetable mode 2 when no creature exists; with Bears targets after mode & publishes mask.
    let grixis = "0H Grixis Charm; 0B Island; 0B Swamp; 0B Mountain; libs Island*2";
    let mut g = setup(&[GRIXIS_CHARM], grixis);
    exec(&mut g, "cast 0");
    assert_eq!(
        crate::distinct_modes(&g.expect_decision(0, Reason::ChooseModes))
            .into_keys()
            .collect::<Vec<_>>(),
        [0b001, 0b100]
    );

    let mut g = setup(&[GRIXIS_CHARM], &format!("{grixis}; 1B Grizzly Bears"));
    cast_modes(&mut g, &[0b001, 0b010, 0b100], 0b010);
    exec(&mut g, "req; chk reason=Targets; restore; chk offer_objs=4");
    assert!(
        g.top().unwrap().declaration.modes == Some(0b010)
            && g.observe_seat(1).view.stack.last().unwrap().mode_mask == Some(0b010)
    );
    exec(&mut g, "t 4; pay 1..=3; settle; chk zone 4=G1");

    // Farewell: all 15 nonempty subsets offered.
    let mut g = setup(
        &[FAREWELL],
        "0H Farewell; 0B Plains*6; 1B Grizzly Bears; 1B Sol Ring; 1G Lightning Bolt; libs Island*2",
    );
    cast_modes(&mut g, &(1..16).collect::<Vec<u8>>(), 0b1010);
    exec(
        &mut g,
        "pay 1..=6; settle; chk zone 7=E; chk zone 8=B; chk zone 9=E",
    );

    // Invoke the Firemind: modes announced before X, chosen mode reads X.
    for (mask, tgts, want) in [
        (0b01, "", "hand 0=2; life 1=40"),
        (0b10, "t p1;", "hand 0=0; life 1=38"),
    ] {
        let mut g = setup(
            &[INVOKE_THE_FIREMIND],
            "0H Invoke the Firemind; 0B Island*2; 0B Mountain*3",
        );
        cast_modes(&mut g, &[0b01, 0b10], mask);
        exec(
            &mut g,
            &format!("req; chk reason=0:AnnounceX; x 2; {tgts} pay 1..=5; settle"),
        );
        check(&g, want);
    }
}

/// CR 601.2c, 608.2b: one mode announces several targets and still affects those left legal.
#[test]
fn one_mode_with_several_targets() {
    let cards = [
        record!("2da232d8-580f-4116-b977-2c59cd21b5a4"),
        record!("c3c25a2c-f71c-4cb7-9117-0bcda9248bfd"),
        record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
    ];
    let board = "any; 0H Hull Breach; 0H Prismari Charm; 0B Forest; 0B Island; 0B Mountain; 1B Ornithopter; 1B Glorious Anthem; 1H Lightning Bolt; 1B Mountain";
    for script in [
        "cast 0; mode 2; req; restore; t 5,6; pay 2,4; settle; chk zone 5=G1; chk zone 6=G1",
        "cast 0; mode 2; t 5,6; pay 2,4; pass; cast 7; t 5; pay 8; pass 4; req; chk zone 5=G1; chk zone 6=B; settle; chk zone 6=G1",
        "cast 1; mode 1; req; chk offer_slot 0=1..2; t p1; pay 3,4; settle; chk life 1=39; chk dmg 5=0",
        "cast 1; mode 1; t p1,5; pay 3,4; settle; chk life 1=39; chk dmg 5=1; chk zone 5=B",
    ] {
        exec(&mut setup(&cards, board), script);
    }
}

#[test]
fn repeated_modes() {
    let fiery = record!("3c22e031-4804-4c31-bd3c-c3f29d456b34");
    let armor = record!("e5fa232a-c8f2-4532-88bf-60d1223181b0");
    let righteous = record!("ee28937b-7ead-45ad-8448-35c51a09fb32");
    let twincast = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
    let eldrazi = record!("01160cb5-6d83-4317-9522-74083b3a83bb");
    let white = "any; 0H Righteous Confluence; 0B Plains*5";
    let summon = "req; chk offer_slot 0=3..3; chk offer_modes=4; mode 0,0,2; pay 1..=5";
    let knights = "tok 0:Knight Token=2; life 0=45";
    let copy = format!("{white}; 1B Glorious Anthem*2; 0H Twincast; 0B Island*2");
    for (cards, board, play, modes, want) in [
        // CR 700.2d: Armor prevents one from each hit.
        (
            [fiery, armor],
            "any; 0H Fiery Confluence; 0B Mountain*4; 1B Grizzly Bears; 1B Urza's Armor",
            "mode 0,1,1; pay 1..=4",
            [0, 1, 1],
            "dmg 5=1; life 1=38; life 2=36",
        ),
        ([righteous, twincast], white, summon, [0, 0, 2], knights),
        // CR 608.2c: each "it" is what its own mode's exile left there.
        (
            [eldrazi, twincast],
            "any; 0H Eldrazi Confluence; 0B Sol Ring*3; 1B Glorious Anthem",
            "mode 1,1,2; t 3 | 4; pay 1..=2",
            [1, 1, 2],
            "tap 3=y; tap 4=y; ctrl 3=0; ctrl 4=1; tok 0=1",
        ),
        // CR 707.10c, 608.2b: the copy changes one target. Both targets
        // of the original are now illegal, so only the copy gains life.
        (
            [righteous, twincast],
            &copy,
            "req; chk offer_modes=10; mode 1,1,2; t 6 | 6; pay 1..=5; cast 8; t s0; pay 9,10; pass 4; pick -; pickc 7",
            [1, 1, 2],
            "zone 6=E; zone 7=E; life 0=45",
        ),
    ] {
        let mut g = setup(&cards, board);
        exec(&mut g, "cast 0");
        let choice = g.expect_decision(0, Reason::ChooseModes);
        let labels = crate::checked_decision_labels(&g, &choice)
            .decision_context
            .unwrap()
            .candidates;
        assert_eq!(
            choice.mode_answers()[modes.as_slice()],
            Answer::Pick {
                picks: vec![modes.map(u32::from).to_vec()]
            }
        );
        exec(&mut g, &format!("{play}; req; restore"));
        let view = g.observe_seat(1).view;
        let top = view.stack.last().unwrap();
        assert_eq!(top.chosen_modes.as_deref(), Some(modes.as_slice()));
        assert_eq!(
            top.chosen_mode_labels,
            modes.map(|i| labels[i as usize].text.clone())
        );
        g.resolve_with(|_, d| panic!("expected Priority, got {d:?}"));
        g.checked_recoverable();
        check(&g, want);
    }
}

/// CR 601.2b-c, 603.3d: the bot reads the targets of the announced modes or
/// cost and of the face that is up, and answers a "when you do" trigger.
#[test]
fn the_bot_targets_for_the_announced_program() {
    let cards = [
        record!("2da232d8-580f-4116-b977-2c59cd21b5a4"),
        record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3"),
        record!("82b6a283-9897-4ce1-8de3-e7579cc9b75b"),
        record!(witness_only "bfa60dd1-fcc8-4126-ab7a-4695c74f5bce"),
        record!("6ca2a89e-7032-4864-b4e9-66f3178f90ab"),
    ];
    let board = "any; 0H Hull Breach; 0H Dreamtail Heron; 0B Forest; 0B Mountain; 0B Island*4; 0B Grizzly Bears; 1B Sol Ring; 0H Ruthless Lawbringer; 0H Murder; 0B Bereaved Survivor; 0G Essence Warden; 0B Swamp*2; 0B Plains; libs Island*4";
    for (cast, rest) in [
        ("cast 0", "pay 2,3; settle; chk zone 9=G1"),
        (
            "cast 1; add_cost mutate",
            "pay 4..=7; choice; inst 0; settle_order; chk pt 8=3/4",
        ),
        (
            "play 10 pay=14..=16 prio; to_choice; pickc 12",
            "settle; chk zone 9=G1",
        ),
        (
            "play 11 t=8 pay=14..=16; settle; atk 12->1; to_choice",
            "to_choice; pick 0; settle; chk zone 8=B",
        ),
    ] {
        let mut g = setup(&cards, board);
        let catalog = g.prepared.catalog.clone();
        let mut bot = Strategy::new(&catalog, Policy::Develop, [0; 4]);
        exec(&mut g, cast);
        while !matches!(g.req().reason, Reason::Mana { .. } | Reason::Priority) {
            let d = g.req();
            let answer = bot.choose_with_game(&g.observe_seat(0), &g).unwrap();
            g.reply(&d, answer);
        }
        exec(&mut g, rest);
    }
}
