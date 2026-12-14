//! CR 106.1b/4/12b, 605.1/4a, 608.2d/h, 614.5, 616.1f, 734.1: fixed, counted, multiplied, and reversed mana production.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, run_cases, setup};

mod chosen_counter_removal;
mod kept_mana;

const DARK_RITUAL: &str = record!("53f7c868-b03e-4fc2-8dcf-a75bbfa3272b");
const SEETHING_SONG: &str = record!("64bf8929-f5f2-4d50-8667-13b1d007bcfc");
const CHANNEL_THE_SUNS: &str = record!("d1b1be96-b2aa-4386-97d2-eb0a8cc47210");
const BATTLE_HYMN: &str = record!("4b977117-741c-4157-8fcf-719e475a8a4c");
pub(super) const MANA_REFLECTION: &str = record!("a3a8a044-283d-443e-bc40-c2f826d70c22");
const NYXBLOOM_ANCIENT: &str = record!("8b610f8f-c8dd-4eeb-bc6e-3bc706d5f63e");
const MANABARBS: &str = record!("0f1afedd-c60f-454f-b84a-c8117aec0128");
const WILD_GROWTH: &str = record!("706ae742-1807-44b7-a4fa-f2e26f61519a");
const SIMIC_GROWTH_CHAMBER: &str = record!("046f5783-cc7b-416a-8cf6-2bcef9c2cc1a");
pub(super) const MANA_FLARE: &str = record!("97159138-c34b-416e-b079-5c952383a243");
const BURST_OF_ENERGY: &str = record!("b795ecfd-31ac-4a2a-9679-97b088932d93");
const KINNAN: &str = record!("8d11aa49-d4cd-48b1-aa0f-8548fa733416");
const ROSHEEN: &str = record!("892d318e-34bd-4fca-a2a1-0c3534c68068");
const MATTERBENDING_MAGE: &str = record!("94688e25-28cb-45aa-95ea-0d6f547cae57");
const SOL_RING: &str = record!("6ad8011d-3471-4369-9d68-b264cc027487");

fn production_rows(g: &Game) -> Vec<&ManaProductionFacts> {
    g.trace()
        .occurrences()
        .filter_map(|r| r.actual.mana.as_ref()?.production.as_ref())
        .collect()
}

#[test]
fn mana_production_battle_hymn_and_kinnan_scenarios() {
    run_cases(&[
        (
            "battle hymn counts surviving creature",
            &[BATTLE_HYMN],
            "any; profile=mana-production; unstarted; 0H Battle Hymn; 0B Mountain; 0B Forest; 0B Llanowar Elves; 1H Lightning Bolt; 1B Mountain; libs Forest*4",
            "play 0 pay=1,2 prio; pass 4; req",
            "stack=0; mana 0=R:1",
        ),
        (
            "battle hymn counts zero when creature killed in response",
            &[BATTLE_HYMN],
            "any; profile=mana-production; unstarted; 0H Battle Hymn; 0B Mountain; 0B Forest; 0B Llanowar Elves; 1H Lightning Bolt; 1B Mountain; libs Forest*4",
            "play 0 pay=1,2 prio; pass; play 4 t=3 pay=5 prio; pass 4; req; chk zone 3=G0; chk stack=1; pass 4; req",
            "stack=0; mana 0=-",
        ),
        (
            "kinnan adds one mana for nonland sources only",
            &[KINNAN],
            "any; profile=mana-production; unstarted; 0B Kinnan, Bonder Prodigy; 0B Sol Ring; 0B Llanowar Elves; 0B Forest; libs Forest*4",
            "mana 1; req; chk mana 0=C:3; mana 2; req; chk mana 0=C:3,G:2; mana 3; req",
            "stack=0; mana 0=C:3,G:3",
        ),
    ]);

    // Fixed bundles settle completely in one rule step at quantum 1.
    for (card, board, cast, first, expected) in [
        (
            DARK_RITUAL,
            "0H Dark Ritual; 0B Swamp",
            "play 0 pay=1 prio",
            Color::B,
            "mana 0=B:3",
        ),
        (
            SEETHING_SONG,
            "0H Seething Song; 0B Mountain*3",
            "play 0 pay=1..=3 prio",
            Color::R,
            "mana 0=R:5",
        ),
        (
            CHANNEL_THE_SUNS,
            "0H Channel the Suns; 0B Forest*4",
            "play 0 pay=1..=4 prio",
            Color::W,
            "mana 0=W:1,U:1,B:1,R:1,G:1",
        ),
    ] {
        let mut g = setup(
            &[card],
            &format!("any; profile=mana-production; unstarted; {board}; libs Forest*4"),
        );
        exec(
            &mut g,
            &format!("{cast}; chk stack=1; chk mana 0=-; pass 4"),
        );
        for _ in 0..32 {
            if g.mana(PlayerId(0), first).unwrap_or_default() > Quantity::zero() {
                break;
            }
            assert!(matches!(
                g.advance(Budget::new(1)),
                Advance::Suspended { .. }
            ));
        }
        check(&g, &format!("{expected}; reason=Priority"));
        exec(&mut g, "req");
        check(&g, "stack=0");
        assert_recoverable((&g).into());
    }
}

#[test]
fn mana_flare_and_multiplicative_replacements() {
    for (color, col_str, keep) in [(Color::U, "U", true), (Color::G, "G", false)] {
        let mut g = setup(
            &[
                MANA_FLARE,
                MANA_REFLECTION,
                SIMIC_GROWTH_CHAMBER,
                MANABARBS,
                BURST_OF_ENERGY,
            ],
            "any; profile=mana-production; unstarted; 0B Simic Growth Chamber; 1B Mana Flare; 0B Mana Reflection; 1B Manabarbs; 0B Sol Ring; 0H Grizzly Bears; 0H Burst of Energy; libs Forest*4",
        );
        let flare = g.obj(1);
        exec(&mut g, "mana 4; req; chk reason=Priority; chk mana 0=C:4");
        let before = g.state.rules.players[0].mana.clone();
        assert_eq!(production_rows(&g).len(), 1);
        exec(
            &mut g,
            if keep {
                "cast 5; mana 0"
            } else {
                "cast 6; t 0; mana 0"
            },
        );
        let req = g.req();
        assert_eq!(
            (req.player, &req.reason),
            (
                PlayerId(0),
                &Reason::ManaColor {
                    source: Some(flare),
                    amount: Some(Quantity::from(1)),
                }
            )
        );
        assert_eq!(
            req.candidates,
            [
                Candidate::Color { color: Color::U },
                Candidate::Color { color: Color::G }
            ]
        );
        assert!(
            g.state.rules.stack.len() == 1
                && !matches!(g.state.rules.stack[0].kind, StackKind::Triggered { .. })
                && g.state.rules.pending_triggers.len() == 1
        );
        check(&g, "mana 0=C:4,U:2,G:2");
        assert_recoverable((&g).into());
        reject_forged(
            &g,
            |s| {
                let b = &mut s["frame"]["mana"]["ordered"][0]["witness"]["production"]["buckets"];
                assert_eq!(b.as_array().unwrap().len(), 2);
                b[0]["color"] = serde_json::json!("R");
            },
            "snapshot immediate mana continuation invariant",
        );
        let mut g = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
        let restored = g.req();
        assert_eq!(restored, req);
        assert!(
            g.respond(
                PlayerId(0),
                restored.id,
                Answer::Pick {
                    picks: vec![vec![2]]
                }
            )
            .is_err()
        );
        exec(&mut g, &format!("col {col_str}; req; chk reason=Pay"));
        check(
            &g,
            if color == Color::U {
                "mana 0=C:4,U:3,G:2"
            } else {
                "mana 0=C:4,U:2,G:3"
            },
        );
        let rows = production_rows(&g);
        assert!(rows.len() == 3 && rows[2].source == flare && rows[2].activation.is_none());
        assert_eq!(
            rows[2].buckets,
            [ManaBucket {
                color,
                amount: 1.into(),
                restriction: None,
                kept: false
            }]
        );
        exec(&mut g, "pay -; req; chk reason=Priority");
        check(
            &g,
            if keep {
                "tap 0=y; stack=2"
            } else {
                "tap 0=n; stack=0"
            },
        );
        assert!(g.state.rules.pending_triggers.is_empty());
        if !keep {
            assert_eq!(g.state.rules.players[0].mana, before);
        }
        assert_recoverable((&g).into());
    }

    // Mana Reflection + Nyxbloom Ancient apply once each -> 6G 6U, single Manabarbs trigger.
    let mut g = setup(
        &[
            MANA_REFLECTION,
            NYXBLOOM_ANCIENT,
            SIMIC_GROWTH_CHAMBER,
            MANABARBS,
        ],
        "any; profile=mana-production; unstarted; 0B Simic Growth Chamber; 0B Mana Reflection; 0B Nyxbloom Ancient; 1B Manabarbs; libs Forest*4",
    );
    exec(
        &mut g,
        "mana 0; req; chk reason=Priority; chk mana 0=G:6,U:6; chk stack=1",
    );
    assert_eq!(production_rows(&g).len(), 1);
    let row = g
        .trace()
        .occurrences()
        .find(|r| r.actual.mana.is_some())
        .unwrap();
    let ProposedEvent::AddMana { buckets, .. } = &row.proposed else {
        panic!("add mana")
    };
    assert!(buckets.len() == 2 && row.quantities.len() == 2);
    for (b, app) in buckets.iter().zip(&row.quantities) {
        assert!(
            b.amount == 1.into()
                && app.original == 1.into()
                && app.amount == 6.into()
                && app.applied.len() == 2
                && app.applied[0] != app.applied[1]
        );
    }
    assert_recoverable((&g).into());
}

#[test]
fn mana_events_reverse_bundled_children_through_nested_payment() {
    use mtg_contracts::{
        CostTerm, ManaActivationRestriction, ManaProduction,
        kir::{Node, PlayerExpr, Verb},
    };
    for kept in [false, true] {
        let mut cat =
            mtg_witness::catalog(&[WILD_GROWTH, MANABARBS, MANA_REFLECTION, BURST_OF_ENERGY]);
        let signet = cat
            .definitions
            .iter_mut()
            .find(|d| d.name == "Izzet Signet")
            .unwrap();
        let abil = &mut signet.mana_abilities[0];
        let cost = abil
            .costs
            .0
            .iter_mut()
            .find_map(|t| match t {
                CostTerm::Mana { cost } => Some(cost),
                _ => None,
            })
            .unwrap();
        (cost.generic, cost.colored) = (0.into(), vec![Color::G; 3]);
        abil.restriction = Some(ManaActivationRestriction::OnceEachTurn);
        abil.production = ManaProduction::Fixed {
            symbols: vec![Color::U],
        };
        if kept {
            abil.riders = vec![Node::Do(Verb::GainLife {
                player: PlayerExpr::you(mtg_contracts::kir::Context::Activated),
                amount: Amount::Fixed { value: 1.into() },
            })];
        }
        signet.source_labels = None;
        signet.capabilities = signet.requirements();
        let mut g = Board::from_catalog(cat, "mana-production-reversal")
            .hand(0, "Wild Growth")
            .battlefield_n(0, "Forest", 2)
            .battlefield(0, "Izzet Signet")
            .hand(0, "Grizzly Bears")
            .battlefield(0, "Sol Ring")
            .battlefield(1, "Manabarbs")
            .hand(0, "Burst of Energy")
            .battlefield(0, "Plains")
            .battlefield(0, "Mana Reflection")
            .libraries("Forest", 4)
            .game(TraceMode::Detailed);
        exec(
            &mut g,
            "play 0 t=1 pay=2; to Main2; chk step=Main2; mana 5; req; cast 4; mana 3; mana 1; req; chk mana 0=C:4,G:3",
        );
        let manabarbs = g.state.rules.pending_triggers[0].id;
        exec(&mut g, "pay -; req; chk mana 0=C:4,U:2; recover");
        assert!(g.mana_ability_used(g.obj(3)));
        exec(&mut g, "pay -; req; chk reason=Priority; recover");
        check(
            &g,
            if kept {
                "mana 0=C:4,U:2; tap 1=y; tap 3=y; stack=1"
            } else {
                "mana 0=C:4; tap 1=n; tap 3=n; stack=0"
            },
        );
        assert_eq!(g.mana_ability_used(g.obj(3)), kept);
        if kept {
            assert!(
                matches!(&g.state.rules.stack[0].kind, StackKind::Triggered { trigger_id, .. } if *trigger_id == manabarbs)
            );
            exec(&mut g, "play 7 t=3 pay=8; settle_stack");
        } else {
            let pool = &g.state.rules.players[0].mana;
            assert!(!pool.contains_key(&Color::G) && !pool.contains_key(&Color::U));
        }
        check(
            &g,
            &format!("tap 3=n; can_mana 3={}", if kept { "n" } else { "y" }),
        );
        if !kept {
            exec(&mut g, "mana 3; req; chk reason=Pay; recover");
        } else {
            let d = g.req();
            assert!(
                g.respond(d.player, d.id, d.activate_mana(g.obj(3)))
                    .is_err()
            );
        }
    }
}

const LUMBERJACK: &str = record!("383e3fe4-8558-4561-8632-6eadb5d5963c");
const CRUCIBLE: &str = record!("ecfbebc9-7fc7-474e-8c59-8ede800e082e");
const AXEBANE: &str = record!("060e0378-e335-4b3d-82aa-ae36639339f6");
const SANCTUM_WEAVER: &str = record!("acfe7ec0-0606-4d5e-b1fa-25f0c7aeec47");
const LOTUS_BLOSSOM: &str = record!("32e66ea0-5f35-4df8-8d00-580403c51bb5");

/// CR 106.1a, 605.3b: a combination's count is split among its listed colors.
#[test]
fn mana_in_any_combination_splits_as_it_resolves() {
    run_cases(&[
        (
            "lumberjack splits three among red and green after the sacrifice",
            &[LUMBERJACK],
            "any; profile=mana-production; 0B Orcish Lumberjack; 0B Forest",
            "mana 0; pickc 1; chk reason=ManaColor; cols R,G,G; req",
            "zone 1=G0; mana 0=R:1,G:2",
        ),
        (
            "axebane counts defenders as the ability resolves",
            &[AXEBANE],
            "any; profile=mana-production; 0B Axebane Guardian*2",
            "mana 0; cols W,W; req",
            "mana 0=W:2",
        ),
        (
            "sanctum weaver adds one chosen color per enchantment",
            &[SANCTUM_WEAVER, MANA_REFLECTION],
            "any; profile=mana-production; 0B Sanctum Weaver*2; 0H Mana Reflection; 0B Forest*4",
            "mana 0; chk reason 2=ManaColor; col G; req; chk mana 0=G:2; play 2 pay=3..=6; mana 1; chk reason -=ManaColor; col G; req",
            "mana 0=G:6",
        ),
        (
            // CR 608.2h: the sacrificed Blossom's petals are last known.
            "lotus blossom counts its petals after the sacrifice",
            &[LOTUS_BLOSSOM],
            "any; profile=mana-production; 0B Lotus Blossom",
            "to_choice; chk reason=0:OptionalEffect; opt y; settle; to_main 0; mana 0; recover; col U; req",
            "zone 0=G0; mana 0=U:1",
        ),
    ]);

    // CR 106.6: the split keeps the Dragon spend restriction.
    let mut g = setup(
        &[CRUCIBLE],
        "any; profile=mana-production; 0B Crucible of the Spirit Dragon; 0B Plains*2; 0L Plains*4",
    );
    exec(
        &mut g,
        "use 0 pay=1; to_main 0; use 0 pay=2; to_main 0; mana 0; pick 1; num 2; pick 0; chk reason=ManaColor; cols U,B; req",
    );
    check(&g, "ctr 0:storage=0; mana 0=-");
    let mut pool: Vec<_> = (g.state.rules.players[0].restricted_mana.iter())
        .map(|m| (m.color, m.amount.clone()))
        .collect();
    pool.sort();
    assert_eq!(pool, [(Color::U, 1.into()), (Color::B, 1.into())]);
}

#[test]
fn x_only_mana_pays_costs_with_x_and_x_spells_trigger() {
    use super::{continuous::MIRROR_ENTITY, entry_x::WALKING_BALLISTA};
    let mut g = setup(
        &[
            ROSHEEN,
            MATTERBENDING_MAGE,
            SOL_RING,
            WALKING_BALLISTA,
            MIRROR_ENTITY,
        ],
        "any; 0B Rosheen Meanderer; 0B Matterbending Mage; 0B Mirror Entity; 0B Plains; \
         0H Sol Ring; 0H Walking Ballista; 1B Colossal Dreadmaw",
    );
    // CR 106.6, 107.3: Rosheen's mana can't pay for Sol Ring, but pays
    // for Walking Ballista's {X}{X} and Mirror Entity's {X}.
    exec(&mut g, "mana 0; cast 4; finish_undo");
    check(&g, "zone 4=H0");
    exec(
        &mut g,
        "cast 5; x 1; finish; settle_stack; act 2; x 2; finish; settle_stack",
    );
    check(&g, "ctr 5:+1=1; pt 2=2/2");
    // CR 202.1: only a spell with {X} in its mana cost triggers the Mage.
    exec(&mut g, "cast 4; mana 3; finish");
    check(&g, "stack=1");
    exec(&mut g, "settle_stack");
    let d = super::evasion::attack(&mut g, &[1]);
    assert_eq!(super::evasion::offered(&g, &d)[&6], Vec::<u32>::new());
}

#[test]
fn x_only_mana_pays_an_opponents_unless_pays_x() {
    // CR 106.6, 107.3: Esper Sentinel's {X} is a cost with {X}, though its
    // controller's creature sets X and the payer pays it during resolution.
    let mut g = setup(
        &[super::where_x::ESPER_SENTINEL, ROSHEEN, SOL_RING],
        "any; 1B Esper Sentinel; 0B Rosheen Meanderer; 0B Plains; 0H Sol Ring; libs Island*6",
    );
    let hand1 = g.hand_cards(1).len();
    exec(
        &mut g,
        "mana 1; cast 3; pay 2; to_choice; chk reason=0:OptionalEffect; opt y; finish; settle",
    );
    check(&g, "zone 3=B");
    assert_eq!(g.hand_cards(1).len(), hand1);
}
