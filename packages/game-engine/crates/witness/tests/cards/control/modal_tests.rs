//! CR 601.2b–c, 608.2c, 700.2a/c–d: fixed-count, target-filtered, one-or-more, and modes-before-X modal spells.
use mtg_contracts::kir::Tiers;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const AUSTERE_COMMAND: &str = record!("09cc8709-fe10-472a-b05c-e89f3523018d");
const INVOKE_THE_FIREMIND: &str = record!("2037659f-2efe-4321-afaf-961bbec35e9e");
const GRIXIS_CHARM: &str = record!("387ae7be-1cb5-4ae8-bb63-edf4941945a9");
const FAREWELL: &str = record!("4eb813fd-2d5a-4b02-8193-662681ef4e7d");
const CLEANSING_NOVA: &str = record!("aff34f28-f707-4458-8af3-1bd5b13a6b10");

fn modal(raw: &str, board: &str) -> Game {
    assert!(
        mtg_witness::lower_tiers(raw, Tiers::EXECUTES)
            .modal_spell
            .is_some()
    );
    setup(&[raw], board)
}

fn offered(d: &Decision<Rules>) -> Vec<u8> {
    d.candidates
        .iter()
        .map(|c| match c {
            Candidate::Modes { mask, .. } => *mask,
            o => panic!("{o:?}"),
        })
        .collect()
}

fn cast_modes(g: &mut Game, masks: &[u8], mask: u8) {
    exec(g, "cast 0");
    let d = g.expect_decision(0, Reason::ChooseModes);
    assert!(matches!(d.shape, Shape::Pick { .. }) && offered(&d) == masks);
    let c = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Modes { mask: m, .. } if *m == mask))
        .unwrap();
    g.reply(&d, d.pick_one(c).unwrap());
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
    ] {
        let mut g = modal(raw, board);
        cast_modes(&mut g, masks, mask);
        exec(&mut g, &format!("pay {pay}; settle"));
        check(&g, want);
    }

    // Grixis Charm: omits untargetable mode 2 when no creature exists; with Bears targets after mode & publishes mask.
    let grixis = "0H Grixis Charm; 0B Island; 0B Swamp; 0B Mountain";
    let mut g = modal(GRIXIS_CHARM, &format!("{grixis}; libs Island*2"));
    exec(&mut g, "cast 0");
    assert_eq!(
        offered(&g.expect_decision(0, Reason::ChooseModes)),
        [0b001, 0b100]
    );

    let mut g = modal(
        GRIXIS_CHARM,
        &format!("{grixis}; 1B Grizzly Bears; libs Island*2"),
    );
    cast_modes(&mut g, &[0b001, 0b010, 0b100], 0b010);
    exec(&mut g, "req; chk reason=Targets; restore; chk offer_objs=4");
    assert!(
        g.top().unwrap().mode_mask == Some(0b010)
            && g.observe_seat(1).view.stack.last().unwrap().mode_mask == Some(0b010)
    );
    exec(&mut g, "t 4; pay 1..=3; settle; chk zone 4=G1");

    // Farewell: all 15 nonempty subsets offered.
    let mut g = modal(
        FAREWELL,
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
        let mut g = modal(
            INVOKE_THE_FIREMIND,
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
