//! Resolution-time counts after earlier actions (CR 107.3, 608.2h, 611.2c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Change, Verb};
use mtg_witness::{record, run_cases};

const CHAIN_REACTION: &str = record!("086b2564-9114-4ba2-94fd-b490f98f38a7");
const STAMPEDE: &str = record!("e1e96802-fd0c-41f1-aa21-3287d75a0e88");
const SANGUIMANCY: &str = record!("f0a85525-b174-41d9-8871-870af29d3480");

#[test]
fn resolution_counts_use_the_current_board_and_lock_the_result() {
    assert!(crate::has_verb(
        &mtg_witness::lower(STAMPEDE),
        |verb| matches!(
            verb, Verb::Continuous { changes, .. } if changes.iter().any(|change| matches!(
                change, Change::PowerToughness { power, .. }
                    if !matches!(power, mtg_contracts::kir::Amount::Fixed { .. })
            ))
        )
    ));
    run_cases(&[
        (
            "Chain Reaction counts the three creatures left after Bolt",
            &[CHAIN_REACTION],
            "any; seed=5; 0H Chain Reaction; 0H Lightning Bolt; 0B Mountain*5; \
             0B Colossal Dreadmaw; 1B Grizzly Bears*3; libs Island*6",
            "play 0 pay=2,3,4,5 prio; play 1 t=8 pay=6 check",
            "zone 7=B; dmg 7=3; zone 8=G1; zone 9=G1; zone 10=G1",
        ),
        (
            "Stampede reads one greatest power before buffing either creature",
            &[STAMPEDE],
            "any; seed=5; 0H Overwhelming Stampede; 0B Forest*5; 0B Grizzly Bears; \
             0B Colossal Dreadmaw; 1B Colossal Dreadmaw; 1B Grizzly Bears; libs Island*6",
            "play 0 pay=1,2,3,4,5 check",
            "pt 6=8/8; pt 7=12/12; pt 8=6/6; pt 9=2/2",
        ),
        (
            "Sanguimancy draws and loses its controller's devotion",
            &[SANGUIMANCY],
            "any; seed=5; 0H Sanguimancy; 0B Swamp*5; 0B Vampire Nighthawk; 0B Typhoid Rats; \
             1B Vampire Nighthawk; libs Island*6",
            "play 0 pay=1,2,3,4,5 check",
            "hand 0=3; life 0=37",
        ),
    ]);
}
