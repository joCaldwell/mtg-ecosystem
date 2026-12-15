//! Simultaneous trigger occurrences: per-source lifelink triggers + forgeries, granted/printed
//! grouped combat damage, shared entry+placement member, and COR-14 private library ordering.
//! CR 119.9, 120.3f, 510.2, 702.15e.
use super::*;
use mtg_contracts::kir::*;
use mtg_core::TriggerEventRead;
use mtg_witness::{check, exec, record, setup};

const SPEAKER: &str = record!("e4bacf1b-0a45-4c73-857d-dffadb7e6fa5");
const VITO: &str = record!("7336a541-3ae9-4ab2-acb8-f574c0a5b3a9");
const FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const DORMANT: &str = record!("2bc3d5b2-076f-4e01-87be-28d7eb70a2db");
const NOURISH: &str = record!("9d5e82d3-79ac-4dbe-80e8-1db6dd6c8767");

fn gain(w: &TriggerEventWitness) -> (Quantity, &mtg_core::EventId) {
    let TriggerEventWitness::LifeGained { amount, member, .. } = w else {
        panic!("{w:?}")
    };
    (amount.clone(), member)
}

#[test]
fn simultaneous_occurrences_lifelink_damage_groups_and_entry_placement() {
    for (second, pwr) in [("Vampire Nighthawk", 2i64), ("Speaker of the Heavens", 1)] {
        let b = format!(
            "step=BeginCombat; 0B Speaker of the Heavens; 0B {second}; 0B Vito, Thorn of the Dusk Rose; libs Island*6"
        );
        let mut g = setup(&[VITO, SPEAKER], &b);
        exec(&mut g, "atk 0->1,1->1; blk -");
        drive(&mut g, &[], |g| {
            matches!(
                g.state.rules.frame,
                Frame::TriggerOrder { .. } | Frame::TriggerTargets { .. }
            )
        });
        // Equal gains read the same amount: no order to choose (CR 603.3b).
        let ord = g.req();
        assert_eq!(ord.reason == Reason::OrderTriggers, pwr != 1);
        let ordered: Vec<_> = (g.state.rules.stack.iter())
            .filter_map(|e| match &e.kind {
                StackKind::Triggered { witness, .. } => Some(witness),
                _ => None,
            })
            .chain(g.state.rules.pending_triggers.iter().map(|t| &t.witness))
            .map(gain)
            .collect();
        let [(g0, m0), (g1, m1)] = ordered.as_slice() else {
            panic!()
        };
        assert!(m0.occurrence == m1.occurrence && m0 != m1);
        let mut gs = [g0.clone(), g1.clone()];
        gs.sort();
        assert_eq!(gs, [1.into(), pwr.into()]);
        let ordered = [(*m0).clone(), (*m1).clone()];
        assert_recoverable_pending(&g);
        let dmg = 1 + pwr;
        check(&g, &format!("life 0={}; life 1={}", 40 + dmg, 40 - dmg));
        exec(
            &mut g,
            if pwr == 1 {
                "t p1; t p1"
            } else {
                "order 0,1; t p1; t p1"
            },
        );
        assert_eq!(g.req().reason, Reason::Priority);
        for (e, want) in g.state.rules.stack.iter().zip(&ordered) {
            assert!(
                matches!(&e.kind, StackKind::Triggered { witness, .. } if gain(witness).1 == want)
            );
        }
        assert_recoverable_pending(&g);
        for (unk, err) in [
            (false, "duplicate trigger occurrence"),
            (true, "triggered invocation invariant"),
        ] {
            let mut f = dup_trigger(&g, 0);
            if unk
                && let StackKind::Triggered {
                    witness: TriggerEventWitness::LifeGained { member, .. },
                    ..
                } = &mut f.state.rules.stack.last_mut().unwrap().kind
            {
                member.member = u32::MAX;
            }
            assert_forgery_rejected(&g, f, err);
        }
        exec(&mut g, "settle");
        check(&g, &format!("life 0={}; life 1={}", 40 + dmg, 40 - 2 * dmg));
    }

    for granted in [false, true] {
        let mut defs = compiled(&[DORMANT], false);
        let StaticEffect::Continuous { changes, .. } = &mut defs[0].static_abilities[1].effect
        else {
            panic!()
        };
        let abil = changes
            .iter_mut()
            .find_map(|c| match c {
                Change::GrantAbility {
                    ability: GrantedAbility::Triggered(a),
                } => Some(a),
                _ => None,
            })
            .unwrap();
        let dp = EventPattern::DealsDamage {
            source: Pred::default(),
            combat: true,
            recipient: None,
            permanent_recipient: None,
        };
        abil.condition = TriggerCondition::on(EventPattern::Grouped {
            by: EventGroupBy::Source,
            pattern: Box::new(dp),
        });
        if !granted {
            let p = abil.clone();
            defs[0].static_abilities.remove(1);
            defs[0].triggered.push(p);
        }
        defs[0].source_labels = None;
        defs[0].capabilities = defs[0].requirements();
        assert_eq!(definition_tiers(&defs[0]).unwrap(), Tiers::EXECUTES);
        let mut g = Board::new(mtg_witness::catalog_defs(defs), "trigger-occ")
            .step(TurnStep::BeginningCombat)
            .battlefield_n(0, "Grizzly Bears", 2)
            .battlefield(1, "Dormant Sliver")
            .libraries("Island", 6)
            .start();
        let atks = [g.obj(0), g.obj(1)];
        exec(&mut g, "atk 0->1,1->1; blk -");
        drive(&mut g, &[], triggered);
        let h1 = g.hand_cards(1).len();
        // One bearer and no read fact tells the two triggers apart: no order.
        assert_eq!(g.req().reason, Reason::Priority);
        let mut srcs: Vec<_> = g
            .state
            .rules
            .stack
            .iter()
            .map(|e| match &e.kind {
                StackKind::Triggered {
                    ability,
                    witness: TriggerEventWitness::Grouped { members, .. },
                    ..
                } => {
                    assert_eq!(
                        matches!(ability, EffectiveTriggerAbility::Granted { .. }),
                        granted
                    );
                    let [m] = members.as_slice() else { panic!() };
                    let TriggerEventWitness::DamageDealt { damage, .. } = &m.witness else {
                        panic!()
                    };
                    damage.source.object
                }
                _ => panic!(),
            })
            .collect();
        srcs.sort();
        assert_eq!(srcs, atks);
        assert_recoverable_pending(&g);
        assert_forgery_rejected(&g, dup_trigger(&g, 0), "duplicate trigger occurrence");

        let mut f = snap(&g);
        let [s0, s1] = f.state.rules.stack.as_mut_slice() else {
            unreachable!()
        };
        if let (
            StackKind::Triggered {
                witness: TriggerEventWitness::Grouped { members: m0, .. },
                ..
            },
            StackKind::Triggered {
                witness: TriggerEventWitness::Grouped { members: m1, .. },
                ..
            },
        ) = (&s0.kind, &mut s1.kind)
        {
            assert!(m0[0].id.occurrence == m1[0].id.occurrence && m0[0].id != m1[0].id);
            m1[0].id = m0[0].id.clone();
        }
        assert_forgery_rejected(&g, f, "duplicate committed trigger member");
        exec(&mut g, "settle");
        check(&g, &format!("hand 1={}", h1 + 2));
    }

    let mut defs = compiled(&[IMPACT_TREMORS, FEEDER], false);
    let ent = EventPattern::Enters {
        object: Pred(vec![Atom::Type {
            kind: CardKind::Creature,
        }]),
        from: None,
        created: false,
    };
    let ctr = EventPattern::CountersPlaced {
        object: Pred::default(),
        counter: Some(CounterKind::PlusOnePlusOne),
        placer: None,
        per_counter: false,
    };
    defs[0].triggered[0].condition = TriggerCondition::on(EventPattern::AnyOf {
        first: Box::new(ent),
        second: Box::new(ctr),
    });
    defs[0].source_labels = None;
    defs[0].capabilities = defs[0].requirements();
    let mut g = Board::new(mtg_witness::catalog_defs(defs), "trigger-occ")
        .hand(0, "Spike Feeder")
        .battlefield_n(0, "Forest", 3)
        .battlefield(0, "Impact Tremors")
        .libraries("Island", 6)
        .start();
    exec(&mut g, "cast 0; pay 1,2,3");
    drive(&mut g, &[], triggered);
    check(&g, "stack=1");
    assert_recoverable_pending(&g);
    let mut f = dup_trigger(&g, 0);
    let StackKind::Triggered {
        witness: TriggerEventWitness::Entered { entrant, .. },
        ..
    } = &f.state.rules.stack[0].kind
    else {
        panic!()
    };
    let (member, change, holder) = f
        .state
        .rules
        .history
        .records
        .iter()
        .find_map(|r| match (&r.id, &r.fact) {
            (
                mtg_core::HistoryId::Actual(m),
                HistoryFact::CountersPlaced {
                    change,
                    holder: Some(h),
                    ..
                },
            ) if h.object == entrant.object && change.with_entry.is_some() => {
                Some((m.clone(), change.clone(), h.clone()))
            }
            _ => None,
        })
        .unwrap();
    if let StackKind::Triggered {
        witness, binding, ..
    } = &mut f.state.rules.stack[1].kind
    {
        *binding = serde_json::from_value(serde_json::json!({
            "players": { "controller_of_event_object": holder.controller },
            "amounts": { "occurrence": change.delta() }
        }))
        .unwrap();
        *witness = TriggerEventWitness::CounterChanged {
            member,
            change,
            holder,
            ordinal: None,
        };
    }
    assert_forgery_rejected(&g, f, "duplicate committed trigger member");
}

#[test]
fn cor14_private_library_amounts_order_public_trigger_options() {
    let mut defs = compiled(&[VITO, NOURISH], false);
    defs[0].triggered[0].condition = TriggerCondition::on(EventPattern::GainsLife {
        player: PlayerExpr::EachPlayer,
    });
    let you = PlayerExpr::you(Context::Spell);
    let node = Node::Inspect {
        var: 0,
        viewer: you.clone(),
        visibility: InspectVisibility::Private,
        source: InspectSource::LibraryTop {
            player: you.clone(),
            count: 2,
            until: None,
        },
        body: Box::new(Node::ForEach {
            var: 1,
            over: Domain::Objects {
                set: SetExpr::Revealed {
                    var: 0,
                    filter: Pred::default(),
                    except: None,
                },
            },
            body: Box::new(Node::Do(Verb::GainLife {
                player: you,
                amount: Amount::StatOf {
                    object: Ref::BoundVar { id: 1 },
                    stat: Stat::ManaValue,
                },
            })),
        }),
    };
    defs[1].spell.as_mut().unwrap().instructions = vec![Instruction::Kernel {
        source_block: 0,
        node,
    }];
    for d in &mut defs {
        d.source_labels = None;
        d.capabilities = d.requirements();
        assert_eq!(definition_tiers(d).unwrap(), Tiers::EXECUTES);
    }

    let mut res = Vec::new();
    for (top, next) in [
        ("Grizzly Bears", "Pristine Talisman"),
        ("Pristine Talisman", "Grizzly Bears"),
    ] {
        let mut g = Board::new(mtg_witness::catalog_defs(defs.clone()), "trigger-occ")
            .hand(0, "Nourish")
            .battlefield_n(0, "Forest", 2)
            .battlefield(1, "Vito, Thorn of the Dusk Rose")
            .library_card(top, 0)
            .library_card(next, 0)
            .libraries("Island", 6)
            .start();
        let mut seq = Vec::new();
        let mut see = |g: &Game| seq.push(serde_json::to_vec(&g.observe_seat(1)).unwrap());
        see(&g);
        exec(&mut g, "cast 0");
        see(&g);
        exec(&mut g, "pay 1,2");
        see(&g);
        let req = loop {
            let d = g.req();
            see(&g);
            if d.reason == Reason::OrderTriggers {
                break d;
            }
            Driver::pass(&mut g);
        };
        assert!(req.player == PlayerId(1) && req.candidates.len() == 2);
        check(&g, "life 0=45");
        let amts: Vec<_> = req
            .candidates
            .iter()
            .map(|c| match c {
                Candidate::Trigger { trigger } => {
                    gain(
                        &g.state
                            .rules
                            .pending_triggers
                            .iter()
                            .find(|r| r.id == *trigger)
                            .unwrap()
                            .witness,
                    )
                    .0
                }
                _ => panic!(),
            })
            .collect();
        let lbls = g.observe_seat(1).decision_context.unwrap().candidates;
        assert!(
            lbls.len() == 2
                && lbls.iter().zip(&amts).all(|(l, a)| l
                    .event_reads
                    .contains(&TriggerEventRead::Amount { amount: a.clone() }))
        );
        assert_recoverable_pending(&g);
        exec(&mut g, "order 0,1");
        for cmd in ["t p0", "t p2"] {
            see(&g);
            exec(&mut g, cmd);
        }
        loop {
            let d = g.req();
            see(&g);
            assert_eq!(d.reason, Reason::Priority);
            if g.state.rules.stack.is_empty() {
                break;
            }
            Driver::pass(&mut g);
        }
        check(&g, "life 0=43; life 2=37");
        res.push((seq, amts));
    }
    assert!(
        res[0].0 == res[1].0
            && res[0].1 == [2.into(), 3.into()]
            && res[1].1 == [2.into(), 3.into()]
    );
}
