//! Separate event-participant bindings & LKI reads: multi-blocker pairs (Ashmouth Hound + Skewer
//! Slinger), counterpart controller now/departed (Meglonoth), dead-incarnation power (Mortis Dogs),
//! and departed-source pronoun damage (City of Brass). CR 400.7, 509.3b/d, 603.10, 608.2h.
use super::*;
use mtg_witness::{check, exec, record, setup};

const ASHMOUTH_HOUND: &str = record!("d40fd63b-f55d-49f6-b4e5-a8d00f22e8e1");
const SKEWER_SLINGER: &str = record!("2e8433a2-ad71-4d30-84fe-12b709197824");
const MEGLONOTH: &str = record!("92e287b1-7cb1-4536-8942-d1ad059bf9bc");
const MORTIS_DOGS: &str = record!("a89994d0-2110-4ca0-abfc-5dd232981acf");
const CITY_OF_BRASS: &str = record!("f25351e3-539b-4bbc-b92d-6480acf4d722");

fn move_to(g: &mut Game, object: ObjectId, destination: Zone) -> ObjectId {
    g.commit_batch(
        BatchCause::Fixture,
        EventGroup::Occurrence {
            proposed: ProposedEvent::Move {
                object,
                destination,
            },
        },
    )
    .unwrap();
    let next = g.obj(object.card.0);
    assert_ne!(next, object);
    next
}

#[test]
fn object_roles_blocking_pairs_counterparts_and_departure_facts() {
    // Ashmouth Hound (granted UnlimitedBlocks) + Skewer Slinger: 4 distinct (source, subject) triggers.
    use mtg_contracts::{
        StaticAbility,
        kir::{CombatRequirement, Scope, StaticEffect, StaticRule},
    };
    let mut defs = compiled(&[ASHMOUTH_HOUND, SKEWER_SLINGER], false);
    defs[0].static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::Rule {
            condition: None,
            rule: StaticRule::Combat {
                affects: Scope::Source,
                requirement: CombatRequirement::UnlimitedBlocks,
            },
        },
    });
    defs[0].source_labels = None;
    defs[0].capabilities = defs[0].requirements();
    let mut g = mtg_witness::board_defs(defs)
        .step(TurnStep::BeginningCombat)
        .battlefield(0, "Skewer Slinger")
        .battlefield(0, "Grizzly Bears")
        .battlefield(1, "Ashmouth Hound")
        .battlefield(1, "Grizzly Bears")
        .libraries("Island", 6)
        .game(TraceMode::Detailed);
    let [slinger, bear, hound, other] = [0, 1, 2, 3].map(|i| g.obj(i));
    exec(
        &mut g,
        "atk 0->1,1->1; blk 2->0,2->1,3->0; order 0,1; order 0,1; req",
    );
    check(&g, "stack=4");
    let mut got: Vec<_> = g
        .state
        .rules
        .stack
        .iter()
        .map(|e| match &e.kind {
            StackKind::Triggered { witness, .. } => (e.source.unwrap(), witness.subject().unwrap()),
            _ => panic!(),
        })
        .collect();
    got.sort();
    let mut want = vec![
        (slinger, hound),
        (slinger, other),
        (hound, slinger),
        (hound, bear),
    ];
    want.sort();
    assert_eq!(got, want);
    exec(&mut g, "recover; settle");
    check(&g, "dmg 1=1; dmg 3=1; dmg 0=1; zone 2=G1");

    // Meglonoth reads blocked attacker's current or last controller (stolen by seat 2, optionally bounced).
    use crate::token_controllers::{ACT_OF_AGGRESSION, aggression};
    for leaves in [false, true] {
        let mut g = setup(
            &[MEGLONOTH, ACT_OF_AGGRESSION],
            "any; step=BeginCombat; 0B Grizzly Bears; 1B Meglonoth; 2H Act of Aggression; \
             0H Unsummon; 0B Island; 2B Mountain*5; libs Island*6",
        );
        let attacker = g.obj(0);
        exec(&mut g, "atk 0->1; blk 1->0; req");
        let orig = g.top().unwrap().id;
        while g.req().player != PlayerId(2) {
            Driver::pass(&mut g);
        }
        aggression(&mut g, 2, attacker, &[5, 6, 7, 8, 9]);
        drive(&mut g, &[], |g| g.top().is_ok_and(|e| e.id == orig));
        check(&g, "ctrl 0=2");
        if leaves {
            exec(&mut g, "play 3 t=0 pay=4 prio");
            drive(&mut g, &[], |g| g.top().is_ok_and(|e| e.id == orig));
            assert!(g.current(attacker).is_err());
        }
        exec(&mut g, "recover; settle");
        check(&g, "life 0=40; life 1=40; life 2=34");
    }

    // Mortis Dogs: attacking (4 power) murdered -> returns via fixture as 2/2, trigger still deals LKI 4.
    let mut g = setup(
        &[MORTIS_DOGS],
        "any; step=BeginCombat; 0B Mortis Dogs; 0H Murder; 0B Swamp*3; libs Island*6",
    );
    let dogs = g.obj(0);
    exec(&mut g, "atk 0->1; blk -");
    check(&g, "pt 0=4/2");
    exec(&mut g, "play 1 t=0 pay=2,3,4 prio");
    drive(&mut g, &[], |g| g.current(dogs).is_err());
    let dead = g.obj(0);
    exec(&mut g, "t p1; recover");
    let ret = move_to(&mut g, dead, Zone::Battlefield);
    assert_eq!(g.characteristics(ret).unwrap().power, Some(2.into()));
    g.validate_state().unwrap();
    drive(&mut g, &[], |g| {
        g.state.rules.stack.is_empty()
            && g.state.rules.pending_triggers.is_empty()
            && matches!(g.state.rules.frame, Frame::Priority)
    });
    g.validate_state().unwrap();
    check(&g, "life 1=36");

    // City of Brass tapped for mana then returned to hand via fixture: still deals 1 from battlefield LKI.
    let mut g = setup(&[CITY_OF_BRASS], "any; 0B City of Brass; libs Island*6");
    let city = g.obj(0);
    exec(&mut g, "mana 0; col U");
    drive(&mut g, &[], triggered);
    assert_eq!(g.top().unwrap().source, Some(city));
    exec(&mut g, "recover");
    move_to(&mut g, city, Zone::Hand { owner: PlayerId(0) });
    g.validate_state().unwrap();
    drive(&mut g, &[], |g| {
        g.state.rules.stack.is_empty()
            && g.state.rules.pending_triggers.is_empty()
            && matches!(g.state.rules.frame, Frame::Priority)
    });
    g.validate_state().unwrap();
    check(&g, "life 0=39");
    let dmg = g
        .trace()
        .occurrences()
        .find_map(|r| r.actual.damage.as_ref())
        .unwrap();
    assert_eq!(
        (dmg.hits[0].source.object, dmg.hits[0].source.zone),
        (city, Zone::Battlefield)
    );
}
