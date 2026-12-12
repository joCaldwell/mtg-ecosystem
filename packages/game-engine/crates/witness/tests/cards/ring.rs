//! CR 701.54: the Ring, its bearer and completed temptations.
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

pub(super) const ESCAPE: &str = record!("4f958678-2a32-4a30-8fe7-47df9ada6b2f");
const CALL: &str = record!("9fcb920c-b8d7-4a79-a335-f63050182cca");

#[test]
fn mandatory_choice_loses_its_only_candidate() {
    const TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
    let mut g = setup(
        &[ESCAPE, TREASON, CALL],
        "0H Act of Treason; 0H Birthday Escape; 1B Grizzly Bears; 0B Call of the Ring; 0B Mountain*3; 0B Island; libs Forest*6",
    );
    exec(
        &mut g,
        "play 0 t=2 pay=4..=6; cast 1; pay 7; choice; chk has_offer=2; recover",
    );
    let v = g.observe_seat(2).view;
    assert_eq!(v.emblems[0].name.as_deref(), Some("The Ring"));
    assert_eq!(v.players[0].temptations, 0.into());
    exec(
        &mut g,
        "concede 1; settle; recover; chk stack=0; chk life 0=40",
    );
    assert_eq!(g.observe_seat(2).view.players[0].temptations, 1.into());
}

#[test]
fn choosing_again_counts_without_a_second_grant() {
    let mut g = setup(
        &[ESCAPE, CALL],
        "0H Birthday Escape*2; 0B Grizzly Bears; 0B Call of the Ring; 0B Island*2; libs Forest*8",
    );
    exec(
        &mut g,
        "cast 0; pay 4; choice; pickc 2; choice; recover; pick 0; settle; cast 1; pay 5; choice; pickc 2; choice; pick 0; settle; recover; chk life 0=36",
    );
    let v = g.observe_seat(1).view;
    assert_eq!(v.players[0].temptations, 2.into());
    assert_eq!(v.emblems.len(), 1);
    assert_eq!(v.emblems[0].abilities.len(), 2);
    assert!(v.objects.iter().any(|o| o.designations.ring_bearer));
}

#[test]
fn earned_abilities_bind_each_blocker_at_declaration() {
    const CLAIM: &str = record!("8b0a0991-2327-45ea-b47f-c31db367fa1d");
    const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
    const ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");
    const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
    let mut g = setup(
        &[CLAIM, ESCAPE, OX, ANGER, CLOUDSHIFT],
        "any; 0H Claim the Precious; 0H Birthday Escape*2; 0B Grizzly Bears; 1B Yoked Ox*2; 2B Grizzly Bears; 0B Swamp*3; 0B Island*2; 0H Blind with Anger; 0B Mountain*4; 1H Cloudshift; 1B Plains; 0H Forest; 0H Birthday Escape; 0B Island; 1B Colossal Dreadmaw; libs Forest*9",
    );
    exec(
        &mut g,
        "cast 0; t 6; pay 7..=9; choice; pickc 3; settle; cast 1; pay 10; choice; pickc 3; settle; cast 2; pay 11; choice; pickc 3; settle; recover",
    );
    assert_eq!(g.observe_seat(2).view.emblems[0].abilities.len(), 3);
    assert!(g.derived_characteristics(g.obj(3)).unwrap().legendary);
    assert!(!g.can_block(g.obj(22), g.obj(3)));
    let mut hit = g.fork();
    exec(
        &mut hit,
        "cast 20; pay 21; choice; pickc 3; settle; atk 3->1; choice; pickc 19; settle; blk -; to Main2; chk life 1=35; chk life 2=37; chk life 3=37; recover",
    );
    exec(&mut g, "atk 3->1; req");
    let v = g.observe_seat(0).view;
    assert_eq!(
        v.stack[0].triggered.as_ref().unwrap().text.as_ref(),
        Some(&v.emblems[0].abilities[1])
    );
    exec(
        &mut g,
        "choice; recover; pickc 19; settle; blk 4->3,5->3; choice; recover; order 0,1; req",
    );
    let v = g.observe_seat(2).view;
    assert_eq!(
        v.stack[0].triggered.as_ref().unwrap().text.as_ref(),
        Some(&v.emblems[0].abilities[2])
    );
    exec(&mut g, "settle; recover");
    let mut departed = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut departed, "concede 0; req; recover");
    assert!(departed.observe_seat(2).view.emblems.is_empty());
    exec(
        &mut g,
        "play 12 t=4 pay=13..=16; pass; play 17 t=5 pay=18; to Main2; chk zone 4=G1; chk zone 5=B; recover",
    );
}

#[test]
fn temptation_precedes_the_attacking_sources_draw_check() {
    const FRODO: &str = record!("58ee8c10-7be8-4889-944d-13cae0a4166d");
    const SALVE: &str = record!("8da8644c-75a1-4fe9-8e94-900d948d631c");
    let mut g = setup(
        &[FRODO, SALVE, ESCAPE],
        "any; 0B Frodo, Adventurous Hobbit; 0H Healing Salve; 0H Birthday Escape; 0B Plains; 0B Island; 0B Grizzly Bears; libs Forest*8",
    );
    exec(
        &mut g,
        "cast 1; mode 0; t p0; pay 3; settle; cast 2; pay 4; choice; pickc 5; settle; atk 0->1; choice; recover; pickc 0; settle; chk hand 0=2",
    );
}

#[test]
fn intervening_conditions_use_the_choice_and_the_live_bearer() {
    const RANGERS: &str = record!("7de2a364-4383-437a-b6d6-55e4721a0141");
    const GANDALF: &str = record!("7f7c917b-f940-4f43-bafa-31f50a6d9d6f");
    const FARAMIR: &str = record!("adeed5e8-9019-4740-83ea-67dcd754e194");
    let mut g = setup(
        &[ESCAPE, RANGERS, GANDALF, FARAMIR],
        "any; 0B Dúnedain Rangers; 0B Gandalf, Friend of the Shire; 0B Faramir, Field Commander; 0H Forest; 0H Birthday Escape*2; 0B Island*2; 0H Lightning Bolt; 0B Mountain; libs Forest*9",
    );
    exec(
        &mut g,
        "land 3; req; chk stack=1; cast 4; pay 6; choice; pickc 1; req; chk stack=2; cast 5; pay 7; choice; pickc 2; req; chk stack=3; recover; play 8 t=1 pay=9; settle; chk tok 0=1; chk hand 0=3; chk stack=0",
    );
    assert_eq!(g.observe_seat(1).view.players[0].temptations, 2.into());
}

/// CR 701.54c, 613.6: admission pairs the grant with its action and reads
/// scopes and domains by rule, not atom order.
#[test]
fn admission_pairs_the_grant_with_its_action_in_any_atom_order() {
    use mtg_contracts::Instruction;
    use mtg_contracts::kir::{self, Amount, Change, ChoiceDomain, Node, Scope, SetExpr, Verb};
    let base = mtg_witness::lower(ESCAPE);
    let tiers = kir::definition_tiers(&base).unwrap();
    let admits = |edit: &dyn Fn(&mut Vec<Node>)| {
        let mut d = base.clone();
        for step in &mut d.spell.as_mut().unwrap().instructions {
            if let Instruction::Kernel {
                node: Node::Seq(nodes),
                ..
            } = step
            {
                edit(nodes);
            }
        }
        d.capabilities = d.requirements();
        d.validate().is_ok() && kir::definition_tiers(&d).is_ok_and(|t| t == tiers)
    };
    let effects = |nodes: &mut Vec<Node>, edit: &dyn Fn(&mut Scope, &mut Vec<Change>)| {
        let Node::Do(Verb::CreateEmblem { statics, .. }) = &mut nodes[0] else {
            panic!("grant first");
        };
        for s in statics {
            if let kir::StaticEffect::Continuous {
                affects, changes, ..
            } = &mut s.effect
            {
                edit(affects, changes);
            }
        }
    };
    assert!(!admits(&|nodes| drop(nodes.remove(0))));
    assert!(!admits(&|nodes| drop(nodes.remove(1))));
    assert!(admits(&|nodes| {
        let Node::Perform { body, .. } = &mut nodes[1] else {
            panic!("action second");
        };
        let Node::Choose {
            domain:
                ChoiceDomain::Objects {
                    set: SetExpr::Matching { filter, .. },
                    ..
                },
            ..
        } = body.as_mut()
        else {
            panic!("bearer choice");
        };
        filter.0.reverse();
    }));
    assert!(admits(&|nodes| effects(nodes, &|scope, _| {
        let Scope::Matching { filter, .. } = scope else {
            panic!("matched scope");
        };
        filter.0.reverse();
    })));
    assert!(!admits(&|nodes| effects(nodes, &|_, changes| {
        changes.push(Change::PowerToughness {
            power: Amount::fixed(1),
            toughness: Amount::fixed(1),
        });
    })));
}
