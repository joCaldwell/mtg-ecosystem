//! Retargeting spells & abilities: modal tuples, repeated targets, Wild Ricochet copy, Ward
//! attribution, Unsubstantiate branch switch, ability retargeting, and Willbender.
//! CR 115.5, 115.7, 115.8, 702.21a, 707.10.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const REDIRECT: &str = record!("74a7d880-5a49-412b-af4d-0b4cdb8453ee");
const SHUNT: &str = record!("e714bcfb-b451-4b7b-ab60-4cb845c75647");
const WILD_RICOCHET: &str = record!("8c35fd11-be45-4984-bd83-6e4f3fbc47a9");
const GUARD: &str = record!("b68cf4e6-205e-40b6-b28b-f4b7d8af7017");
const UNSUBSTANTIATE: &str = record!("c387f46f-ad91-4964-8dc6-acefe537fe3c");
const PRIMAL_COMMAND: &str = record!("350f5c0a-563f-41c5-8f7b-10f409bb4d3b");
const SWAT: &str = record!("ae120613-97d6-4393-b39d-c3e6c076f5d6");
const MALFUNCTION: &str = record!("2c49d24a-98a4-43c2-bb59-1ef13d4214c2");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const WILLBENDER: &str = record!("0aae277e-e58e-4115-b5fd-0459451e17ec");

fn resolving(g: &mut Game) -> Decision<Rules> {
    let top = g.state.rules.stack.last().unwrap().id;
    g.pass_until(|game, d| {
        d.reason != Reason::Priority || game.state.rules.stack.last().is_none_or(|e| e.id != top)
    })
}

fn pick_mode_mask(g: &mut Game, mask: u8) {
    let d = g.req();
    let m = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Modes { mask: x, .. } if *x == mask))
        .unwrap()
        .clone();
    g.reply(&d, d.pick_one(&m).unwrap());
}

/// CR 115.7-8, 702.21a, 707.10: Redirect on modal Primal Command & repeated-target spell, Wild
/// Ricochet + Shunt copy, Ward attribution on retarget, and Unsubstantiate stack->creature switch.
#[test]
fn spell_retargeting_modal_repeated_copy_ward_and_branch_switch() {
    let mut g = setup(
        &[REDIRECT, PRIMAL_COMMAND],
        "any; 0H Primal Command; 1H Redirect; 0B Sol Ring; 1B Sol Ring; 1B Grizzly Bears; 0B Forest*5; 1B Island*2; libs Forest*8",
    );
    exec(&mut g, "cast 0");
    pick_mode_mask(&mut g, 3);
    exec(&mut g, "t p0,2; pay 5,6,7,8,9");
    let (aff, mask) = (g.top().unwrap().id, g.top().unwrap().mode_mask);
    exec(&mut g, "pass; cast 1; t s0; pay 10,11");
    let d = resolving(&mut g);
    assert!(
        d.player == PlayerId(1)
            && d.reason == Reason::ResolveEntityChoice
            && d.index(&Candidate::Object { object: g.obj(4) }).is_none()
    );
    let seen = crate::checked_decision_labels(&g, &d);
    let slots = seen.decision_context.unwrap().slots;
    let player = slots[0].original.as_ref().unwrap();
    let ring = slots[1].original.as_ref().unwrap();
    assert_eq!(player.player, Some(PlayerId(0)));
    assert_eq!(ring.object, Some(g.handle_for(d.player, g.obj(2)).unwrap()));
    assert_eq!(
        player.candidate,
        d.index(&Candidate::Player {
            player: PlayerId(0)
        })
    );
    assert_eq!(
        ring.candidate,
        d.index(&Candidate::Object { object: g.obj(2) })
    );
    exec(&mut g, "t p1,3; restore; req");
    assert!((g.top().unwrap().id, g.top().unwrap().mode_mask) == (aff, mask));
    exec(&mut g, "settle");
    check(&g, "life 1=47; zone 2=B; zone 3=L1");

    // Repeated targets on 2-slot damage spell (2 to slot 0, 1 to slot 1): Shunt not offered; Redirect splits freely.
    let mut cat = mtg_witness::catalog(&[REDIRECT, SHUNT]);
    let bolt = cat
        .definitions
        .iter_mut()
        .find(|d| d.name == "Lightning Bolt")
        .unwrap();
    bolt.name = "Separate damage occurrences".into();
    bolt.source_labels = None;
    let prog = bolt.spell.as_mut().unwrap();
    let mut s2 = prog.targets[0].clone();
    (s2.slot, s2.selection_id) = (1, "second_target".into());
    prog.targets.push(s2);
    prog.instructions = [2, 1]
        .into_iter()
        .enumerate()
        .map(|(slot, amt)| {
            Instruction::act(
                Verb::damage(
                    kir::Ref::Source,
                    kir::DamageTo::Ref {
                        who: kir::Ref::Target { slot: slot as u32 },
                    },
                    Amount::fixed(amt),
                ),
                0,
            )
        })
        .collect();
    bolt.capabilities = bolt.requirements();
    assert_eq!(
        kir::definition_tiers(bolt).unwrap(),
        kir::Tiers::SEARCH_HOSTING
    );
    let mut g = Board::from_catalog(cat, "retarget-occ")
        .hand(0, "Separate damage occurrences")
        .hand(1, "Redirect")
        .hand(1, "Shunt")
        .battlefield(0, "Mountain")
        .battlefield_n(1, "Island", 2)
        .battlefield_n(1, "Mountain", 3)
        .libraries("Forest", 8)
        .start();
    exec(&mut g, "cast 0; t p0,p0; pay 3; pass");
    check(&g, "can_cast 2=n");
    exec(&mut g, "cast 1; t s0; pay 4,5");
    assert!(matches!(&resolving(&mut g).shape, Shape::Pick { rules, .. } if rules.is_empty()));
    let snap = g.snapshot().unwrap();
    for (cmd, expect) in [
        ("t p0,p0", "life 0=37; life 1=40"),
        ("t p0,p1", "life 0=38; life 1=39"),
        ("t p1,p0", "life 0=39; life 1=38"),
    ] {
        let mut br = restore_snapshot(&g, &snap);
        exec(&mut br, &format!("{cmd}; restore; settle"));
        check(&br, expect);
    }

    // Wild Ricochet changes original & copies changed target under P1; Shunt redirects copy back to Bears.
    let mut g = setup(
        &[WILD_RICOCHET, SHUNT],
        "any; 0H Unsummon; 1H Wild Ricochet; 0B Grizzly Bears; 1B Llanowar Elves; 0B Island; 1B Mountain*4; 0H Shunt; 0B Mountain*3; libs Forest*8",
    );
    exec(
        &mut g,
        "play 0 t=2 pay=4 prio; pass; cast 1; t s0; pay 5,6,7,8",
    );
    assert_eq!(resolving(&mut g).reason, Reason::ResolveEntityChoice);
    exec(&mut g, "t 3");
    let copy = g.req();
    let seen = crate::checked_decision_labels(&g, &copy);
    let slot = &seen.decision_context.unwrap().slots[0];
    let original = slot.original.as_ref().unwrap();
    assert!(original.candidate.is_none() && original.object.is_some() && slot.empty.is_some());
    exec(&mut g, "restore; t -; req; restore");
    let [orig, copy] = &g.state.rules.stack[..] else {
        panic!()
    };
    assert!(
        orig.targets == [g.obj(3)]
            && copy.targets == orig.targets
            && copy.controller == PlayerId(1)
    );
    exec(&mut g, "cast 9; t s1; pay 10,11,12");
    assert_eq!(resolving(&mut g).reason, Reason::ResolveEntityChoice);
    exec(&mut g, "t 2; req; restore; settle");
    check(&g, "zone 2=H0; zone 3=H1");

    // Ward uses affected spell's controller; Unsubstantiate switches from stack target to creature.
    for opp in [false, true] {
        let mut g = setup(
            &[REDIRECT, GUARD],
            &format!(
                "any; 0H Unsummon; 1H Redirect; 0B Grizzly Bears; {}B Tomakul Honor Guard; 0B Island; 1B Island*2; libs Forest*8",
                usize::from(opp)
            ),
        );
        exec(&mut g, "play 0 t=2 pay=4 prio; pass; cast 1; t s0; pay 5,6");
        assert_eq!(resolving(&mut g).reason, Reason::ResolveEntityChoice);
        exec(&mut g, "t 3; req; restore");
        check(&g, &format!("stack={}", if opp { 2 } else { 1 }));
        if opp {
            let d = resolving(&mut g);
            assert!(d.player == PlayerId(0) && d.reason == Reason::OptionalEffect);
            exec(&mut g, "flag decline; settle");
            check(&g, "zone 3=B");
        } else {
            exec(&mut g, "settle");
            check(&g, "zone 3=H0");
        }
    }

    let mut g = setup(
        &[REDIRECT, UNSUBSTANTIATE],
        "any; 0H Lightning Bolt; 1H Unsubstantiate; 0H Redirect; 0B Grizzly Bears; 0B Sol Ring; 0B Mountain; 0B Island*2; 1B Island*2; libs Forest*8",
    );
    exec(
        &mut g,
        "play 0 t=p1 pay=5 prio; pass; cast 1; t s0; pay 8,9; pass 3; cast 2; t s1; pay 6,7",
    );
    assert!(
        !resolving(&mut g)
            .candidates
            .contains(&Candidate::Object { object: g.obj(4) })
    );
    exec(&mut g, "t 3; req; restore");
    assert!(
        g.top().unwrap().stack_targets.is_empty()
            && g.top().unwrap().targets == [g.obj(3)]
            && resolving(&mut g).reason == Reason::Priority
    );
    check(&g, "stack=1; zone 3=H0");
    g.checked_recoverable();
}

/// CR 115.5, 115.7a/d, 702.21a: Deflecting Swat / Untimely Malfunction on abilities + Ward, and Willbender.
#[test]
fn ability_retargeting_and_willbender_trigger() {
    for (card, trig, guard) in [
        (7u32, true, true),
        (7, false, true),
        (8, false, true),
        (8, true, false),
    ] {
        let mut g = setup(
            &[SWAT, MALFUNCTION, EXCLUSION_MAGE, GUARD],
            &format!(
                "any; 0H Exclusion Mage; 0B Kamahl, Pit Fighter; 0B Island*3; 1B Grizzly Bears; 0B Grizzly Bears; 1H Deflecting Swat; 1H Untimely Malfunction; 1B Mountain*3{}; libs Forest*8",
                if guard {
                    "; 1B Tomakul Honor Guard"
                } else {
                    ""
                }
            ),
        );
        exec(
            &mut g,
            if trig {
                "play 0 pay=2,3,4 prio; choice; t 5"
            } else {
                "act 1; t 5"
            },
        );
        let abil = g.top().unwrap().id;
        assert!(!g.top().unwrap().kind.is_spell());
        exec(&mut g, &format!("pass; cast {card}"));
        if card == 8 {
            pick_mode_mask(&mut g, 2);
        }
        exec(
            &mut g,
            &format!("t s0; pay {}", if card == 7 { "9,10,11" } else { "9,10" }),
        );
        let d = resolving(&mut g);
        if !guard {
            assert!(
                d.reason == Reason::Priority
                    && g.top().unwrap().id == abil
                    && g.top().unwrap().targets == [g.obj(5)]
            );
            exec(&mut g, "settle");
            check(&g, "zone 5=H1");
            continue;
        }
        assert!(
            d.player == PlayerId(1)
                && d.reason == Reason::ResolveEntityChoice
                && d.index(&Candidate::Object { object: g.obj(6) }).is_some() == !trig
        );
        exec(&mut g, "t 12; req; restore");
        let [entry, ward] = &g.state.rules.stack[..] else {
            panic!()
        };
        assert!(entry.id == abil && ward.controller == PlayerId(1));
        let d = resolving(&mut g);
        assert!(d.player == PlayerId(0) && d.reason == Reason::OptionalEffect);
        exec(&mut g, "flag decline; settle");
        check(&g, "stack=0; zone 12=B");
    }

    let mut g = setup(
        &[WILLBENDER],
        "any; 0H Willbender; 1H Lightning Bolt; 0B Grizzly Bears; 1B Grizzly Bears; 0B Island*5; 1B Mountain; libs Forest*8",
    );
    exec(
        &mut g,
        "cast_down 0; req; pay 4,5,6; settle; pass; play 1 t=2 pay=9 prio",
    );
    let bolt = g.top().unwrap().id;
    exec(&mut g, "pass 3; face_up 0; pay 7,8");
    let trig = g.top().unwrap().id;
    assert!(trig != bolt && g.req().index(&Candidate::Stack { stack: trig }).is_none());
    exec(&mut g, "t s0; restore");
    let d = resolving(&mut g);
    assert!(
        d.player == PlayerId(0)
            && d.reason == Reason::ResolveEntityChoice
            && d.index(&Candidate::Stack { stack: bolt }).is_none()
    );
    exec(&mut g, "t 3; req; restore");
    assert_eq!(
        g.top().unwrap().entity_targets,
        [TargetEntity::Object { object: g.obj(3) }]
    );
    exec(&mut g, "settle");
    check(&g, "zone 2=B; zone 3=G1");
}
