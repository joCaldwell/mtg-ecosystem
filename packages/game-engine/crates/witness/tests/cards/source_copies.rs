//! Token copies of an ability's own source: unpumped copiable values, destroyed/flickered LKI,
//! back-face transformed copies, and end-step conditional tapped copies.
//! CR 110.5, 111.1-2, 400.7, 603.4, 608.2h, 707.2/8a, 712.11.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const MYR_PROPAGATOR: &str = record!("d071e2fc-3be8-4168-afa9-ba34edad18b9");
const COMPY_SWARM: &str = record!("f5bd96dd-0d1f-4923-a014-6c8dcb3b2266");
const THRABEN_GARGOYLE: &str = record!("9b5cf592-8385-4115-b27a-98f42bdf6329");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");

fn tokens(g: &Game) -> Vec<ObjectId> {
    let mut ids: Vec<_> = g
        .state
        .rules
        .tokens
        .keys()
        .filter_map(|c| g.state.rules.objects.get(c))
        .filter(|o| o.zone == Zone::Battlefield)
        .map(|o| o.id)
        .collect();
    ids.sort();
    ids
}

fn verify_copy(g: &Game, expected_name: &str, expected_orig: ObjectId, tapped: bool) -> ObjectId {
    let [tok] = tokens(g)[..] else {
        panic!("{:?}", tokens(g))
    };
    let tokens::TokenTemplate::TokenCopy { original, .. } = g.state.rules.tokens[&tok.card].spec
    else {
        panic!()
    };
    assert!(
        g.state.rules.tokens[&tok.card].definition.name == expected_name
            && original == expected_orig
    );
    let c = g.current(tok).unwrap();
    assert!(
        g.state.rules.cards[&tok.card].owner == PlayerId(0)
            && c.controller == PlayerId(0)
            && c.tapped == tapped
    );
    let rows = |s: u8| {
        let mut r: Vec<_> = g
            .observe_seat(s)
            .view
            .objects
            .into_iter()
            .filter(|o| o.token.is_some() && o.zone == Zone::Battlefield)
            .map(|o| {
                (
                    o.oracle_id,
                    o.owner,
                    o.controller,
                    o.tapped,
                    o.characteristics,
                    o.names,
                    o.attached_to.is_some(),
                )
            })
            .collect();
        r.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
        r
    };
    let s0 = rows(0);
    assert!(s0.len() == 1 && (1..4).all(|s| rows(s) == s0));
    assert_eq!(
        restore_snapshot(g, &g.snapshot().unwrap())
            .characteristics(tok)
            .unwrap(),
        g.characteristics(tok).unwrap()
    );
    tok
}

/// CR 110.5, 400.7, 603.4, 608.2h, 707.2/8a, 712.11: Myr Propagator (unpumped & Murdered LKI),
/// transformed + Cloudshifted Thraben Gargoyle (back-face Horror copy), and Compy Swarm end-step copy.
#[test]
fn source_copies_unpumped_lki_transformed_and_end_step_conditional() {
    // Pumped Myr Propagator -> untapped 1/1 copy.
    let mut g = setup(
        &[MYR_PROPAGATOR],
        "any; 0B Myr Propagator; 0H Giant Growth; 0B Forest*4; libs Forest*20",
    );
    let myr = g.obj(0);
    exec(&mut g, "play 1 t=0 pay=2 check");
    check(&g, "pt 0=4/4");
    exec(&mut g, "use 0 pay=3,4,5 check");
    let tok = verify_copy(&g, "Myr Propagator", myr, false);
    assert_eq!(g.characteristics(tok).unwrap().power, Some(1.into()));
    check(&g, "tap 0=y");

    // Murdered Myr Propagator -> copies LKI.
    let mut g = setup(
        &[MYR_PROPAGATOR],
        "any; 0B Myr Propagator; 0H Murder; 0B Swamp*3; 0B Forest*3; libs Forest*20",
    );
    let myr = g.obj(0);
    exec(
        &mut g,
        "use 0 pay=5,6,7 prio; play 1 t=0 pay=2,3,4 prio; settle",
    );
    check(&g, "zone 0=G0");
    let tok = verify_copy(&g, "Myr Propagator", myr, false);
    assert_eq!(g.characteristics(tok).unwrap().power, Some(1.into()));

    // Transformed Thraben Gargoyle flickered by Cloudshift -> back-face Gargoyle Horror token copy.
    let mut garg = mtg_witness::lower(THRABEN_GARGOYLE);
    let back = garg.back_face.as_mut().unwrap();
    back.activated
        .push(mtg_witness::lower(MYR_PROPAGATOR).activated[0].clone());
    back.source_labels.as_mut().unwrap().activated.push(0);
    back.capabilities = back.requirements();
    garg.capabilities = garg.requirements();
    let mut g = Board::from_catalog(
        mtg_witness::catalog_defs([garg, mtg_witness::lower(CLOUDSHIFT)]),
        "source-copies",
    )
    .battlefield(0, "Thraben Gargoyle")
    .hand(0, "Cloudshift")
    .battlefield(0, "Plains")
    .battlefield_n(0, "Forest", 9)
    .libraries("Forest", 20)
    .start();
    exec(&mut g, "use 0 pay=3,4,5,6,7,8 check");
    let antag = g.obj(0);
    assert_eq!(g.current(antag).unwrap().face(), CardFace::Back);
    exec(
        &mut g,
        "use 0 pay=9,10,11 prio; play 1 t=0 pay=2 prio; settle",
    );
    let ret = g.obj(0);
    assert!(ret != antag && g.current(ret).unwrap().face() == CardFace::Front);
    let tok = verify_copy(&g, "Thraben Gargoyle", antag, false);
    let def = &g.state.rules.tokens[&tok.card].definition;
    assert!(
        g.current(tok).unwrap().face() == CardFace::Back
            && def.face(CardFace::Front).is_some()
            && def.face(CardFace::Back).is_some()
    );
    assert!(
        g.characteristics(tok)
            .unwrap()
            .subtypes
            .iter()
            .any(|s| s == "Horror")
            && !g
                .characteristics(ret)
                .unwrap()
                .subtypes
                .iter()
                .any(|s| s == "Horror")
    );

    // Compy Swarm: tapped copy at P0's end step after turn-1 death; none on other seats or deathless turn.
    let mut g = setup(
        &[COMPY_SWARM],
        "any; 0B Compy Swarm; 0H Lightning Bolt*2; 0B Mountain*2; 1B Grizzly Bears; 2B Grizzly Bears; libs Forest*20",
    );
    let swarm = g.obj(0);
    exec(&mut g, "play 1 t=5 pay=3 check");
    assert!(tokens(&g).is_empty());
    g.pass_until(|game, d| game.state.rules.turn_owner == PlayerId(1) && d.player == PlayerId(0));
    let tok = verify_copy(&g, "Compy Swarm", swarm, true);
    check(&g, "tap 0=n");
    exec(&mut g, "play 2 t=6 pay=4 check");
    g.pass_until(|game, _| {
        if game.state.rules.turn_owner != PlayerId(0) {
            assert_eq!(tokens(game), [tok]);
        }
        game.state.rules.turn.number == 6
    });
    assert_eq!(tokens(&g), [tok]);
    g.checked_recoverable();
}
