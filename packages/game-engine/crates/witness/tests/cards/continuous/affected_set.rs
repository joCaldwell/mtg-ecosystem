//! CR 302.6, 400.7, 608.2b–c, 611.2c, 702.10b: continuous affected sets, partial legal targets, and sibling provenance.
use super::*;
use mtg_witness::{check, exec, record as r7, setup};

const RALLYING_ROAR: &str = r7!("40ee79dd-cf53-415c-8e3c-d1a125a735db");
const SYNCHRONIZED_STRIKE: &str = r7!("59d9070c-dc60-420e-aa0e-32cfb97dfe88");
const BROADCAST_TAKEOVER: &str = r7!("e0d221da-16cd-4399-830f-eecc9a0912eb");

fn captured(g: &Game) -> Vec<Vec<ObjectId>> {
    g.state
        .rules
        .effects
        .iter()
        .filter_map(|e| match &e.kind {
            ResolvedEffectKind::Continuous { targets, .. } => {
                let mut t = targets.clone();
                t.sort();
                Some(t)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn continuous_affected_sets_partial_targets_and_sibling_provenance() {
    // Rallying Roar: captures own Bears (tapped + home), untaps both, leaves opponent's Bears alone.
    let mut g = setup(
        &[RALLYING_ROAR],
        "0H Rallying Roar; 0B Grizzly Bears*2; 1B Grizzly Bears; 0B Plains*3; libs Forest*6",
    );
    let mut ours = vec![g.obj(1), g.obj(2)];
    ours.sort();
    exec(
        &mut g,
        "atk 1->1; req; chk tap 1=y; play 0 pay=4..=6; chk tap 1=n; chk tap 2=n; chk pt 1=3/3; chk pt 2=3/3; chk pt 3=2/2",
    );
    assert_eq!(captured(&g), vec![ours]);

    // Synchronized Strike: bouncing one target in response still untaps & pumps the remaining legal target.
    let mut g = setup(
        &[SYNCHRONIZED_STRIKE],
        "0H Synchronized Strike; 0H Unsummon; 0B Grizzly Bears*2; 0B Forest*3; 0B Island; libs Forest*6",
    );
    let kept = g.obj(2);
    exec(
        &mut g,
        "atk 2->1,3->1; cast 0; t 2,3; pay 4..=6; cast 1; t 3; pay 7; settle; chk tap 2=n; chk pt 2=4/4; chk zone 3=H0",
    );
    assert_eq!(captured(&g), vec![vec![kept]]);

    // Broadcast Takeover: steals tapped Myr + noncreature Sol Ring with haste; forged Bears grant rejected by sibling proof.
    let mut g = setup(
        &[BROADCAST_TAKEOVER],
        "0H Broadcast Takeover; 1B Darksteel Myr; 1B Grizzly Bears; 1B Sol Ring; 0B Mountain*5; libs Forest*6",
    );
    let [myr, bears, ring] = [1, 2, 3].map(|i| g.obj(i));
    exec(
        &mut g,
        "to_turn 1; atk 1->0; blk -; to_main 0; chk tap 1=y; play 0 pay=4..=8; chk ctrl 1=0; chk tap 1=n; chk has_kw 1=Haste; chk ctrl 2=1; chk no_kw 2=Haste; chk ctrl 3=0; chk has_kw 3=Haste",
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
