//! Mana-spent conditions (CR 601.2h) and mana-ability delayed triggers (CR 106.6, 603.7a/e).
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};
use std::collections::BTreeMap;

const PATH_OF_ANCESTRY: &str = record!("b473e293-59e3-4e04-acf2-622604aeb25f");
const SCALED_NURTURER: &str = record!("13b96709-0e88-476b-9485-956e682bb818");
const EZURI: &str = record!("6734497c-16f0-4c4b-ba24-337333511fc6");
const DRAGON_HATCHLING: &str = record!("3f48f6a7-906d-4287-8440-06bfabc93b89");
const RIBBONS: &str = record!("f074c0d0-8455-484d-ae75-820fdfbc4740");
const OPAL_PALACE: &str = record!("aa6723a2-75da-49f5-a1ba-cbfa82c55301");
const GOGGLES: &str = record!("f76bcbfe-483f-4e63-8425-76feca1abf3e");
const ETCHED_ORACLE: &str = record!("7ecfa47e-1165-46a6-884c-290b1c14d020");
const GILANRA: &str = record!("4bda947d-493f-47a0-b0d2-516a6ef6b2c0");

fn spend_restricted(g: &mut Game, unrestricted: BTreeMap<Color, Quantity>) {
    let d = g.req();
    g.reply(
        &d,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    let d = g.req();
    let Shape::Pay { pool, .. } = d.shape.clone() else {
        panic!("{d:?}")
    };
    let restricted = pool
        .restricted
        .iter()
        .enumerate()
        .map(|(i, u)| RestrictedSpend {
            bucket: i as u32,
            amount: u.amount.clone(),
        })
        .collect();
    g.reply(
        &d,
        Answer::Pay {
            pay: PayAnswer::SpendRestricted {
                unrestricted,
                restricted,
            },
        },
    );
    g.req();
}

fn triggers_from(g: &Game, src: ObjectId) -> usize {
    let r = &g.state.rules;
    r.stack
        .iter()
        .filter(|s| s.source == Some(src) && matches!(s.kind, StackKind::Triggered { .. }))
        .count()
        + r.pending_triggers
            .iter()
            .filter(|t| t.source == Some(src))
            .count()
}

fn settle_scries(g: &mut Game) -> Vec<usize> {
    let mut scries = vec![];
    g.resolve_with(|_, d| match &d.reason {
        Reason::LibraryPartition {
            destination: LibraryPartitionEnd::Bottom,
        } => {
            assert_eq!(d.player, PlayerId(0));
            scries.push(d.candidates.len());
            Answer::Pick {
                picks: vec![vec![]],
            }
        }
        Reason::OrderTriggers | Reason::OrderLibraryTop => Answer::Order {
            order: (0..d.candidates.len() as u32).collect(),
        },
        r => panic!("{r:?}"),
    });
    g.checked_recoverable();
    scries
}

/// CR 106.6, 601.2h, 603.7a/e, 702.44: sunburst, Ribbons of Night, Path of Ancestry scry, stolen Scaled Nurturer,
/// Opal Palace entry counters, Pyromancer's Goggles, and phased-out Gilanra.
#[test]
fn mana_spent_conditions_triggers_entry_counters_and_copies() {
    run_cases(&[
        (
            "Ribbons of Night draws when blue mana was spent",
            &[RIBBONS],
            "0H Ribbons of Night; 1B Colossal Dreadmaw; 0B Swamp*5; 0B Island; libs Forest*4",
            "play 0 t=1 pay=2,3,4,5,7 check",
            "dmg 1=4; life 0=44; hand 0=1",
        ),
        (
            "Gilanra's spent mana still draws while its producer is phased out",
            &[GILANRA, record!("82506e51-3fe1-446f-83c9-69e67583cefc")],
            "0B Gilanra, Caller of Wirewood; 0H Colossal Dreadmaw; 0H Slip Out the Back; 0B Island; 0B Forest*5; libs Forest*4",
            "mana 0; req; cast 2; t 0; pay 3; pass 4; req; chk phased 0=y; recover; cast 1; pay 4..=8; settle",
            "hand 0=1",
        ),
        (
            // CR 702.44a, d: the printed card type picks the kind of counter.
            "sunburst counts the colors spent on a creature and on another artifact",
            &[
                ETCHED_ORACLE,
                record!("72e8d67a-41e6-4074-bcbd-b54ead995237"), // Pentad Prism
            ],
            "0H Etched Oracle; 0H Pentad Prism; 0B Island; 0B Swamp; 0B Forest*3; 0B Mountain",
            "play 0 pay=2,3,4,5 check; play 1 pay=6,7 check",
            "ctr 0:+1=3; pt 0=3/3; ctr 1:charge=2",
        ),
        (
            "sunburst counts nothing on a permanent that was not cast",
            &[
                ETCHED_ORACLE,
                record!("264f944b-386b-4378-9764-4a8bde246809"), // Evil Reawakened
            ],
            "0G Etched Oracle; 0H Evil Reawakened; 0B Swamp*5",
            "play 1 t=0 pay=2..=6 check",
            "zone 0=B; ctr 0:+1=2",
        ),
        (
            // CR 602.2b, 608.2h: X is the number of counters the cost removed.
            "Infused Arrows gives -X/-X for the charge counters removed",
            &[record!(witness_only "942216f7-6803-4ab3-9239-463002590f6f")],
            "0H Infused Arrows; 1B Colossal Dreadmaw; 0B Island; 0B Swamp; 0B Forest; 0B Mountain",
            "play 0 pay=2..=5 check; chk ctr 0:charge=4; act 0; num 2; t 1; settle; recover",
            "ctr 0:charge=2; pt 1=4/4",
        ),
    ]);

    for (spell, forest, want) in [("Llanowar Elves", false, 1), ("Grizzly Bears", true, 0)] {
        let mut g = setup(
            &[PATH_OF_ANCESTRY, EZURI],
            &format!(
                "any; 0C! Ezuri, Renegade Leader; 0B Path of Ancestry; 0B Forest; 0H {spell}; libs Forest*4"
            ),
        );
        let path = g.obj(1);
        exec(&mut g, "mana 1; req; restore");
        let mut un = BTreeMap::new();
        if forest {
            exec(&mut g, "mana 2; req");
            un.insert(Color::G, 1.into());
        }
        exec(&mut g, "cast 3");
        spend_restricted(&mut g, un);
        assert!(
            g.state.rules.players[0].restricted_mana.is_empty() && triggers_from(&g, path) == want
        );
        assert_eq!(settle_scries(&mut g), vec![1; want]);
    }

    let mut g = setup(
        &[
            SCALED_NURTURER,
            DRAGON_HATCHLING,
            crate::token_controllers::ACT_OF_AGGRESSION,
        ],
        "any; 0B Scaled Nurturer; 0H Dragon Hatchling; 0B Mountain; 1H Act of Aggression; 1B Mountain*5; libs Forest*4",
    );
    let nurt = g.obj(0);
    exec(&mut g, "mana 0; req; pass");
    crate::token_controllers::aggression(&mut g, 3, nurt, &[4, 5, 6, 7, 8]);
    exec(&mut g, "settle; chk ctrl 0=1; mana 2; req; cast 1");
    spend_restricted(&mut g, BTreeMap::from([(Color::R, 1.into())]));
    assert_eq!(triggers_from(&g, nurt), 1);
    exec(&mut g, "settle; chk life 0=42");

    let mut g = setup(
        &[OPAL_PALACE, super::planeswalker::FREYALISE],
        "any; 0C! Freyalise, Llanowar's Fury; 0B Opal Palace; 0B Forest*5; libs Forest*4",
    );
    exec(
        &mut g,
        "mana 1; pick 1; pay 2; mana 3; mana 4; mana 5; mana 6; cast 0",
    );
    spend_restricted(&mut g, BTreeMap::from([(Color::G, 4.into())]));
    g.checked_recoverable();
    exec(&mut g, "settle");
    check(&g, "ctr 0:+1=1; ctr 0:loyalty=3");

    let mut g = setup(
        &[GOGGLES, super::colour_counts::COUNTERSPELL],
        "0B Pyromancer's Goggles; 0H Lightning Bolt; 1H Counterspell; 1B Island*2",
    );
    exec(&mut g, "mana 0; req; cast 1; t p1");
    spend_restricted(&mut g, BTreeMap::new());
    exec(
        &mut g,
        "chk stack=2; chk reads 1=stack:1; restore; pass; cast 2; t s0; pay 3,4; pass 4; req; chk zone 1=G0; chk stack=1; chk reads 1=stack:!; restore; pass 4; t p2; settle",
    );
    check(&g, "life 1=40; life 2=37");
}
