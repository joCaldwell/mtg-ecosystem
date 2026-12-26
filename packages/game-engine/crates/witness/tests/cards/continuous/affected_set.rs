//! CR 302.6, 400.7, 608.2b–c, 611.2c, 702.10b: continuous affected sets, partial legal targets, and sibling provenance.
use super::*;
use mtg_witness::{check, exec, record as r7, setup};

const RALLYING_ROAR: &str = r7!("40ee79dd-cf53-415c-8e3c-d1a125a735db");
const SYNCHRONIZED_STRIKE: &str = r7!("59d9070c-dc60-420e-aa0e-32cfb97dfe88");
const BROADCAST_TAKEOVER: &str = r7!("e0d221da-16cd-4399-830f-eecc9a0912eb");
const WAKE_THE_PAST: &str = r7!("34143cfa-aa48-481c-af42-1240af174b80");

#[test]
fn continuous_affected_sets_partial_targets_and_sibling_provenance() {
    run_cases(&[
        (
            "CR 611.2c: the target and its namesakes are fixed before a later entrant",
            &[r7!(witness_only "0dd95516-893d-477e-a38c-3cc37c6e7ae0")],
            "any; 0H Bile Blight; 0B Swamp*2; 0B Colossal Dreadmaw; 1B Colossal Dreadmaw; 0H Colossal Dreadmaw; 0B Forest*6; libs Forest*4",
            "play 0 t=3 pay=1,2; recover; play 5 pay=6..=11; settle",
            "pt 3=3/3; pt 4=3/3; pt 5=6/6",
        ),
        (
            "CR 303.4m, 608.2h: a departed host still supplies its creature types",
            &[r7!(witness_only "0b5f94be-7e56-44ee-9af2-d664d9f91193")],
            "any; 0H Crown of Vigor; 0B Forest*2; 0B Grizzly Bears; 1B Grizzly Bears; 0H Unsummon; 0B Island; libs Forest*4",
            "play 0 t=3 pay=1,2; act 0; pay; cast 5; t 3; pay 6; settle; recover",
            "zone 3=H0; pt 4=3/3",
        ),
        (
            "CR 701.8: one no-regeneration batch destroys both permanents",
            &[r7!(witness_only "f79f5cb7-d238-41ab-85f0-eb21cc6bf561")],
            "any; 0H Plague Spores; 0B Mountain*5; 0B Swamp; 1B Grizzly Bears; 2B Forest; libs Forest*4",
            "cast 0; t 7,8; pay 1..=6; settle",
            "zone 7=G1; zone 8=G2",
        ),
    ]);
    // Rallying Roar: captures own Bears (tapped + home), untaps both, leaves opponent's Bears alone.
    let mut g = setup(
        &[RALLYING_ROAR],
        "0H Rallying Roar; 0B Grizzly Bears*2; 1B Grizzly Bears; 0B Plains*3; libs Forest*6",
    );
    exec(
        &mut g,
        "atk 1->1; req; chk tap 1=y; play 0 pay=4..=6; chk tap 1=n; chk tap 2=n; chk pt 1=3/3; chk pt 2=3/3; chk pt 3=2/2",
    );

    // Wake the Past: "they" are the artifacts the mass return put onto the battlefield; Bears stays.
    let mut g = setup(
        &[WAKE_THE_PAST],
        "0H Wake the Past; 0G Darksteel Myr; 0G Sol Ring; 0G Grizzly Bears; 0B Plains*6; 0B Mountain; libs Forest*6",
    );
    exec(
        &mut g,
        "to_main 0; play 0 pay=4..=10 check; chk zone 1=B; chk zone 2=B; chk zone 3=G0; chk has_kw 1=Haste; chk has_kw 2=Haste",
    );

    // Synchronized Strike: bouncing one target in response still untaps & pumps the remaining legal target.
    let mut g = setup(
        &[SYNCHRONIZED_STRIKE],
        "0H Synchronized Strike; 0H Unsummon; 0B Grizzly Bears*2; 0B Forest*3; 0B Island; libs Forest*6",
    );
    exec(
        &mut g,
        "atk 2->1,3->1; cast 0; t 2,3; pay 4..=6; cast 1; t 3; pay 7; settle; chk tap 2=n; chk pt 2=4/4; chk zone 3=H0",
    );

    // Broadcast Takeover: steals tapped Myr + noncreature Sol Ring with haste; forged Bears grant rejected by sibling proof.
    let mut g = setup(
        &[BROADCAST_TAKEOVER],
        "0H Broadcast Takeover; 1B Darksteel Myr; 1B Grizzly Bears; 1B Sol Ring; 0B Mountain*5; libs Forest*6",
    );
    let [myr, bears, ring] = [1, 2, 3].map(|i| g.obj(i));
    exec(
        &mut g,
        "to_turn 1; atk 1->0; blk -; to_main 0; chk tap 1=y; play 0 pay=4..=8; chk ctrl 1=0; chk tap 1=n; chk has_kw 1=Haste; chk ctrl 2=1; chk no_kw 2=Haste; chk ctrl 3=0; chk has_kw 3=Haste; leaves",
    );
    assert!(
        !g.characteristics(ring)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    let snap = g.snapshot().unwrap();
    assert_eq!(restore_snapshot(&g, &snap).snapshot().unwrap(), snap);

    let mut forged = g.fork();
    let handles: Vec<_> = (0..4)
        .map(|v| {
            forged.state.knowledge.visibility[v]
                .handles
                .handle_for(bears)
                .unwrap()
                .clone()
        })
        .collect();
    let grant = forged.state.rules.effects.iter_mut().filter(|e| matches!(&e.kind, ResolvedEffectKind::Continuous { targets, .. } if targets.contains(&myr))).max_by_key(|e| e.id).unwrap();
    let ResolvedEffectKind::Continuous { targets, .. } = &mut grant.kind else {
        unreachable!()
    };
    let at = targets.partition_point(|t| *t < bears);
    targets.insert(at, bears);
    grant.target_handles.splice(at * 4..at * 4, handles);
    let err = forged
        .snapshot()
        .and_then(|s| Game::restore(g.prepared.as_ref().clone(), &s).map(drop))
        .unwrap_err();
    assert_eq!(err.to_string(), "effect definition/provenance invariant");

    let r = attackers(&mut g);
    assert!(
        r.index(&Candidate::Object { object: myr }).is_some()
            && r.index(&Candidate::Object { object: bears }).is_none()
    );
    check(&g, "ctrl 1=0");
}
