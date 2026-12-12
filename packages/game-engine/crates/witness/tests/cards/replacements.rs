//! Quantity & counter/token replacements, effect-vs-cost origin, APNAP ordering, concession
//! rebuild, and chosen creature-type mana.
//! CR 111.1/13, 118.11, 122.6, 306.5b, 614.1a/c/5/6/12/16, 616.1-2, 715.3a, 800.4a.
use history_query::HistoryFact;
use mtg_contracts::kir::{self, StaticEffect, StaticRule};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const HARDENED_SCALES: &str = record!("a1f3da21-af6d-450e-bf0b-985d158418e6");
const GIRD_FOR_BATTLE: &str = record!("bc72d463-8818-4c19-bd5a-f47841d1adb0");
const BATTLEGROWTH: &str = record!("650bf82e-7f83-470c-bf4a-34281bfe9341");
const FAITHFUL_WATCHDOG: &str = record!("139fb542-89fd-4b9e-87e6-ec925bcca93a");
const HISTORY_OF_BENALIA: &str = record!("c15bb7eb-aaaa-4468-9641-8f706d6137e8");
const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");
const UNCLAIMED_TERRITORY: &str = record!("584b15f2-6ae9-413a-8b8d-9244dbea4878");
const CAVERN_OF_SOULS: &str = record!("89ca686a-7c72-4d8f-9290-e89635624a83");

#[test]
fn battlefield_statics_omit_only_the_sources_own_entry() {
    let g = setup(
        &[record!(witness_only "4bba3663-7f3c-4589-88aa-cf0bfe36b171")],
        "any; 0B Crumbling Necropolis; 1B Imposing Sovereign; 0B Glorious Anthem",
    );
    let view = g.observe_seat(0).view;
    for (card, rows) in [(0, 0), (1, 1), (2, 1)] {
        let handle = g.handle_for(view.viewer, g.obj(card)).unwrap();
        let object = view.objects.iter().find(|o| o.handle == handle).unwrap();
        assert_eq!(object.statics.len(), rows, "card {card}");
    }
}

pub(super) fn add_quantity_fixture(
    catalog: &mut Catalog,
    event: kir::QuantityEvent,
    change: QuantityModification,
) {
    let s = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    s.source_labels = None;
    s.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::Rule {
            rule: StaticRule::ModifyQuantity { event, change },
            condition: None,
        },
    });
    s.capabilities.insert(Capability::QuantityReplacementV1);
}

fn until_choice(g: &mut Game) -> Decision<Rules> {
    let d =
        g.pass_until(|game, d| d.reason != Reason::Priority || game.state.rules.stack.is_empty());
    assert_restorable(g);
    d
}

fn pick_repl(g: &mut Game, d: &Decision<Rules>, card: u32) {
    let c = Candidate::Replacement {
        choice: ReplacementOption::Source {
            object: g.obj(card),
        },
    };
    g.reply(d, d.pick_one(&c).unwrap());
}

/// CR 119.10, 121.6, 504.1, 614.5, 616.1: choose the order per gain. A
/// replaced draw's children share its exclusions, but only the first
/// completed draw in the active player's draw step is exempt from Insight.
#[test]
fn printed_life_and_draw_replacements() {
    const ANGEL: &str = record!("635fe908-6f58-4c9e-ac55-0775a7c6f278");
    const BOON: &str = record!("b86d3142-568a-4eea-b1ae-5fcfc1453533");
    const VORTEX: &str = record!("7652f328-e142-494b-a869-772ced10c26a");
    const THOUGHT: &str = record!("692a6833-3014-42f6-b1ad-333bb3292c65");
    const INSIGHT: &str = record!("1c9e1f75-73f0-4846-b53f-458a0984b1bb");
    for (first, expected) in [(1, "life 0=25; pt 1=4/4"), (2, "life 0=24; pt 1=2/2")] {
        let mut g = setup(
            &[ANGEL, BOON],
            "life 0=21; 0B Pristine Talisman; 0B Angel of Vitality; 0B Boon Reflection; 0H Sign in Blood; 0B Swamp*2",
        );
        exec(
            &mut g,
            "mana 0; req; chk reason=0:Replacement; chk life 0=21; restore",
        );
        let d = g.req();
        pick_repl(&mut g, &d, first);
        exec(&mut g, "req");
        check(&g, expected);
        if first == 1 {
            exec(&mut g, "play 3 t=p0 pay=4,5");
            check(&g, "life 0=23; pt 1=2/2");
        }
        g.checked_recoverable();
    }
    mtg_witness::run_cases(&[
        (
            "another player's replacement eliminates the gain",
            &[VORTEX, ANGEL],
            "1B Sulfuric Vortex; 0B Pristine Talisman; 0B Angel of Vitality",
            "mana 1; req",
            "life 0=40; mana 0=C:1",
        ),
        (
            "Insight checks each child of the turn draw, then the later draw",
            &[THOUGHT, INSIGHT],
            "step=Upkeep; 0B Thought Reflection; 0B Teferi's Ageless Insight; 0B Grizzly Bears; 0H Pressure Point; 0B Plains*2; libs Island*9",
            "to Draw; chk hand 0=4; play 3 t=2 pay=4,5",
            "hand 0=7; lib 0=2",
        ),
        (
            "each original draw can be replaced",
            &[THOUGHT],
            "0B Thought Reflection; 0H Sign in Blood; 0B Swamp*2; libs Island*5",
            "play 1 t=p0 pay=2,3",
            "hand 0=4; life 0=38",
        ),
    ]);
}

/// Instruction-count and empty-library Skip replacements.
#[test]
fn draw_count_and_empty_library_replacements() {
    let p = PlayerId(0);
    for (name, land, to_p, lib_n, keep, skip, want) in [
        ("Pressure Point", "Plains", false, 2, false, true, 2),
        ("Pressure Point", "Plains", false, 2, true, false, 1),
        ("Pressure Point", "Plains", false, 1, false, true, 2),
        ("Sign in Blood", "Swamp", true, 0, false, false, 3),
        ("Sign in Blood", "Swamp", true, 0, false, true, 3),
    ] {
        let mut cat = FixtureCatalog::Witness.get().clone();
        let draw_ev = kir::QuantityEvent::DrawCards {
            max_hand_size: Some(0),
        };
        add_quantity_fixture(
            &mut cat,
            draw_ev,
            QuantityModification::Add { amount: 1.into() },
        );
        if skip {
            add_quantity_fixture(
                &mut cat,
                kir::QuantityEvent::DrawFromEmptyLibrary,
                QuantityModification::Skip,
            );
        }
        let mut b = Board::from_catalog(cat, "e3-draw")
            .hand(0, name)
            .battlefield_n(0, land, 2)
            .battlefield(0, "Grizzly Bears");
        if keep {
            b = b.hand(0, "Island");
        }
        for _ in 0..lib_n {
            b = b.library_card("Island", 0);
        }
        let mut g = b.empty_libraries().game(TraceMode::Detailed);
        g.actual_journal = Some(Box::default());
        let tgt = if to_p {
            TargetEntity::Player { player: p }
        } else {
            TargetEntity::Object { object: g.obj(3) }
        };
        g.play_spell(0).targets(vec![tgt]).resolve();
        let j = g.actual_journal.take().unwrap();
        let draws: Vec<_> = j
            .actuals
            .iter()
            .filter(|a| {
                a.facet(FacetKind::DrawInstruction).is_some() || a.facet(FacetKind::Draw).is_some()
            })
            .collect();
        let (instr, atts) = draws.split_first().unwrap();
        assert_eq!(
            instr.facet(FacetKind::DrawInstruction),
            Some(&Facet::DrawInstruction {
                player: p,
                count: Quantity::from(want as i64)
            })
        );
        assert_eq!(
            instr.lineage.as_ref().map(|l| l.applied.len()),
            (!keep).then_some(1)
        );
        assert_eq!(atts.len(), want);
        let done = want.min(lib_n);
        for (i, a) in atts.iter().enumerate() {
            let status = if i < done {
                DrawStatus::Completed
            } else if skip {
                DrawStatus::Replaced
            } else {
                DrawStatus::Failed
            };
            assert_eq!(
                a.facet(FacetKind::Draw),
                Some(&Facet::Draw { player: p, status })
            );
            assert_eq!(a.zone_change().is_some(), i < done);
            assert_eq!(
                a.lineage.as_ref().map(|l| l.applied.len()),
                (i >= done && skip).then_some(1)
            );
        }
        assert_eq!(
            turn_history(&g, 0)
                .filter(|f| matches!(f, HistoryFact::Drew {}))
                .count(),
            done
        );
        assert_eq!(g.is_live(p), done == want || skip);
        g.checked_recoverable();
    }
}

/// CR 118.11, 122.6, 306.5b, 614.1c/16, 616.1, 715.3a, 800.4a: Scales+Season ordering & lineage,
/// Watchdog entry counters, Saga entry lore, Jace entry/cost/proliferate, APNAP Gird ordering,
/// and suspended concession rebuild + restore.
#[test]
fn counter_token_replacements_ordering_origin_apnap_and_concession() {
    let transfer_cards = &[
        record!("10d366cb-b92f-401c-a88e-60b267bd8ae5"),
        record!("d27bb97d-286b-4947-8d7b-443e4df93319"),
        HARDENED_SCALES,
        DOUBLING_SEASON,
    ];
    // CR 122.5, 800.4a. Either suspended choice loses its recipient.
    for choice in ["", "pick 0; choice"] {
        let mut g = setup(
            transfer_cards,
            "any; 0H Weapon Rack; 0B Forest*5; 0B Nesting Grounds; 1B Grizzly Bears; 1B Hardened Scales; 1B Doubling Season; libs Forest*8",
        );
        exec(&mut g, "play 0 pay=1..=4; act 6; t 0 | 7; pay 5; choice");
        exec(&mut g, choice);
        exec(&mut g, "concede 1; req; recover; settle");
        check(&g, "ctr 0:+1=3; stack=0");
    }
    // CR 122.5: the debit waits for the credit's replacement choice.
    for (first, credited) in [(8, 4), (9, 3)] {
        let mut g = setup(
            transfer_cards,
            "any; 0H Weapon Rack; 0B Forest*5; 0B Nesting Grounds; 0B Grizzly Bears; 0B Hardened Scales; 0B Doubling Season; libs Forest*8",
        );
        exec(
            &mut g,
            "play 0 pay=1..=4; act 6; t 0 | 7; pay 5; choice; recover; pick 0",
        );
        let d = until_choice(&mut g);
        check(&g, "ctr 0:+1=6; ctr 7:+1=0");
        pick_repl(&mut g, &d, first);
        exec(&mut g, "settle");
        check(&g, &format!("ctr 0:+1=5; ctr 7:+1={credited}"));
    }
    for scales_first in [true, false] {
        let mut g = setup(
            &[BATTLEGROWTH, HARDENED_SCALES, DOUBLING_SEASON],
            "any; seed=12; 0H Battlegrowth; 0B Forest; 0B Grizzly Bears; 0B Hardened Scales; 0B Doubling Season; libs Island*6",
        );
        let bears = g.obj(2);
        exec(&mut g, "play 0 t=2 pay=1 prio");
        let d = until_choice(&mut g);
        assert_eq!(d.player, PlayerId(0));
        assert_eq!(
            d.reason,
            Reason::Replacement {
                affected: Some(TargetEntity::Object { object: bears })
            }
        );
        check(&g, "ctr 2:+1=0");
        let labels = crate::checked_decision_labels(&g, &d)
            .decision_context
            .unwrap()
            .candidates;
        for (cand, lbl) in d.candidates.iter().zip(labels) {
            match cand {
                Candidate::Replacement {
                    choice: ReplacementOption::Source { object },
                } => {
                    let q = if object.card == CardId(3) {
                        "If one or more +1/+1 counters would be put on a creature you control, that many plus one +1/+1 counters are put on it instead."
                    } else {
                        "If an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead."
                    };
                    assert_eq!(
                        (lbl.text.as_str(), lbl.source.unwrap().object),
                        (q, Some(g.handle_for(PlayerId(0), *object).unwrap()))
                    );
                }
                Candidate::Object { object } if *object == bears => {
                    assert_eq!((lbl.text.as_str(), lbl.source), ("Grizzly Bears", None))
                }
                _ => panic!("{cand:?}"),
            }
        }
        g.checked_recoverable();
        g.actual_journal = Some(Box::default());
        pick_repl(&mut g, &d, if scales_first { 3 } else { 4 });
        assert_eq!(until_choice(&mut g).reason, Reason::Priority);
        let want = if scales_first { 4 } else { 3 };
        check(&g, &format!("ctr 2:+1={want}"));
        let (sc, se) = (
            ReplacementKey {
                source: g.obj(3),
                ability: 0,
            },
            ReplacementKey {
                source: g.obj(4),
                ability: 1,
            },
        );
        let order = if scales_first {
            vec![sc, se]
        } else {
            vec![se, sc]
        };
        let j = g.actual_journal.take().unwrap();
        let lin: Vec<_> = j
            .actuals
            .iter()
            .filter_map(|a| {
                let c = a.counters()?;
                (c.holder
                    == CounterHolder::Object {
                        object: g.obj(2),
                        controller: PlayerId(0),
                    })
                .then(|| {
                    (
                        c.delta(),
                        a.lineage.as_ref().map_or(vec![], |l| l.applied.clone()),
                    )
                })
            })
            .collect();
        assert_eq!(lin, vec![(Quantity::from(want), order)]);
        g.checked_recoverable();
    }

    // Faithful Watchdog entry counters: (3+1)*2 = 8; History of Benalia + Season: 2 lore -> 4 Knights.
    let mut g = setup(
        &[FAITHFUL_WATCHDOG, HARDENED_SCALES, DOUBLING_SEASON],
        "any; trace=Stream; 0H Faithful Watchdog; 0B Forest; 0B Plains; 0B Hardened Scales; 0B Doubling Season; libs Island*6",
    );
    exec(&mut g, "play 0 pay=1,2 prio");
    let d = until_choice(&mut g);
    assert_eq!(
        d.reason,
        Reason::Replacement {
            affected: Some(TargetEntity::Object { object: g.obj(0) })
        }
    );
    pick_repl(&mut g, &d, 3);
    assert_eq!(until_choice(&mut g).reason, Reason::Priority);
    check(&g, "ctr 0:+1=8");
    g.checked_recoverable();

    let mut g = setup(
        &[HISTORY_OF_BENALIA, DOUBLING_SEASON],
        "any; 0H History of Benalia; 0B Plains*3; 0B Doubling Season; libs Island*6",
    );
    exec(&mut g, "play 0 pay=1,2,3 prio; settle_order");
    check(&g, "zone 0=B; ctr 0:lore=2; tok 0=4");

    // Jace + Doubling Season: entry 6, +2 loyalty cost -> 8 (Cost origin, no lineage), proliferate -> 10.
    let mut g = setup(
        &[super::planeswalker::JACE, DOUBLING_SEASON, CONTENTIOUS_PLAN],
        "any; 0H Jace Beleren; 0H Contentious Plan; 0B Island*5; 0B Doubling Season; libs Island*8",
    );
    exec(&mut g, "play 0 pay=2,3,4 check");
    check(&g, "ctr 0:loyalty=6");
    let jace = g.obj(0);
    g.actual_journal = Some(Box::default());
    exec(&mut g, "act 0.0; req");
    check(&g, "ctr 0:loyalty=8");
    let j = g.actual_journal.take().unwrap();
    let cost: Vec<_> = j
        .actuals
        .iter()
        .filter(|a| a.counters().is_some())
        .map(|a| {
            (
                a.origin.root,
                a.lineage.is_some(),
                a.counters().unwrap().delta(),
            )
        })
        .collect();
    assert_eq!(cost, vec![(Root::Cost(CostOf::Loyalty), false, 2.into())]);
    exec(&mut g, "settle; play 1 pay=5,6 prio");
    crate::proliferate(&mut g, 0, &[(jace, true)], None);
    exec(&mut g, "settle");
    check(&g, "ctr 0:loyalty=10");

    // Gird for Battle APNAP ordering in both target orders + unrelated P1 concession.
    for tgts in ["2,3", "3,2"] {
        let mut g = setup(
            &[GIRD_FOR_BATTLE, HARDENED_SCALES, DOUBLING_SEASON],
            "any; 0H Gird for Battle; 0B Plains; 0B Grizzly Bears; 2B Grizzly Bears; 2B Hardened Scales; 2B Doubling Season; 0B Hardened Scales; 0B Doubling Season; libs Island*6",
        );
        exec(&mut g, &format!("cast 0; t {tgts}; pay 1"));
        let d1 = until_choice(&mut g);
        assert_eq!(d1.player, PlayerId(0));
        assert_eq!(
            d1.reason,
            Reason::Replacement {
                affected: Some(TargetEntity::Object { object: g.obj(2) })
            }
        );
        pick_repl(&mut g, &d1, 6);
        let d2 = until_choice(&mut g);
        assert_eq!(d2.player, PlayerId(2));
        assert_eq!(
            d2.reason,
            Reason::Replacement {
                affected: Some(TargetEntity::Object { object: g.obj(3) })
            }
        );
        check(&g, "ctr 2:+1=0; ctr 3:+1=0");
        pick_repl(&mut g, &d2, 5);
        exec(&mut g, "concede 1");
        assert_eq!(until_choice(&mut g).reason, Reason::Priority);
        check(&g, "ctr 2:+1=4; ctr 3:+1=3");
        g.checked_recoverable();
    }

    // Concession mid-replacement rebuilds suspended order and matches restored replay.
    let mut g = setup(
        &[GIRD_FOR_BATTLE, HARDENED_SCALES, DOUBLING_SEASON],
        "any; 0H Gird for Battle; 0B Plains; 0B Grizzly Bears; 2B Grizzly Bears; 2B Hardened Scales; 2B Doubling Season; libs Island*6",
    );
    let theirs = g.obj(3);
    exec(&mut g, "cast 0; t 3,2; pay 1");
    let d = until_choice(&mut g);
    assert_eq!(d.player, PlayerId(2));
    exec(&mut g, "concede 2; recover");
    assert!(
        matches!(g.advance(Budget::new(1)), Advance::Suspended { .. })
            && g.current(theirs).is_err()
    );
    check(&g, "live 2=n; ctr 2:+1=0");
    let mut restored = restore_snapshot(&g, &g.snapshot().unwrap());
    for r in [&mut g, &mut restored] {
        assert_eq!(until_choice(r).reason, Reason::Priority);
        check(r, "ctr 2:+1=1");
    }
    assert_eq!(restored.snapshot().unwrap(), g.snapshot().unwrap());
}

/// Chosen creature-type lands: private entry choice in hand, restricted mana eligibility, reversal
/// on mismatch, and `mana_uncounterable` flag.
#[test]
fn chosen_creature_type_mana_can_only_pay_the_linked_purchase() {
    let elf = kir::CreatureType::from_name("Elf").unwrap();
    for (raw, land, spell, protects) in [
        (
            UNCLAIMED_TERRITORY,
            "Unclaimed Territory",
            "Llanowar Elves",
            false,
        ),
        (CAVERN_OF_SOULS, "Cavern of Souls", "Llanowar Elves", true),
        (CAVERN_OF_SOULS, "Cavern of Souls", "Grizzly Bears", false),
    ] {
        let mut g = setup(
            &[raw],
            &format!("any; 0H {land}; 0H {spell}; libs Island*6"),
        );
        exec(&mut g, "land 0");
        let d = g.req();
        assert!(d.player == PlayerId(0) && matches!(d.reason, Reason::Replacement { .. }));
        check(&g, "zone 0=H0");
        assert_restorable(&g);
        let oid = mtg_witness::lower(raw).oracle_id;
        for seat in 1..4 {
            let o = g.observe_seat(seat);
            assert!(o.decision.is_none() && o.view.objects.iter().all(|x| x.oracle_id != oid));
        }
        g.reply(
            &d,
            d.pick_one(&Candidate::CreatureType { kind: elf }).unwrap(),
        );
        g.req();
        assert_eq!(
            g.current(g.obj(0)).unwrap().entry_selection,
            Some(EntrySelection::CreatureType { kind: elf })
        );
        exec(&mut g, "cast 1; mana 0");
        let d = g.req();
        let ab = Candidate::ManaAbility {
            ability: ManaAbilityIdentity::Printed { index: 1 },
        };
        g.reply(&d, d.pick_one(&ab).unwrap());
        exec(&mut g, "col G");
        let d = g.req();
        let Shape::Pay { pool, .. } = &d.shape else {
            panic!("{d:?}")
        };
        let ok = spell == "Llanowar Elves";
        assert_eq!(pool.restricted.len(), usize::from(ok));
        assert_eq!(g.state.rules.players[0].restricted_mana.len(), 1);
        exec(&mut g, "finish_undo");
        g.req();
        assert!(g.state.rules.players[0].restricted_mana.is_empty());
        if ok {
            assert_eq!(
                g.state.rules.stack.last().unwrap().mana_uncounterable,
                protects
            );
        } else {
            check(&g, "stack=0");
        }
        g.checked_recoverable();
    }
}
